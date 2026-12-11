//! Preview, classify, stage and apply against a real store folder.
use musterbook::import::adapters::ParseOpts;
use musterbook::import::classify::Class;
use musterbook::import::{self, ApplyOpts, Resolve};
use musterbook::paths::Env;
use musterbook::store::{Store, WriteReq};
use std::path::{Path, PathBuf};

fn store() -> (tempfile::TempDir, Store) {
    let d = tempfile::tempdir().unwrap();
    let s = Store::open_with_env(d.path().join("Musterbook"), &Env::default())
        .with_cache_base(d.path().join("cache"));
    s.init().unwrap();
    (d, s)
}

fn fx(rel: &str) -> PathBuf {
    Path::new("fixtures/import").join(rel)
}

fn mem(s: &Store, title: &str, body: &str, path: &str) -> String {
    s.write_memory(&WriteReq {
        title: title.into(),
        body: body.into(),
        source: "user".into(),
        path: Some(path.into()),
        tags: vec!["mine".into()],
        ..Default::default()
    })
    .unwrap()
    .path
}

fn class_of<'a>(p: &'a import::Plan, title_part: &str) -> &'a musterbook::import::Item {
    p.items
        .iter()
        .find(|i| i.title.contains(title_part))
        .unwrap_or_else(|| {
            panic!(
                "no item {title_part}: {:?}",
                p.items.iter().map(|i| &i.title).collect::<Vec<_>>()
            )
        })
}

fn all_files(root: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    fn go(d: &Path, v: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                go(&p, v)
            } else {
                v.push(p)
            }
        }
    }
    go(root, &mut v);
    v
}

#[test]
fn preview_classifies_new_duplicate_near_conflict_and_refused() {
    let (_d, s) = store();
    // exact duplicate, with different case and punctuation
    mem(
        &s,
        "Dark mode",
        "prefers DARK mode in every editor, and terminal!",
        "pref/dark.md",
    );
    // near duplicate: the old text plus a little more
    mem(
        &s,
        "Location",
        "Moved to Portland from Seattle in 2024 and likes the area a lot",
        "facts/location.md",
    );
    // conflict: same imported title, different body
    mem(
        &s,
        "Prefers tabs over spaces in every editor",
        "Alex prefers spaces over tabs in all files",
        "prefs/indent.md",
    );
    let before = all_files(&s.root).len();

    let plan = import::preview(&s, "mem0", &fx("mem0/export.json"), &ParseOpts::default()).unwrap();
    assert_eq!(class_of(&plan, "dark mode").class, Class::Duplicate);
    let near = class_of(&plan, "Moved to");
    assert_eq!(near.class, Class::NearDuplicate, "{:?}", near.matched);
    assert!(
        near.matched.as_ref().unwrap().reason.contains("contained"),
        "{:?}",
        near.matched
    );
    let diff = near.diff.as_ref().unwrap();
    assert!(
        diff.contains("--- memory/facts/location.md (store)")
            && diff.contains("+++ import export.json:"),
        "{diff}"
    );
    assert!(
        diff.contains("~ ") && diff.contains("[-"),
        "word diff shown: {diff}"
    );
    let conflict = class_of(&plan, "tabs");
    assert_eq!(conflict.class, Class::Conflict);
    assert_eq!(
        conflict.matched.as_ref().unwrap().path,
        "memory/prefs/indent.md"
    );
    let refused = plan
        .items
        .iter()
        .find(|i| i.class == Class::Refused)
        .unwrap();
    assert!(refused.candidate.is_none());
    assert_eq!(plan.skipped.len(), 2, "expired + no text");

    // preview writes nothing to the content folder
    assert_eq!(all_files(&s.root).len(), before);
    // the plan is staged in the cache dir, outside the content folder
    let staged = import::stage_dir(&s);
    assert!(staged.starts_with(s.cache_dir()) && !staged.starts_with(&s.root));
    assert!(staged.join(format!("{}.json", plan.id)).is_file());

    // the secret never reaches the staged plan
    let raw = std::fs::read_to_string(staged.join(format!("{}.json", plan.id))).unwrap();
    assert!(
        !raw.contains("Zk93mQpX71vLs0TnB4yWc8Rd") && !raw.contains("staging token"),
        "plan must not hold refused text"
    );
    let text = import::render_text(&plan, false);
    assert!(
        !text.contains("Zk93m")
            && text.contains("REFUSED")
            && text.contains("DUPLICATE")
            && text.contains("NEAR-DUP")
            && text.contains("CONFLICT"),
        "{text}"
    );
}

