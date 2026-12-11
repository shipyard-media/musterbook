//! `musterbook sync`: managed blocks, idempotent re-sync, drift, dry run, status, secret guard,
//! skill install --all, and repo scoping of memory.search. Uses the generic fixture in fixtures/sync.
mod common;
use musterbook::store::WriteReq;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct E {
    _d: tempfile::TempDir,
    home: PathBuf,
    root: PathBuf,
    cache: PathBuf,
    repo: PathBuf,
}

fn env() -> E {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home");
    let repo = d.path().join("repo");
    std::fs::create_dir_all(&home).unwrap();
    common::copy_tree(Path::new("fixtures/sync/repo"), &repo);
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::write(
        repo.join(".git/config"),
        "[remote \"origin\"]\n\turl = git@example.org:team/widgets.git\n",
    )
    .unwrap();
    let (root, cache) = (d.path().join("Musterbook"), d.path().join("cache"));
    E {
        _d: d,
        home,
        root,
        cache,
        repo,
    }
}

impl E {
    fn run(&self, cwd: &Path, args: &[&str]) -> (i32, String, String) {
        let o = Command::new(env!("CARGO_BIN_EXE_musterbook"))
            .arg("--root")
            .arg(&self.root)
            .args(args)
            .current_dir(cwd)
            .env("HOME", &self.home)
            .env("MUSTERBOOK_CACHE", &self.cache)
            .env_remove("CODEX_HOME")
            .env_remove("GROK_HOME")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        (
            o.status.code().unwrap(),
            String::from_utf8_lossy(&o.stdout).to_string(),
            String::from_utf8_lossy(&o.stderr).to_string(),
        )
    }
    fn ok(&self, args: &[&str]) -> String {
        let (c, out, err) = self.run(&self.repo, args);
        assert_eq!(c, 0, "musterbook {args:?}\nstdout: {out}\nstderr: {err}");
        out
    }
    fn rule(&self, title: &str, body: &str, repo: Option<&str>) -> String {
        let (c, out, err) = self.run(&self.repo, &{
            let mut v = vec!["add", "memory", title, "--kind", "rule", "--body", body];
            if let Some(r) = repo {
                v.push("--repo");
                v.push(r);
            }
            v
        });
        assert_eq!(c, 0, "{out}{err}");
        out
    }
    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.repo.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }
}

fn fixture(rel: &str) -> String {
    std::fs::read_to_string(Path::new("fixtures/sync/repo").join(rel)).unwrap()
}

fn state_of(status: &str, file: &str) -> String {
    let l = status
        .lines()
        .find(|l| l.split_whitespace().any(|w| w == file))
        .unwrap_or_else(|| panic!("no row for {file} in\n{status}"));
    l.split_whitespace()
        .skip_while(|w| *w != file)
        .nth(1)
        .unwrap_or("")
        .to_string()
}

/// Text outside the managed block, i.e. everything a sync must never change.
fn outside(text: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("<!-- musterbook:begin") {
            inside = true;
            continue;
        }
        if line.trim() == "<!-- musterbook:end -->" {
            inside = false;
            continue;
        }
        if !inside {
            out.push_str(line);
        }
    }
    out
}

