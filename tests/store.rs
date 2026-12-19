mod common;
use common::*;
use musterbook::atomic::{write_atomic, Expect};
use musterbook::index::SearchOpts;
use musterbook::store::{SkillWriteReq, Store, WriteReq};
use musterbook::{doctor, watch, Error};
use std::collections::BTreeSet;
use std::fs;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

fn hits(s: &musterbook::Store, q: &str) -> Vec<(String, String)> {
    s.search(
        q,
        &SearchOpts {
            corpora: vec![
                "memory".into(),
                "skills".into(),
                "routines".into(),
                "plans".into(),
            ],
            limit: 50,
            ..Default::default()
        },
    )
    .unwrap()
    .into_iter()
    .map(|h| (h.path, h.title))
    .collect()
}

#[test]
fn init_add_search_show() {
    let (_d, s) = store();
    for d in ["memory", "skills", "routines"] {
        assert!(s.root.join(d).is_dir(), "{d}");
    }
    // plans/ is not built in, and no derived state lives in the content folder
    for d in ["plans", ".run", ".musterbook", "index.sqlite"] {
        assert!(
            !s.root.join(d).exists(),
            "{d} should not be created in the root"
        );
    }
    assert!(
        s.index_file().is_file(),
        "index lives in the cache: {:?}",
        s.index_file()
    );
    assert!(s.cache_dir().starts_with(_d.path().join("cache")));
    let names: Vec<_> = fs::read_dir(&s.root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        names
            .iter()
            .all(|n| ["memory", "skills", "routines"].contains(&n.as_str())),
        "{names:?}"
    );
    let r = mem(
        &s,
        "Prefers short plain answers",
        "Keep answers short and plain. Lead with the answer.",
    );
    assert!(r.id.starts_with("mem_") && r.id.len() == 30);
    assert_eq!(r.path, "memory/prefers-short-plain-answers.md");
    let h = s.search("short answers", &SearchOpts::default()).unwrap();
    assert_eq!(h.len(), 1);
    assert!(
        h[0].snippet.contains('['),
        "snippet marks hits: {}",
        h[0].snippet
    );
    let d = s.read(&r.id, &["memory"]).unwrap();
    let fm = d.front_matter.unwrap();
    assert_eq!(fm["schema"], 1);
    assert_eq!(fm["source"], "cli");
    assert_eq!(fm["kind"], "fact");
    assert!(musterbook::schema::validate(musterbook::schema::DocType::Memory, &fm).is_empty());
}

#[test]
fn delete_index_rebuild_same_results() {
    let (_d, s) = store();
    mem(
        &s,
        "Exeat daemon",
        "Rust daemon with a sandbox and an approval gate.",
    );
    mem(
        &s,
        "Hashmark",
        "Markdown app with live reload of external edits.",
    );
    s.write_memory(&WriteReq { path: Some("projects/planloop.md".into()), title: "planloop".into(), body: "# planloop\n\n## Loop\nPlans then calls the model.\n\n## Sandbox\nUses exeat for risky work.".into(), kind: Some("project".into()), tags: vec!["rust".into()], source: "user".into(), ..Default::default() }).unwrap();
    s.add_skill(
        "morning-brief",
        "Summarize plans that changed overnight",
        "Read the plans folder.",
        false,
    )
    .unwrap();
    s.add_routine(
        "weekly-plan",
        "0 9 * * 1",
        Some("morning-brief"),
        "Make the weekly plan.",
        false,
    )
    .unwrap();
    let queries = [
        "sandbox",
        "exeat approval",
        "markdown live",
        "plans",
        "overnight",
        "weekly",
        "loop model",
    ];
    let before: Vec<_> = queries.iter().map(|q| hits(&s, q)).collect();
    assert!(before.iter().all(|h| !h.is_empty()), "{before:?}");
    let docs_before = s.index().unwrap().doc_paths().unwrap();

    // delete the whole cache directory
    fs::remove_dir_all(s.cache_dir()).unwrap();
    assert!(!s.index_file().exists());
    let stats = s.reindex().unwrap();
    assert_eq!(stats.indexed, docs_before.len());
    let after: Vec<_> = queries.iter().map(|q| hits(&s, q)).collect();
    assert_eq!(before, after);
    assert_eq!(docs_before, s.index().unwrap().doc_paths().unwrap());
    // and nothing was lost from the files
    assert!(s.root.join("memory/projects/planloop.md").is_file());
}

#[test]
fn index_without_init_or_with_wrong_version_rebuilds_itself() {
    let (_d, s) = store();
    mem(&s, "Alpha note", "unique-word-zebra");
    {
        let idx = s.index().unwrap();
        idx.conn
            .execute_batch("PRAGMA user_version = 99; DROP TABLE chunks_fts;")
            .unwrap();
    }
    // version mismatch: tables dropped and rebuilt on next open + sync
    assert_eq!(hits(&s, "zebra").len(), 1);
    let v: i32 = s
        .index()
        .unwrap()
        .conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    assert_eq!(v, musterbook::index::SCHEMA_VERSION);
}

#[test]
fn external_edits_are_picked_up_by_sync() {
    let (_d, s) = store();
    let r = mem(&s, "Note", "original text");
    assert_eq!(hits(&s, "original").len(), 1);
    // a Hashmark-style in-place edit, same size, same second
    let abs = s.abs(&r.path);
    let t = fs::read_to_string(&abs)
        .unwrap()
        .replace("original text", "replaced  text");
    fs::write(&abs, t).unwrap();
    assert_eq!(hits(&s, "original").len(), 0);
    assert_eq!(hits(&s, "replaced").len(), 1);
    // a brand new file created by hand, no front matter
    fs::write(
        s.root.join("memory/handmade.md"),
        "# Handmade\n\nwritten in an editor",
    )
    .unwrap();
    assert_eq!(hits(&s, "editor").len(), 1);
    // delete
    fs::remove_file(s.root.join("memory/handmade.md")).unwrap();
    assert_eq!(hits(&s, "editor").len(), 0);
}