#[test]
fn op_references_are_allowed_but_real_keys_refused() {
    let (_d, s) = store();
    let plan = import::preview(
        &s,
        "claude-code",
        &fx("claude-code/myproj"),
        &ParseOpts::default(),
    )
    .unwrap();
    let env = plan
        .items
        .iter()
        .find(|i| i.origin.ends_with("#Local env"))
        .unwrap();
    assert_eq!(env.class, Class::Refused);
    assert_eq!(env.findings[0].kind, "openai-style-key");
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("m.md");
    std::fs::write(&f, "- The prod database password lives at op://Infra/prod-db/password\n- Second note here is fine\n").unwrap();
    let p = import::preview(&s, "markdown", &f, &ParseOpts::default()).unwrap();
    assert!(
        p.items.iter().all(|i| i.class == Class::New),
        "{:?}",
        p.items.iter().map(|i| i.class).collect::<Vec<_>>()
    );
}

#[test]
fn apply_writes_only_new_with_source_timestamps_and_valid_front_matter() {
    let (_d, s) = store();
    mem(
        &s,
        "Dark mode",
        "Prefers dark mode in every editor and terminal",
        "pref/dark.md",
    );
    let plan = import::preview(&s, "mem0", &fx("mem0/export.json"), &ParseOpts::default()).unwrap();
    let rep = import::apply(&s, Some(&plan.id), &ApplyOpts::default()).unwrap();
    assert_eq!(rep.written.len(), 3, "{rep:?}"); // moved + tabs + manager; dark is a duplicate, key is refused
    assert!(rep.failed.is_empty());

    let w = rep
        .written
        .iter()
        .find(|w| w.path.contains("moved-to"))
        .unwrap();
    let d = s.read_rel(&w.path).unwrap();
    let fm = d.front_matter.unwrap();
    assert_eq!(fm["source"], "import:mem0");
    assert_eq!(
        fm["created"], "2026-01-16T09:00:00Z",
        "original timestamp kept"
    );
    assert_eq!(fm["updated"], "2026-01-16T09:00:00Z");
    assert_eq!(
        fm["imported_from"],
        "mem0:7f1c2a9e-0b1d-4c55-9a1e-222222222222"
    );
    assert_eq!(fm["kind"], "fact");
    assert!(fm["id"].as_str().unwrap().starts_with("mem_"));
    assert!(fm["tags"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t == "imported"));
    assert_eq!(d.body.trim(), "Moved to Portland from Seattle in 2024");

    // doctor accepts everything that was written
    let f = musterbook::doctor::run(&s, false).unwrap();
    assert!(!f.iter().any(|x| x.severity == "error"), "{f:?}");
    // searchable straight away
    let hits = s.search("Portland", &Default::default()).unwrap();
    assert!(hits.iter().any(|h| h.path == w.path));
    // the refused text is nowhere in the store
    for p in all_files(&s.root) {
        assert!(
            !std::fs::read_to_string(&p).unwrap().contains("Zk93mQpX71"),
            "{p:?}"
        );
    }
    // applying again does nothing
    let again = import::apply(&s, Some(&plan.id), &ApplyOpts::default()).unwrap();
    assert!(
        again.written.is_empty()
            && again
                .skipped
                .iter()
                .all(|(_, why)| why.contains("already applied")),
        "{again:?}"
    );
    // and a fresh preview now sees only duplicates
    let p2 = import::preview(&s, "mem0", &fx("mem0/export.json"), &ParseOpts::default()).unwrap();
    assert_eq!(p2.count(Class::New), 0);
    assert_eq!(p2.count(Class::Duplicate), 4);
}

