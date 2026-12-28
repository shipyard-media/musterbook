mod common;
use common::*;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

struct Client {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
    next: u64,
}

impl Client {
    fn spawn(root: &std::path::Path, extra: &[&str]) -> Client {
        // Use exactly the args from the Claude Desktop example snippet (plus --root and flags for the test).
        let cfg: Value = serde_json::from_str(
            &std::fs::read_to_string("examples/claude_desktop_config.json").unwrap(),
        )
        .unwrap();
        let args: Vec<String> = cfg["mcpServers"]["musterbook"]["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| a.as_str().unwrap().to_string())
            .collect();
        let mut child = Command::new(env!("CARGO_BIN_EXE_musterbook"))
            .arg("--root")
            .arg(root)
            .args(&args)
            .arg("--no-watch")
            .args(extra)
            .env("MUSTERBOOK_CACHE", root.parent().unwrap().join("cache"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Client {
            child,
            stdin,
            out,
            next: 1,
        }
    }
    fn raw(&mut self, line: &str) -> Option<Value> {
        writeln!(self.stdin, "{line}").unwrap();
        self.stdin.flush().unwrap();
        let mut s = String::new();
        self.out.read_line(&mut s).unwrap();
        if s.is_empty() {
            None
        } else {
            Some(
                serde_json::from_str(&s)
                    .unwrap_or_else(|e| panic!("non-JSON on stdout: {s:?}: {e}")),
            )
        }
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let r = self
            .raw(&json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}).to_string())
            .unwrap();
        assert_eq!(r["id"], id);
        r
    }
    fn notify(&mut self, method: &str) {
        writeln!(self.stdin, "{}", json!({"jsonrpc":"2.0","method":method})).unwrap();
    }
    fn tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let r = self.rpc("tools/call", json!({"name": name, "arguments": args}));
        let res = &r["result"];
        let text = res["content"][0]["text"].as_str().unwrap();
        let v: Value = serde_json::from_str(text).unwrap();
        if res["isError"] == false {
            assert_eq!(
                res["structuredContent"], v,
                "structuredContent mirrors text"
            );
        }
        (res["isError"] == true, v)
    }
    fn init(&mut self, version: &str) -> Value {
        let r = self.rpc("initialize", json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "claude-desktop", "version": "1"}}));
        self.notify("notifications/initialized");
        r
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn full_session_over_stdio() {
    let (_d, s) = store();
    let mut c = Client::spawn(&s.root, &[]);

    let init = c.init("2025-06-18");
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "musterbook");
    assert!(init["result"]["capabilities"]["tools"].is_object());

    assert!(c.rpc("ping", json!({}))["result"].is_object());

    let list = c.rpc("tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "memory.search",
            "memory.read",
            "memory.write",
            "memory.append",
            "memory.list",
            "memory.delete",
            "skills.list",
            "skills.read",
            "skills.write",
            "skills.delete",
            "memory.import_preview"
        ]
    );
    for t in list["result"]["tools"].as_array().unwrap() {
        assert_eq!(t["inputSchema"]["type"], "object");
        assert!(t["description"].as_str().unwrap().len() > 20);
    }

    // write -> search -> read -> append -> read
    let (err, w) = c.tool("memory.write", json!({"title":"Prefers short answers","body":"Lead with the answer. Keep it plain.","kind":"preference","tags":["style"],"source":"run_8fa2"}));
    assert!(!err, "{w}");
    let (path, id, hash) = (
        w["path"].as_str().unwrap().to_string(),
        w["id"].as_str().unwrap().to_string(),
        w["hash"].as_str().unwrap().to_string(),
    );
    assert_eq!(path, "memory/prefers-short-answers.md");
    assert!(id.starts_with("mem_"));
    assert_eq!(hash.len(), 64);

    let (err, r) = c.tool("memory.search", json!({"query":"plain answer"}));
    assert!(!err);
    assert_eq!(r["count"], 1);
    assert_eq!(r["results"][0]["path"], path);
    assert_eq!(r["results"][0]["id"], id);

    let (_, rd) = c.tool("memory.read", json!({"id": id}));
    assert_eq!(rd["front_matter"]["source"], "run_8fa2");
    assert_eq!(rd["front_matter"]["agent"], "claude-desktop");
    assert_eq!(rd["hash"], hash);

    // a second write to the same path is refused, never silently overwritten
    let (err, e) = c.tool(
        "memory.write",
        json!({"title":"Prefers short answers","body":"x"}),
    );
    assert!(err);
    assert_eq!(e["error"], "exists");

    // source defaults to mcp:<client>
    let (_, a) = c.tool(
        "memory.append",
        json!({"path": path, "text": "- also: no emoji", "expected_hash": hash}),
    );
    assert_eq!(a["front_matter_added"], false);
    let (_, rd2) = c.tool("memory.read", json!({"path": "prefers-short-answers.md"}));
    // append keeps the original source and records the appender in last_source (default mcp:<client>)
    assert_eq!(rd2["front_matter"]["source"], "run_8fa2");
    assert_eq!(rd2["front_matter"]["last_source"], "mcp:claude-desktop");
    assert!(rd2["body"]
        .as_str()
        .unwrap()
        .ends_with("- also: no emoji\n"));
    // stale hash -> conflict
    let (err, e) = c.tool(
        "memory.append",
        json!({"path": path, "text": "x", "expected_hash": hash}),
    );
    assert!(err);
    assert_eq!(e["error"], "conflict");

    // secret refusal, with findings but never the value
    let key = format!("{}{}", "gh", "p_abcdefghijklmnopqrstuvwxyz0123456789");
    let (err, e) = c.tool(
        "memory.write",
        json!({"title":"creds","body": format!("token {key}")}),
    );
    assert!(err);
    assert_eq!(e["error"], "secret_refused");
    assert!(!e.to_string().contains("abcdefghijkl"));
    assert!(!s.root.join("memory/creds.md").exists());

    // skills
    s.add_skill(
        "morning-brief",
        "Summarize plans that changed overnight",
        "Read plans/ and list what needs approval.",
        false,
    )
    .unwrap();
    std::fs::create_dir_all(s.root.join("skills/morning-brief/scripts")).unwrap();
    std::fs::write(
        s.root.join("skills/morning-brief/scripts/run.sh"),
        "echo hi",
    )
    .unwrap();
    let (_, l) = c.tool("skills.list", json!({}));
    assert_eq!(l["count"], 1);
    assert_eq!(l["skills"][0]["name"], "morning-brief");
    assert_eq!(l["skills"][0]["path"], "skills/morning-brief/SKILL.md");
    let (_, sk) = c.tool("skills.read", json!({"name": "morning-brief"}));
    assert!(sk["body"].as_str().unwrap().contains("needs approval"));
    assert_eq!(sk["resources"], json!(["scripts/run.sh"]));
    let (err, e) = c.tool("skills.read", json!({"name": "nope"}));
    assert!(err && e["error"] == "not_found");
    let (err, _) = c.tool("skills.read", json!({"name": "../../etc/passwd"}));
    assert!(err);

    // search sees skills only when asked
    assert_eq!(
        c.tool("memory.search", json!({"query":"overnight"})).1["count"],
        0
    );
    assert_eq!(
        c.tool(
            "memory.search",
            json!({"query":"overnight","scope":"skills"})
        )
        .1["count"],
        1
    );

    // protocol errors
    assert_eq!(c.rpc("nope/nothing", json!({}))["error"]["code"], -32601);
    assert_eq!(
        c.rpc("tools/call", json!({"name":"memory.nope","arguments":{}}))["error"]["code"],
        -32602
    );
    assert_eq!(c.raw("{not json").unwrap()["error"]["code"], -32700);
    // still alive after garbage
    assert!(c.rpc("ping", json!({}))["result"].is_object());
}

