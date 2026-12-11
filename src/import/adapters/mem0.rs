//! Mem0 and generic JSON / JSONL memory lists.
//! Mem0's `get_all` / `POST /v3/memories/` returns `{count, next, previous, results: [{id, memory,
//! metadata, categories, created_at, updated_at, expiration_date?}]}` (docs.mem0.ai, "Get Memories").
//! A dashboard export is a JSON download of the same records. Anything else with a text field
//! (`memory`, `text`, `content`, `fact`) is read the same way. Schema-shaped exports made with
//! `create_memory_export` carry no memory text and cannot be imported.
use super::*;
use serde_json::Value;

const TEXT_KEYS: [&str; 5] = ["memory", "text", "content", "fact", "data"];

pub fn parse(path: &Path) -> Result<Parsed> {
    if path.is_dir() {
        return Err(Error::Invalid(
            "mem0 adapter needs a .json or .jsonl file, not a folder".into(),
        ));
    }
    let text = read_text(path)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let (records, mut skipped) = records(&text, &name)?;
    let mut out = Parsed::default();
    out.skipped.append(&mut skipped);
    let file_ts = mtime_ts(path);
    for (i, r) in records.iter().enumerate() {
        match candidate(r, i, &name, &file_ts) {
            Ok(c) => out.candidates.push(c),
            Err(reason) => out.skipped.push(Skip {
                origin: format!("{name}[{i}]"),
                reason,
            }),
        }
    }
    Ok(out)
}

fn records(text: &str, name: &str) -> Result<(Vec<Value>, Vec<Skip>)> {
    let t = text.trim_start_matches('\u{feff}').trim();
    if t.is_empty() {
        return Ok((
            vec![],
            vec![Skip {
                origin: name.into(),
                reason: "empty file".into(),
            }],
        ));
    }
    let mut skipped = Vec::new();
    match serde_json::from_str::<Value>(t) {
        Ok(Value::Array(a)) => Ok((a, skipped)),
        Ok(Value::Object(o)) => {
            for k in ["results", "memories", "items", "data"] {
                if let Some(Value::Array(a)) = o.get(k) {
                    return Ok((a.clone(), skipped));
                }
            }
            if o.keys().any(|k| TEXT_KEYS.contains(&k.as_str())) {
                return Ok((vec![Value::Object(o)], skipped));
            }
            Err(Error::Invalid(format!(
                "{name}: JSON object has no results/memories array and no memory/text/content field (a schema-shaped Mem0 export holds no memory text)"
            )))
        }
        Ok(_) => Err(Error::Invalid(format!(
            "{name}: expected a JSON array or object"
        ))),
        Err(first) => {
            // JSON Lines
            let mut v = Vec::new();
            for (n, line) in t.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(line) {
                    Ok(x) => v.push(x),
                    Err(e) => skipped.push(Skip {
                        origin: format!("{name}:{}", n + 1),
                        reason: format!("not JSON ({e})"),
                    }),
                }
            }
            if v.is_empty() {
                return Err(Error::Invalid(format!(
                    "{name}: not valid JSON or JSONL ({first})"
                )));
            }
            Ok((v, skipped))
        }
    }
}

fn s(v: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        match v.get(*k) {
            Some(Value::String(x)) if !x.trim().is_empty() => return Some(x.trim().to_string()),
            Some(Value::Number(n)) => return Some(n.to_string()),
            _ => {}
        }
    }
    None
}

fn ts(v: &Value, keys: &[&str]) -> Option<String> {
    for k in keys {
        match v.get(*k) {
            Some(Value::String(x)) => {
                if let Some(t) = norm_ts(x) {
                    return Some(t);
                }
            }
            Some(Value::Number(n)) => {
                if let Some(t) = n.as_f64().and_then(epoch_ts) {
                    return Some(t);
                }
            }
            _ => {}
        }
    }
    None
}

fn strings(v: Option<&Value>) -> Vec<String> {
    match v {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        Some(Value::String(x)) => x
            .split(',')
            .map(|y| y.trim().to_string())
            .filter(|y| !y.is_empty())
            .collect(),
        _ => vec![],
    }
}

fn candidate(
    r: &Value,
    i: usize,
    name: &str,
    file_ts: &Option<String>,
) -> std::result::Result<Candidate, String> {
    let (text, rec) = match r {
        Value::String(t) => (t.trim().to_string(), &Value::Null),
        Value::Object(_) => match s(r, &TEXT_KEYS) {
            Some(t) => (t, r),
            None => return Err("no memory/text/content field".into()),
        },
        _ => return Err("not an object or string".into()),
    };
    // Records Mem0 or the exporter marked as deleted or expired are history, not memory.
    if rec
        .get("deleted")
        .and_then(|x| x.as_bool())
        .unwrap_or(false)
        || rec
            .get("is_deleted")
            .and_then(|x| x.as_bool())
            .unwrap_or(false)
        || s(rec, &["state", "status"])
            .map(|x| x.eq_ignore_ascii_case("deleted"))
            .unwrap_or(false)
    {
        return Err("deleted in the source".into());
    }
    if let Some(exp) = ts(rec, &["expiration_date", "expires_at"]) {
        if let Ok(d) = chrono::DateTime::parse_from_rfc3339(&exp) {
            if d < chrono::Utc::now() {
                return Err(format!("expired ({exp})"));
            }
        }
    }
    let id = s(rec, &["id", "memory_id", "uuid"]).unwrap_or_else(|| format!("{name}#{i}"));
    let md = rec.get("metadata").cloned().unwrap_or(Value::Null);
    let first_line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .to_string();
    let title = s(rec, &["title", "name"]).unwrap_or_else(|| one_line(&first_line, 80));
    let cats = {
        let mut c = strings(rec.get("categories"));
        c.extend(strings(md.get("categories")));
        c.extend(strings(rec.get("tags")));
        c.extend(strings(md.get("tags")));
        c.extend(strings(rec.get("labels")));
        c
    };
    let kind = s(&md, &["type", "kind"])
        .or_else(|| s(rec, &["kind", "type"]))
        .map(|k| k.to_ascii_lowercase())
        .filter(|k| crate::store::KINDS.contains(&k.as_str()))
        .or_else(|| kind_from_categories(&cats))
        .unwrap_or_else(|| "fact".into());
    let created =
        ts(rec, &["created_at", "created", "timestamp", "date"]).or_else(|| file_ts.clone());
    let updated = ts(rec, &["updated_at", "modified_at", "updated"]).or_else(|| created.clone());
    Ok(Candidate {
        id: String::new(),
        adapter: "mem0".into(),
        origin: format!("{name}:{id}"),
        import_key: format!("mem0:{id}"),
        title,
        body: text,
        kind,
        tags: cats,
        created,
        updated,
        confidence: None,
        repo: None,
        path: String::new(),
    })
}

fn kind_from_categories(cats: &[String]) -> Option<String> {
    for c in cats {
        match c.to_ascii_lowercase().as_str() {
            "preference" | "preferences" | "personal_preferences" | "interests" => {
                return Some("preference".into())
            }
            "person" | "people" | "family" | "relationships" | "relationship" => {
                return Some("person".into())
            }
            "project" | "projects" | "work" | "professional_details" => {
                return Some("project".into())
            }
            "decision" | "decisions" => return Some("decision".into()),
            _ => {}
        }
    }
    None
}