#[test]
fn never_overwrites_without_flag() {
    let (_d, s) = store();
    let r = mem(&s, "Same title", "first");
    let e = s
        .write_memory(&WriteReq {
            title: "Same title".into(),
            body: "second".into(),
            source: "cli".into(),
            ..Default::default()
        })
        .unwrap_err();
    assert!(matches!(e, Error::Exists(_)), "{e}");
    assert!(fs::read_to_string(s.abs(&r.path))
        .unwrap()
        .contains("first"));
    // overwrite keeps id and created
    let before = s.read(&r.path, &["memory"]).unwrap();
    let r2 = s
        .write_memory(&WriteReq {
            title: "Same title".into(),
            body: "second".into(),
            source: "run_8fa2".into(),
            overwrite: true,
            expected_hash: Some(before.hash.clone()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(r2.id, r.id);
    assert!(!r2.created);
    let after = s.read(&r.path, &["memory"]).unwrap();
    assert_eq!(
        after.front_matter.as_ref().unwrap()["created"],
        before.front_matter.as_ref().unwrap()["created"]
    );
    assert_eq!(after.front_matter.as_ref().unwrap()["source"], "run_8fa2");
    assert!(after.body.contains("second"));
}

#[test]
fn stale_expected_hash_cannot_clobber_a_concurrent_edit() {
    // Hashmark edits the file between the agent's read and its write: no lost update.
    let (_d, s) = store();
    let r = mem(&s, "Shared note", "line one");
    let seen = s.read(&r.path, &["memory"]).unwrap();
    let abs = s.abs(&r.path);
    fs::write(
        &abs,
        format!(
            "{}\nhuman edit\n",
            fs::read_to_string(&abs).unwrap().trim_end()
        ),
    )
    .unwrap();
    let e = s
        .write_memory(&WriteReq {
            title: "Shared note".into(),
            body: "agent rewrite".into(),
            source: "run_8fa2".into(),
            overwrite: true,
            expected_hash: Some(seen.hash.clone()),
            ..Default::default()
        })
        .unwrap_err();
    assert!(matches!(e, Error::Conflict(_)), "{e}");
    let e = s
        .append_memory(&r.path, "agent append", "run_8fa2", None, Some(&seen.hash))
        .unwrap_err();
    assert!(matches!(e, Error::Conflict(_)), "{e}");
    assert!(fs::read_to_string(&abs).unwrap().contains("human edit"));
    // append without a hash re-reads and layers on top of the human edit
    s.append_memory(&r.path, "agent append", "run_8fa2", None, None)
        .unwrap();
    let t = fs::read_to_string(&abs).unwrap();
    assert!(t.contains("human edit") && t.contains("agent append"));
}

#[test]
fn compare_and_swap_detects_edit_during_commit() {
    let d = tempfile::tempdir().unwrap();
    let target = d.path().join("a.md");
    let h = write_atomic(&target, b"v1", &Expect::Absent).unwrap();
    fs::write(&target, b"edited elsewhere").unwrap();
    assert!(matches!(
        write_atomic(&target, b"v2", &Expect::Hash(h)),
        Err(Error::Conflict(_))
    ));
    assert_eq!(fs::read(&target).unwrap(), b"edited elsewhere");
    assert_eq!(
        fs::read_dir(d.path())
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name() != "a.md")
            .count(),
        0,
        "no temp files left behind"
    );
}

#[test]
fn append_touches_only_updated_source_agent_and_keeps_comments() {
    let (_d, s) = store();
    let p = s.root.join("memory/hand.md");
    fs::write(&p, "---\nschema: 1\nid: mem_01JF8Q9ZXA\nkind: project   # keep this comment\ntitle: Hand written\ncreated: 2026-12-01T10:00:00-08:00\nupdated: 2026-12-01T10:00:00-08:00\nsource: user\ncustom: [a, b]\n---\n# Hand\n\nbody\n").unwrap();
    let before_updated = "2026-12-01T10:00:00-08:00";
    s.append_memory(
        "memory/hand.md",
        "- new fact",
        "run_8fa2",
        Some("claude-desktop"),
        None,
    )
    .unwrap();
    let t = fs::read_to_string(&p).unwrap();
    assert!(t.contains("kind: project   # keep this comment"), "{t}");
    assert!(t.contains("custom: [a, b]"));
    assert!(
        t.contains("source: user")
            && t.contains("last_source: run_8fa2")
            && t.contains("agent: claude-desktop"),
        "{t}"
    );
    assert!(!t.contains(&format!("updated: {before_updated}")));
    assert!(t.ends_with("body\n\n- new fact\n"), "{t}");
    // append by id
    s.append_memory("mem_01JF8Q9ZXA", "- again", "user", None, None)
        .unwrap();
    assert!(fs::read_to_string(&p).unwrap().contains("- again"));
}

#[test]
fn append_adds_front_matter_to_a_plain_note() {
    let (_d, s) = store();
    fs::write(
        s.root.join("memory/plain.md"),
        "# Plain note\n\nno front matter\n",
    )
    .unwrap();
    let r = s
        .append_memory("plain.md", "more", "cli", None, None)
        .unwrap();
    assert!(r.front_matter_added);
    let d = s.read("plain.md", &["memory"]).unwrap();
    let fm = d.front_matter.unwrap();
    assert!(
        musterbook::schema::validate(musterbook::schema::DocType::Memory, &fm).is_empty(),
        "{fm}"
    );
    assert_eq!(fm["title"], "Plain note");
}

#[test]
fn refuses_secrets_and_leaves_no_file() {
    let (_d, s) = store();
    let key = format!("{}{}", "sk-ant-", "api03-ABCDEFGHIJKLMNOPQRSTUVWXYZ");
    let e = s
        .write_memory(&WriteReq {
            title: "API notes".into(),
            body: format!("my key is {key}"),
            source: "cli".into(),
            ..Default::default()
        })
        .unwrap_err();
    assert!(matches!(e, Error::Secret(_)));
    assert!(
        !e.to_string().contains("ABCDEFGH"),
        "error must not echo the secret: {e}"
    );
    assert!(!s.root.join("memory/api-notes.md").exists());
    let r = mem(&s, "Fine note", "nothing secret");
    assert!(matches!(
        s.append_memory(&r.path, &format!("token {key}"), "cli", None, None),
        Err(Error::Secret(_))
    ));
    assert!(matches!(
        s.write_memory(&WriteReq {
            title: key.clone(),
            body: "x".into(),
            source: "cli".into(),
            ..Default::default()
        }),
        Err(Error::Secret(_))
    ));
}

#[test]
fn rejects_traversal_symlinks_bad_source_and_bad_kind() {
    let (_d, s) = store();
    let base = WriteReq {
        title: "T".into(),
        body: "b".into(),
        source: "cli".into(),
        ..Default::default()
    };
    for p in [
        "../evil.md",
        "/etc/passwd",
        "a/../../b.md",
        ".hidden.md",
        "a//b.md",
    ] {
        let e = s
            .write_memory(&WriteReq {
                path: Some(p.into()),
                ..base.clone()
            })
            .unwrap_err();
        assert!(matches!(e, Error::InvalidPath(_)), "{p}: {e}");
    }
    assert!(matches!(
        s.write_memory(&WriteReq {
            source: "Alex said so".into(),
            ..base.clone()
        }),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        s.write_memory(&WriteReq {
            kind: Some("opinion".into()),
            ..base.clone()
        }),
        Err(Error::Invalid(_))
    ));
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), s.root.join("memory/link")).unwrap();
    assert!(matches!(
        s.write_memory(&WriteReq {
            path: Some("link/x.md".into()),
            ..base.clone()
        }),
        Err(Error::InvalidPath(_))
    ));
    assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
}

