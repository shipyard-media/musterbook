//! Adapters read real-shaped exports from fixtures/import and produce the right candidates.
use musterbook::import::adapters::{self, ParseOpts, Parsed};
use std::path::Path;

fn parse(adapter: &str, rel: &str) -> Parsed {
    adapters::parse(
        adapter,
        &Path::new("fixtures/import").join(rel),
        &ParseOpts::default(),
    )
    .unwrap()
}

fn titles(p: &Parsed) -> Vec<&str> {
    p.candidates.iter().map(|c| c.title.as_str()).collect()
}

#[test]
fn claude_code_project_folder_splits_claude_md_by_section_and_reads_rules() {
    let p = parse("claude-code", "claude-code/myproj");
    let t = titles(&p);
    assert!(t.contains(&"myproj/CLAUDE.md: Package manager"), "{t:?}");
    assert!(t.contains(&"myproj/CLAUDE.md: Testing"));
    assert!(t.contains(&"myproj/.claude/rules/api-style.md: API style"));
    let rule = p
        .candidates
        .iter()
        .find(|c| c.title.ends_with("API style"))
        .unwrap();
    assert!(
        rule.body
            .starts_with("_Applies to: src/api/**/*.ts, src/routes/**/*.ts_"),
        "{}",
        rule.body
    );
    assert_eq!(rule.kind, "project");
    assert!(
        rule.tags.contains(&"claude-code".to_string()) && rule.tags.contains(&"rule".to_string())
    );
    let pm = p
        .candidates
        .iter()
        .find(|c| c.title.ends_with("Package manager"))
        .unwrap();
    assert_eq!(
        pm.import_key,
        "claude-code:myproj/CLAUDE.md#package-manager"
    );
    assert!(pm.id.starts_with("c-") && pm.id.len() == 10);
    assert!(
        pm.path.starts_with("imports/claude-code/myproj/"),
        "{}",
        pm.path
    );
}

#[test]
fn claude_code_auto_memory_uses_type_and_modified() {
    let p = parse("claude-code", "claude-code/claude-home");
    // MEMORY.md is an index, never a memory
    assert!(
        p.skipped.iter().any(|s| s.origin.ends_with("MEMORY.md")),
        "{:?}",
        p.skipped
    );
    assert!(!p.candidates.iter().any(|c| c.origin.ends_with("MEMORY.md")));
    let fb = p
        .candidates
        .iter()
        .find(|c| c.title == "testing feedback")
        .unwrap();
    assert_eq!(fb.kind, "preference");
    assert_eq!(fb.updated.as_deref(), Some("2026-11-19T16:40:00-08:00"));
    assert!(fb
        .body
        .starts_with("Do not mock the database in integration tests"));
    assert!(
        fb.tags.contains(&"feedback".to_string()) && fb.tags.contains(&"auto-memory".to_string())
    );
    let role = p
        .candidates
        .iter()
        .find(|c| c.title == "user role")
        .unwrap();
    assert_eq!(role.kind, "preference");
}

#[test]
fn claude_code_accepts_a_single_file() {
    let p = parse("claude", "claude-code/myproj/CLAUDE.md");
    assert!(p.candidates.len() >= 4);
}

#[test]
fn agents_md_reads_agents_and_override_files() {
    let p = parse("codex", "agents-md/repo");
    assert_eq!(p.candidates.len(), 3, "{:?}", titles(&p));
    let ov = p
        .candidates
        .iter()
        .find(|c| c.title.contains("API service"))
        .unwrap();
    assert!(ov.tags.contains(&"override".to_string()));
    assert!(ov
        .import_key
        .starts_with("agents-md:repo/services/api/AGENTS.override.md#"));
}

#[test]
fn cursor_reads_mdc_even_when_globs_is_not_valid_yaml() {
    let p = parse("cursor", "cursor/webapp");
    assert_eq!(p.candidates.len(), 3, "{:?}", titles(&p));
    let r = p
        .candidates
        .iter()
        .find(|c| c.title.ends_with("React patterns"))
        .unwrap();
    assert!(r.body.contains("_React component conventions_"));
    assert!(r.body.contains("Applies to: **/*.tsx"), "{}", r.body);
    let g = p
        .candidates
        .iter()
        .find(|c| c.title.ends_with(": general"))
        .unwrap();
    assert!(g.body.starts_with("Always applied."));
    assert!(
        p.candidates
            .iter()
            .any(|c| c.tags.contains(&"legacy-rules".to_string())),
        ".cursorrules is read too"
    );
}

#[test]
fn mem0_export_keeps_ids_timestamps_categories_and_skips_expired() {
    let p = parse("mem0", "mem0/export.json");
    let dark = p
        .candidates
        .iter()
        .find(|c| c.title.starts_with("Prefers dark mode"))
        .unwrap();
    assert_eq!(dark.kind, "preference");
    assert_eq!(dark.created.as_deref(), Some("2026-01-15T10:30:00Z"));
    assert_eq!(dark.updated.as_deref(), Some("2026-02-01T08:00:00Z"));
    assert_eq!(dark.import_key, "mem0:7f1c2a9e-0b1d-4c55-9a1e-111111111111");
    assert!(dark.tags.contains(&"preferences".to_string()));
    let tabs = p
        .candidates
        .iter()
        .find(|c| c.title.starts_with("Prefers tabs"))
        .unwrap();
    assert_eq!(tabs.kind, "preference");
    let mgr = p
        .candidates
        .iter()
        .find(|c| c.title.starts_with("Alex's manager"))
        .unwrap();
    assert_eq!(mgr.kind, "person", "category people");
    let loc = p
        .candidates
        .iter()
        .find(|c| c.title.starts_with("Moved to"))
        .unwrap();
    assert!(
        loc.tags.contains(&"location".to_string())
            && loc.tags.contains(&"personal_details".to_string()),
        "{:?}",
        loc.tags
    );
    assert!(
        p.skipped.iter().any(|s| s.reason.starts_with("expired")),
        "{:?}",
        p.skipped
    );
    assert!(p.skipped.iter().any(|s| s.reason.contains("no memory")));
}

