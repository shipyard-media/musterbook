//! Root, cache and extra-root resolution, and "delete the cache, rebuild, same results".
mod common;
use common::*;
use musterbook::doctor;
use musterbook::index::SearchOpts;
use musterbook::paths::{self, Env};
use musterbook::store::Store;
use std::fs;
use std::path::{Path, PathBuf};

fn env() -> Env {
    Env {
        home: Some(PathBuf::from("/Users/alex")),
        platform_cache: Some(PathBuf::from("/Users/alex/Library/Caches")),
        ..Default::default()
    }
}

#[test]
fn root_defaults_to_home_musterbook_and_flags_win_over_env() {
    let e = env();
    assert_eq!(
        paths::resolve_root(None, &e),
        PathBuf::from("/Users/alex/Musterbook")
    );
    let e2 = Env {
        musterbook_home: Some(PathBuf::from("/srv/notes")),
        ..env()
    };
    assert_eq!(paths::resolve_root(None, &e2), PathBuf::from("/srv/notes"));
    assert_eq!(
        paths::resolve_root(Some(Path::new("/tmp/flag")), &e2),
        PathBuf::from("/tmp/flag")
    );
    // ~ is expanded
    let e3 = Env {
        musterbook_home: Some(PathBuf::from("~/Notes")),
        ..env()
    };
    assert_eq!(
        paths::resolve_root(None, &e3),
        PathBuf::from("/Users/alex/Notes")
    );
    // an empty variable counts as unset
    let e4 = Env {
        musterbook_home: None,
        ..env()
    };
    assert_eq!(
        paths::resolve_root(None, &e4),
        PathBuf::from("/Users/alex/Musterbook")
    );
}

#[test]
fn cache_defaults_to_platform_cache_and_is_keyed_by_root() {
    let e = env();
    assert_eq!(
        paths::cache_base(&e),
        PathBuf::from("/Users/alex/Library/Caches/Musterbook")
    );
    let e2 = Env {
        musterbook_cache: Some(PathBuf::from("/var/cache/alm")),
        ..env()
    };
    assert_eq!(paths::cache_base(&e2), PathBuf::from("/var/cache/alm"));
    let base = paths::cache_base(&e);
    let a = paths::root_cache_dir(&base, Path::new("/Users/alex/Musterbook"));
    let b = paths::root_cache_dir(&base, Path::new("/Users/alex/Other"));
    assert_ne!(a, b, "different roots get different caches");
    assert_eq!(
        a,
        paths::root_cache_dir(&base, Path::new("/Users/alex/x/../Musterbook/")),
        "same root, same cache"
    );
    assert_eq!(a.parent().unwrap(), base);
    assert_eq!(a.file_name().unwrap().len(), 16);

    // the real platform default follows the OS convention
    let p = paths::cache_base(&Env {
        home: Some(PathBuf::from("/Users/alex")),
        platform_cache: dirs::cache_dir(),
        ..Default::default()
    });
    if cfg!(target_os = "macos") {
        assert!(p.ends_with("Library/Caches/Musterbook"), "{p:?}");
    } else if let Some(c) = dirs::cache_dir() {
        assert_eq!(p, c.join("Musterbook"));
    }
}

#[test]
fn cli_uses_musterbook_home_and_musterbook_cache_and_ignores_old_variables() {
    let d = tempfile::tempdir().unwrap();
    let home = d.path().join("home-root");
    let cache = d.path().join("cache");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_musterbook"))
        .arg("paths")
        .arg("--json")
        .env("HOME", d.path())
        .env("MUSTERBOOK_HOME", &home)
        .env("MUSTERBOOK_CACHE", &cache)
        .env("ALMANAC_HOME", d.path().join("old-home"))
        .env("ALMANAC_CACHE", d.path().join("old-cache"))
        .env("SHIPYARD_HOME", d.path().join("old"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["root"].as_str().unwrap(), home.to_str().unwrap());
    assert!(
        Path::new(v["cache"].as_str().unwrap()).starts_with(&cache),
        "{v}"
    );

    // --root beats MUSTERBOOK_HOME
    let flag = d.path().join("flag-root");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_musterbook"))
        .arg("--root")
        .arg(&flag)
        .args(["paths", "--json"])
        .env("HOME", d.path())
        .env("MUSTERBOOK_HOME", &home)
        .env("MUSTERBOOK_CACHE", &cache)
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["root"].as_str().unwrap(), flag.to_str().unwrap());

    // default root is ~/Musterbook, default cache under the platform cache dir
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_musterbook"))
        .args(["paths", "--json"])
        .env("HOME", d.path())
        .env_remove("MUSTERBOOK_HOME")
        .env_remove("MUSTERBOOK_CACHE")
        .env("ALMANAC_HOME", d.path().join("old-home"))
        .env("ALMANAC_CACHE", d.path().join("old-cache"))
        .env("SHIPYARD_HOME", d.path().join("old"))
        .env("XDG_CACHE_HOME", d.path().join("xdg"))
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        v["root"].as_str().unwrap(),
        d.path().join("Musterbook").to_str().unwrap()
    );
    let cache_path = Path::new(v["cache"].as_str().unwrap());
    assert!(
        !cache_path.starts_with(d.path().join("old-cache")),
        "ALMANAC_CACHE must be ignored: {v}"
    );
    // macOS uses ~/Library/Caches and does not read XDG_CACHE_HOME. Linux does.
    let cache_base = if cfg!(target_os = "macos") {
        d.path().join("Library/Caches/Musterbook")
    } else {
        d.path().join("xdg/Musterbook")
    };
    assert!(cache_path.starts_with(&cache_base), "{v}");
    assert!(
        !d.path().join("Musterbook").exists(),
        "paths does not create anything"
    );
}

