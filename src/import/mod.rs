//! `musterbook import`: bring memories in from other tools, review them, then apply.
//!
//! Flow: `preview` parses the source with an adapter, runs every candidate through the secret
//! tripwire, classifies it against the store (new / duplicate / near duplicate / conflict) and
//! stages a plan under the cache directory, outside the content folder. Nothing in the store is
//! touched. `apply` is a separate, human-approved CLI step that writes the chosen items with
//! `source: import:<adapter>`, keeping original timestamps where the source knew them.
pub mod adapters;
pub mod classify;
pub mod cli;
pub mod diff;

use crate::atomic::{write_atomic, Expect};
use crate::doc;
use crate::error::{Error, Result};
use crate::redact;
use crate::store::{check_source, now_ts, Store, MAX_BODY};
use adapters::{Candidate, ParseOpts, Skip};
use classify::{Class, Existing, Match};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub const PLAN_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub kind: String,
    pub field: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub class: Class,
    pub title: String,
    pub origin: String,
    /// Absent for refused and invalid items: their text is never stored in the plan.
    pub candidate: Option<Candidate>,
    pub matched: Option<Match>,
    pub diff: Option<String>,
    pub findings: Vec<Finding>,
    pub note: Option<String>,
    /// Planned path (memory/imports/<adapter>/<slug>.md); made unique again at apply time.
    pub target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Applied {
    pub item: String,
    pub path: String,
    pub mode: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub version: u32,
    pub id: String,
    pub adapter: String,
    pub input: String,
    pub made_at: String,
    pub store_root: String,
    pub items: Vec<Item>,
    pub skipped: Vec<Skip>,
    pub applied: Vec<Applied>,
}

impl Plan {
    pub fn counts(&self) -> BTreeMap<&'static str, usize> {
        let mut m = BTreeMap::new();
        for i in &self.items {
            *m.entry(i.class.label()).or_insert(0) += 1;
        }
        m
    }
    pub fn count(&self, c: Class) -> usize {
        self.items.iter().filter(|i| i.class == c).count()
    }
    pub fn item(&self, key: &str) -> Result<&Item> {
        let idx = resolve_item(&self.items, key)?;
        Ok(&self.items[idx])
    }
}

fn resolve_item(items: &[Item], key: &str) -> Result<usize> {
    if let Some(i) = items.iter().position(|x| x.id == key) {
        return Ok(i);
    }
    let hits: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, x)| key.len() >= 4 && x.id.starts_with(key))
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        1 => Ok(hits[0]),
        0 => Err(Error::NotFound(format!("import item {key}"))),
        _ => Err(Error::Invalid(format!(
            "{key} matches several items; use more characters"
        ))),
    }
}

// ---- staging area ----------------------------------------------------------------------------

pub fn stage_dir(store: &Store) -> PathBuf {
    store.cache_dir().join("import")
}

fn save_plan(store: &Store, plan: &Plan) -> Result<PathBuf> {
    let dir = stage_dir(store);
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(store.cache_dir(), std::fs::Permissions::from_mode(0o700));
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let p = dir.join(format!("{}.json", plan.id));
    write_atomic(
        &p,
        serde_json::to_string_pretty(plan)?.as_bytes(),
        &Expect::Any,
    )?;
    Ok(p)
}

pub fn list_plans(store: &Store) -> Vec<(String, std::time::SystemTime)> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(stage_dir(store)) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(id) = n.strip_suffix(".json") {
                if id.starts_with("imp_") {
                    if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                        v.push((id.to_string(), m));
                    }
                }
            }
        }
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    v
}

