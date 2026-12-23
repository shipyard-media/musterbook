//! CLI and MCP surface: `musterbook import`, `musterbook skill install`, memory.import_preview, instructions.
use musterbook::schema::{self, DocType};
use musterbook::skillinstall::{self, Scope, SKILL_MD};
use musterbook::store::Store;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Env {
    _d: tempfile::TempDir,
    root: PathBuf,
    cache: PathBuf,
}

fn env() -> Env {
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Musterbook");
    let cache = d.path().join("cache");
    Env { root, cache, _d: d }
}

fn run(e: &Env, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_musterbook"))
        .arg("--root")
        .arg(&e.root)
        .args(args)
        .env("MUSTERBOOK_CACHE", &e.cache)
        .env("HOME", e._d.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (
        o.status.code().unwrap(),
        String::from_utf8_lossy(&o.stdout).to_string(),
        String::from_utf8_lossy(&o.stderr).to_string(),
    )
}

fn plan_id(out: &str) -> String {
    out.lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(2)
        .unwrap()
        .to_string()
}

#[test]
fn cli_preview_then_apply_needs_a_person() {
    let e = env();
    assert_eq!(run(&e, &["init"]).0, 0);
    let (code, out, _) = run(&e, &["import", "mem0", "fixtures/import/mem0/export.json"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("nothing has been written") && out.contains("REFUSED"),
        "{out}"
    );
    assert!(
        !e.root.join("memory/imports").exists(),
        "preview writes no memory"
    );
    let id = plan_id(&out);
    assert!(id.starts_with("imp_"), "{id}");

    // no terminal and no --yes: refuses
    let (code, _, err) = run(&e, &["import", "apply"]);
    assert_eq!(code, 2);
    assert!(err.contains("needs a person"), "{err}");
    assert!(!e.root.join("memory/imports").exists());

    // dry-run is allowed without --yes and writes nothing
    let (code, out, _) = run(&e, &["import", "apply", "--dry-run"]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("would write") && !e.root.join("memory/imports").exists());

    let (code, out, err) = run(&e, &["import", "apply", &id, "--yes"]);
    assert_eq!(code, 0, "{out} {err}");
    assert!(out.contains("4 written"), "{out}");
    assert!(e.root.join("memory/imports/mem0").is_dir());

    let (code, out, _) = run(&e, &["search", "Portland", "--json"]);
    assert_eq!(code, 0);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["results"].as_array().unwrap().len(), 1);

    let (code, out, _) = run(&e, &["import", "list"]);
    assert_eq!(code, 0);
    assert!(out.contains(&id) && out.contains("4 applied"), "{out}");
    let (code, out, _) = run(&e, &["import", "show", "--json"]);
    assert_eq!(code, 0);
    assert_eq!(
        serde_json::from_str::<Value>(&out).unwrap()["applied"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let (code, out, _) = run(&e, &["import", "clean"]);
    assert_eq!(code, 0);
    assert!(out.contains("removed 1"));
    assert_eq!(run(&e, &["doctor"]).0, 0);
}

#[test]
fn cli_json_output_and_adapters_list() {
    let e = env();
    let (code, out, _) = run(
        &e,
        &[
            "import",
            "markdown",
            "fixtures/import/markdown/pasted/claude-memory.md",
            "--json",
        ],
    );
    assert_eq!(code, 0, "{out}");
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["plan"]["items"].as_array().unwrap().len(), 2);
    let (_, out, _) = run(&e, &["import", "adapters"]);
    for a in ["claude-code", "agents-md", "cursor", "mem0", "markdown"] {
        assert!(out.contains(a), "{out}");
    }
    let (code, _, err) = run(&e, &["import", "notion", "."]);
    assert_eq!(code, 2);
    assert!(err.contains("unknown adapter"), "{err}");
}

// ---- MCP --------------------------------------------------------------------------------------

fn mcp(e: &Env, msgs: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_musterbook"))
        .arg("--root")
        .arg(&e.root)
        .args(["mcp", "--no-watch"])
        .env("MUSTERBOOK_CACHE", &e.cache)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut res = vec![];
    for m in msgs {
        writeln!(stdin, "{m}").unwrap();
        if m.get("id").is_some() {
            let mut s = String::new();
            out.read_line(&mut s).unwrap();
            res.push(serde_json::from_str(&s).unwrap());
        }
    }
    drop(stdin);
    let _ = child.wait();
    res
}

fn init_msg() -> Value {
    json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test-client","version":"1"}}})
}

#[test]
fn mcp_instructions_say_read_freely_write_only_when_asked() {
    let e = env();
    let r = mcp(&e, &[init_msg()]);
    let ins = r[0]["result"]["instructions"].as_str().unwrap();
    assert!(ins.len() < 1200, "short: {}", ins.len());
    for needle in [
        "READ freely",
        "memory.search",
        "WRITE only when the user explicitly asks",
        "source",
        "op://",
        "human CLI step",
    ] {
        assert!(ins.contains(needle), "{needle} missing from {ins}");
    }
}

#[test]
fn mcp_import_preview_is_read_only_and_apply_is_not_exposed() {
    let e = env();
    run(&e, &["init"]);
    // nothing staged yet
    let r = mcp(
        &e,
        &[
            init_msg(),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"memory.import_preview","arguments":{}}}),
        ],
    );
    assert_eq!(r[1]["result"]["isError"], true);
    assert!(r[1]["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("not_found"));

    let (_, out, _) = run(&e, &["import", "mem0", "fixtures/import/mem0/export.json"]);
    let id = plan_id(&out);
    let r = mcp(
        &e,
        &[
            init_msg(),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"memory.import_preview","arguments":{}}}),
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"memory_import_preview","arguments":{"plan": id, "include_diffs": false}}}),
            json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"memory.import_apply","arguments":{}}}),
        ],
    );
    let tools = r[1]["result"]["tools"].as_array().unwrap();
    let t = tools
        .iter()
        .find(|t| t["name"] == "memory.import_preview")
        .unwrap();
    assert_eq!(t["annotations"]["readOnlyHint"], true);
    assert!(!tools
        .iter()
        .any(|t| t["name"].as_str().unwrap().contains("apply")));
    let v = &r[2]["result"]["structuredContent"];
    assert_eq!(v["plan"], id);
    assert_eq!(v["counts"]["NEW"], 4);
    assert_eq!(v["counts"]["REFUSED"], 1);
    let text = r[2]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains("k7m2q9x4zp"), "no secret text over MCP");
    assert_eq!(
        r[3]["result"]["isError"], false,
        "underscore spelling works"
    );
    assert_eq!(r[4]["error"]["code"], -32602, "no apply tool");
    // and calling preview changed nothing
    assert!(!e.root.join("memory/imports").exists());
}

