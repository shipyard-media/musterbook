use musterbook::doc;
use musterbook::redact;
use musterbook::schema::{self, DocType};
use std::fs;
use std::path::Path;

fn fm_of(path: &Path) -> Result<serde_json::Value, String> {
    let text = fs::read_to_string(path).unwrap();
    let p = doc::parse(&text);
    if let Some(e) = p.error {
        return Err(e);
    }
    p.fm.ok_or_else(|| "no front matter".to_string())
}

/// Valid fixtures are laid out like a Musterbook root: the top folder says what a file is.
/// Plan fixtures live separately in fixtures/extra-roots/plans (an extra read-only root).
fn ty_of_path(rel: &str) -> DocType {
    match rel.split('/').next().unwrap() {
        "memory" => DocType::Memory,
        "skills" => DocType::Skill,
        "routines" => DocType::Routine,
        _ => DocType::Plan,
    }
}

fn ty_of(name: &str) -> DocType {
    if name.starts_with("memory") {
        DocType::Memory
    } else if name == "SKILL.md" || name.starts_with("skill") {
        DocType::Skill
    } else if name.starts_with("routine") {
        DocType::Routine
    } else {
        DocType::Plan
    }
}

#[test]
fn valid_fixtures_validate() {
    let mut n = 0;
    for e in walk("fixtures/valid") {
        if e.to_str().unwrap().contains("/resources/") || e.to_str().unwrap().contains("/scripts/")
        {
            continue;
        } // skill resources, not documents
        let rel = e
            .strip_prefix("fixtures/valid")
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        let fm = fm_of(&e).unwrap_or_else(|er| panic!("{e:?}: {er}"));
        let errs = schema::validate(ty_of_path(&rel), &fm);
        assert!(errs.is_empty(), "{e:?}: {errs:?}");
        n += 1;
    }
    assert!(n >= 5);
}

#[test]
fn invalid_fixtures_are_rejected() {
    let mut n = 0;
    for e in walk("fixtures/invalid") {
        let name = e.file_name().unwrap().to_str().unwrap().to_string();
        let fm = fm_of(&e).unwrap();
        let errs = schema::validate(ty_of(&name), &fm);
        assert!(!errs.is_empty(), "{e:?} should be invalid");
        n += 1;
    }
    assert!(n >= 5);
}

#[test]
fn future_schema_is_reported_not_validated() {
    let fm = fm_of(Path::new("fixtures/invalid/memory-future-schema.md")).unwrap();
    let errs = schema::validate(DocType::Memory, &fm);
    assert!(errs[0].contains("newer than this reader"), "{errs:?}");
}

/// Where Planloop keeps its schemas on this box, and the files we copy verbatim.
/// To follow a Planloop rename: re-copy the files into schemas/contract/, update this list,
/// and update `$ref`s to Planloop's common schema in our own schemas if its `$id` changed.
const PLANLOOP_SCHEMAS: &str = "/workspace/planloop/contract/schemas";
const PLANLOOP_COPIES: [&str; 2] = ["common.schema.json", "plan.schema.json"];

/// The copied Planloop schemas must stay byte-identical to the originals (when Planloop's repo is on this box).
#[test]
fn copied_planloop_schemas_match_originals() {
    let base = Path::new(PLANLOOP_SCHEMAS);
    if !base.exists() {
        eprintln!("planloop repo not present, skipping");
        return;
    }
    for f in PLANLOOP_COPIES {
        let src = base.join(f);
        assert!(
            src.exists(),
            "{f} is missing from {PLANLOOP_SCHEMAS}; did Planloop rename it?"
        );
        let a = fs::read_to_string(&src).unwrap();
        let b = fs::read_to_string(Path::new("schemas/contract").join(f))
            .unwrap_or_else(|_| panic!("schemas/contract/{f} missing"));
        assert_eq!(a, b, "{f} drifted from Planloop's copy; re-copy it");
    }
}

fn id_of(text: &str) -> String {
    serde_json::from_str::<serde_json::Value>(text).unwrap()["$id"]
        .as_str()
        .unwrap()
        .to_string()
}

/// Our own schemas use the neutral urn:musterbook:schema:1:<name> ids and never mention another product.
#[test]
fn own_schema_ids_are_neutral() {
    for (name, text) in [
        ("musterbook-common", schema::MUSTERBOOK_COMMON),
        ("memory-frontmatter", schema::MEMORY),
        ("skill-frontmatter", schema::SKILL),
        ("routine-frontmatter", schema::ROUTINE),
    ] {
        assert_eq!(id_of(text), format!("urn:musterbook:schema:1:{name}"));
        assert!(
            !text.to_lowercase().contains("shipyard"),
            "{name} mentions shipyard"
        );
    }
    // every $ref in our schemas resolves: validation of a good document succeeds
    let fm = fm_of(Path::new("fixtures/valid/memory/preferences.md")).unwrap();
    assert!(schema::validate(DocType::Memory, &fm).is_empty());
}