#[test]
fn sync_writes_only_inside_the_block_and_keeps_existing_content() {
    let e = env();
    e.rule("Use tabs", "Indent with tabs.", None);
    e.rule(
        "Run tests first",
        "Run the tests before committing.",
        Some("."),
    );
    let out = e.ok(&["sync"]);
    assert!(
        out.contains("updated") && out.contains("AGENTS.md"),
        "{out}"
    );

    for f in ["CLAUDE.md", "AGENTS.md"] {
        let now = e.read(f);
        assert!(now.contains("<!-- musterbook:begin v1 hash="), "{now}");
        assert!(
            now.starts_with(fixture(f).trim_end()),
            "{f}: original text must stay first\n{now}"
        );
    }
    assert!(e
        .read("CLAUDE.md")
        .contains("Run the tests before committing."));
    assert!(
        !e.read("CLAUDE.md").contains("Indent with tabs."),
        "repo CLAUDE.md gets repo rules only; global ones live in ~/.claude/CLAUDE.md"
    );
    // the global rule went to the user-level file
    let g = std::fs::read_to_string(e.home.join(".claude/CLAUDE.md")).unwrap();
    assert!(g.contains("Indent with tabs."), "{g}");
    // Cursor: whole-file .mdc with alwaysApply; the project's other rule is untouched
    let mdc = e.read(".cursor/rules/musterbook.mdc");
    assert!(mdc.starts_with("---\ndescription: Standing rules synced from Musterbook (musterbook sync)\nalwaysApply: true\n---\n"), "{mdc}");
    assert!(
        mdc.contains("Indent with tabs.") && mdc.contains("Run the tests before committing."),
        "Cursor has no user-level rules file, so it carries both\n{mdc}"
    );
    assert_eq!(
        e.read(".cursor/rules/style.mdc"),
        fixture(".cursor/rules/style.mdc")
    );
}

#[test]
fn resync_is_idempotent_and_status_reports_in_sync() {
    let e = env();
    e.rule(
        "Run tests first",
        "Run the tests before committing.",
        Some("."),
    );
    e.ok(&["sync"]);
    let files = ["CLAUDE.md", "AGENTS.md", ".cursor/rules/musterbook.mdc"];
    let snap: Vec<String> = files.iter().map(|f| e.read(f)).collect();
    let out = e.ok(&["sync"]);
    assert!(
        !out.contains("updated") && !out.contains("created"),
        "{out}"
    );
    for (f, before) in files.iter().zip(&snap) {
        assert_eq!(&e.read(f), before, "{f} changed on re-sync");
    }
    let st = e.ok(&["sync", "--status"]);
    for f in files {
        assert_eq!(state_of(&st, f), "in", "{st}");
        assert!(
            st.lines().any(|l| l.contains(f) && l.contains("in sync")),
            "{st}"
        );
    }
    // a changed rule makes the file out of date, and sync refreshes it
    std::fs::write(
        e.root.join("memory/run-tests-first.md"),
        std::fs::read_to_string(e.root.join("memory/run-tests-first.md"))
            .unwrap()
            .replace("before committing", "before pushing"),
    )
    .unwrap();
    let st = e.ok(&["sync", "--status"]);
    assert!(st.contains("out of date"), "{st}");
    e.ok(&["sync"]);
    assert!(e.read("CLAUDE.md").contains("before pushing"));
}

#[test]
fn dry_run_shows_a_diff_and_writes_nothing() {
    let e = env();
    e.rule(
        "Run tests first",
        "Run the tests before committing.",
        Some("."),
    );
    let out = e.ok(&["sync", "--dry-run"]);
    assert!(
        out.contains("dry run")
            && out.contains("would update")
            && out.contains("+ <!-- musterbook:begin v1 hash="),
        "{out}"
    );
    for f in ["CLAUDE.md", "AGENTS.md", ".cursor/rules/style.mdc"] {
        assert_eq!(e.read(f), fixture(f), "{f} was modified by a dry run");
    }
    assert!(!e.repo.join(".cursor/rules/musterbook.mdc").exists());
    let st = e.ok(&["sync", "--status"]);
    assert!(
        st.lines()
            .any(|l| l.contains("AGENTS.md") && l.contains("missing")),
        "{st}"
    );
}

