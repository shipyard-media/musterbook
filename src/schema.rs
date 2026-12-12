//! JSON Schema validation of front matter, using the shared files in schemas/ (embedded).
use jsonschema::Validator;
use serde_json::Value;
use std::sync::OnceLock;

pub const COMMON: &str = include_str!("../schemas/contract/common.schema.json");
pub const MUSTERBOOK_COMMON: &str = include_str!("../schemas/musterbook-common.schema.json");
pub const MEMORY: &str = include_str!("../schemas/memory.frontmatter.schema.json");
pub const SKILL: &str = include_str!("../schemas/skill.frontmatter.schema.json");
pub const ROUTINE: &str = include_str!("../schemas/routine.frontmatter.schema.json");
/// Planloop's schema, copied verbatim. Planloop owns plans; we only validate (as warnings).
pub const PLAN: &str = include_str!("../schemas/contract/plan.schema.json");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocType {
    Memory,
    Skill,
    Routine,
    Plan,
}

impl DocType {
    pub fn from_corpus(c: &str) -> Option<DocType> {
        match c {
            "memory" => Some(DocType::Memory),
            "skills" => Some(DocType::Skill),
            "routines" => Some(DocType::Routine),
            "plans" => Some(DocType::Plan),
            _ => None,
        }
    }
    pub fn source(self) -> &'static str {
        match self {
            DocType::Memory => MEMORY,
            DocType::Skill => SKILL,
            DocType::Routine => ROUTINE,
            DocType::Plan => PLAN,
        }
    }
}

/// `$id` of an embedded schema, read from the file itself. Planloop's verbatim copies keep
/// whatever id Planloop gives them, so re-copying a renamed schema needs no code change here.
fn schema_id(text: &str) -> String {
    let v: Value = serde_json::from_str(text).expect("schema json");
    v.get("$id")
        .and_then(|x| x.as_str())
        .expect("schema $id")
        .to_string()
}

fn build(t: DocType) -> Validator {
    let common: Value = serde_json::from_str(COMMON).expect("common schema");
    let lc: Value = serde_json::from_str(MUSTERBOOK_COMMON).expect("musterbook-common schema");
    let schema: Value = serde_json::from_str(t.source()).expect("schema json");
    jsonschema::options()
        .with_resource(
            schema_id(COMMON),
            jsonschema::Resource::from_contents(common).expect("resource"),
        )
        .with_resource(
            schema_id(MUSTERBOOK_COMMON),
            jsonschema::Resource::from_contents(lc).expect("resource"),
        )
        .build(&schema)
        .expect("schema compiles")
}

fn validator(t: DocType) -> &'static Validator {
    static V: OnceLock<[Validator; 4]> = OnceLock::new();
    let v = V.get_or_init(|| {
        [
            build(DocType::Memory),
            build(DocType::Skill),
            build(DocType::Routine),
            build(DocType::Plan),
        ]
    });
    &v[t as usize]
}

/// Validate parsed front matter. Returns human-readable problems (empty = valid).
pub fn validate(t: DocType, fm: &Value) -> Vec<String> {
    if let Some(n) = fm.get("schema").and_then(|v| v.as_i64()) {
        if n > crate::doc::SCHEMA {
            return vec![format!(
                "schema {n} is newer than this reader ({}); not validated",
                crate::doc::SCHEMA
            )];
        }
    }
    validator(t)
        .iter_errors(fm)
        .map(|e| {
            let p = e.instance_path.to_string();
            if p.is_empty() {
                e.to_string()
            } else {
                format!("{p}: {e}")
            }
        })
        .collect()
}
