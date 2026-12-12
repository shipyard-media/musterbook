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

/// Vendored copies of Planloop's contract files: (path under Planloop's contract dir, path in this repo).
const PLANLOOP_COPIES: [(&str, &str); 3] = [
    (
        "schemas/common.schema.json",
        "schemas/contract/common.schema.json",
    ),
    (
        "schemas/plan.schema.json",
        "schemas/contract/plan.schema.json",
    ),
    ("fixtures/secrets/cases.json", "fixtures/secrets/cases.json"),
];

/// Pinned sha256 of the vendored copies, with the Planloop commit they came from.
const UPSTREAM_MANIFEST: &str = "schemas/contract/UPSTREAM.sha256";

/// Planloop's contract directory, if it is available here:
/// 1. `$PLANLOOP_CONTRACT_DIR`, when set (must be a directory, otherwise the test fails);
/// 2. otherwise a sibling checkout, `../planloop/contract` next to this crate;
/// 3. otherwise `None`, and the upstream tests skip.
fn planloop_contract_dir() -> Option<std::path::PathBuf> {
    if let Some(dir) = std::env::var_os("PLANLOOP_CONTRACT_DIR") {
        let p = std::path::PathBuf::from(dir);
        assert!(
            p.is_dir(),
            "PLANLOOP_CONTRACT_DIR is set to {}, which is not a directory",
            p.display()
        );
        return Some(p);
    }
    let sibling = Path::new(env!("CARGO_MANIFEST_DIR")).join("../planloop/contract");
    sibling.is_dir().then_some(sibling)
}

fn skip_without_planloop(test: &str) {
    eprintln!(
        "skipping {test}: no Planloop contract dir. Set PLANLOOP_CONTRACT_DIR, or check out planloop next to this repo (../planloop/contract)."
    );
}

/// The vendored Planloop files must stay byte-identical to the originals, when a Planloop checkout is available.
#[test]
fn copied_planloop_files_match_originals() {
    let Some(base) = planloop_contract_dir() else {
        skip_without_planloop("copied_planloop_files_match_originals");
        return;
    };
    for (upstream, vendored) in PLANLOOP_COPIES {
        let src = base.join(upstream);
        assert!(
            src.is_file(),
            "{} is missing; is {} Planloop's contract dir?",
            src.display(),
            base.display()
        );
        let a = fs::read(&src).unwrap();
        let b = fs::read(vendored).unwrap_or_else(|_| panic!("{vendored} missing"));
        assert_eq!(
            a,
            b,
            "{vendored} drifted from Planloop's {upstream} ({}); re-copy it and update {UPSTREAM_MANIFEST}",
            base.display()
        );
    }
}

/// Always runs, including in CI: the vendored copies must match the sha256 values pinned in
/// `schemas/contract/UPSTREAM.sha256`, so a copy cannot change without the manifest being updated.
#[test]
fn vendored_contract_files_match_pinned_hashes() {
    let manifest = fs::read_to_string(UPSTREAM_MANIFEST)
        .unwrap_or_else(|e| panic!("{UPSTREAM_MANIFEST}: {e}"));
    let mut pinned = std::collections::BTreeMap::new();
    for (n, line) in manifest.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (hash, path) = line.split_once(char::is_whitespace).unwrap_or_else(|| {
            panic!("{UPSTREAM_MANIFEST}:{}: expected '<sha256>  <path>'", n + 1)
        });
        assert!(
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "{UPSTREAM_MANIFEST}:{}: {hash:?} is not a lowercase sha256",
            n + 1
        );
        let path = path.trim().to_string();
        assert!(
            pinned.insert(path.clone(), hash.to_string()).is_none(),
            "{UPSTREAM_MANIFEST}: {path} is listed twice"
        );
    }
    let expected: std::collections::BTreeSet<&str> =
        PLANLOOP_COPIES.iter().map(|(_, v)| *v).collect();
    let listed: std::collections::BTreeSet<&str> = pinned.keys().map(String::as_str).collect();
    assert_eq!(
        listed, expected,
        "{UPSTREAM_MANIFEST} must list exactly the vendored copies"
    );
    for (path, want) in &pinned {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let got = musterbook::atomic::hash_bytes(&bytes);
        assert_eq!(
            &got, want,
            "{path} does not match {UPSTREAM_MANIFEST}; if the change is an intentional re-copy from Planloop, update the hash and the planloop commit there"
        );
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
    let Some(contract) = planloop_contract_dir() else {
        skip_without_planloop("planloop_plan_fixtures_conform");
        return;
    };
    let base = contract.join("fixtures/plan");
    assert!(base.is_dir(), "{} is missing", base.display());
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