// ---- skill ------------------------------------------------------------------------------------

#[test]
fn bundled_skill_is_a_valid_musterbook_skill() {
    let p = musterbook::doc::parse(SKILL_MD);
    assert!(p.error.is_none());
    let fm = p.fm.unwrap();
    assert!(
        schema::validate(DocType::Skill, &fm).is_empty(),
        "{:?}",
        schema::validate(DocType::Skill, &fm)
    );
    assert_eq!(fm["name"], "musterbook");
    assert!(
        fm["description"].as_str().unwrap().len() <= 1024
            && !fm["description"].as_str().unwrap().contains('<')
    );
    let tools: Vec<&str> = fm["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    for t in [
        "musterbook.memory.search",
        "musterbook.memory.read",
        "musterbook.skills.list",
        "musterbook.skills.read",
        "musterbook.memory.write",
        "musterbook.memory.append",
        "musterbook.skills.write",
        "musterbook.skills.delete",
    ] {
        assert!(tools.contains(&t), "{t}");
    }
    let appr: Vec<&str> = fm["approvals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap())
        .collect();
    assert_eq!(
        appr,
        [
            "musterbook.memory.write=ask",
            "musterbook.memory.append=ask",
            "musterbook.memory.delete=ask",
            "musterbook.skills.write=ask",
            "musterbook.skills.delete=ask"
        ]
    );
    // flat keys only, so Hashmark's table shows them all
    assert!(fm.as_object().unwrap().values().all(|v| !v.is_object()));
    assert!(musterbook::redact::scan("skill", SKILL_MD).is_empty());
    // the rules the skill teaches
    for needle in [
        "Read freely",
        "Write only when asked",
        "source",
        "run_",
        "conv_",
        "expected_hash",
        "secret_refused",
        "musterbook import apply",
    ] {
        assert!(SKILL_MD.contains(needle), "{needle}");
    }
    assert!(SKILL_MD.len() < 8000);
}

#[test]
fn skill_install_paths_for_each_target() {
    let home = Path::new("/h");
    let cwd = Path::new("/w/proj");
    let s = Store::open_with_env("/r/Musterbook", &musterbook::paths::Env::default());
    let d = |t: &str, sc| skillinstall::skills_dir(t, sc, home, cwd, &s).unwrap();
    assert_eq!(
        d("claude-code", Scope::User),
        Path::new("/h/.claude/skills")
    );
    assert_eq!(
        d("claude-code", Scope::Project),
        Path::new("/w/proj/.claude/skills")
    );
    assert_eq!(d("codex", Scope::User), Path::new("/h/.agents/skills"));
    assert_eq!(
        d("codex", Scope::Project),
        Path::new("/w/proj/.agents/skills")
    );
    assert_eq!(d("cursor", Scope::User), Path::new("/h/.cursor/skills"));
    assert_eq!(
        d("cursor", Scope::Project),
        Path::new("/w/proj/.cursor/skills")
    );
    assert_eq!(d("store", Scope::User), Path::new("/r/Musterbook/skills"));
    assert_eq!(d("dir:/tmp/x", Scope::User), Path::new("/tmp/x"));
    assert_eq!(d("dir:~/s", Scope::User), Path::new("/h/s"));
    assert_eq!(d("dir:rel", Scope::User), Path::new("/w/proj/rel"));
    assert!(skillinstall::skills_dir("emacs", Scope::User, home, cwd, &s).is_err());
    assert!(skillinstall::skills_dir("dir:", Scope::User, home, cwd, &s).is_err());
}

#[test]
fn skill_install_is_atomic_idempotent_and_never_clobbers() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("skills");
    assert_eq!(
        skillinstall::install(&dir, false, true).unwrap().status,
        "would install"
    );
    assert!(!dir.exists());
    let r = skillinstall::install(&dir, false, false).unwrap();
    assert_eq!(r.status, "installed");
    assert_eq!(std::fs::read_to_string(&r.path).unwrap(), SKILL_MD);
    assert_eq!(
        skillinstall::install(&dir, false, false).unwrap().status,
        "already up to date"
    );
    // a user's edited copy is kept unless --force
    std::fs::write(&r.path, "my edits\n").unwrap();
    assert!(skillinstall::install(&dir, false, false).is_err());
    assert_eq!(std::fs::read_to_string(&r.path).unwrap(), "my edits\n");
    assert_eq!(
        skillinstall::install(&dir, true, false).unwrap().status,
        "replaced"
    );
    assert_eq!(std::fs::read_to_string(&r.path).unwrap(), SKILL_MD);
    // no temp files left behind
    let names: Vec<_> = std::fs::read_dir(dir.join("musterbook"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, ["SKILL.md"]);
    // symlinks are refused
    let other = d.path().join("elsewhere");
    std::fs::write(&other, "x").unwrap();
    std::fs::remove_file(&r.path).unwrap();
    std::os::unix::fs::symlink(&other, &r.path).unwrap();
    assert!(skillinstall::install(&dir, true, false).is_err());
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "x");
}