#[test]
fn json_lines_with_epoch_timestamps_and_a_bad_line() {
    let p = parse("jsonl", "mem0/notes.jsonl");
    assert_eq!(p.candidates.len(), 2);
    assert_eq!(
        p.candidates[0].created.as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
    assert_eq!(p.skipped.len(), 1);
}

#[test]
fn mem0_rejects_a_folder_and_a_schema_shaped_export() {
    assert!(adapters::parse(
        "mem0",
        Path::new("fixtures/import/mem0"),
        &ParseOpts::default()
    )
    .is_err());
    let d = tempfile::tempdir().unwrap();
    let f = d.path().join("shaped.json");
    std::fs::write(&f, r#"{"full_name":"Dev","current_role":"engineer"}"#).unwrap();
    let e = adapters::parse("mem0", &f, &ParseOpts::default())
        .unwrap_err()
        .to_string();
    assert!(e.contains("no results/memories array"), "{e}");
}

#[test]
fn basic_memory_and_obsidian_folders_one_note_per_file() {
    let p = parse("basic-memory", "markdown/basic-memory");
    let c = p
        .candidates
        .iter()
        .find(|c| c.title == "Coffee Brewing Methods")
        .unwrap();
    assert_eq!(
        c.import_key, "markdown:coffee-brewing-methods",
        "permalink is the key"
    );
    assert_eq!(c.created.as_deref(), Some("2026-08-01T14:30:00Z"));
    assert_eq!(c.updated.as_deref(), Some("2026-08-03T09:00:00Z"));
    assert!(
        c.body
            .contains("- [method] Pour over provides more flavor clarity"),
        "observations stay verbatim"
    );
    assert!(c.body.contains("[[Coffee Bean Origins]]"));
    assert_eq!(c.tags, ["coffee", "brewing"]);
    let pg = p
        .candidates
        .iter()
        .find(|c| c.title == "Paul Graham")
        .unwrap();
    assert_eq!(pg.kind, "person", "type: Person");

    let v = parse("obsidian", "markdown/vault");
    assert_eq!(v.candidates.len(), 2, "{:?}", titles(&v));
    assert!(
        !v.candidates.iter().any(|c| c.body.contains("theme")),
        ".obsidian is skipped"
    );
    let n = v
        .candidates
        .iter()
        .find(|c| c.title == "project musterbook")
        .unwrap();
    assert_eq!(n.created.as_deref(), Some("2026-12-01T00:00:00Z"));
    assert!(n.tags.contains(&"memory-store".to_string()));
    assert!(
        v.candidates.iter().any(|c| c.title == "2026-12-10"),
        "date-like names are kept as written"
    );
}

#[test]
fn pasted_memory_text_splits_into_bullets_or_sections() {
    let p = parse("markdown", "markdown/pasted/chatgpt-memories.md");
    assert_eq!(p.candidates.len(), 4, "{:?}", titles(&p));
    assert_eq!(
        p.candidates[1].body,
        "Prefers concise answers with no filler"
    );
    let q = parse("markdown", "markdown/pasted/claude-memory.md");
    assert_eq!(titles(&q), ["Work", "Preferences"]);
    let whole = adapters::parse(
        "markdown",
        Path::new("fixtures/import/markdown/pasted/chatgpt-memories.md"),
        &ParseOpts {
            split: Some("file".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(whole.candidates.len(), 1);
    assert!(adapters::parse(
        "markdown",
        Path::new("fixtures/import/markdown/pasted/chatgpt-memories.md"),
        &ParseOpts {
            split: Some("nope".into()),
            ..Default::default()
        }
    )
    .is_err());
}

#[test]
fn unknown_adapter_and_missing_path_are_errors() {
    assert!(
        adapters::parse("evernote", Path::new("."), &ParseOpts::default())
            .unwrap_err()
            .to_string()
            .contains("claude-code")
    );
    assert!(adapters::parse(
        "mem0",
        Path::new("fixtures/import/nope.json"),
        &ParseOpts::default()
    )
    .is_err());
}

#[test]
fn timestamps_normalise_to_rfc3339_with_offset() {
    use musterbook::import::adapters::norm_ts;
    assert_eq!(
        norm_ts("2026-01-15T10:30:00Z").unwrap(),
        "2026-01-15T10:30:00Z"
    );
    assert_eq!(
        norm_ts("2026-01-15 10:30:00").unwrap(),
        "2026-01-15T10:30:00Z"
    );
    assert_eq!(norm_ts("2026-01-15").unwrap(), "2026-01-15T00:00:00Z");
    assert_eq!(
        norm_ts("2026-01-15T10:30:00-08:00").unwrap(),
        "2026-01-15T10:30:00-08:00"
    );
    assert_eq!(norm_ts("1767225600").unwrap(), "2026-01-01T00:00:00Z");
    assert!(norm_ts("last tuesday").is_none());
}