/// Run Planloop's own plan fixtures through our validator: valid ones pass, invalid ones fail
/// (as a parse error, a missing front matter or a schema error).
#[test]
fn planloop_plan_fixtures_conform() {
    let base = Path::new("/workspace/planloop/contract/fixtures/plan");
    if !base.exists() {
        eprintln!("planloop fixtures not present, skipping");
        return;
    }
    for e in walk(base.join("valid").to_str().unwrap()) {
        let fm = fm_of(&e).unwrap_or_else(|er| panic!("{e:?}: {er}"));
        let errs = schema::validate(DocType::Plan, &fm);
        assert!(errs.is_empty(), "{e:?}: {errs:?}");
    }
    for e in walk(base.join("invalid").to_str().unwrap()) {
        let body = doc::parse(&fs::read_to_string(&e).unwrap()).body;
        let bad = match fm_of(&e) {
            Err(_) => true,
            Ok(fm) => {
                !schema::validate(DocType::Plan, &fm).is_empty()
                    || !doc::duplicate_step_ids(&body).is_empty()
            }
        };
        assert!(bad, "{e:?} should be rejected");
    }
}

#[test]
fn shared_secret_cases() {
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string("fixtures/secrets/cases.json").unwrap()).unwrap();
    for c in v["cases"].as_array().unwrap() {
        let text: String = c["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        let flagged = !redact::scan("body", &text).is_empty();
        assert_eq!(flagged, c["flag"].as_bool().unwrap(), "case {}", c["name"]);
        // findings must never echo the secret
        for f in redact::scan("body", &text) {
            assert!(!format!("{f:?}").contains(&text[text.len().saturating_sub(12)..]));
        }
    }
}

fn walk(dir: &str) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    fn rec(p: &Path, out: &mut Vec<std::path::PathBuf>) {
        let mut es: Vec<_> = fs::read_dir(p).unwrap().flatten().collect();
        es.sort_by_key(|e| e.path());
        for e in es {
            let p = e.path();
            if p.is_dir() {
                rec(&p, out)
            } else if p.extension().map(|x| x == "md").unwrap_or(false) {
                out.push(p)
            }
        }
    }
    rec(Path::new(dir), &mut out);
    out
}

// ---- front matter terminator: `---` or `...`, within the first 1,000 lines ----

fn doc_with_close(filler: usize, close: &str) -> String {
    // line 1 is `---`, line 2 is `schema: 1`, then filler lines, the terminator is line filler+3
    let mut s = String::from("---\nschema: 1\n");
    for _ in 0..filler {
        s.push_str("# filler\n");
    }
    s.push_str(close);
    s.push_str("\nbody text\n");
    s
}

#[test]
fn dotted_terminator_is_accepted() {
    let (fm, body) = doc::split("---\nschema: 1\ntitle: T\n...\nbody text\n").unwrap();
    assert_eq!(fm.unwrap(), "schema: 1\ntitle: T\n");
    assert_eq!(body, "body text\n");
    let p = doc::parse("---\nschema: 1\ntitle: T\n...\nbody text\n");
    assert!(p.error.is_none());
    assert_eq!(p.fm.unwrap()["title"], "T");
    // CRLF variant
    let (fm, body) = doc::split("---\r\nschema: 1\r\n...\r\nbody\r\n").unwrap();
    assert!(fm.is_some());
    assert_eq!(body, "body\r\n");
    // `...` in the body is not a terminator, and a `...` inside the block is not one either
    let (fm, body) = doc::split("---\nschema: 1\n---\n...\nrest\n").unwrap();
    assert!(fm.is_some());
    assert_eq!(body, "...\nrest\n");
    // unterminated is still an error
    assert!(doc::split("---\nschema: 1\nbody\n").is_err());
}

#[test]
fn terminator_must_be_within_first_1000_lines() {
    // terminator on line 1000: accepted; on line 1001: not
    for close in ["---", "..."] {
        let ok = doc_with_close(997, close);
        let (fm, _) = doc::split(&ok).unwrap();
        assert!(fm.is_some(), "{close} on line 1000 should close");
        let late = doc_with_close(998, close);
        let e = doc::split(&late).unwrap_err();
        assert!(e.contains("1000"), "{e}");
    }
    // a late terminator means the document is treated as having broken front matter, not silently split
    let p = doc::parse(&doc_with_close(999, "..."));
    assert!(p.error.is_some());
}

#[test]
fn writers_emit_only_dashes() {
    let out = doc::render("schema: 1\n", "body\n");
    assert_eq!(out, "---\nschema: 1\n---\nbody\n");
    assert!(!out.contains("..."));
}

#[test]
fn extra_root_plan_fixtures_validate() {
    let mut n = 0;
    for e in walk("fixtures/extra-roots/plans") {
        let fm = fm_of(&e).unwrap_or_else(|er| panic!("{e:?}: {er}"));
        let errs = schema::validate(DocType::Plan, &fm);
        assert!(errs.is_empty(), "{e:?}: {errs:?}");
        n += 1;
    }
    assert_eq!(n, 2);
    assert!(
        !Path::new("fixtures/valid/plans").exists(),
        "plans/ is not part of the Musterbook root fixtures"
    );
}