#[test]
fn concurrent_creates_of_one_path_exactly_one_wins() {
    let (_d, s) = store();
    let n = 12;
    let barrier = Arc::new(Barrier::new(n));
    let handles: Vec<_> = (0..n)
        .map(|i| {
            let s = s.clone();
            let b = barrier.clone();
            std::thread::spawn(move || {
                b.wait();
                s.write_memory(&WriteReq {
                    path: Some("race.md".into()),
                    title: "Race".into(),
                    body: format!("writer {i}"),
                    source: "cli".into(),
                    ..Default::default()
                })
            })
        })
        .collect();
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(results
        .iter()
        .filter(|r| r.is_err())
        .all(|r| matches!(r, Err(Error::Exists(_)))));
    let d = s.read("race.md", &["memory"]).unwrap();
    assert!(d.parse_error.is_none());
    assert_eq!(s.leftover_temps().len(), 0);
}

#[test]
fn concurrent_appends_from_threads_lose_nothing() {
    let (_d, s) = store();
    let r = mem(&s, "Log", "start");
    let n = 24;
    let barrier = Arc::new(Barrier::new(n));
    let hs: Vec<_> = (0..n)
        .map(|i| {
            let (s, b, p) = (s.clone(), barrier.clone(), r.path.clone());
            std::thread::spawn(move || {
                b.wait();
                s.append_memory(&p, &format!("entry-{i:02}"), "cli", None, None)
                    .unwrap();
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let t = fs::read_to_string(s.abs(&r.path)).unwrap();
    for i in 0..n {
        assert!(t.contains(&format!("entry-{i:02}")), "lost entry {i}");
    }
    assert!(musterbook::doc::parse(&t).error.is_none());
    assert_eq!(s.leftover_temps().len(), 0);
}

#[test]
fn concurrent_appends_from_processes_lose_nothing() {
    let (d, s) = store();
    let r = mem(&s, "Log", "start");
    let bin = env!("CARGO_BIN_EXE_musterbook");
    let n = 8;
    // `musterbook mcp --no-watch` per process, one append each, fired together
    let procs: Vec<_> = (0..n).map(|i| {
        use std::io::Write;
        let mut c = std::process::Command::new(bin)
            .args(["--root", s.root.to_str().unwrap(), "mcp", "--no-watch"])
            .env("MUSTERBOOK_CACHE", s.root.parent().unwrap().join("cache"))
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
            .spawn().unwrap();
        let mut stdin = c.stdin.take().unwrap();
        writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","clientInfo":{{"name":"p{i}"}}}}}}"#).unwrap();
        (c, stdin, i)
    }).collect();
    let mut outs = vec![];
    for (c, mut stdin, i) in procs {
        use std::io::Write;
        let path = r.path.clone();
        let msg = serde_json::json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"memory.append","arguments":{"path":path,"text":format!("proc-entry-{i}")}}});
        writeln!(stdin, "{msg}").unwrap();
        drop(stdin);
        outs.push(c);
    }
    for c in outs {
        let o = c.wait_with_output().unwrap();
        assert!(
            String::from_utf8_lossy(&o.stdout).contains(r#""isError":false"#),
            "{}",
            String::from_utf8_lossy(&o.stdout)
        );
    }
    let t = fs::read_to_string(s.abs(&r.path)).unwrap();
    for i in 0..n {
        assert!(t.contains(&format!("proc-entry-{i}")), "lost {i}");
    }
    drop(d);
}

#[test]
fn readers_never_see_a_partial_file_while_it_is_rewritten() {
    let d = tempfile::tempdir().unwrap();
    let target = d.path().join("doc.md");
    write_atomic(&target, "A".repeat(200_000).as_bytes(), &Expect::Absent).unwrap();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (t2, s2) = (target.clone(), stop.clone());
    let reader = std::thread::spawn(move || {
        let mut reads = 0;
        while !s2.load(std::sync::atomic::Ordering::Relaxed) {
            let b = fs::read(&t2).unwrap();
            assert!(
                b.len() == 200_000 || b.len() == 300_000,
                "torn read of {} bytes",
                b.len()
            );
            assert!(b.iter().all(|c| *c == b[0]), "mixed content");
            reads += 1;
        }
        reads
    });
    for i in 0..60 {
        let (c, n) = if i % 2 == 0 {
            (b'B', 300_000)
        } else {
            (b'A', 200_000)
        };
        write_atomic(&target, &vec![c; n], &Expect::Any).unwrap();
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(reader.join().unwrap() > 10);
}

#[test]
fn plan_step_markers_and_unknown_keys_are_tolerated() {
    let (d, s) = store();
    let plans = d.path().join("Planloop-plans");
    fs::create_dir_all(&plans).unwrap();
    let s = with_extra_plans(&d, &s.root, &plans);
    fs::write(plans.join("2026-12-11-fix-billing.md"), "---\nschema: 1\nid: plan_01JF8R\nstatus: active\nconv: conv_01JF8Q\nowner: planloop\nreviewer: alex\n---\n# Fix the failing billing test\n- [x] Read the failing test <!-- step:s1 -->\n- [ ] Round half-cent amounts <!-- step:s2 -->\n- [ ] A human added step\n").unwrap();
    let h = s
        .search(
            "billing",
            &SearchOpts {
                corpora: vec!["plans".into()],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(h.len(), 1);
    // marker text is not searchable
    assert!(s
        .search(
            "s2",
            &SearchOpts {
                corpora: vec!["plans".into()],
                ..Default::default()
            }
        )
        .unwrap()
        .is_empty());
    let f = doctor::run(&s, false).unwrap();
    assert!(
        !f.iter()
            .any(|x| x.path.as_deref() == Some("plans/2026-12-11-fix-billing.md")),
        "{f:?}"
    );
    // plans are read-only for Musterbook
    assert!(s
        .append_memory("plans/2026-12-11-fix-billing.md", "x", "cli", None, None)
        .is_err());
    let d = s.read("plan_01JF8R", &["memory"]).unwrap();
    assert_eq!(d.path, "plans/2026-12-11-fix-billing.md");
}

#[test]
fn doctor_finds_problems() {
    let (_d, s) = store();
    mem(
        &s,
        "Good one",
        "a perfectly fine note with enough words in it",
    );
    let good = s.read("good-one.md", &["memory"]).unwrap();
    let id = good.front_matter.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    // duplicate id + duplicate content
    let t = fs::read_to_string(s.abs("memory/good-one.md")).unwrap();
    fs::write(s.root.join("memory/copy.md"), &t).unwrap();
    // bad kind, broken yaml, unterminated, secret, future schema
    fs::write(s.root.join("memory/badkind.md"), "---\nschema: 1\nid: mem_AAAA1111\nkind: opinion\ntitle: x\ncreated: 2026-12-11T10:00:00-08:00\nupdated: 2026-12-11T10:00:00-08:00\nsource: user\n---\nx\n").unwrap();
    fs::write(
        s.root.join("memory/unterminated.md"),
        "---\nschema: 1\ntitle: oops\nno end",
    )
    .unwrap();
    fs::write(s.root.join("memory/leak.md"), format!("---\nschema: 1\nid: mem_BBBB2222\nkind: fact\ntitle: leak\ncreated: 2026-12-11T10:00:00-08:00\nupdated: 2026-12-11T10:00:00-08:00\nsource: user\nlinks: [missing.md, mem_ZZZZ9999]\n---\ntoken ghp_{}\n", "abcdefghijklmnopqrstuvwxyz0123456789")).unwrap();
    fs::write(
        s.root.join("memory/future.md"),
        "---\nschema: 2\nid: mem_CCCC3333\n---\nx",
    )
    .unwrap();
    // skills: name mismatch, orphan dir, stray file; routine with missing skill
    fs::create_dir_all(s.root.join("skills/real")).unwrap();
    fs::write(
        s.root.join("skills/real/SKILL.md"),
        "---\nschema: 1\nname: other\ndescription: d\n---\nx",
    )
    .unwrap();
    fs::create_dir_all(s.root.join("skills/empty-dir")).unwrap();
    fs::write(s.root.join("skills/README.md"), "x").unwrap();
    s.add_routine("nightly", "0 3 * * *", Some("ghost-skill"), "run it", false)
        .unwrap();
    let plans = _d.path().join("plans-extra");
    fs::create_dir_all(&plans).unwrap();
    let s = with_extra_plans(&_d, &s.root, &plans);
    fs::write(
        plans.join("p.md"),
        "---\nschema: 1\nid: bogus\nstatus: nope\n---\n",
    )
    .unwrap();

    let f = doctor::run(&s, false).unwrap();
    let has = |code: &str, path: &str| {
        f.iter()
            .any(|x| x.code == code && x.path.as_deref().map(|p| p.contains(path)).unwrap_or(false))
    };
    assert!(
        f.iter()
            .any(|x| x.code == "duplicate-id" && x.message.contains(&id)),
        "{f:#?}"
    );
    assert!(f.iter().any(|x| x.code == "duplicate-content"));
    assert!(has("schema", "badkind.md"));
    assert!(has("front-matter-parse", "unterminated.md"));
    assert!(has("secret", "leak.md"));
    assert!(has("orphan-link", "leak.md"));
    assert!(has("schema", "future.md"));
    assert!(has("name-mismatch", "skills/real"));
    assert!(has("orphan-skill-dir", "empty-dir"));
    assert!(has("stray-file", "skills/README.md"));
    assert!(has("orphan-skill-ref", "routines/nightly.md"));
    let plan = f
        .iter()
        .find(|x| x.path.as_deref() == Some("plans/p.md"))
        .unwrap();
    assert_eq!(
        plan.severity, "warn",
        "plan problems are warnings; planloop owns plans"
    );
    assert!(f.iter().any(|x| x.severity == "error"));
    assert!(
        !f.iter()
            .any(|x| x.message.contains("ghp_") || x.message.contains("abcdefghijkl")),
        "doctor must not echo secrets"
    );
}

#[test]
fn doctor_clean_store_has_no_errors() {
    let (_d, s) = store();
    mem(&s, "One", "first note text here");
    mem(&s, "Two", "second different note text");
    s.add_skill("morning-brief", "Summarize", "steps", false)
        .unwrap();
    s.add_routine(
        "weekly-plan",
        "0 9 * * 1",
        Some("morning-brief"),
        "go",
        false,
    )
    .unwrap();
    let f = doctor::run(&s, false).unwrap();
    assert!(f.iter().all(|x| x.severity != "error"), "{f:#?}");
}

#[test]
fn watcher_picks_up_external_edits_within_one_second() {
    let (_d, s) = store();
    let h = watch::start(s.clone(), false);
    std::thread::sleep(Duration::from_millis(300));
    let wait = |q: &str, present: bool| -> Duration {
        let t = Instant::now();
        loop {
            // read the index directly: no sync_index, so only the watcher can have updated it
            let n = s
                .index()
                .unwrap()
                .search(q, &SearchOpts::default())
                .unwrap()
                .len();
            if (n > 0) == present {
                return t.elapsed();
            }
            assert!(
                t.elapsed() < Duration::from_secs(3),
                "watcher ({}) never saw change for {q}",
                h.backend
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    // in-place write, like an editor
    fs::write(s.root.join("memory/live.md"), "# Live\n\nzanzibar").unwrap();
    let d1 = wait("zanzibar", true);
    // atomic replace, like Hashmark / planloop
    let tmp = s.root.join("memory/.live.md.tmp");
    fs::write(&tmp, "# Live\n\nquokka").unwrap();
    fs::rename(&tmp, s.root.join("memory/live.md")).unwrap();
    let d2 = wait("quokka", true);
    wait("zanzibar", false);
    fs::remove_file(s.root.join("memory/live.md")).unwrap();
    let d3 = wait("quokka", false);
    eprintln!(
        "watcher backend={} create={d1:?} replace={d2:?} delete={d3:?}",
        h.backend
    );
    for d in [d1, d2, d3] {
        assert!(d < Duration::from_secs(1), "{d:?} is over 1s");
    }
}

#[test]
fn polling_fallback_also_works() {
    let (_d, s) = store();
    let _h = watch::start(s.clone(), true);
    fs::write(s.root.join("memory/p.md"), "polled-word").unwrap();
    let t = Instant::now();
    while s
        .index()
        .unwrap()
        .search("polled", &SearchOpts::default())
        .unwrap()
        .is_empty()
    {
        assert!(t.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn search_scopes_kind_tag_and_limit() {
    let (_d, s) = store();
    s.write_memory(&WriteReq {
        title: "Hiking trails".into(),
        body: "Ridge loop and Lake trail".into(),
        kind: Some("preference".into()),
        tags: vec!["hiking".into()],
        source: "user".into(),
        ..Default::default()
    })
    .unwrap();
    s.write_memory(&WriteReq {
        title: "Trail permit".into(),
        body: "Ranger station and park office for the trail".into(),
        kind: Some("project".into()),
        tags: vec!["park".into()],
        source: "user".into(),
        ..Default::default()
    })
    .unwrap();
    s.add_skill("trail-check", "Check trail conditions", "body", false)
        .unwrap();
    let all = |kind: Option<&str>, tag: Option<&str>, scopes: &[&str]| {
        s.search(
            "trail",
            &SearchOpts {
                corpora: scopes.iter().map(|x| x.to_string()).collect(),
                kind: kind.map(String::from),
                tag: tag.map(String::from),
                limit: 10,
                repo_ids: None,
            },
        )
        .unwrap()
    };
    assert_eq!(all(None, None, &["memory"]).len(), 2);
    assert_eq!(all(None, None, &["memory", "skills"]).len(), 3);
    assert_eq!(all(Some("project"), None, &["memory"]).len(), 1);
    assert_eq!(all(None, Some("hiking"), &["memory"]).len(), 1);
    assert_eq!(
        s.search(
            "trail",
            &SearchOpts {
                limit: 1,
                ..Default::default()
            }
        )
        .unwrap()
        .len(),
        1
    );
    // hostile query text is just words
    assert!(s
        .search("\"; DROP TABLE docs; -- NEAR( AND", &SearchOpts::default())
        .is_ok());
    assert_eq!(
        s.search("TRAIL", &SearchOpts::default()).unwrap().len(),
        2,
        "case-insensitive"
    );
    assert_eq!(
        s.search("trails", &SearchOpts::default()).unwrap().len(),
        2,
        "porter stemming"
    );
    let _: BTreeSet<String> = BTreeSet::new();
}

#[test]
fn dotted_terminator_files_index_and_append_keeps_them_readable() {
    let (_d, s) = store();
    let p = s.root.join("memory/dotted.md");
    fs::write(&p, "---\nschema: 1\nid: mem_DOTS0001\nkind: fact\ntitle: Dotted close\ncreated: 2026-12-11T10:00:00-08:00\nupdated: 2026-12-11T10:00:00-08:00\nsource: user\n...\nquokka body\n").unwrap();
    assert_eq!(hits(&s, "quokka").len(), 1);
    let d = s.read("dotted.md", &["memory"]).unwrap();
    assert_eq!(d.front_matter.unwrap()["title"], "Dotted close");
    assert_eq!(d.body.trim(), "quokka body");
    s.append_memory("dotted.md", "more words", "cli", None, None)
        .unwrap();
    let t = fs::read_to_string(&p).unwrap();
    assert!(t.contains("quokka body") && t.contains("more words"), "{t}");
    let d = s.read("dotted.md", &["memory"]).unwrap();
    assert!(d.parse_error.is_none());
    assert_eq!(
        d.body.matches("quokka body").count(),
        1,
        "body not duplicated: {t}"
    );
    assert!(d.front_matter.unwrap().get("title").is_some());
    // a new write still ends front matter with ---
    let r = mem(&s, "Written note", "x");
    let t = fs::read_to_string(s.abs(&r.path)).unwrap();
    assert_eq!(t.lines().filter(|l| *l == "---").count(), 2);
    assert!(!t.lines().any(|l| l == "..."));
}

#[test]
fn skill_approvals_are_a_flat_list_and_duplicates_are_flagged() {
    let (_d, s) = store();
    fs::create_dir_all(s.root.join("skills/flat")).unwrap();
    fs::write(s.root.join("skills/flat/SKILL.md"), "---\nschema: 1\nname: flat\ndescription: d\napprovals: [mail.send=ask, git.push=deny]\n---\nx\n").unwrap();
    fs::create_dir_all(s.root.join("skills/dup")).unwrap();
    fs::write(s.root.join("skills/dup/SKILL.md"), "---\nschema: 1\nname: dup\ndescription: d\napprovals: [mail.send=ask, mail.send=deny]\n---\nx\n").unwrap();
    fs::create_dir_all(s.root.join("skills/nested")).unwrap();
    fs::write(
        s.root.join("skills/nested/SKILL.md"),
        "---\nschema: 1\nname: nested\ndescription: d\napprovals:\n  mail.send: ask\n---\nx\n",
    )
    .unwrap();
    let list = s.list_skills();
    assert_eq!(
        list.iter().find(|v| v["name"] == "flat").unwrap()["approvals"],
        serde_json::json!(["mail.send=ask", "git.push=deny"])
    );
    let f = doctor::run(&s, false).unwrap();
    assert!(
        !f.iter()
            .any(|x| x.path.as_deref() == Some("skills/flat/SKILL.md")),
        "{f:?}"
    );
    assert!(f.iter().any(
        |x| x.code == "duplicate-approval" && x.path.as_deref() == Some("skills/dup/SKILL.md")
    ));
    assert!(
        f.iter()
            .any(|x| x.code == "schema" && x.path.as_deref() == Some("skills/nested/SKILL.md")),
        "old nested map form is rejected"
    );
}

#[test]
fn append_keeps_original_source_and_records_last_source() {
    let (_d, s) = store();
    let r = s
        .write_memory(&WriteReq {
            title: "Origin".into(),
            body: "first".into(),
            source: "conv_01JF8Q".into(),
            ..Default::default()
        })
        .unwrap();
    s.append_memory(&r.path, "second", "run_8fa2", Some("claude-desktop"), None)
        .unwrap();
    s.append_memory(&r.path, "third", "user", None, None)
        .unwrap();
    let fm = s.read(&r.path, &["memory"]).unwrap().front_matter.unwrap();
    assert_eq!(fm["source"], "conv_01JF8Q");
    assert_eq!(fm["last_source"], "user");
    assert!(
        musterbook::schema::validate(musterbook::schema::DocType::Memory, &fm).is_empty(),
        "{fm}"
    );
    // last_source must pass the source pattern
    assert!(matches!(
        s.append_memory(&r.path, "x", "Alex said so", None, None),
        Err(Error::Invalid(_))
    ));
    // a note whose front matter has no source gets one from the append
    let p = s.root.join("memory/nosrc.md");
    fs::write(&p, "---\nschema: 1\ntitle: No source\n---\nbody\n").unwrap();
    s.append_memory("nosrc.md", "added", "cli", None, None)
        .unwrap();
    let fm = s
        .read("nosrc.md", &["memory"])
        .unwrap()
        .front_matter
        .unwrap();
    assert_eq!(fm["source"], "cli");
    assert_eq!(fm["last_source"], "cli");
}

#[test]
fn human_edits_do_not_bump_updated() {
    let (_d, s) = store();
    let r = mem(&s, "Edited later", "before");
    let before = s.read(&r.path, &["memory"]).unwrap().front_matter.unwrap()["updated"].clone();
    let abs = s.abs(&r.path);
    fs::write(
        &abs,
        fs::read_to_string(&abs)
            .unwrap()
            .replace("before", "after human edit"),
    )
    .unwrap();
    assert_eq!(hits(&s, "human").len(), 1);
    doctor::run(&s, false).unwrap();
    let after = s.read(&r.path, &["memory"]).unwrap().front_matter.unwrap()["updated"].clone();
    assert_eq!(before, after);
}

fn fm_keys(path: &std::path::Path) -> Vec<String> {
    let t = fs::read_to_string(path).unwrap();
    let mut out = vec![];
    for l in t.lines().skip(1) {
        if l == "---" {
            break;
        }
        if !l.starts_with(' ') && l.contains(':') {
            out.push(l.split(':').next().unwrap().to_string());
        }
    }
    out
}

#[test]
fn writers_emit_keys_in_canonical_order() {
    let (_d, s) = store();
    let r = s
        .write_memory(&WriteReq {
            title: "Ordered".into(),
            body: "b".into(),
            kind: Some("project".into()),
            tags: vec!["a".into()],
            links: vec!["preferences.md".into()],
            confidence: Some("high".into()),
            source: "user".into(),
            agent: Some("claude-desktop".into()),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        fm_keys(&s.abs(&r.path)),
        [
            "title",
            "kind",
            "tags",
            "agent",
            "source",
            "created",
            "updated",
            "confidence",
            "links",
            "id",
            "schema"
        ]
    );
    // a plain note that gains front matter on append
    fs::write(s.root.join("memory/plain.md"), "# Plain\n\ntext\n").unwrap();
    s.append_memory("plain.md", "more", "cli", None, None)
        .unwrap();
    assert_eq!(
        fm_keys(&s.root.join("memory/plain.md")),
        [
            "title",
            "kind",
            "source",
            "created",
            "updated",
            "last_source",
            "id",
            "schema"
        ]
    );
    s.add_skill("ordered-skill", "d", "b", false).unwrap();
    assert_eq!(
        fm_keys(&s.root.join("skills/ordered-skill/SKILL.md")),
        ["name", "description", "schema"]
    );
    s.add_routine(
        "ordered-routine",
        "0 9 * * 1",
        Some("ordered-skill"),
        "p",
        false,
    )
    .unwrap();
    assert_eq!(
        fm_keys(&s.root.join("routines/ordered-routine.md")),
        ["name", "schedule", "enabled", "skill", "agent", "approval", "schema"]
    );
}

fn fixture_keys(path: &std::path::Path) -> Vec<String> {
    fm_keys(path)
}

fn is_subsequence(keys: &[String], order: &[&str]) -> bool {
    let mut it = order.iter();
    keys.iter().all(|k| it.any(|o| o == k))
}

#[test]
fn valid_fixtures_are_a_musterbook_root_that_passes_doctor_with_canonical_order() {
    let src = std::path::Path::new("fixtures/valid");
    let d = tempfile::tempdir().unwrap();
    let root = d.path().join("Musterbook");
    copy_tree(src, &root);
    for dir in ["memory", "skills", "routines"] {
        assert!(root.join(dir).is_dir(), "{dir}");
    }
    assert!(
        !root.join("plans").exists(),
        "plans/ is not part of a Musterbook root"
    );
    let s = Store::open(&root).with_cache_base(d.path().join("cache"));
    let findings = doctor::run(&s, false).unwrap();
    assert!(findings.is_empty(), "{findings:#?}");

    // every memory kind is represented
    let mut kinds = std::collections::BTreeSet::new();
    for rel in s.scan() {
        if rel.starts_with("memory/") {
            if let Some(k) = s
                .read_rel(&rel)
                .unwrap()
                .front_matter
                .and_then(|f| f["kind"].as_str().map(String::from))
            {
                kinds.insert(k);
            }
        }
    }
    for k in ["fact", "preference", "project", "person", "decision"] {
        assert!(kinds.contains(k), "missing kind {k}");
    }

    // canonical order in the fixtures
    let mem = [
        "title",
        "kind",
        "tags",
        "agent",
        "repo",
        "source",
        "last_source",
        "created",
        "updated",
        "confidence",
        "links",
        "supersedes",
        "id",
        "schema",
    ];
    let skill = [
        "name",
        "description",
        "version",
        "tools",
        "approvals",
        "policy",
    ];
    let routine = ["name", "schedule", "enabled", "skill", "agent", "approval"];
    let mut large_words = 0;
    for rel in s.scan() {
        let p = root.join(&rel);
        let keys = fixture_keys(&p);
        if rel.starts_with("memory/") {
            // unknown keys (kept from a hand edit) are allowed anywhere before `schema`
            let known: Vec<String> = keys
                .iter()
                .filter(|k| mem.contains(&k.as_str()))
                .cloned()
                .collect();
            assert!(is_subsequence(&known, &mem), "{rel}: {keys:?}");
            assert_eq!(keys.last().unwrap(), "schema", "{rel}");
            large_words =
                large_words.max(fs::read_to_string(&p).unwrap().split_whitespace().count());
        } else if rel.starts_with("skills/") {
            let known: Vec<String> = keys
                .iter()
                .filter(|k| skill.contains(&k.as_str()))
                .cloned()
                .collect();
            assert!(is_subsequence(&known, &skill), "{rel}: {keys:?}");
            assert_eq!(keys.last().unwrap(), "schema", "{rel}");
        } else if rel.starts_with("routines/") {
            let known: Vec<String> = keys
                .iter()
                .filter(|k| routine.contains(&k.as_str()))
                .cloned()
                .collect();
            assert!(is_subsequence(&known, &routine), "{rel}: {keys:?}");
            assert_eq!(keys.last().unwrap(), "schema", "{rel}");
        }
    }
    assert!(
        (2000..=5000).contains(&large_words),
        "large memory has {large_words} words"
    );

    // the fully populated files carry every optional key
    let full = s
        .read("projects/hashmark-front-matter.md", &["memory"])
        .unwrap()
        .front_matter
        .unwrap();
    for k in [
        "tags",
        "agent",
        "last_source",
        "confidence",
        "links",
        "supersedes",
    ] {
        assert!(!full[k].is_null(), "memory missing {k}");
    }
    let sk = s
        .read("release-notes", &["skills"])
        .unwrap()
        .front_matter
        .unwrap();
    for k in ["version", "tools", "approvals", "policy"] {
        assert!(!sk[k].is_null(), "skill missing {k}");
    }
    let rt = s
        .read("routines/release-notes-friday.md", &["routines"])
        .unwrap()
        .front_matter
        .unwrap();
    for k in ["enabled", "skill", "agent", "approval"] {
        assert!(!rt[k].is_null(), "routine missing {k}");
    }
}

mod skill_write {
    use super::*;
    use musterbook::store::SkillWriteReq;

    fn req(name: &str, body: &str) -> SkillWriteReq {
        SkillWriteReq {
            name: name.into(),
            description: Some("Does a thing".into()),
            body: body.into(),
            source: "cli".into(),
            ..Default::default()
        }
    }

    #[test]
    fn create_validates_against_schema_and_lists() {
        let (_d, s) = store();
        let mut r = req("my-skill", "Steps.");
        r.tools = vec!["musterbook.memory.search".into()];
        r.version = Some("1".into());
        let w = s.write_skill(&r).unwrap();
        assert!(w.created);
        let d = s.read("my-skill", &["skills"]).unwrap();
        assert_eq!(d.hash, w.hash);
        assert!(d.parse_error.is_none());
        let fm = d.front_matter.unwrap();
        assert_eq!(fm["name"], "my-skill");
        assert_eq!(fm["schema"], 1);
        assert!(musterbook::schema::validate(musterbook::schema::DocType::Skill, &fm).is_empty());
        assert_eq!(s.list_skills().len(), 1);
    }

    #[test]
    fn rejects_bad_input() {
        let (_d, s) = store();
        assert!(s.write_skill(&req("Bad Name", "x")).is_err());
        let mut r = req("ok", "x");
        r.description = None;
        assert!(s.write_skill(&r).is_err());
        let mut r = req("ok", "x");
        r.tags = vec!["Bad Tag".into()];
        assert!(s.write_skill(&r).is_err());
        let mut r = req("ok", "x");
        r.approvals = vec!["nonsense".into()];
        assert!(s.write_skill(&r).is_err());
        assert!(s.write_skill(&req("ok", "  ")).is_err());
        assert!(!s.root.join("skills/ok").exists());
    }

    #[test]
    fn overwrite_preserves_resources_and_expected_hash_needs_file() {
        let (_d, s) = store();
        let mut r = req("sk", "one");
        r.expected_hash = Some("0".repeat(64));
        assert!(s.write_skill(&r).is_err()); // not_found: nothing to compare against
        let w = s.write_skill(&req("sk", "one")).unwrap();
        std::fs::write(s.root.join("skills/sk/res.txt"), "r").unwrap();
        let mut r = req("sk", "two");
        r.overwrite = true;
        r.expected_hash = Some(w.hash);
        s.write_skill(&r).unwrap();
        assert!(s.root.join("skills/sk/res.txt").exists());
    }

    const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";

    fn skill_text(s: &Store, n: &str) -> String {
        fs::read_to_string(s.root.join(format!("skills/{n}/SKILL.md"))).unwrap()
    }

    fn seed_guarded(s: &Store) -> String {
        fs::create_dir_all(s.root.join("skills/guarded")).unwrap();
        let p = s.root.join("skills/guarded/SKILL.md");
        fs::write(&p, "---\nname: guarded\ndescription: old\ntools: [musterbook.memory.read]\napprovals: [mail.send=deny]\npolicy: strict\nlicense: MIT\nsource: cli\nschema: 1\n---\nold body\n").unwrap();
        musterbook::atomic::hash_bytes(&fs::read(&p).unwrap())
    }

    #[test]
    fn secrets_in_policy_and_frontmatter_are_refused() {
        let (_d, s) = store();
        let mut r = req("s3", "x");
        r.policy = Some(TOKEN.into());
        assert!(matches!(s.write_skill(&r), Err(Error::Secret(_))));
        // custom key inside a full SKILL.md body
        let r = req(
            "s4",
            &format!("---\nname: s4\ndescription: d\nnote: {TOKEN}\n---\nx\n"),
        );
        assert!(matches!(s.write_skill(&r), Err(Error::Secret(_))));
        assert!(!s.root.join("skills/s3").exists());
        assert!(!s.root.join("skills/s4").exists());
        // a secret already in a custom key of the existing file is not rewritten
        let h = seed_guarded(&s);
        let p = s.root.join("skills/guarded/SKILL.md");
        let t = fs::read_to_string(&p).unwrap().replace("MIT", TOKEN);
        fs::write(&p, &t).unwrap();
        let mut r = req("guarded", "new");
        r.overwrite = true;
        let _ = h;
        assert!(matches!(s.write_skill(&r), Err(Error::Secret(_))));
        assert_eq!(fs::read_to_string(&p).unwrap(), t);
    }

    #[test]
    fn overwrite_preserves_unset_keys_and_replaces_explicit_ones() {
        let (_d, s) = store();
        let h = seed_guarded(&s);
        let mut r = req("guarded", "updated body");
        r.description = Some("d".into());
        r.overwrite = true;
        r.expected_hash = Some(h);
        s.write_skill(&r).unwrap();
        let t = skill_text(&s, "guarded");
        assert!(t.contains("tools: [musterbook.memory.read]"), "{t}");
        assert!(t.contains("approvals: [mail.send=deny]"), "{t}");
        assert!(t.contains("policy: strict"), "{t}");
        assert!(t.contains("license: MIT"), "{t}");
        assert!(t.contains("description: d\n"), "{t}");
        assert!(t.ends_with("---\nupdated body\n"), "{t}");
        // description omitted too: kept; explicit tools replace only tools
        let mut r = req("guarded", "again");
        r.description = None;
        r.tools = vec!["musterbook.memory.search".into()];
        r.overwrite = true;
        s.write_skill(&r).unwrap();
        let t = skill_text(&s, "guarded");
        assert!(t.contains("tools: [musterbook.memory.search]"), "{t}");
        assert!(!t.contains("memory.read"), "{t}");
        assert!(t.contains("approvals: [mail.send=deny]"), "{t}");
        assert!(t.contains("policy: strict") && t.contains("license: MIT"));
        assert!(t.contains("description: d\n"));
        // front matter inside body beats the existing file
        let mut r = req(
            "guarded",
            "---\nname: guarded\ndescription: d\npolicy: lax\n---\nthird\n",
        );
        r.description = None;
        r.overwrite = true;
        s.write_skill(&r).unwrap();
        let t = skill_text(&s, "guarded");
        assert!(t.contains("policy: lax") && t.contains("approvals: [mail.send=deny]"));
    }

    #[test]
    fn create_from_full_skill_md_keeps_unknown_keys_and_stringifies_version() {
        let (_d, s) = store();
        let mut r = req(
            "",
            "---\nname: fm2\ndescription: d\nlicense: MIT\nversion: 2\nmeta:\n  a: 1\n---\nx\n",
        );
        r.description = None;
        s.write_skill(&r).unwrap();
        let t = skill_text(&s, "fm2");
        assert!(t.contains("license: MIT"), "{t}");
        assert!(
            t.contains("version: '2'") || t.contains("version: \"2\""),
            "{t}"
        );
        assert!(t.contains("meta:"), "{t}");
        let d = s.read("fm2", &["skills"]).unwrap();
        assert!(d.parse_error.is_none());
    }

    #[test]
    fn leading_rule_and_indentation_stay_in_body() {
        let (_d, s) = store();
        s.write_skill(&req("rule", "---\nNote: read first\n---\nSteps"))
            .unwrap();
        assert!(skill_text(&s, "rule").contains("Note: read first"));
        s.write_skill(&req("indent", "    code()\nmore")).unwrap();
        assert!(skill_text(&s, "indent").contains("---\n    code()\nmore\n"));
    }

    #[test]
    fn future_schema_symlink_and_too_large_are_refused() {
        let (_d, s) = store();
        fs::create_dir_all(s.root.join("skills/fut")).unwrap();
        fs::write(
            s.root.join("skills/fut/SKILL.md"),
            "---\nname: fut\ndescription: d\nschema: 99\n---\nx\n",
        )
        .unwrap();
        let mut r = req("fut", "y");
        r.overwrite = true;
        assert!(matches!(s.write_skill(&r), Err(Error::FutureSchema(..))));
        let big = req("big", &"x".repeat(300 * 1024));
        assert!(matches!(s.write_skill(&big), Err(Error::TooLarge(_))));
        #[cfg(unix)]
        {
            let outside = s.root.join("outside.md");
            fs::write(&outside, "---\nname: ln\n---\n").unwrap();
            fs::create_dir_all(s.root.join("skills/ln")).unwrap();
            std::os::unix::fs::symlink(&outside, s.root.join("skills/ln/SKILL.md")).unwrap();
            let mut r = req("ln", "y");
            r.overwrite = true;
            assert!(s.write_skill(&r).is_err());
            assert!(s.delete_skill("ln", None).is_err());
            assert_eq!(
                fs::read_to_string(&outside).unwrap(),
                "---\nname: ln\n---\n"
            );
        }
    }
}

#[test]
fn skill_placeholder_beside_a_real_token_is_refused() {
    let (_d, s) = store();
    let tok = ["gh", "p_", "abcdefghijklmnopqrstuvwxyz0123456789"].concat();
    let ph = ["exeat-placeholder-", "a.b"].concat();
    let base = |name: &str| SkillWriteReq {
        name: name.into(),
        description: Some("d".into()),
        body: "x".into(),
        source: "cli".into(),
        ..Default::default()
    };
    let mut cases: Vec<(&str, SkillWriteReq)> = Vec::new();
    let mut r = base("phtools");
    r.tools = vec![ph.clone(), format!("{tok}.x")];
    cases.push(("phtools", r));
    let mut r = base("phappr");
    r.approvals = vec![format!("{ph}=allow"), format!("{tok}.z=deny")];
    cases.push(("phappr", r));
    let mut r = base("phtags");
    r.tags = vec![ph.clone(), tok.clone()];
    cases.push(("phtags", r));
    let mut r = base("phpolicy");
    r.policy = Some(format!("{ph} {tok}"));
    cases.push(("phpolicy", r));
    let mut r = base("phlist");
    r.body = format!("---\nname: phlist\ndescription: d\nnotes: [{ph}, {tok}]\n---\nx\n");
    cases.push(("phlist", r));
    let mut r = base("phscalar");
    r.body = format!("---\nname: phscalar\ndescription: d\nnotes: \"{ph} {tok}\"\n---\nx\n");
    cases.push(("phscalar", r));
    let mut r = base("phkey");
    r.body = format!("---\nname: phkey\ndescription: d\n{tok}: 1\n---\nx\n");
    cases.push(("phkey", r));
    let mut r = base("phbody");
    r.body = format!("{ph} {tok}");
    cases.push(("phbody", r));
    for (name, r) in cases {
        let e = s.write_skill(&r).unwrap_err();
        assert!(matches!(e, Error::Secret(_)), "{name}: {e}");
        assert!(!s.root.join("skills").join(name).exists(), "{name} written");
    }
    // a placeholder alone is fine
    let mut r = base("phok");
    r.tools = vec![ph.clone()];
    r.approvals = vec![format!("{ph}=allow")];
    r.policy = Some(ph.clone());
    s.write_skill(&r).unwrap();
}

#[test]
fn skill_overwrite_refuses_unparseable_existing_front_matter() {
    let (_d, s) = store();
    fs::create_dir_all(s.root.join("skills/bad")).unwrap();
    let p = s.root.join("skills/bad/SKILL.md");
    let orig = "---\n- just\n- a list\n---\nold\n";
    fs::write(&p, orig).unwrap();
    let e = s
        .write_skill(&SkillWriteReq {
            name: "bad".into(),
            description: Some("d".into()),
            body: "new".into(),
            source: "cli".into(),
            overwrite: true,
            ..Default::default()
        })
        .unwrap_err();
    assert!(matches!(e, Error::Invalid(_)), "{e}");
    assert_eq!(fs::read_to_string(&p).unwrap(), orig);
}

fn joined_keys() -> Vec<(&'static str, String)> {
    vec![
        ("aws", ["AK", "IA", "ABCDEFGHIJKLMNOP"].concat()),
        ("slack", ["xox", "b-", "1234567890-abcdefghij"].concat()),
        (
            "anthropic",
            ["sk-", "ant-", "api03abcdefghijklmnop"].concat(),
        ),
        (
            "openai-proj",
            ["sk-", "proj-", "abcdefghijklmnopqrstuvwx12"].concat(),
        ),
        ("openai", ["sk-", "abcdefghijklmnopqrstuvwx12"].concat()),
        ("xai", ["xai", "-", &"a1B2c3D4".repeat(5)].concat()),
        ("github", ["gh", "p_", &"a1B2c3D4e5".repeat(4)].concat()),
    ]
}

#[test]
fn skill_and_memory_placeholder_joined_to_a_key_is_refused() {
    let (d, s) = store();
    let mut n = 0;
    for (kname, key) in joined_keys() {
        for join in [".", "-", ""] {
            let bad = format!("exeat-placeholder-a.b{join}{key}");
            n += 1;
            let base = |label: &str| SkillWriteReq {
                name: format!("j{n}{label}"),
                description: Some("d".into()),
                body: "x".into(),
                source: "cli".into(),
                ..Default::default()
            };
            let mut cases: Vec<SkillWriteReq> = Vec::new();
            let mut r = base("body");
            r.body = format!("key {bad}");
            cases.push(r);
            let mut r = base("bearer");
            r.body = format!("Bearer {bad}");
            cases.push(r);
            let mut r = base("tools");
            r.tools = vec![bad.clone()];
            cases.push(r);
            let mut r = base("policy");
            r.policy = Some(bad.clone());
            cases.push(r);
            let mut r = base("custom");
            r.body = format!("---\nname: j{n}custom\ndescription: d\n{bad}: 1\n---\nx\n");
            cases.push(r);
            for r in cases {
                let name = r.name.clone();
                let e = s.write_skill(&r).unwrap_err();
                assert!(matches!(e, Error::Secret(_)), "{kname} {name}: {e}");
                assert!(!d.path().join("skills").join(&name).exists(), "{name}");
            }
            let e = s
                .write_memory(&WriteReq {
                    title: format!("m{n}"),
                    body: format!("k {bad}"),
                    source: "cli".into(),
                    ..Default::default()
                })
                .unwrap_err();
            assert!(matches!(e, Error::Secret(_)), "{kname} memory: {e}");
        }
    }
    // genuine placeholders are still accepted
    let mut r = SkillWriteReq {
        name: "okph".into(),
        description: Some("d".into()),
        body: "Bearer exeat-placeholder-anthropic-0001".into(),
        source: "cli".into(),
        ..Default::default()
    };
    r.tools = vec!["exeat-placeholder-a.b".into()];
    s.write_skill(&r).unwrap();
}