/// Load a plan by id (or unique prefix); None means the most recent one.
pub fn load_plan(store: &Store, id: Option<&str>) -> Result<Plan> {
    let plans = list_plans(store);
    let pick = match id {
        None | Some("latest") => plans.first().map(|p| p.0.clone()).ok_or_else(|| {
            Error::NotFound(
                "no staged import plan; run `musterbook import <adapter> <path>` first".into(),
            )
        })?,
        Some(k) => {
            let hits: Vec<&String> = plans
                .iter()
                .map(|p| &p.0)
                .filter(|p| p.starts_with(k))
                .collect();
            match hits.len() {
                0 => return Err(Error::NotFound(format!("import plan {k}"))),
                1 => hits[0].clone(),
                _ => return Err(Error::Invalid(format!("{k} matches several plans"))),
            }
        }
    };
    let t = std::fs::read_to_string(stage_dir(store).join(format!("{pick}.json")))?;
    let plan: Plan = serde_json::from_str(&t)?;
    if plan.version > PLAN_VERSION {
        return Err(Error::Invalid(format!(
            "plan {pick} was made by a newer Musterbook (plan version {})",
            plan.version
        )));
    }
    Ok(plan)
}

pub fn clean_plans(store: &Store) -> Result<usize> {
    let mut n = 0;
    for (id, _) in list_plans(store) {
        if std::fs::remove_file(stage_dir(store).join(format!("{id}.json"))).is_ok() {
            n += 1;
        }
    }
    Ok(n)
}

// ---- preview ---------------------------------------------------------------------------------

fn scan_candidate(c: &Candidate) -> Vec<Finding> {
    let mut f = Vec::new();
    let mut add = |field: &str, text: &str| {
        for x in redact::scan(field, text) {
            f.push(Finding {
                kind: x.kind.to_string(),
                field: x.field,
                line: x.line,
            });
        }
    };
    add("title", &c.title);
    add("body", &c.body);
    for t in &c.tags {
        add("tags", t);
    }
    add("imported_from", &c.import_key);
    f
}

fn unique_target(taken: &mut HashSet<String>, wanted: &str) -> String {
    let (stem, ext) = wanted.rsplit_once('.').unwrap_or((wanted, "md"));
    let mut p = wanted.to_string();
    let mut n = 2;
    while !taken.insert(p.clone()) {
        p = format!("{stem}-{n}.{ext}");
        n += 1;
    }
    p
}

/// Parse, classify and stage. Writes only the plan file in the cache directory.
pub fn preview(store: &Store, adapter: &str, input: &Path, opts: &ParseOpts) -> Result<Plan> {
    let parsed = adapters::parse(adapter, input, opts)?;
    let adapter_name = adapters::canonical_name(adapter).unwrap_or("import");
    let mut existing = classify::load_existing(store);
    let mut taken: HashSet<String> = existing.iter().map(|e| e.path.clone()).collect();
    let mut items: Vec<Item> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();
    for mut c in parsed.candidates {
        // identical candidates (same adapter, place and text) appear once
        if !seen_ids.insert(c.id.clone()) {
            continue;
        }
        let findings = scan_candidate(&c);
        if !findings.is_empty() {
            let title_hit = findings
                .iter()
                .any(|f| f.field == "title" || f.field == "imported_from");
            items.push(Item {
                id: c.id.clone(),
                class: Class::Refused,
                title: if title_hit {
                    "(withheld)".into()
                } else {
                    c.title.clone()
                },
                origin: if title_hit {
                    "(withheld)".into()
                } else {
                    c.origin.clone()
                },
                candidate: None,
                matched: None,
                diff: None,
                findings,
                note: Some(
                    "looks like a key or credential; not stored in the plan, never written".into(),
                ),
                target: None,
            });
            continue;
        }
        if c.body.len() > MAX_BODY {
            items.push(Item {
                id: c.id.clone(),
                class: Class::Invalid,
                title: c.title.clone(),
                origin: c.origin.clone(),
                candidate: None,
                matched: None,
                diff: None,
                findings: vec![],
                note: Some(format!("too large: {} bytes, max {MAX_BODY}", c.body.len())),
                target: None,
            });
            continue;
        }
        let (class, matched) = classify::classify(&c, &existing);
        let diff = match (&class, &matched) {
            (Class::NearDuplicate | Class::Conflict, Some(m)) => {
                let old = existing
                    .iter()
                    .find(|e| e.path == m.path)
                    .map(|e| e.body.clone())
                    .unwrap_or_default();
                let old_label = if m.in_batch {
                    m.path.clone()
                } else {
                    format!("{} (store)", m.path)
                };
                diff::unified(
                    &old_label,
                    &format!("import {}", c.origin),
                    old.trim(),
                    c.body.trim(),
                    2,
                )
            }
            _ => None,
        };
        let target = if class == Class::Duplicate {
            None
        } else {
            Some(unique_target(&mut taken, &format!("memory/{}", c.path)))
        };
        if let (Class::New, Some(t)) = (&class, &target) {
            // later candidates in the same batch are compared with this one too
            existing.push(Existing::build(
                format!("(this import) {}", c.id),
                None,
                c.title.clone(),
                Some(c.import_key.clone()),
                c.body.clone(),
                None,
                true,
            ));
            let _ = t;
        }
        c.path = target.clone().unwrap_or_default();
        items.push(Item {
            id: c.id.clone(),
            class,
            title: c.title.clone(),
            origin: c.origin.clone(),
            candidate: Some(c),
            matched,
            diff,
            findings: vec![],
            note: None,
            target,
        });
    }
    let plan = Plan {
        version: PLAN_VERSION,
        id: format!("imp_{}", ulid::Ulid::generate()),
        adapter: adapter_name.to_string(),
        input: std::fs::canonicalize(input)
            .unwrap_or_else(|_| input.to_path_buf())
            .display()
            .to_string(),
        made_at: now_ts(),
        store_root: store.root.display().to_string(),
        items,
        skipped: parsed.skipped,
        applied: vec![],
    };
    save_plan(store, &plan)?;
    Ok(plan)
}