#[test]
fn hand_edits_are_drift_and_are_not_overwritten() {
    let e = env();
    e.rule(
        "Run tests first",
        "Run the tests before committing.",
        Some("."),
    );
    e.ok(&["sync"]);
    let edited = e.read("CLAUDE.md").replace(
        "Run the tests before committing.",
        "Run the tests and the linter before committing.",
    );
    std::fs::write(e.repo.join("CLAUDE.md"), &edited).unwrap();

    let (c, out, _) = e.run(&e.repo, &["sync"]);
    assert_eq!(c, 1, "{out}");
    assert!(
        out.contains("skipped") && out.contains("edited by hand"),
        "{out}"
    );
    assert_eq!(
        e.read("CLAUDE.md"),
        edited,
        "drifted block must be left alone"
    );

    let (c, st, _) = e.run(&e.repo, &["sync", "--status"]);
    assert_eq!(c, 1);
    assert!(
        st.lines()
            .any(|l| l.contains("CLAUDE.md") && l.contains("drifted")),
        "{st}"
    );
    // other targets are unaffected
    assert!(
        st.lines()
            .any(|l| l.contains("AGENTS.md") && l.contains("in sync")),
        "{st}"
    );

    // --import-drift stages the hand edit through the import flow; the store is unchanged until apply
    let before = std::fs::read_to_string(e.root.join("memory/run-tests-first.md")).unwrap();
    let out = e.ok(&["sync", "--import-drift"]);
    assert!(
        out.contains("staged imp_") && out.contains("CLAUDE.md"),
        "{out}"
    );
    assert_eq!(
        std::fs::read_to_string(e.root.join("memory/run-tests-first.md")).unwrap(),
        before
    );
    let show = e.ok(&["import", "show"]);
    assert!(
        show.contains("CONFLICT") && show.contains("linter"),
        "{show}"
    );
    let id = show
        .lines()
        .find(|l| l.contains("CONFLICT"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string();
    e.ok(&[
        "import",
        "apply",
        "--only",
        &id,
        "--resolve",
        "replace",
        "--yes",
    ]);
    e.ok(&["sync"]);
    assert!(e
        .read("CLAUDE.md")
        .contains("Run the tests and the linter before committing."));
    assert!(
        e.read("AGENTS.md")
            .contains("Run the tests and the linter before committing."),
        "the edit reached the other tools"
    );
}

#[test]
fn force_replaces_a_drifted_block_only_when_asked() {
    let e = env();
    e.rule(
        "Run tests first",
        "Run the tests before committing.",
        Some("."),
    );
    e.ok(&["sync"]);
    let good = e.read("AGENTS.md");
    std::fs::write(
        e.repo.join("AGENTS.md"),
        good.replace("Run the tests before committing.", "Skip the tests."),
    )
    .unwrap();
    let (c, _, _) = e.run(&e.repo, &["sync"]);
    assert_eq!(c, 1);
    assert!(e.read("AGENTS.md").contains("Skip the tests."));
    e.ok(&["sync", "--force"]);
    assert_eq!(e.read("AGENTS.md"), good);
    assert!(e
        .read("AGENTS.md")
        .starts_with(fixture("AGENTS.md").trim_end()));
}

#[test]
fn edits_outside_the_block_are_kept_and_are_not_drift() {
    let e = env();
    e.rule(
        "Run tests first",
        "Run the tests before committing.",
        Some("."),
    );
    e.ok(&["sync"]);
    let t = e.read("CLAUDE.md");
    std::fs::write(
        e.repo.join("CLAUDE.md"),
        format!("{t}\nAppended by a person below the block.\n"),
    )
    .unwrap();
    let st = e.ok(&["sync", "--status"]);
    assert!(
        st.lines()
            .any(|l| l.contains("CLAUDE.md") && l.contains("in sync")),
        "{st}"
    );
    std::fs::write(
        e.root.join("memory/run-tests-first.md"),
        std::fs::read_to_string(e.root.join("memory/run-tests-first.md"))
            .unwrap()
            .replace("committing", "pushing"),
    )
    .unwrap();
    e.ok(&["sync"]);
    let now = e.read("CLAUDE.md");
    assert!(
        now.contains("Appended by a person below the block.") && now.contains("before pushing"),
        "{now}"
    );
    assert_eq!(
        outside(&now)
            .trim_end()
            .replace("\n\n\n", "\n\n")
            .lines()
            .filter(|l| !l.is_empty())
            .count(),
        outside(&t).lines().filter(|l| !l.is_empty()).count() + 1
    );
}

#[test]
fn secret_guard_refuses_to_sync_a_key_and_writes_nothing() {
    let e = env();
    e.rule(
        "Run tests first",
        "Run the tests before committing.",
        Some("."),
    );
    e.ok(&["sync"]);
    let snap: Vec<String> = ["CLAUDE.md", "AGENTS.md", ".cursor/rules/musterbook.mdc"]
        .iter()
        .map(|f| e.read(f))
        .collect();
    // a rule edited by hand in the store, bypassing the write guard
    std::fs::write(
        e.root.join("memory/leaky-rule.md"),
        "---\ntitle: Deploy token\nkind: rule\nsource: user\ncreated: 2026-01-01T00:00:00-08:00\nupdated: 2026-01-01T00:00:00-08:00\nid: mem_00000000000000000000000001\nschema: 1\nrepo: example.org/team/widgets\n---\nDeploy with AKIAIOSFODNN7EXAMPLE in the environment.\n",
    ).unwrap();
    let (c, out, err) = e.run(&e.repo, &["sync"]);
    assert_ne!(c, 0);
    assert!(format!("{out}{err}").contains("secret"), "{out}{err}");
    assert!(
        !format!("{out}{err}").contains("AKIAIOSFODNN7EXAMPLE"),
        "the key itself is never echoed"
    );
    for (f, before) in ["CLAUDE.md", "AGENTS.md", ".cursor/rules/musterbook.mdc"]
        .iter()
        .zip(&snap)
    {
        assert_eq!(&e.read(f), before);
    }
    // a placeholder reference is fine
    std::fs::write(e.root.join("memory/leaky-rule.md"), "---\ntitle: Deploy token\nkind: rule\nsource: user\ncreated: 2026-01-01T00:00:00-08:00\nupdated: 2026-01-01T00:00:00-08:00\nid: mem_00000000000000000000000001\nschema: 1\nrepo: example.org/team/widgets\n---\nRead the deploy key from op://vault/deploy/key.\n").unwrap();
    e.ok(&["sync"]);
    assert!(e.read("AGENTS.md").contains("op://vault/deploy/key"));
}

#[test]
fn rules_are_scoped_by_repository() {
    let e = env();
    e.rule("For widgets", "Only in the widgets repo.", Some("."));
    let other = e.repo.parent().unwrap().join("other");
    std::fs::create_dir_all(other.join(".git")).unwrap();
    std::fs::write(
        other.join(".git/config"),
        "[remote \"origin\"]\n\turl = https://example.org/team/other.git\n",
    )
    .unwrap();
    std::fs::write(other.join("AGENTS.md"), "# Other\n").unwrap();
    let (c, out, _) = e.run(&other, &["sync", "--target", "codex", "--scope", "repo"]);
    assert_eq!(c, 0, "{out}");
    assert_eq!(
        std::fs::read_to_string(other.join("AGENTS.md")).unwrap(),
        "# Other\n",
        "another repo's rule is not synced here"
    );
    // the same rule in its own repo, with a different spelling of the remote, is
    e.ok(&["sync", "--target", "codex", "--scope", "repo"]);
    assert!(e.read("AGENTS.md").contains("Only in the widgets repo."));
    let note = std::fs::read_to_string(e.root.join("memory/for-widgets.md")).unwrap();
    assert!(note.contains("repo: example.org/team/widgets\n"), "{note}");
}

#[test]
fn targets_all_dir_and_path_override() {
    let e = env();
    e.rule("Global one", "Global rule text.", None);
    e.rule("Repo one", "Repo rule text.", Some("."));
    e.ok(&["sync", "--all"]);
    assert!(std::fs::read_to_string(e.home.join(".codex/AGENTS.md"))
        .unwrap()
        .contains("Global rule text."));
    assert!(
        std::fs::read_to_string(e.home.join(".grok/rules/musterbook.md"))
            .unwrap()
            .contains("Global rule text.")
    );
    // AGENTS.md is shared by codex and grok-build and written once, with repo rules only (global ones have their own files)
    let a = e.read("AGENTS.md");
    assert_eq!(a.matches("musterbook:begin").count(), 1);
    assert!(
        a.contains("Repo rule text.") && !a.contains("Global rule text."),
        "{a}"
    );
    // dir:<path>
    let out_dir = e.repo.parent().unwrap().join("elsewhere");
    e.ok(&["sync", "--target", &format!("dir:{}", out_dir.display())]);
    let d = std::fs::read_to_string(out_dir.join("musterbook.md")).unwrap();
    assert!(
        d.contains("Global rule text.") && d.contains("Repo rule text."),
        "{d}"
    );
    // --path: a different file for a tool
    e.ok(&[
        "sync",
        "--target",
        "claude-code",
        "--scope",
        "repo",
        "--path",
        "claude-code=CLAUDE.local.md",
    ]);
    assert!(e.read("CLAUDE.local.md").contains("Repo rule text."));
    let (c, _, err) = e.run(&e.repo, &["sync", "--target", "nope"]);
    assert_ne!(c, 0);
    assert!(err.contains("unknown target"), "{err}");
    // t3-code means the agents it drives
    let st = e.ok(&["sync", "--status", "--target", "t3-code"]);
    assert!(st.contains("claude-code") && st.contains("codex"), "{st}");
}

#[test]
fn symlinked_targets_are_refused_and_broken_markers_are_not_touched() {
    let e = env();
    e.rule("Repo one", "Repo rule text.", Some("."));
    let victim = e.repo.parent().unwrap().join("victim.md");
    std::fs::write(&victim, "do not touch\n").unwrap();
    std::fs::remove_file(e.repo.join("CLAUDE.md")).unwrap();
    std::os::unix::fs::symlink(&victim, e.repo.join("CLAUDE.md")).unwrap();
    std::fs::write(
        e.repo.join("AGENTS.md"),
        "# A\n<!-- musterbook:begin v1 hash=00 -->\nunterminated\n",
    )
    .unwrap();
    let before_agents = e.read("AGENTS.md");
    let (c, out, _) = e.run(
        &e.repo,
        &[
            "sync",
            "--target",
            "claude-code",
            "--target",
            "codex",
            "--scope",
            "repo",
        ],
    );
    assert_eq!(c, 1, "{out}");
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "do not touch\n");
    assert_eq!(e.read("AGENTS.md"), before_agents);
}

#[test]
fn skill_install_all_copies_and_links_every_store_skill() {
    let e = env();
    e.ok(&["init"]);
    e.ok(&[
        "add",
        "skill",
        "deploy-check",
        "--description",
        "Check a deploy",
        "--body",
        "Steps.",
    ]);
    for d in [".claude", ".codex", ".cursor", ".grok"] {
        std::fs::create_dir_all(e.home.join(d)).unwrap();
    }
    let out = e.ok(&["skill", "install", "--all", "--dry-run"]);
    assert!(out.contains("would install"), "{out}");
    assert!(!e.home.join(".claude/skills").exists());
    e.ok(&["skill", "install", "--all"]);
    for d in [
        ".claude/skills",
        ".agents/skills",
        ".cursor/skills",
        ".grok/skills",
    ] {
        for s in ["musterbook", "deploy-check"] {
            assert!(
                e.home.join(d).join(s).join("SKILL.md").is_file(),
                "{d}/{s} missing"
            );
        }
    }
    let out = e.ok(&["skill", "install", "--all"]);
    assert!(out.contains("already up to date"), "{out}");

    // --link: symlinks back to the store, so an edit shows up everywhere
    let e2 = env();
    e2.ok(&["init"]);
    e2.ok(&[
        "add",
        "skill",
        "deploy-check",
        "--description",
        "Check a deploy",
        "--body",
        "Steps.",
    ]);
    e2.ok(&[
        "skill",
        "install",
        "--all",
        "--target",
        "grok-build",
        "--link",
    ]);
    let p = e2.home.join(".grok/skills/deploy-check");
    assert!(std::fs::symlink_metadata(&p)
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(p.join("SKILL.md").is_file());
    // the bundled skill has no folder in the store, so it is copied
    assert!(e2.home.join(".grok/skills/musterbook/SKILL.md").is_file());

    // project scope
    e2.ok(&[
        "skill", "install", "--all", "--target", "cursor", "--scope", "project",
    ]);
    assert!(e2
        .repo
        .join(".cursor/skills/deploy-check/SKILL.md")
        .is_file());
}

#[test]
fn mcp_search_returns_repo_memory_plus_global() {
    use std::io::{BufRead, BufReader, Write};
    let e = env();
    e.ok(&["init"]);
    let w = |title: &str, repo: Option<&str>| {
        let mut v = vec![
            "add",
            "memory",
            title,
            "--body",
            "Shared topic word: kumquat.",
        ];
        if let Some(r) = repo {
            v.push("--repo");
            v.push(r);
        }
        e.ok(&v);
    };
    w("Global kumquat", None);
    w("Widgets kumquat", Some("."));
    let other = e.repo.parent().unwrap().join("other");
    std::fs::create_dir_all(other.join(".git")).unwrap();
    std::fs::write(
        other.join(".git/config"),
        "[remote \"origin\"]\n\turl = https://example.org/team/other.git\n",
    )
    .unwrap();
    w("Other kumquat", Some(other.to_str().unwrap()));

    let search = |cwd: &Path, args: serde_json::Value| -> Vec<String> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_musterbook"))
            .arg("--root")
            .arg(&e.root)
            .args(["mcp", "--no-watch"])
            .current_dir(cwd)
            .env("HOME", &e.home)
            .env("MUSTERBOOK_CACHE", &e.cache)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut send = |v: serde_json::Value| {
            writeln!(stdin, "{v}").unwrap();
            stdin.flush().unwrap();
        };
        send(
            serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}),
        );
        let mut l = String::new();
        out.read_line(&mut l).unwrap();
        send(
            serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"memory.search","arguments":args}}),
        );
        l.clear();
        out.read_line(&mut l).unwrap();
        let v: serde_json::Value = serde_json::from_str(&l).unwrap();
        let r = &v["result"]["structuredContent"];
        let _ = child.kill();
        let _ = child.wait();
        r["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["title"].as_str().unwrap().to_string())
            .collect()
    };
    let mut t = search(&e.repo, serde_json::json!({"query": "kumquat"}));
    t.sort();
    assert_eq!(
        t,
        ["Global kumquat", "Widgets kumquat"],
        "cwd scopes to the repo plus global"
    );
    let mut t = search(&other, serde_json::json!({"query": "kumquat"}));
    t.sort();
    assert_eq!(t, ["Global kumquat", "Other kumquat"]);
    let mut t = search(
        &other,
        serde_json::json!({"query": "kumquat", "repo": "git@example.org:team/widgets.git"}),
    );
    t.sort();
    assert_eq!(
        t,
        ["Global kumquat", "Widgets kumquat"],
        "an explicit repo argument wins"
    );
    assert_eq!(
        search(
            &other,
            serde_json::json!({"query": "kumquat", "repo": "all"})
        )
        .len(),
        3
    );

    // CLI search with --repo
    let out = e.ok(&["search", "kumquat", "--repo", ".", "--limit", "10"]);
    assert!(
        out.contains("widgets-kumquat")
            && out.contains("global-kumquat")
            && !out.contains("other-kumquat"),
        "{out}"
    );
}

#[test]
fn write_request_repo_key_sits_after_agent() {
    let (_d, s) = common::store();
    let r = s
        .write_memory(&WriteReq {
            title: "Order".into(),
            body: "b".into(),
            source: "cli".into(),
            agent: Some("tester".into()),
            repo: Some("https://Example.org/Team/Widgets.git".into()),
            tags: vec!["rule".into()],
            ..Default::default()
        })
        .unwrap();
    let t = std::fs::read_to_string(s.root.join(&r.path)).unwrap();
    let keys: Vec<&str> = t
        .lines()
        .skip(1)
        .take_while(|l| *l != "---")
        .map(|l| l.split(':').next().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "title", "kind", "tags", "agent", "repo", "source", "created", "updated", "id",
            "schema"
        ]
    );
    assert!(t.contains("repo: example.org/team/widgets\n"), "{t}");
}
