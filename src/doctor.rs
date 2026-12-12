//! `musterbook doctor`: validate front matter against the shared schemas, find duplicates and orphans,
//! scan for secrets, and report stale index rows and leftover temp files.
use crate::doc;
use crate::error::Result;
use crate::redact;
use crate::schema::{self, DocType};
use crate::store::Store;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub severity: &'static str, // error | warn | info
    pub code: &'static str,
    pub path: Option<String>,
    pub message: String,
}

fn f(sev: &'static str, code: &'static str, path: Option<&str>, msg: impl Into<String>) -> Finding {
    Finding {
        severity: sev,
        code,
        path: path.map(|s| s.to_string()),
        message: msg.into(),
    }
}

pub fn run(store: &Store, fix: bool) -> Result<Vec<Finding>> {
    let mut out = Vec::new();
    let files = store.scan();

    // stale index rows (before we sync them away)
    if let Some(e) = &store.config_error {
        out.push(f(
            "error",
            "config",
            Some(crate::paths::CONFIG_FILE),
            e.clone(),
        ));
    }
    for e in &store.extra {
        if !e.path.is_dir() {
            out.push(f(
                "warn",
                "extra-root-missing",
                None,
                format!(
                    "extra root {} does not exist (nothing indexed from it)",
                    e.path.display()
                ),
            ));
        }
    }
    if store.index_file().exists() {
        if let Ok(idx) = store.index() {
            if let Ok(paths) = idx.doc_paths() {
                let set: std::collections::HashSet<&String> = files.iter().collect();
                for p in paths.iter().filter(|p| !set.contains(p)) {
                    out.push(f(
                        "warn",
                        "index-stale",
                        Some(p),
                        "index row has no file (index will be synced)",
                    ));
                }
            }
        }
    }
    store.sync_index()?;

    let mut ids: HashMap<String, Vec<String>> = HashMap::new();
    let mut names: HashMap<(String, String), Vec<String>> = HashMap::new();
    let mut bodies: HashMap<String, Vec<String>> = HashMap::new();
    let mut titles: HashMap<String, Vec<String>> = HashMap::new();
    let mut memory_links: Vec<(String, String)> = Vec::new();
    let mut routine_skills: Vec<(String, String)> = Vec::new();

    for rel in &files {
        let Ok(bytes) = fs::read(store.abs(rel)) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes).to_string();
        let p = doc::parse(&text);
        let corpus = doc::corpus_of(rel);
        let ty = DocType::from_corpus(corpus).unwrap();
        let strict = ty != DocType::Plan; // plans belong to Planloop: problems are warnings
        let sev = if strict { "error" } else { "warn" };

        if let Some(e) = &p.error {
            out.push(f(sev, "front-matter-parse", Some(rel), e.clone()));
        }
        match &p.fm {
            None if p.error.is_none() => {
                let (s, m) = match ty {
                    DocType::Memory => ("warn", "no front matter (added on first append; add schema/id/kind/title/created/updated/source)"),
                    _ => (sev, "no front matter"),
                };
                out.push(f(s, "front-matter-missing", Some(rel), m));
            }
            Some(fm) => {
                for e in schema::validate(ty, fm) {
                    out.push(f(sev, "schema", Some(rel), e));
                }
                let s = |k: &str| fm.get(k).and_then(|v| v.as_str()).map(|x| x.to_string());
                match ty {
                    DocType::Memory | DocType::Plan => {
                        if let Some(id) = s("id") {
                            ids.entry(id).or_default().push(rel.clone());
                        }
                        if let Some(t) = s("title") {
                            titles
                                .entry(t.trim().to_lowercase())
                                .or_default()
                                .push(rel.clone());
                        }
                        if ty == DocType::Memory {
                            if let Some(a) = fm.get("links").and_then(|v| v.as_array()) {
                                for l in a.iter().filter_map(|x| x.as_str()) {
                                    memory_links.push((rel.clone(), l.to_string()));
                                }
                            }
                        }
                    }
                    DocType::Skill => {
                        let dir = rel.split('/').nth(1).unwrap_or("");
                        if let Some(n) = s("name") {
                            if n != dir {
                                out.push(f(
                                    "error",
                                    "name-mismatch",
                                    Some(rel),
                                    format!("name {n:?} does not match directory {dir:?}"),
                                ));
                            }
                            names
                                .entry(("skill".into(), n))
                                .or_default()
                                .push(rel.clone());
                        }
                        // approvals: "server.tool=action"; a tool may be listed only once
                        if let Some(a) = fm.get("approvals").and_then(|v| v.as_array()) {
                            let mut seen = std::collections::HashSet::new();
                            for e in a.iter().filter_map(|x| x.as_str()) {
                                let tool = e.split('=').next().unwrap_or(e);
                                if !seen.insert(tool.to_string()) {
                                    out.push(f(
                                        "error",
                                        "duplicate-approval",
                                        Some(rel),
                                        format!("approvals lists {tool} more than once"),
                                    ));
                                }
                            }
                        }
                    }
                    DocType::Routine => {
                        let stem = std::path::Path::new(rel)
                            .file_stem()
                            .and_then(|x| x.to_str())
                            .unwrap_or("");
                        if let Some(n) = s("name") {
                            if n != stem {
                                out.push(f(
                                    "error",
                                    "name-mismatch",
                                    Some(rel),
                                    format!("name {n:?} does not match file {stem:?}"),
                                ));
                            }
                            names
                                .entry(("routine".into(), n))
                                .or_default()
                                .push(rel.clone());
                        }
                        if let Some(sk) = s("skill") {
                            routine_skills.push((rel.clone(), sk));
                        }
                    }
                }
            }
            None => {}
        }

        if ty == DocType::Plan {
            for d in doc::duplicate_step_ids(&p.body) {
                out.push(f(
                    "warn",
                    "duplicate-step-id",
                    Some(rel),
                    format!("step id {d} appears more than once"),
                ));
            }
        }
        if ty == DocType::Memory {
            let norm: String = p
                .body
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            if norm.len() >= 20 {
                bodies
                    .entry(crate::atomic::hash_bytes(norm.as_bytes()))
                    .or_default()
                    .push(rel.clone());
            }
        }

        // secrets in anything we index (front matter + body)
        let mut found = redact::scan("front matter", p.raw_fm.as_deref().unwrap_or(""));
        found.extend(redact::scan("body", &p.body));
        for s in found {
            out.push(f(
                "error",
                "secret",
                Some(rel),
                format!(
                    "looks like a secret ({}) in {} line {}",
                    s.kind, s.field, s.line
                ),
            ));
        }
    }

    for (id, ps) in ids.iter().filter(|(_, v)| v.len() > 1) {
        out.push(f(
            "error",
            "duplicate-id",
            Some(&ps[0]),
            format!("id {id} is used by {}", ps.join(", ")),
        ));
    }
    for ((k, n), ps) in names.iter().filter(|(_, v)| v.len() > 1) {
        out.push(f(
            "error",
            "duplicate-name",
            Some(&ps[0]),
            format!("{k} name {n} is used by {}", ps.join(", ")),
        ));
    }
    for ps in bodies.values().filter(|v| v.len() > 1) {
        out.push(f(
            "warn",
            "duplicate-content",
            Some(&ps[0]),
            format!("identical body in {}", ps.join(", ")),
        ));
    }
    for (t, ps) in titles.iter().filter(|(_, v)| v.len() > 1) {
        out.push(f(
            "info",
            "duplicate-title",
            Some(&ps[0]),
            format!("title {t:?} appears in {}", ps.join(", ")),
        ));
    }

    // orphans
    for (from, l) in &memory_links {
        let ok = if l.ends_with(".md") {
            store.abs(&format!("memory/{l}")).is_file()
        } else {
            ids.contains_key(l)
        };
        if !ok {
            out.push(f(
                "warn",
                "orphan-link",
                Some(from),
                format!("links to {l} which does not exist"),
            ));
        }
    }
    for (from, sk) in &routine_skills {
        if !store.abs(&format!("skills/{sk}/SKILL.md")).is_file() {
            out.push(f(
                "warn",
                "orphan-skill-ref",
                Some(from),
                format!("references skill {sk:?} which does not exist"),
            ));
        }
    }
    if let Ok(rd) = fs::read_dir(store.root.join("skills")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with('.') {
                continue;
            }
            let rel = format!("skills/{n}");
            match e.file_type() {
                Ok(t) if t.is_dir() => {
                    if !e.path().join("SKILL.md").is_file() {
                        out.push(f(
                            "error",
                            "orphan-skill-dir",
                            Some(&rel),
                            "directory has no SKILL.md",
                        ));
                    }
                }
                _ => out.push(f(
                    "warn",
                    "stray-file",
                    Some(&rel),
                    "skills/ should contain only <name>/SKILL.md directories",
                )),
            }
        }
    }
    // leftover hidden temp files (.<name>.musterbook-*.tmp, next to their target) from a crashed writer
    for p in store.leftover_temps() {
        let old = fs::metadata(&p)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map(|d| d.as_secs() > 600)
            .unwrap_or(false);
        if old {
            if fix {
                let _ = fs::remove_file(&p);
                out.push(f(
                    "info",
                    "tmp-removed",
                    None,
                    format!("removed {}", p.display()),
                ));
            } else {
                out.push(f(
                    "warn",
                    "tmp-leftover",
                    None,
                    format!("{} (run doctor --fix to remove)", p.display()),
                ));
            }
        }
    }
    out.sort_by(|a, b| {
        (a.severity != "error", &a.path, a.code).cmp(&(b.severity != "error", &b.path, b.code))
    });
    Ok(out)
}