#[test]
fn older_protocol_versions_and_underscore_names() {
    let (_d, s) = store();
    let mut c = Client::spawn(&s.root, &["--underscore-names"]);
    let init = c.init("2025-03-26");
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    let list = c.rpc("tools/list", json!({}));
    assert_eq!(list["result"]["tools"][0]["name"], "memory_search");
    let r = c.rpc(
        "tools/call",
        json!({"name":"memory_write","arguments":{"title":"T","body":"hello underscore"}}),
    );
    assert_eq!(r["result"]["isError"], false);
    assert!(
        r["result"].get("structuredContent").is_none(),
        "structuredContent only for 2025-06-18"
    );
    // dotted names still accepted
    let r = c.rpc(
        "tools/call",
        json!({"name":"memory.search","arguments":{"query":"underscore"}}),
    );
    assert_eq!(r["result"]["isError"], false);
    // unknown version -> server offers its latest
    let mut c2 = Client::spawn(&s.root, &[]);
    assert_eq!(
        c2.init("2099-01-01")["result"]["protocolVersion"],
        "2025-06-18"
    );
}

#[test]
fn example_configs_are_well_formed() {
    let j: Value = serde_json::from_str(
        &std::fs::read_to_string("examples/claude_desktop_config.json").unwrap(),
    )
    .unwrap();
    assert_eq!(j["mcpServers"]["musterbook"]["args"], json!(["mcp"]));
    let t = std::fs::read_to_string("examples/codex_config.toml").unwrap();
    assert!(t.contains("[mcp_servers.musterbook]") && t.contains(r#"args = ["mcp"]"#));
    let y = std::fs::read_to_string("examples/planloop_config.yaml").unwrap();
    let v: Value = serde_yaml_ng::from_str(&y).unwrap();
    assert_eq!(
        v["tools"]["mcp_servers"]["musterbook"]["args"],
        json!(["mcp"])
    );
}

#[test]
fn watcher_in_server_keeps_index_fresh_for_external_edits() {
    // Without --no-watch the server also runs the file watcher.
    let (_d, s) = store();
    let mut child = Command::new(env!("CARGO_BIN_EXE_musterbook"))
        .arg("--root")
        .arg(&s.root)
        .arg("mcp")
        .env("MUSTERBOOK_CACHE", s.root.parent().unwrap().join("cache"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    std::fs::write(s.root.join("memory/ext.md"), "# Ext\n\nedited in hashmark").unwrap();
    let t = std::time::Instant::now();
    loop {
        let n = s
            .index()
            .unwrap()
            .search("hashmark", &musterbook::index::SearchOpts::default())
            .unwrap()
            .len();
        if n == 1 {
            break;
        }
        assert!(t.elapsed() < std::time::Duration::from_secs(3));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        t.elapsed() < std::time::Duration::from_secs(1),
        "{:?}",
        t.elapsed()
    );
    let _ = child.kill();
    let _ = child.wait();
}

#[test]
fn skills_write_preserves_and_scans_frontmatter_over_stdio() {
    let (_d, s) = store();
    let mut c = Client::spawn(&s.root, &[]);
    c.init("2025-06-18");
    let key = format!("{}{}", "gh", "p_abcdefghijklmnopqrstuvwxyz0123456789");
    let (err, e) = c.tool(
        "skills.write",
        json!({"name":"s3","description":"d","body":"x","policy":key}),
    );
    assert!(err);
    assert_eq!(e["error"], "secret_refused");
    assert!(!s.root.join("skills/s3").exists());

    std::fs::create_dir_all(s.root.join("skills/guarded")).unwrap();
    let p = s.root.join("skills/guarded/SKILL.md");
    std::fs::write(&p, "---\nname: guarded\ndescription: old\ntools: [musterbook.memory.read]\napprovals: [mail.send=deny]\npolicy: strict\nlicense: MIT\nsource: cli\nschema: 1\n---\nold\n").unwrap();
    let (_, r) = c.tool("skills.read", json!({"name":"guarded"}));
    let h = r["hash"].clone();
    let (err, w) = c.tool(
        "skills.write",
        json!({"name":"guarded","description":"d","body":"updated body","overwrite":true,"expected_hash":h}),
    );
    assert!(!err, "{w}");
    let t = std::fs::read_to_string(&p).unwrap();
    for want in [
        "tools: [musterbook.memory.read]",
        "approvals: [mail.send=deny]",
        "policy: strict",
        "license: MIT",
    ] {
        assert!(t.contains(want), "{t}");
    }
    // explicit field replaces only that field
    let (err, _) = c.tool(
        "skills.write",
        json!({"name":"guarded","body":"b3","policy":"lax","overwrite":true}),
    );
    assert!(!err);
    let t = std::fs::read_to_string(&p).unwrap();
    assert!(
        t.contains("policy: lax") && t.contains("mail.send=deny") && t.contains("license: MIT")
    );
    // secret in a custom key of a full SKILL.md body
    let doc = format!("---\nname: fm3\ndescription: d\nnote: {key}\n---\nx\n");
    let (err, e) = c.tool("skills.write", json!({"body": doc}));
    assert!(err);
    assert_eq!(e["error"], "secret_refused");
    assert!(!s.root.join("skills/fm3").exists());
    // create from full SKILL.md keeps unknown keys and stringifies version
    let (err, w) = c.tool(
        "skills.write",
        json!({"body":"---\nname: fm2\ndescription: d\nlicense: MIT\nversion: 2\n---\nx\n"}),
    );
    assert!(!err, "{w}");
    let t = std::fs::read_to_string(s.root.join("skills/fm2/SKILL.md")).unwrap();
    assert!(
        t.contains("license: MIT") && t.contains("version: '2'"),
        "{t}"
    );
}

#[test]
fn skills_write_update_delete_over_stdio() {
    let (_d, s) = store();
    let mut c = Client::spawn(&s.root, &[]);
    let init = c.init("2025-06-18");

    // annotations: write is not read-only, delete is destructive
    let list = c.rpc("tools/list", json!({}));
    let tool = |n: &str| -> Value {
        list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == n)
            .unwrap()
            .clone()
    };
    assert_eq!(tool("skills.write")["annotations"]["readOnlyHint"], false);
    assert_eq!(
        tool("skills.write")["annotations"]["destructiveHint"],
        false
    );
    assert_eq!(
        tool("skills.delete")["annotations"]["destructiveHint"],
        true
    );
    assert!(init["result"]["instructions"]
        .as_str()
        .unwrap()
        .contains("skills.write"));

    let (_, l) = c.tool("skills.list", json!({}));
    assert_eq!(l["count"], 0);

    // create
    let (err, w) = c.tool(
        "skills.write",
        json!({"name":"split-check","description":"Split a restaurant check fairly","body":"# Split check\n\n1. Add tax and tip.\n2. Divide by diners.","tags":["money"],"source":"conv_abc123"}),
    );
    assert!(!err, "{w}");
    assert_eq!(w["path"], "skills/split-check/SKILL.md");
    assert_eq!(w["created"], true);
    let h1 = w["hash"].as_str().unwrap().to_string();

    // list shows it, read returns the same hash
    let (_, l) = c.tool("skills.list", json!({}));
    assert_eq!(l["count"], 1);
    assert_eq!(l["skills"][0]["name"], "split-check");
    let (_, r) = c.tool("skills.read", json!({"name":"split-check"}));
    assert_eq!(r["hash"], h1);
    assert_eq!(r["front_matter"]["schema"], 1);
    assert_eq!(r["front_matter"]["source"], "conv_abc123");
    assert!(r["body"].as_str().unwrap().contains("Divide by diners"));
    // it is searchable in the skills corpus
    let (_, sr) = c.tool("memory.search", json!({"query":"diners","scope":"skills"}));
    assert_eq!(sr["count"], 1);

    // refuse overwrite without overwrite
    let (err, e) = c.tool(
        "skills.write",
        json!({"name":"split-check","description":"d","body":"x"}),
    );
    assert!(err);
    assert_eq!(e["error"], "exists");

    // update with hash
    let (err, w2) = c.tool(
        "skills.write",
        json!({"name":"split-check","description":"Split a check fairly","body":"v2 body","overwrite":true,"expected_hash":h1}),
    );
    assert!(!err, "{w2}");
    assert_eq!(w2["created"], false);
    let h2 = w2["hash"].as_str().unwrap().to_string();
    assert_ne!(h1, h2);
    let (_, r) = c.tool("skills.read", json!({"name":"split-check"}));
    assert_eq!(r["front_matter"]["source"], "conv_abc123");
    assert_eq!(r["front_matter"]["last_source"], "mcp:claude-desktop");

    // stale hash conflicts, on write and on delete
    let (err, e) = c.tool(
        "skills.write",
        json!({"name":"split-check","description":"d","body":"v3","overwrite":true,"expected_hash":h1}),
    );
    assert!(err);
    assert_eq!(e["error"], "conflict");
    let (err, e) = c.tool(
        "skills.delete",
        json!({"name":"split-check","expected_hash":h1}),
    );
    assert!(err);
    assert_eq!(e["error"], "conflict");

    // invalid names
    for bad in ["Split Check", "../evil", "a/b", ""] {
        let (err, e) = c.tool(
            "skills.write",
            json!({"name":bad,"description":"d","body":"x"}),
        );
        assert!(err, "{bad}");
        assert_eq!(e["error"], "invalid", "{bad}");
    }
    assert!(!s.root.join("evil").exists());

    // secret refusal
    let key = format!("{}{}", "gh", "p_abcdefghijklmnopqrstuvwxyz0123456789");
    let (err, e) = c.tool(
        "skills.write",
        json!({"name":"leaky","description":"d","body":format!("token {key}")}),
    );
    assert!(err);
    assert_eq!(e["error"], "secret_refused");
    assert!(!s.root.join("skills/leaky").exists());

    // a body that is a whole SKILL.md is merged, not double-wrapped
    let doc = "---\nname: tip-calc\ndescription: Work out a tip\ntools: [musterbook.memory.search]\n---\n# Tip\n\nMultiply by 0.2.\n";
    let (err, w) = c.tool("skills.write", json!({"body": doc}));
    assert!(!err, "{w}");
    let text = std::fs::read_to_string(s.root.join("skills/tip-calc/SKILL.md")).unwrap();
    assert_eq!(text.matches("\n---\n").count(), 1, "{text}");
    assert!(text.starts_with("---\nname: tip-calc\ndescription: Work out a tip\n"));
    assert!(text.contains("tools: [musterbook.memory.search]"));
    assert!(text.ends_with("---\n# Tip\n\nMultiply by 0.2.\n"));
    // name mismatch with embedded front matter is refused
    let (err, e) = c.tool("skills.write", json!({"name":"other","body": doc}));
    assert!(err);
    assert_eq!(e["error"], "invalid");

    // delete keeps resource files and reports them
    std::fs::write(s.root.join("skills/split-check/notes.txt"), "keep").unwrap();
    let (err, d) = c.tool(
        "skills.delete",
        json!({"name":"split-check","expected_hash":h2}),
    );
    assert!(!err, "{d}");
    assert_eq!(d["removed_dir"], false);
    assert_eq!(d["kept_resources"], json!(["notes.txt"]));
    assert!(s.root.join("skills/split-check/notes.txt").exists());
    let (_, l) = c.tool("skills.list", json!({}));
    assert_eq!(l["count"], 1);
    let (_, sr) = c.tool("memory.search", json!({"query":"diners","scope":"skills"}));
    assert_eq!(sr["count"], 0);

    // delete of an empty folder removes it; missing skill is not_found
    let (err, d) = c.tool("skills.delete", json!({"name":"tip-calc"}));
    assert!(!err);
    assert_eq!(d["removed_dir"], true);
    assert!(!s.root.join("skills/tip-calc").exists());
    let (err, e) = c.tool("skills.delete", json!({"name":"tip-calc"}));
    assert!(err);
    assert_eq!(e["error"], "not_found");
}

#[test]
fn memory_delete_forgets_one_note_and_nothing_outside_memory() {
    let (_d, s) = store();
    let mut c = Client::spawn(&s.root, &[]);
    c.init("2025-06-18");
    let (err, w) = c.tool(
        "memory.write",
        json!({"title":"Boat word","body":"The boat word is bluefin."}),
    );
    assert!(!err, "{w}");
    let (_, r) = c.tool("memory.read", json!({"path": w["path"]}));
    let hash = r["hash"].as_str().unwrap().to_string();
    let abs = s.root.join(w["path"].as_str().unwrap());
    assert!(abs.exists());

    // a stale hash, a missing note and a path outside memory/ are refused
    let (err, e) = c.tool(
        "memory.delete",
        json!({"path": w["path"], "expected_hash": "nope"}),
    );
    assert!(err);
    assert_eq!(e["error"], "conflict");
    let (err, e) = c.tool("memory.delete", json!({"path": "missing.md"}));
    assert!(err);
    assert_eq!(e["error"], "not_found");
    let (err, _) = c.tool("memory.delete", json!({"path": "../AGENTS.md"}));
    assert!(err);
    let (err, e) = c.tool("memory.delete", json!({}));
    assert!(err);
    assert_eq!(e["error"], "invalid");
    assert!(abs.exists());

    // by id, and it stops coming up at once
    let (err, d) = c.tool(
        "memory.delete",
        json!({"id": r["front_matter"]["id"], "expected_hash": hash}),
    );
    assert!(!err, "{d}");
    assert_eq!(d["deleted"], true);
    assert!(!abs.exists());
    let (_, sr) = c.tool("memory.search", json!({"query": "bluefin"}));
    assert_eq!(sr["count"], 0);
}

#[test]
fn memory_list_tells_every_note_newest_first_and_only_notes() {
    let (_d, s) = store();
    let mem = s.root.join("memory");
    std::fs::create_dir_all(mem.join("people")).unwrap();
    std::fs::write(
        mem.join("old.md"),
        "---\ntitle: Camping pack list\nkind: preference\nagent: planloop\nsource: run_8fa2\nupdated: 2026-01-02T10:00:00-08:00\nid: mem_01JF8QAAAAAAAAAAAAAAAAAAAA\nschema: 1\n---\n# Camping pack list\n\nTwo lamps,\nand the *blue* tent.\n",
    )
    .unwrap();
    std::fs::write(
        mem.join("people/ana.md"),
        "---\ntitle: Ana\nkind: person\nagent: claude-code\nsource: mcp:claude-code\nupdated: 2026-01-02T19:00:00Z\nid: mem_01JF8QBBBBBBBBBBBBBBBBBBBB\nschema: 1\n---\nLikes tea.\n",
    )
    .unwrap();
    // by hand, with no front matter: listed, by its heading, as of when the file changed
    std::fs::write(mem.join("mine.md"), "# Wifi at the cabin\nAsk Jo.\n").unwrap();
    std::fs::create_dir_all(s.root.join("skills/tip")).unwrap();
    std::fs::write(
        s.root.join("skills/tip/SKILL.md"),
        "---\nname: tip\ndescription: d\n---\nx\n",
    )
    .unwrap();

    let mut c = Client::spawn(&s.root, &[]);
    c.init("2025-06-18");
    let (err, l) = c.tool("memory.list", json!({}));
    assert!(!err, "{l}");
    assert_eq!(l["count"], 3);
    let titles: Vec<&str> = l["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Wifi at the cabin", "Ana", "Camping pack list"]);
    assert_eq!(l["notes"][0]["id"], Value::Null);
    assert_eq!(l["notes"][0]["path"], "memory/mine.md");
    assert_eq!(l["notes"][0]["preview"], "Ask Jo.");
    assert_eq!(l["notes"][1]["kind"], "person");
    assert_eq!(l["notes"][1]["agent"], "claude-code");
    assert_eq!(l["notes"][2]["source"], "run_8fa2");
    assert_eq!(l["notes"][2]["preview"], "Two lamps, and the *blue* tent.");
    let (_, one) = c.tool("memory.list", json!({"limit": 1}));
    assert_eq!(one["count"], 3);
    assert_eq!(one["notes"].as_array().unwrap().len(), 1);
}

#[test]
fn memory_write_with_an_id_changes_the_words_and_keeps_the_rest() {
    let (_d, s) = store();
    let f = s.root.join("memory/Trip Notes.md");
    std::fs::write(
        &f,
        "---\ntitle: Pack list\nkind: preference\ntags:\n  - camping\n  - gear\nagent: planloop\nsource: run_8fa2\ncreated: 2026-01-02T10:00:00-08:00\nupdated: 2026-01-02T10:00:00-08:00\nmine: keep me\nid: mem_01JF8QAAAAAAAAAAAAAAAAAAAA\nschema: 1\n---\nTwo lamps.\n",
    )
    .unwrap();
    let mut c = Client::spawn(&s.root, &[]);
    c.init("2025-06-18");
    let id = "mem_01JF8QAAAAAAAAAAAAAAAAAAAA";
    let (_, r) = c.tool("memory.read", json!({"id": id}));
    let hash = r["hash"].clone();
    let write = |more: Value| {
        let mut a = json!({"id": id, "title": "Pack list", "body": "One lamp.", "source": "user"});
        for (k, v) in more.as_object().unwrap() {
            a[k] = v.clone();
        }
        a
    };
    // never without saying so, never over newer words, never a key
    let (err, e) = c.tool("memory.write", write(json!({})));
    assert!(err);
    assert_eq!(e["error"], "exists");
    let (err, e) = c.tool(
        "memory.write",
        write(json!({"overwrite": true, "expected_hash": "old"})),
    );
    assert!(err);
    assert_eq!(e["error"], "conflict");
    let tok = ["gh", "p_", "abcdefghijklmnopqrstuvwxyz0123456789"].concat();
    let (err, e) = c.tool(
        "memory.write",
        write(json!({"overwrite": true, "body": tok})),
    );
    assert!(err);
    assert_eq!(e["error"], "secret_refused");
    let (err, e) = c.tool(
        "memory.write",
        write(json!({"overwrite": true, "id": "../AGENTS.md"})),
    );
    assert!(err);
    assert_eq!(e["error"], "invalid_path");

    let (err, w) = c.tool(
        "memory.write",
        write(json!({"overwrite": true, "expected_hash": hash})),
    );
    assert!(!err, "{w}");
    assert_eq!(w["path"], "memory/Trip Notes.md");
    assert_eq!(w["id"], id);
    let (_, r) = c.tool("memory.read", json!({"id": id}));
    assert_eq!(r["body"], "One lamp.\n");
    let fm = &r["front_matter"];
    assert_eq!(fm["tags"], json!(["camping", "gear"]));
    assert_eq!(fm["agent"], "planloop");
    assert_eq!(fm["source"], "run_8fa2");
    assert_eq!(fm["last_source"], "user");
    assert_eq!(fm["mine"], "keep me");
    assert_eq!(fm["created"], "2026-01-02T10:00:00-08:00");
    assert_ne!(fm["updated"], "2026-01-02T10:00:00-08:00");

    // a note written by hand is changed where it is, and gets the front matter it lacked
    let hand = s.root.join("memory/By Hand.md");
    std::fs::write(&hand, "The old words.\n").unwrap();
    let (err, w) = c.tool(
        "memory.write",
        json!({"id": "memory/By Hand.md", "title": "By Hand", "body": "The new words.", "source": "user", "overwrite": true}),
    );
    assert!(!err, "{w}");
    assert_eq!(w["path"], "memory/By Hand.md");
    let (_, r) = c.tool("memory.read", json!({"id": w["id"]}));
    assert_eq!(r["body"], "The new words.\n");
    assert_eq!(r["front_matter"]["source"], "user");
    assert_eq!(r["front_matter"]["agent"], Value::Null);
}

#[test]
fn skills_write_placeholder_beside_token_is_refused_over_stdio() {
    let (_d, s) = store();
    let mut c = Client::spawn(&s.root, &[]);
    c.init("2025-06-18");
    let tok = ["gh", "p_", "abcdefghijklmnopqrstuvwxyz0123456789"].concat();
    let ph = ["exeat-placeholder-", "a.b"].concat();
    let cases = [
        ("t1", json!({"tools":[ph, format!("{tok}.x")]})),
        (
            "t2",
            json!({"approvals":[format!("{ph}=allow"), format!("{tok}.z=deny")]}),
        ),
        ("t3", json!({"tags":[ph, tok]})),
        ("t4", json!({"policy":format!("{ph} {tok}")})),
        (
            "t5",
            json!({"body":format!("---\nname: t5\ndescription: d\nnotes: [{ph}, {tok}]\n---\nx\n")}),
        ),
        (
            "t6",
            json!({"body":format!("---\nname: t6\ndescription: d\nnotes: \"{ph} {tok}\"\n---\nx\n")}),
        ),
    ];
    for (name, extra) in cases {
        let mut args = json!({"name":name,"description":"d","body":"x"});
        for (k, v) in extra.as_object().unwrap() {
            args[k] = v.clone();
        }
        let (err, e) = c.tool("skills.write", args);
        assert!(err, "{name}");
        assert_eq!(e["error"], "secret_refused", "{name}: {e}");
        assert!(!s.root.join("skills").join(name).exists(), "{name}");
    }
    let (err, w) = c.tool(
        "skills.write",
        json!({"name":"ok1","description":"d","body":"x","tools":[ph]}),
    );
    assert!(!err, "{w}");
}

#[test]
fn placeholder_joined_to_a_key_is_refused_over_stdio() {
    let (_d, s) = store();
    let mut c = Client::spawn(&s.root, &[]);
    c.init("2025-06-18");
    let keys = [
        ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat(),
        ["xox", "b-", "1234567890-abcdefghij"].concat(),
        ["sk-", "ant-", "api03abcdefghijklmnop"].concat(),
        ["sk-", "proj-", "abcdefghijklmnopqrstuvwx12"].concat(),
        ["sk-", "abcdefghijklmnopqrstuvwx12"].concat(),
        ["xai", "-", &"a1B2c3D4".repeat(5)].concat(),
        ["gh", "p_", &"a1B2c3D4e5".repeat(4)].concat(),
    ];
    let mut n = 0;
    for key in &keys {
        for join in [".", "-", ""] {
            let bad = format!("exeat-placeholder-a.b{join}{key}");
            n += 1;
            let cases = [
                (format!("b{n}"), json!({"body": format!("key {bad}")})),
                (format!("r{n}"), json!({"body": format!("Bearer {bad}")})),
                (format!("t{n}"), json!({"tools": [bad.clone()]})),
                (format!("p{n}"), json!({"policy": bad.clone()})),
                (
                    format!("c{n}"),
                    json!({"body": format!("---\nname: c{n}\ndescription: d\n{bad}: 1\n---\nx\n")}),
                ),
            ];
            for (name, extra) in cases {
                let mut args = json!({"name":name,"description":"d","body":"x"});
                for (k, v) in extra.as_object().unwrap() {
                    args[k] = v.clone();
                }
                let (err, e) = c.tool("skills.write", args);
                assert!(err, "{name}");
                assert_eq!(e["error"], "secret_refused", "{name}: {e}");
                assert!(!s.root.join("skills").join(&name).exists(), "{name}");
            }
            let (err, e) = c.tool(
                "memory.write",
                json!({"title": format!("m{n}"), "body": format!("k {bad}")}),
            );
            assert!(err);
            assert_eq!(e["error"], "secret_refused", "memory {n}: {e}");
        }
    }
    let (err, w) = c.tool(
        "skills.write",
        json!({"name":"okb","description":"d","body":"Bearer exeat-placeholder-anthropic-0001","tools":["exeat-placeholder-a.b"]}),
    );
    assert!(!err, "{w}");
}