#[test]
fn conflict_is_not_applied_by_default_and_new_file_keeps_the_original() {
    let (_d, s) = store();
    let orig = mem(
        &s,
        "Prefers tabs over spaces in every editor",
        "Alex prefers spaces over tabs in all files",
        "prefs/indent.md",
    );
    let before = std::fs::read(s.abs(&orig)).unwrap();
    let plan = import::preview(&s, "mem0", &fx("mem0/export.json"), &ParseOpts::default()).unwrap();
    let id = class_of(&plan, "tabs").id.clone();
    let r = import::apply(&s, Some(&plan.id), &ApplyOpts::default()).unwrap();
    assert!(
        !r.written.iter().any(|w| w.item == id),
        "conflicts need --only"
    );
    assert_eq!(std::fs::read(s.abs(&orig)).unwrap(), before);

    let r = import::apply(
        &s,
        Some(&plan.id),
        &ApplyOpts {
            only: Some(vec![id.clone()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.written.len(), 1);
    assert_eq!(r.written[0].mode, "new-file");
    assert_ne!(r.written[0].path, orig);
    assert_eq!(
        std::fs::read(s.abs(&orig)).unwrap(),
        before,
        "existing note untouched"
    );
}

#[test]
fn replace_updates_the_matched_note_and_keeps_its_identity() {
    let (_d, s) = store();
    let orig = mem(
        &s,
        "Prefers tabs over spaces in every editor",
        "Alex prefers spaces over tabs in all files",
        "prefs/indent.md",
    );
    let old = s.read_rel(&orig).unwrap();
    let old_fm = old.front_matter.clone().unwrap();
    let plan = import::preview(&s, "mem0", &fx("mem0/export.json"), &ParseOpts::default()).unwrap();
    let id = class_of(&plan, "tabs").id.clone();
    let r = import::apply(
        &s,
        Some(&plan.id),
        &ApplyOpts {
            only: Some(vec![id[..6].to_string()]),
            resolve: Some(Resolve::Replace),
            dry_run: false,
        },
    )
    .unwrap();
    assert_eq!(r.written[0].mode, "replace", "{r:?}");
    let d = s.read_rel(&orig).unwrap();
    let fm = d.front_matter.unwrap();
    assert_eq!(d.body.trim(), "Prefers tabs over spaces in every editor");
    assert_eq!(fm["id"], old_fm["id"]);
    assert_eq!(fm["created"], old_fm["created"]);
    assert_eq!(fm["source"], "user", "original author stays");
    assert_eq!(fm["last_source"], "import:mem0");
    assert_eq!(fm["updated"], "2026-02-02T12:00:00Z");
    assert!(
        fm["tags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "preferences")
            && fm["tags"].as_array().unwrap().iter().any(|t| t == "mine")
    );
    assert_eq!(
        fm["imported_from"],
        "mem0:7f1c2a9e-0b1d-4c55-9a1e-333333333333"
    );
}

#[test]
fn replace_refuses_when_the_file_changed_after_the_preview() {
    let (_d, s) = store();
    let orig = mem(
        &s,
        "Prefers tabs over spaces in every editor",
        "Alex prefers spaces over tabs in all files",
        "prefs/indent.md",
    );
    let plan = import::preview(&s, "mem0", &fx("mem0/export.json"), &ParseOpts::default()).unwrap();
    let id = class_of(&plan, "tabs").id.clone();
    // a person edits the note in Hashmark between preview and apply
    let mut t = std::fs::read_to_string(s.abs(&orig)).unwrap();
    t.push_str("\nEdited by hand.\n");
    std::fs::write(s.abs(&orig), &t).unwrap();
    let r = import::apply(
        &s,
        Some(&plan.id),
        &ApplyOpts {
            only: Some(vec![id]),
            resolve: Some(Resolve::Replace),
            dry_run: false,
        },
    )
    .unwrap();
    assert!(r.written.is_empty());
    assert!(r.failed[0].1.contains("changed since it was read"), "{r:?}");
    assert_eq!(
        std::fs::read_to_string(s.abs(&orig)).unwrap(),
        t,
        "the hand edit survives"
    );
}

#[test]
fn refused_and_duplicate_items_cannot_be_forced() {
    let (_d, s) = store();
    mem(
        &s,
        "Dark",
        "Prefers dark mode in every editor and terminal",
        "dark.md",
    );
    let plan = import::preview(&s, "mem0", &fx("mem0/export.json"), &ParseOpts::default()).unwrap();
    let ids: Vec<String> = plan
        .items
        .iter()
        .filter(|i| matches!(i.class, Class::Refused | Class::Duplicate))
        .map(|i| i.id.clone())
        .collect();
    assert_eq!(ids.len(), 2);
    let r = import::apply(
        &s,
        Some(&plan.id),
        &ApplyOpts {
            only: Some(ids),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(r.written.is_empty() && r.skipped.len() == 2, "{r:?}");
}

#[test]
fn duplicates_inside_one_import_are_caught() {
    let (_d, s) = store();
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("m.jsonl");
    std::fs::write(&f, "{\"id\":\"a\",\"memory\":\"Uses Cloudflare for DNS and CDN\"}\n{\"id\":\"b\",\"memory\":\"uses cloudflare for DNS and CDN.\"}\n").unwrap();
    let plan = import::preview(&s, "json", &f, &ParseOpts::default()).unwrap();
    assert_eq!(plan.count(Class::New), 1);
    assert_eq!(plan.count(Class::Duplicate), 1);
    assert!(plan.items[1].matched.as_ref().unwrap().in_batch);
}

#[test]
fn colliding_paths_get_a_suffix_and_never_overwrite() {
    let (_d, s) = store();
    let plan = import::preview(
        &s,
        "markdown",
        &fx("markdown/pasted/claude-memory.md"),
        &ParseOpts::default(),
    )
    .unwrap();
    let target = plan.items[0].target.clone().unwrap();
    // a file appears at the planned path after the preview
    let under = target.strip_prefix("memory/").unwrap();
    std::fs::create_dir_all(s.abs(&target).parent().unwrap()).unwrap();
    std::fs::write(
        s.abs(&target),
        "---\ntitle: Something else entirely\n---\nmine\n",
    )
    .unwrap();
    let r = import::apply(&s, Some(&plan.id), &ApplyOpts::default()).unwrap();
    assert_eq!(r.written.len(), 2, "{r:?}");
    assert!(std::fs::read_to_string(s.abs(&target))
        .unwrap()
        .ends_with("mine\n"));
    assert!(
        r.written[0].path.ends_with("-2.md")
            && r.written[0]
                .path
                .starts_with(&format!("memory/{}", &under[..under.len() - 3])),
        "{:?}",
        r.written
    );
}

#[test]
fn dry_run_apply_writes_nothing() {
    let (_d, s) = store();
    let plan = import::preview(
        &s,
        "agents-md",
        &fx("agents-md/repo"),
        &ParseOpts::default(),
    )
    .unwrap();
    let n = all_files(&s.root).len();
    let r = import::apply(
        &s,
        Some(&plan.id),
        &ApplyOpts {
            dry_run: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.written.len(), 3);
    assert_eq!(all_files(&s.root).len(), n);
    // unknown or ambiguous ids are errors
    assert!(import::apply(
        &s,
        Some(&plan.id),
        &ApplyOpts {
            only: Some(vec!["c-zzzzzzzz".into()]),
            ..Default::default()
        }
    )
    .is_err());
    assert!(import::apply(&s, Some("imp_nope"), &ApplyOpts::default()).is_err());
}

#[test]
fn imported_files_survive_a_reindex_and_a_cache_wipe() {
    let (_d, s) = store();
    let plan = import::preview(&s, "cursor", &fx("cursor/webapp"), &ParseOpts::default()).unwrap();
    import::apply(&s, Some(&plan.id), &ApplyOpts::default()).unwrap();
    s.clear_cache().unwrap();
    let r = s.reindex().unwrap();
    assert!(r.indexed >= 3);
    assert!(!s
        .search("PascalCase", &Default::default())
        .unwrap()
        .is_empty());
    assert_eq!(
        import::list_plans(&s).len(),
        0,
        "staged plans live in the cache and are disposable"
    );
}

#[test]
fn clean_removes_staged_plans() {
    let (_d, s) = store();
    import::preview(
        &s,
        "markdown",
        &fx("markdown/pasted/claude-memory.md"),
        &ParseOpts::default(),
    )
    .unwrap();
    import::preview(
        &s,
        "markdown",
        &fx("markdown/pasted/chatgpt-memories.md"),
        &ParseOpts::default(),
    )
    .unwrap();
    assert_eq!(import::list_plans(&s).len(), 2);
    assert_eq!(import::clean_plans(&s).unwrap(), 2);
    assert!(import::load_plan(&s, None).is_err());
}