fn all_hits(s: &Store, q: &str) -> Vec<(String, String, String)> {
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
    .map(|h| (h.path, h.title, h.snippet))
    .collect()
}

#[test]
fn extra_roots_index_plans_read_only_from_config_file_and_env() {
    let (d, s) = store();
    mem(&s, "Billing note", "half-cent rounding in billing");
    // no extra root: a plans/ folder inside the root is not built in and is not indexed
    fs::create_dir_all(s.root.join("plans")).unwrap();
    fs::write(
        s.root.join("plans/inside.md"),
        "# Inside\n\nbilling plan inside the root\n",
    )
    .unwrap();
    assert!(all_hits(&s, "billing")
        .iter()
        .all(|h| !h.0.starts_with("plans/")));

    // extra-root fixture, configured through .musterbook.toml
    let plans = d.path().join("Planloop").join("plans");
    copy_tree(Path::new("fixtures/extra-roots/plans"), &plans);
    let s2 = with_extra_plans(&d, &s.root, &plans);
    assert_eq!(s2.extra.len(), 1);
    let h = all_hits(&s2, "billing");
    assert!(
        h.iter().any(|x| x.0 == "plans/2026-12-11-fix-billing.md"),
        "{h:?}"
    );
    assert!(
        h.iter().all(|x| x.0 != "plans/inside.md"),
        "root plans/ stays ignored: {h:?}"
    );
    let doc = s2.read("plan_01JF8R", &["memory"]).unwrap();
    assert_eq!(doc.path, "plans/2026-12-11-fix-billing.md");
    assert!(s2
        .read("plans/2026-12-11-musterbook-fixtures.md", &["plans"])
        .is_ok());
    // read-only: nothing writes into the extra root
    assert!(s2
        .append_memory("plans/2026-12-11-fix-billing.md", "x", "cli", None, None)
        .is_err());
    let before = fs::read_dir(&plans).unwrap().count();
    s2.reindex().unwrap();
    assert_eq!(fs::read_dir(&plans).unwrap().count(), before);
    let f = doctor::run(&s2, false).unwrap();
    assert!(f.iter().all(|x| x.severity != "error"), "{f:#?}");

    // MUSTERBOOK_EXTRA_ROOTS adds plan folders too (env passed explicitly, not via the process)
    let env = Env {
        extra_roots: Some(plans.to_str().unwrap().into()),
        ..Env::default()
    };
    let s3 = Store::open_with_env(&s.root, &env).with_cache_base(d.path().join("cache"));
    assert_eq!(
        s3.extra.len(),
        1,
        "config + env pointing at the same folder are de-duplicated"
    );
    fs::remove_file(s.root.join(".musterbook.toml")).unwrap();
    let s4 = Store::open_with_env(&s.root, &env).with_cache_base(d.path().join("cache"));
    assert!(all_hits(&s4, "billing")
        .iter()
        .any(|x| x.0 == "plans/2026-12-11-fix-billing.md"));

    // a missing extra root is a doctor warning, not an error
    let s5 = with_extra_plans(&d, &s.root, &d.path().join("does-not-exist"));
    let f = doctor::run(&s5, false).unwrap();
    assert!(
        f.iter()
            .any(|x| x.code == "extra-root-missing" && x.severity == "warn"),
        "{f:?}"
    );
    // a broken config is a doctor error
    fs::write(s.root.join(".musterbook.toml"), "[[extra_roots]\n").unwrap();
    let s6 = Store::open(&s.root).with_cache_base(d.path().join("cache"));
    assert!(doctor::run(&s6, false)
        .unwrap()
        .iter()
        .any(|x| x.code == "config" && x.severity == "error"));
}

