//! Source adapters: turn a foreign export or config folder into candidate memories.
//!
//! An adapter only reads. It never touches the store. Each one splits its input into
//! `Candidate`s (one durable note each) and reports what it skipped and why.
use crate::doc;
use crate::error::{Error, Result};
use crate::store::{KINDS, MAX_BODY};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod agents_md;
mod claude_code;
mod cursor;
mod markdown;
mod mem0;

/// One note proposed for import.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Candidate {
    /// `c-` plus 8 hex characters, derived from adapter, origin, title and body.
    pub id: String,
    pub adapter: String,
    /// Human-readable place it came from, e.g. `myproj/CLAUDE.md#Testing`.
    pub origin: String,
    /// Stable key for re-imports, stored as `imported_from` in the written note.
    pub import_key: String,
    pub title: String,
    pub body: String,
    pub kind: String,
    pub tags: Vec<String>,
    /// RFC 3339 with offset, when the source knows it.
    pub created: Option<String>,
    pub updated: Option<String>,
    pub confidence: Option<String>,
    /// Scope the written note to one repository (normalised remote URL or path); None is global.
    #[serde(default)]
    pub repo: Option<String>,
    /// Suggested path under memory/ (the apply step makes it unique).
    pub path: String,
}

/// Something an adapter looked at but did not turn into a candidate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Skip {
    pub origin: String,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct Parsed {
    pub candidates: Vec<Candidate>,
    pub skipped: Vec<Skip>,
}

#[derive(Debug, Clone, Default)]
pub struct ParseOpts {
    /// `markdown` adapter on a single file: auto | file | bullets | headings.
    pub split: Option<String>,
    /// Stamp every candidate (used by `musterbook sync --import-drift`): kind, extra tags, repo scope,
    /// the folder under memory/ to plan them into, and the `import:<label>` source.
    pub stamp: Option<Stamp>,
}

#[derive(Debug, Clone, Default)]
pub struct Stamp {
    pub kind: String,
    pub tags: Vec<String>,
    pub repo: Option<String>,
    pub folder: String,
    pub label: String,
}

pub struct AdapterInfo {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub summary: &'static str,
    pub input: &'static str,
}

pub const ADAPTERS: &[AdapterInfo] = &[
    AdapterInfo {
        name: "claude-code",
        aliases: &["claude", "claudemd"],
        summary: "Claude Code memory: CLAUDE.md, CLAUDE.local.md, .claude/rules/*.md and auto memory topic files",
        input: "a CLAUDE.md file, a project folder, ~/.claude, or an auto memory folder (~/.claude/projects/<p>/memory)",
    },
    AdapterInfo {
        name: "agents-md",
        aliases: &["codex", "agents"],
        summary: "AGENTS.md and AGENTS.override.md (Codex, Cursor, Claude Code and others read these)",
        input: "an AGENTS.md file, a repository folder, or ~/.codex",
    },
    AdapterInfo {
        name: "cursor",
        aliases: &["cursor-rules"],
        summary: "Cursor project rules: .cursor/rules/**/*.mdc and the legacy .cursorrules file",
        input: "a project folder, a .cursor/rules folder, one .mdc file or a .cursorrules file",
    },
    AdapterInfo {
        name: "mem0",
        aliases: &["json", "jsonl"],
        summary: "Mem0 memory export (get_all results) and generic JSON / JSONL lists of memories",
        input: "a .json file ({\"results\": [...]} or a bare array) or a .jsonl file",
    },
    AdapterInfo {
        name: "markdown",
        aliases: &["md", "basic-memory", "obsidian", "text"],
        summary: "Markdown folders (Basic Memory, Obsidian, plain notes) and pasted memory lists (ChatGPT / Claude.ai text)",
        input: "a folder of .md files, or one .md/.txt file (split with --split bullets|headings|file)",
    },
];

pub fn canonical_name(name: &str) -> Option<&'static str> {
    let n = name.trim().to_ascii_lowercase();
    ADAPTERS
        .iter()
        .find(|a| a.name == n || a.aliases.contains(&n.as_str()))
        .map(|a| a.name)
}