#[test]
fn cli_skill_install_into_dir_and_into_the_store() {
    let e = env();
    let target = e._d.path().join("my-skills");
    let (code, out, err) = run(
        &e,
        &[
            "skill",
            "install",
            "--target",
            &format!("dir:{}", target.display()),
        ],
    );
    assert_eq!(code, 0, "{out} {err}");
    assert!(target.join("musterbook/SKILL.md").is_file());
    // user-scope targets resolve against $HOME (the test sets it to the temp dir)
    let (code, _, _) = run(&e, &["skill", "install", "--target", "claude-code"]);
    assert_eq!(code, 0);
    assert!(e
        ._d
        .path()
        .join(".claude/skills/musterbook/SKILL.md")
        .is_file());
    let (code, _, _) = run(&e, &["skill", "install", "--target", "codex"]);
    assert_eq!(code, 0);
    assert!(e
        ._d
        .path()
        .join(".agents/skills/musterbook/SKILL.md")
        .is_file());
    let (code, _, _) = run(&e, &["skill", "install", "--target", "cursor", "--dry-run"]);
    assert_eq!(code, 0);
    assert!(!e._d.path().join(".cursor").exists());

    // installed into the store, Musterbook's own MCP tools see it and doctor accepts it
    run(&e, &["init"]);
    assert_eq!(run(&e, &["skill", "install", "--target", "store"]).0, 0);
    let (code, out, _) = run(&e, &["show", "musterbook", "--json"]);
    assert_eq!(code, 0, "{out}");
    assert_eq!(run(&e, &["doctor"]).0, 0);
    let r = mcp(
        &e,
        &[
            init_msg(),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"skills.list","arguments":{}}}),
        ],
    );
    let skills = r[1]["result"]["structuredContent"]["skills"]
        .as_array()
        .unwrap();
    assert!(
        skills.iter().any(|s| s["name"] == "musterbook"),
        "{skills:?}"
    );
}