#[test]
fn two_extra_plan_roots_get_distinct_prefixes() {
    let (d, s) = store();
    let a = d.path().join("a-plans");
    let b = d.path().join("b-plans");
    fs::create_dir_all(&a).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("one.md"), "# One\n\nquokka plan\n").unwrap();
    fs::write(b.join("one.md"), "# Two\n\nquokka plan\n").unwrap();
    fs::write(
        s.root.join(".musterbook.toml"),
        format!(
            "[[extra_roots]]\npath = {:?}\n\n[[extra_roots]]\npath = {:?}\n",
            a.to_str().unwrap(),
            b.to_str().unwrap()
        ),
    )
    .unwrap();
    let s = Store::open(&s.root).with_cache_base(d.path().join("cache"));
    let mut paths: Vec<String> = all_hits(&s, "quokka").into_iter().map(|h| h.0).collect();
    paths.sort();
    assert_eq!(paths, ["plans/a-plans/one.md", "plans/b-plans/one.md"]);
    assert_eq!(
        fs::read_to_string(s.abs("plans/b-plans/one.md"))
            .unwrap()
            .lines()
            .next()
            .unwrap(),
        "# Two"
    );
}

#[test]
fn delete_cache_rebuild_same_results_and_content_untouched() {
    let (d, s) = store();
    copy_tree(Path::new("fixtures/valid"), &s.root);
    let plans = d.path().join("plans");
    copy_tree(Path::new("fixtures/extra-roots/plans"), &plans);
    let s = with_extra_plans(&d, &s.root, &plans);
    let queries = [
        "front matter",
        "release notes",
        "billing",
        "musterbook",
        "weekly",
        "index",
        "reviewer",
        "cache",
    ];
    let before: Vec<_> = queries.iter().map(|q| all_hits(&s, q)).collect();
    assert!(
        before.iter().filter(|h| !h.is_empty()).count() >= 6,
        "{before:?}"
    );
    assert!(
        before.iter().flatten().any(|h| h.0.starts_with("plans/")),
        "plans from the extra root are indexed"
    );
    let docs_before = s.index().unwrap().doc_paths().unwrap();
    let snapshot = |dir: &Path| -> Vec<(PathBuf, Vec<u8>)> {
        let mut v = vec![];
        fn walk(p: &Path, v: &mut Vec<(PathBuf, Vec<u8>)>) {
            for e in fs::read_dir(p).unwrap().flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), v)
                } else {
                    v.push((e.path(), fs::read(e.path()).unwrap()));
                }
            }
        }
        walk(dir, &mut v);
        v.sort();
        v
    };
    let files_before = (snapshot(&s.root), snapshot(&plans));

    // delete the entire cache directory (index, WAL, lock, marker)
    fs::remove_dir_all(s.cache_dir()).unwrap();
    assert!(!s.cache_dir().exists());
    let after: Vec<_> = queries.iter().map(|q| all_hits(&s, q)).collect();
    assert_eq!(before, after);
    assert_eq!(docs_before, s.index().unwrap().doc_paths().unwrap());
    assert_eq!(
        files_before,
        (snapshot(&s.root), snapshot(&plans)),
        "no content changed"
    );
    // the content folder holds only Markdown-side files: no index, lock or temp files
    let names: Vec<_> = fs::read_dir(&s.root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        names.iter().all(|n| !n.contains("sqlite") && n != ".run"),
        "{names:?}"
    );
    assert!(s.leftover_temps().is_empty());
}

#[test]
fn writes_leave_no_temp_files_and_temps_are_hidden_siblings() {
    let (_d, s) = store();
    let r = mem(&s, "Temp check", "body");
    s.append_memory(&r.path, "more", "cli", None, None).unwrap();
    // a refused write (exists) also cleans up
    assert!(s
        .write_memory(&musterbook::store::WriteReq {
            title: "Temp check".into(),
            body: "x".into(),
            source: "cli".into(),
            ..Default::default()
        })
        .is_err());
    let names: Vec<_> = fs::read_dir(s.root.join("memory"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(names, [r.path.trim_start_matches("memory/").to_string()]);
    assert!(musterbook::atomic::is_tmp_name(
        ".temp-check.md.musterbook-1-2-3.tmp"
    ));
    assert!(!musterbook::atomic::is_tmp_name("temp-check.md"));
    // a stale leftover is reported and removed by doctor --fix
    let stale = s.root.join("memory/.temp-check.md.musterbook-9-9-9.tmp");
    fs::write(&stale, "partial").unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    fs::File::options()
        .write(true)
        .open(&stale)
        .unwrap()
        .set_modified(old)
        .unwrap();
    assert_eq!(hits_count(&s, "partial"), 0, "hidden temps are not indexed");
    let f = doctor::run(&s, false).unwrap();
    assert!(f.iter().any(|x| x.code == "tmp-leftover"), "{f:?}");
    doctor::run(&s, true).unwrap();
    assert!(!stale.exists());
}

fn hits_count(s: &Store, q: &str) -> usize {
    s.search(q, &SearchOpts::default()).unwrap().len()
}