pub fn parse(adapter: &str, path: &Path, opts: &ParseOpts) -> Result<Parsed> {
    let name = canonical_name(adapter).ok_or_else(|| {
        Error::Invalid(format!(
            "unknown adapter {adapter:?}; choose one of: {}",
            ADAPTERS
                .iter()
                .map(|a| a.name)
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })?;
    if !path.exists() {
        return Err(Error::NotFound(path.display().to_string()));
    }
    let mut p = match name {
        "claude-code" => claude_code::parse(path)?,
        "agents-md" => agents_md::parse(path)?,
        "cursor" => cursor::parse(path)?,
        "mem0" => mem0::parse(path)?,
        "markdown" => markdown::parse(path, opts)?,
        _ => unreachable!(),
    };
    finish(&mut p, name, opts.stamp.as_ref());
    Ok(p)
}

/// Fill ids and suggested paths, drop empties, keep order stable.
fn finish(p: &mut Parsed, adapter: &str, stamp: Option<&Stamp>) {
    let mut kept = Vec::new();
    for mut c in std::mem::take(&mut p.candidates) {
        c.body = c.body.trim().to_string();
        c.title = one_line(&c.title, 200);
        if c.body.is_empty() {
            p.skipped.push(Skip {
                origin: c.origin.clone(),
                reason: "empty".into(),
            });
            continue;
        }
        if !KINDS.contains(&c.kind.as_str()) {
            c.kind = "fact".into();
        }
        c.tags = clean_tags(std::mem::take(&mut c.tags));
        c.adapter = adapter.to_string();
        c.id = candidate_id(adapter, &c.import_key, &c.title, &c.body);
        // Adapters may suggest a path (folder structure of the source); else the title decides.
        let hint = std::mem::take(&mut c.path);
        let slug = if hint.trim_matches('/').is_empty() {
            doc::slug(&c.title)
        } else {
            hint.trim_matches('/').to_string()
        };
        let slug = if slug.is_empty() {
            "note".to_string()
        } else {
            slug
        };
        c.path = format!("imports/{adapter}/{slug}.md");
        if let Some(st) = stamp {
            c.kind = st.kind.clone();
            for t in &st.tags {
                if !c.tags.contains(t) {
                    c.tags.push(t.clone());
                }
            }
            c.repo = st.repo.clone();
            c.path = format!("{}/{slug}.md", st.folder.trim_matches('/'));
            c.adapter = st.label.clone();
        }
        kept.push(c);
    }
    p.candidates = kept;
}

pub fn candidate_id(adapter: &str, key: &str, title: &str, body: &str) -> String {
    let h =
        crate::atomic::hash_bytes(format!("{adapter}\u{0}{key}\u{0}{title}\u{0}{body}").as_bytes());
    format!("c-{}", &h[..8])
}

pub fn too_large(c: &Candidate) -> bool {
    c.body.len() > MAX_BODY
}

// ---- shared helpers ------------------------------------------------------------------------

pub fn one_line(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max.saturating_sub(1)).collect();
    if let Some(i) = cut.rfind(' ') {
        if i > max / 2 {
            cut.truncate(i);
        }
    }
    format!("{}…", cut.trim_end_matches([' ', ',', ';', ':', '.']))
}

/// Make a tag fit `^[a-z0-9][a-z0-9_/-]{0,39}$`; None if nothing usable remains.
pub fn tag(s: &str) -> Option<String> {
    let mut out = String::new();
    for c in s
        .trim()
        .trim_start_matches('#')
        .chars()
        .flat_map(|c| c.to_lowercase())
    {
        if c.is_ascii_alphanumeric() || c == '_' || c == '/' {
            out.push(c);
        } else if (c == '-' || c.is_whitespace() || c == '.') && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches(['-', '/', '_']).chars().take(40).collect();
    let out = out.trim_end_matches(['-', '/']).to_string();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

pub fn clean_tags(tags: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in tags {
        if let Some(t) = tag(&t) {
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out.truncate(31);
    out
}

/// Parse a timestamp in the formats real exports use and render RFC 3339 with an offset.
/// Naive times and bare dates are taken as UTC.
pub fn norm_ts(s: &str) -> Option<String> {
    use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat};
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(d) = DateTime::parse_from_rfc3339(s) {
        return Some(d.to_rfc3339_opts(SecondsFormat::Secs, true));
    }
    for f in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%d %H:%M:%S%.f",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M",
    ] {
        if let Ok(n) = NaiveDateTime::parse_from_str(s, f) {
            return Some(n.and_utc().to_rfc3339_opts(SecondsFormat::Secs, true));
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Some(
            d.and_hms_opt(0, 0, 0)?
                .and_utc()
                .to_rfc3339_opts(SecondsFormat::Secs, true),
        );
    }
    // "2026-01-15T10:30:00+0000" style offsets
    if let Ok(d) = DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%z") {
        return Some(d.to_rfc3339_opts(SecondsFormat::Secs, true));
    }
    if let Ok(n) = s.parse::<f64>() {
        return epoch_ts(n);
    }
    None
}

pub fn epoch_ts(n: f64) -> Option<String> {
    use chrono::{DateTime, SecondsFormat};
    let secs = if n > 1e11 { n / 1000.0 } else { n };
    if !(1e8..4e9).contains(&secs) {
        return None;
    }
    DateTime::from_timestamp(secs as i64, 0).map(|d| d.to_rfc3339_opts(SecondsFormat::Secs, true))
}

pub fn mtime_ts(p: &Path) -> Option<String> {
    use chrono::{DateTime, Local, SecondsFormat};
    let m = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(DateTime::<Local>::from(m).to_rfc3339_opts(SecondsFormat::Secs, true))
}

/// Front matter value helpers (front matter parsed by `doc::parse`).
pub fn fm_str(fm: &Option<serde_json::Value>, keys: &[&str]) -> Option<String> {
    let fm = fm.as_ref()?;
    for k in keys {
        match fm.get(*k) {
            Some(serde_json::Value::String(s)) if !s.trim().is_empty() => {
                return Some(s.trim().to_string())
            }
            Some(serde_json::Value::Number(n)) => return Some(n.to_string()),
            _ => {}
        }
    }
    None
}

pub fn fm_list(fm: &Option<serde_json::Value>, keys: &[&str]) -> Vec<String> {
    let Some(fm) = fm.as_ref() else { return vec![] };
    for k in keys {
        match fm.get(*k) {
            Some(serde_json::Value::Array(a)) => {
                return a
                    .iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect();
            }
            Some(serde_json::Value::String(s)) => {
                return s
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter(|x| !x.is_empty())
                    .map(|x| x.to_string())
                    .collect();
            }
            _ => {}
        }
    }
    vec![]
}

pub fn read_text(p: &Path) -> Result<String> {
    let b = std::fs::read(p)?;
    Ok(String::from_utf8_lossy(&b).to_string())
}

const SKIP_DIRS: [&str; 10] = [
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    "vendor",
    ".venv",
    "venv",
    "__pycache__",
    ".trash",
];

/// Walk `dir` collecting files whose name satisfies `want`, skipping dot-dirs listed in
/// SKIP_DIRS (and Obsidian's `.obsidian`). Sorted, depth-limited, never follows symlinks.
pub fn walk(dir: &Path, max_depth: usize, want: &dyn Fn(&Path, &str) -> bool) -> Vec<PathBuf> {
    fn go(
        dir: &Path,
        depth: usize,
        max: usize,
        want: &dyn Fn(&Path, &str) -> bool,
        out: &mut Vec<PathBuf>,
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut es: Vec<_> = rd.flatten().collect();
        es.sort_by_key(|e| e.file_name());
        for e in es {
            let name = e.file_name().to_string_lossy().to_string();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let p = e.path();
            if ft.is_dir() {
                if depth < max && !SKIP_DIRS.contains(&name.as_str()) && name != ".obsidian" {
                    go(&p, depth + 1, max, want, out);
                }
            } else if ft.is_file() && want(&p, &name) {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    go(dir, 0, max_depth, want, &mut out);
    out
}

/// `<root dir name>/<relative path>` label used in titles and import keys.
pub fn label(root: &Path, file: &Path) -> String {
    let base = if root.is_file() {
        root.parent().unwrap_or(root)
    } else {
        root
    };
    let base = base.canonicalize().unwrap_or_else(|_| base.to_path_buf());
    let f = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let rel = f
        .strip_prefix(&base)
        .unwrap_or(&f)
        .to_string_lossy()
        .replace('\\', "/");
    let name = base
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        rel
    } else {
        format!("{name}/{rel}")
    }
}

// ---- section splitting for instruction files -----------------------------------------------

#[derive(Debug, Clone)]
pub struct Section {
    pub heading: String,
    pub text: String,
}

/// Split Markdown instructions at H2 headings (outside code fences). Text before the first H2
/// becomes a section named after the H1, or `fallback` when there is no H1.
/// A file with no H2 yields one section.
pub fn sections(body: &str, fallback: &str) -> Vec<Section> {
    let mut h1: Option<String> = None;
    let mut out: Vec<Section> = Vec::new();
    let mut cur_head: Option<String> = None;
    let mut cur = String::new();
    let mut fenced = false;
    let flush =
        |head: Option<String>, text: &mut String, out: &mut Vec<Section>, h1: &Option<String>| {
            let t = text.trim();
            if !t.is_empty() {
                let heading = head
                    .or_else(|| h1.clone())
                    .unwrap_or_else(|| fallback.to_string());
                out.push(Section {
                    heading,
                    text: t.to_string(),
                });
            }
            text.clear();
        };
    for line in body.lines() {
        let tl = line.trim_start();
        if tl.starts_with("```") || tl.starts_with("~~~") {
            fenced = !fenced;
        }
        if !fenced {
            if let Some(h) = line.strip_prefix("## ") {
                let head = cur_head.take();
                flush(head, &mut cur, &mut out, &h1);
                cur_head = Some(h.trim().trim_matches('#').trim().to_string());
                continue;
            }
            if h1.is_none() && cur_head.is_none() {
                if let Some(h) = line.strip_prefix("# ") {
                    h1 = Some(h.trim().to_string());
                    continue; // the H1 is the document title, not note text
                }
            }
        }
        cur.push_str(line);
        cur.push('\n');
    }
    let head = cur_head.take();
    flush(head, &mut cur, &mut out, &h1);
    out
}

/// `<root>/<file path>` label -> `<root>/<file-path-slug>` hint, with the heading slug appended.
pub fn path_hint(label: &str, heading: &str) -> String {
    let (root, rest) = label.split_once('/').unwrap_or(("", label));
    let rest = rest.rsplit_once('.').map(|x| x.0).unwrap_or(rest);
    let file = doc::slug(&format!("{rest}-{heading}"));
    let root = doc::slug(root);
    if root.is_empty() {
        file
    } else {
        format!("{root}/{file}")
    }
}

/// Build candidates from an instruction-style Markdown file (CLAUDE.md, AGENTS.md, ...).
pub fn instruction_candidates(
    adapter: &str,
    root: &Path,
    file: &Path,
    kind: &str,
    extra_tags: &[&str],
    scope_note: Option<&str>,
) -> Result<Parsed> {
    let text = read_text(file)?;
    let parsed = doc::parse(&text);
    let lab = label(root, file);
    let ts = mtime_ts(file);
    let fallback = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "notes".into());
    let mut out = Parsed::default();
    if let Some(e) = &parsed.error {
        out.skipped.push(Skip {
            origin: lab.clone(),
            reason: format!("front matter not readable ({e}); treated the whole file as text"),
        });
    }
    // On a bad front matter block `parsed.body` is the full text, so the file is still imported.
    let secs = sections(&parsed.body, &fallback);
    if secs.is_empty() {
        out.skipped.push(Skip {
            origin: lab,
            reason: "empty".into(),
        });
        return Ok(out);
    }
    for s in secs {
        let mut body = s.text.clone();
        if let Some(n) = scope_note {
            body = format!("_{n}_\n\n{body}");
        }
        out.candidates.push(Candidate {
            id: String::new(),
            adapter: adapter.into(),
            origin: format!("{lab}#{}", s.heading),
            import_key: format!("{adapter}:{lab}#{}", doc::slug(&s.heading)),
            title: format!("{lab}: {}", s.heading),
            body,
            kind: kind.into(),
            tags: extra_tags.iter().map(|t| t.to_string()).collect(),
            created: ts.clone(),
            updated: ts.clone(),
            confidence: None,
            repo: None,
            path: path_hint(&lab, &s.heading),
        });
    }
    Ok(out)
}

pub fn merge(into: &mut Parsed, from: Parsed) {
    into.candidates.extend(from.candidates);
    into.skipped.extend(from.skipped);
}

/// True when `file` lives under `<home>/<sub>` (e.g. `.claude`, `.codex`).
pub fn under_home(file: &Path, sub: &str) -> bool {
    let Some(h) = dirs::home_dir() else {
        return false;
    };
    let f = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    let base = h.join(sub);
    let base = base.canonicalize().unwrap_or(base);
    f.starts_with(base)
}

/// Humanize a file stem: `react-patterns` -> `react patterns`.
pub fn humanize(stem: &str) -> String {
    // dates, ids and already-styled names ("2026-12-10", "Project Notes") are kept as written
    if stem.chars().any(|c| c.is_uppercase() || c.is_whitespace())
        || stem
            .chars()
            .next()
            .map(|c| c.is_ascii_digit())
            .unwrap_or(true)
    {
        return stem.trim().to_string();
    }
    stem.replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