// ---- apply -----------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Resolve {
    /// Near duplicates and conflicts become a separate new note. The existing note is untouched.
    NewFile,
    /// Replace the body of the matched note (compare-and-swap on its hash from the preview).
    Replace,
}

#[derive(Debug, Clone, Default)]
pub struct ApplyOpts {
    /// Item ids (or unique prefixes). None applies every NEW item.
    pub only: Option<Vec<String>>,
    pub resolve: Option<Resolve>,
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplyReport {
    pub plan: String,
    pub dry_run: bool,
    pub written: Vec<Applied>,
    pub skipped: Vec<(String, String)>,
    pub failed: Vec<(String, String)>,
}

fn clamp_updated(created: &str, updated: &str) -> String {
    use chrono::DateTime;
    match (
        DateTime::parse_from_rfc3339(created),
        DateTime::parse_from_rfc3339(updated),
    ) {
        (Ok(c), Ok(u)) if u < c => created.to_string(),
        _ => updated.to_string(),
    }
}

fn render_new(c: &Candidate, id: &str) -> String {
    let now = now_ts();
    let created = c.created.clone().unwrap_or_else(|| now.clone());
    let updated = clamp_updated(&created, c.updated.as_deref().unwrap_or(&created));
    let source = format!("import:{}", c.adapter);
    let mut fm = format!("title: {}\nkind: {}\n", doc::scalar(c.title.trim()), c.kind);
    if !c.tags.is_empty() {
        let mut t = c.tags.clone();
        if !t.iter().any(|x| x == "imported") {
            t.push("imported".into());
        }
        fm.push_str(&format!("tags: {}\n", doc::flow_list(&t)));
    } else {
        fm.push_str("tags: [imported]\n");
    }
    if let Some(r) = &c.repo {
        fm.push_str(&format!("repo: {}\n", doc::scalar(r)));
    }
    fm.push_str(&format!(
        "source: {}\ncreated: {created}\nupdated: {updated}\n",
        doc::scalar(&source)
    ));
    if let Some(cf) = &c.confidence {
        fm.push_str(&format!("confidence: {cf}\n"));
    }
    fm.push_str(&format!(
        "imported_from: {}\nid: {id}\nschema: {}\n",
        doc::scalar(&c.import_key),
        doc::SCHEMA
    ));
    doc::render(&fm, &format!("{}\n", c.body.trim_end()))
}

fn rescan(c: &Candidate) -> bool {
    !scan_candidate(c).is_empty()
}

/// Write the chosen items. Never overwrites a file unless `Resolve::Replace` was asked for
/// that specific item, and then only if the file still has the hash seen at preview time.
pub fn apply(store: &Store, plan_id: Option<&str>, opts: &ApplyOpts) -> Result<ApplyReport> {
    let mut plan = load_plan(store, plan_id)?;
    let mut rep = ApplyReport {
        plan: plan.id.clone(),
        dry_run: opts.dry_run,
        written: vec![],
        skipped: vec![],
        failed: vec![],
    };

    let explicit: Option<HashSet<usize>> = match &opts.only {
        Some(keys) => {
            let mut s = HashSet::new();
            for k in keys {
                s.insert(resolve_item(&plan.items, k)?);
            }
            Some(s)
        }
        None => None,
    };
    let mode = opts.resolve.unwrap_or(Resolve::NewFile);
    check_source(&format!("import:{}", plan.adapter))?;

    let _g = if opts.dry_run {
        None
    } else {
        Some(store.lock()?)
    };
    let mut current = if opts.dry_run {
        vec![]
    } else {
        classify::load_existing(store)
    };
    let done: HashSet<String> = plan.applied.iter().map(|a| a.item.clone()).collect();

    for idx in 0..plan.items.len() {
        let it = plan.items[idx].clone();
        let picked = explicit
            .as_ref()
            .map(|s| s.contains(&idx))
            .unwrap_or(it.class == Class::New);
        if !picked {
            continue;
        }
        let skip =
            |rep: &mut ApplyReport, why: &str| rep.skipped.push((it.id.clone(), why.to_string()));
        if done.contains(&it.id) {
            skip(&mut rep, "already applied from this plan");
            continue;
        }
        match it.class {
            Class::Duplicate => {
                skip(&mut rep, "exact duplicate of an existing memory");
                continue;
            }
            Class::Refused => {
                skip(&mut rep, "refused: looks like a secret, cannot be applied");
                continue;
            }
            Class::Invalid => {
                skip(&mut rep, it.note.as_deref().unwrap_or("invalid"));
                continue;
            }
            _ => {}
        }
        let Some(c) = it.candidate.clone() else {
            skip(&mut rep, "no candidate stored");
            continue;
        };
        if rescan(&c) {
            skip(&mut rep, "refused: looks like a secret");
            continue;
        }
        if opts.dry_run {
            let how = match (it.class, mode) {
                (Class::New, _) | (_, Resolve::NewFile) => {
                    format!("new file {}", it.target.clone().unwrap_or_default())
                }
                (_, Resolve::Replace) => format!(
                    "replace {}",
                    it.matched
                        .as_ref()
                        .map(|m| m.path.clone())
                        .unwrap_or_default()
                ),
            };
            rep.written.push(Applied {
                item: it.id.clone(),
                path: how,
                mode: "dry-run".into(),
                at: now_ts(),
            });
            continue;
        }
        // The store may have changed since the preview: re-check before writing.
        let (now_class, _) = classify::classify(&c, &current);
        if now_class == Class::Duplicate {
            skip(
                &mut rep,
                "now an exact duplicate (the store changed since the preview)",
            );
            continue;
        }
        if it.class == Class::New && explicit.is_none() && now_class != Class::New {
            skip(
                &mut rep,
                "no longer new (the store changed since the preview); preview again",
            );
            continue;
        }
        let res = if it.class == Class::New || mode == Resolve::NewFile {
            write_new(
                store,
                &c,
                it.target
                    .as_deref()
                    .unwrap_or(&format!("memory/{}", c.path)),
                &mut current,
            )
        } else {
            replace(store, &c, it.matched.as_ref())
        };
        match res {
            Ok((path, m)) => {
                let a = Applied {
                    item: it.id.clone(),
                    path,
                    mode: m,
                    at: now_ts(),
                };
                plan.applied.push(a.clone());
                rep.written.push(a);
            }
            Err(e) => rep.failed.push((it.id.clone(), e.to_string())),
        }
    }
    if !opts.dry_run && !rep.written.is_empty() {
        save_plan(store, &plan)?;
    }
    Ok(rep)
}

fn write_new(
    store: &Store,
    c: &Candidate,
    target: &str,
    current: &mut Vec<Existing>,
) -> Result<(String, String)> {
    let under = target.strip_prefix("memory/").unwrap_or(target);
    let mut n = 1;
    loop {
        let name = if n == 1 {
            under.to_string()
        } else {
            under.replacen(".md", &format!("-{n}.md"), 1)
        };
        let rel = store.resolve("memory", &name, true)?;
        let id = format!("mem_{}", ulid::Ulid::generate());
        let content = render_new(c, &id);
        match write_atomic(&store.abs(&rel), content.as_bytes(), &Expect::Absent) {
            Ok(hash) => {
                let _ = store.index_path(&rel);
                current.push(Existing::build(
                    rel.clone(),
                    Some(id),
                    c.title.clone(),
                    Some(c.import_key.clone()),
                    c.body.clone(),
                    Some(hash),
                    false,
                ));
                return Ok((rel, "new-file".into()));
            }
            Err(Error::Exists(_)) if n < 50 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

fn replace(store: &Store, c: &Candidate, m: Option<&Match>) -> Result<(String, String)> {
    let m = m.ok_or_else(|| Error::Invalid("nothing to replace".into()))?;
    if m.in_batch {
        return Err(Error::Invalid(
            "the match is another item of this import; use new-file".into(),
        ));
    }
    let want = m
        .file_hash
        .clone()
        .ok_or_else(|| Error::Invalid("no hash recorded for the matched note".into()))?;
    let d = store.read_rel(&m.path)?;
    if d.hash != want {
        return Err(Error::Conflict(m.path.clone()));
    }
    let raw = std::fs::read_to_string(store.abs(&m.path))?;
    let p = doc::parse(&raw);
    let Some(rawfm) = p.raw_fm else {
        return Err(Error::Invalid(format!(
            "{} has no front matter; use new-file",
            m.path
        )));
    };
    if let Some(n) =
        p.fm.as_ref()
            .and_then(|f| f.get("schema"))
            .and_then(|v| v.as_i64())
    {
        if n > doc::SCHEMA {
            return Err(Error::FutureSchema(m.path.clone(), n));
        }
    }
    let now = now_ts();
    let updated = c.updated.clone().unwrap_or(now);
    let src = format!("import:{}", c.adapter);
    let mut set: Vec<(&str, String)> =
        vec![("updated", updated), ("last_source", doc::scalar(&src))];
    // union of tags, only rewritten when something is added
    let mut tags: Vec<String> =
        p.fm.as_ref()
            .and_then(|f| f.get("tags"))
            .and_then(|t| t.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
    let before = tags.len();
    for t in &c.tags {
        if !tags.contains(t) {
            tags.push(t.clone());
        }
    }
    if tags.len() != before {
        set.push(("tags", doc::flow_list(&tags)));
    }
    let fm = doc::edit_keys(
        &rawfm,
        &set,
        &[("imported_from", doc::scalar(&c.import_key))],
    );
    let content = doc::render(&fm, &format!("{}\n", c.body.trim_end()));
    write_atomic(&store.abs(&m.path), content.as_bytes(), &Expect::Hash(want))?;
    let _ = store.index_path(&m.path);
    Ok((m.path.clone(), "replace".into()))
}

// ---- reports ---------------------------------------------------------------------------------

fn clip(s: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    if lines.len() <= max_lines {
        return s.trim_end().to_string();
    }
    format!(
        "{}\n... ({} more lines; `musterbook import show --id <id>`)",
        lines[..max_lines].join("\n"),
        lines.len() - max_lines
    )
}

/// Human-readable review of a plan. `full` shows whole diffs and bodies.
pub fn render_text(plan: &Plan, full: bool) -> String {
    let mut o = String::new();
    let counts = plan.counts();
    o.push_str(&format!(
        "import plan {}  ({} <- {})\n",
        plan.id, plan.adapter, plan.input
    ));
    o.push_str("dry run: nothing has been written to your memory folder\n");
    let order = [
        Class::New,
        Class::Duplicate,
        Class::NearDuplicate,
        Class::Conflict,
        Class::Refused,
        Class::Invalid,
    ];
    let parts: Vec<String> = order
        .iter()
        .filter_map(|c| {
            counts
                .get(c.label())
                .map(|n| format!("{n} {}", c.label().to_lowercase()))
        })
        .collect();
    o.push_str(&format!(
        "{} candidate(s): {}",
        plan.items.len(),
        if parts.is_empty() {
            "none".into()
        } else {
            parts.join(" · ")
        }
    ));
    if !plan.skipped.is_empty() {
        o.push_str(&format!("   (+{} skipped)", plan.skipped.len()));
    }
    o.push_str("\n\n");
    for it in &plan.items {
        let sim = match (&it.class, &it.matched) {
            (Class::NearDuplicate | Class::Conflict, Some(m)) => {
                format!(" {:.0}%", m.similarity * 100.0)
            }
            _ => String::new(),
        };
        o.push_str(&format!(
            "  {}  {:<9}{:<4} {}\n",
            it.id,
            it.class.label(),
            sim,
            it.title
        ));
        match it.class {
            Class::New => {
                if let Some(t) = &it.target {
                    o.push_str(&format!("      -> {t}\n"));
                }
                if let Some(c) = &it.candidate {
                    let body = if full {
                        c.body.clone()
                    } else {
                        clip(&c.body, 4)
                    };
                    for l in body.lines() {
                        o.push_str(&format!("      + {l}\n"));
                    }
                }
            }
            Class::Duplicate => {
                if let Some(m) = &it.matched {
                    o.push_str(&format!("      = same as {} (not applied)\n", m.path));
                }
            }
            Class::NearDuplicate | Class::Conflict => {
                if let Some(m) = &it.matched {
                    let sym = if it.class == Class::Conflict {
                        "!="
                    } else {
                        "~="
                    };
                    o.push_str(&format!("      {sym} {} ({})\n", m.path, m.reason));
                }
                if let Some(d) = &it.diff {
                    let d = if full {
                        d.trim_end().to_string()
                    } else {
                        clip(d, 14)
                    };
                    for l in d.lines() {
                        o.push_str(&format!("      {l}\n"));
                    }
                }
            }
            Class::Refused => {
                for f in &it.findings {
                    o.push_str(&format!("      ! {} in {} (line {}); the value is not shown and nothing was stored\n", f.kind, f.field, f.line));
                }
            }
            Class::Invalid => o.push_str(&format!(
                "      ! {}\n",
                it.note.clone().unwrap_or_default()
            )),
        }
    }
    if !plan.skipped.is_empty() {
        o.push_str("\nskipped:\n");
        for s in &plan.skipped {
            o.push_str(&format!("  {}: {}\n", s.origin, s.reason));
        }
    }
    let n_new = plan.count(Class::New);
    o.push_str(&format!(
        "\nnext:\n  musterbook import apply {}            write the {n_new} NEW item(s)\n  musterbook import apply {} --only <id>[,<id>] [--resolve new-file|replace]   pick items, incl. near-duplicates and conflicts\n",
        plan.id, plan.id
    ));
    o
}

/// Compact JSON summary for the read-only `memory.import_preview` MCP tool.
pub fn summary_json(plan: &Plan, include_diffs: bool, max_items: usize) -> Value {
    let items: Vec<Value> = plan
        .items
        .iter()
        .take(max_items)
        .map(|i| {
            let mut v = json!({"id": i.id, "class": i.class, "title": i.title, "origin": i.origin, "target": i.target});
            if let Some(m) = &i.matched {
                v["matches"] = json!({"path": m.path, "similarity": (m.similarity * 100.0).round() / 100.0, "reason": m.reason});
            }
            if !i.findings.is_empty() {
                v["findings"] = json!(i.findings.iter().map(|f| json!({"kind": f.kind, "field": f.field, "line": f.line})).collect::<Vec<_>>());
            }
            if include_diffs {
                if let Some(d) = &i.diff {
                    v["diff"] = json!(clip(d, 40));
                }
            }
            if let (Class::New, Some(c)) = (&i.class, &i.candidate) {
                v["preview"] = json!(clip(&c.body, 3));
            }
            v
        })
        .collect();
    json!({
        "plan": plan.id, "adapter": plan.adapter, "input": plan.input, "made_at": plan.made_at,
        "counts": plan.counts(), "total": plan.items.len(), "shown": items.len(), "applied": plan.applied.len(),
        "skipped": plan.skipped.len(),
        "items": items,
        "note": "Read-only. Applying an import is a human step: `musterbook import apply` in a terminal."
    })
}
