//! The store: a Musterbook root folder (default ~/Musterbook) with memory/, skills/ and routines/,
//! optional read-only extra roots (e.g. a plan folder), and a derived index in the user cache.
use crate::atomic::{hash_bytes, write_atomic, Expect, LockGuard};
use crate::doc;
use crate::error::{Error, Result};
use crate::index::{Hit, Index, SearchOpts, SyncStats};
use crate::paths::{self, Env, ExtraRoot};
use crate::redact;
use serde::Serialize;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// Folders Musterbook owns inside the root.
pub const OWNED: [&str; 3] = ["memory", "skills", "routines"];
/// Every corpus that can be searched: the owned ones plus `plans` from extra read-only roots.
pub const CORPORA: [&str; 4] = ["memory", "skills", "routines", "plans"];
pub const MAX_BODY: usize = 256 * 1024;
/// The five contract kinds, plus two Musterbook extensions: `rule` (standing instructions that
/// `musterbook sync` writes into each agent's own file) and `handoff` (a note one agent leaves for the next).
pub const KINDS: [&str; 7] = [
    "fact",
    "preference",
    "project",
    "person",
    "decision",
    "rule",
    "handoff",
];

#[derive(Debug, Clone)]
pub struct Store {
    pub root: PathBuf,
    /// Base cache directory; this root's cache is `<cache_base>/<hash of root>`.
    pub cache_base: PathBuf,
    /// Extra read-only roots to index (plans), from `.musterbook.toml` and `MUSTERBOOK_EXTRA_ROOTS`.
    pub extra: Vec<ExtraRoot>,
    /// Problem found while reading the config, reported by `doctor`.
    pub config_error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct WriteReq {
    /// Change this existing note in place (a `mem_` id, or its path) instead of creating or
    /// replacing one. Needs `overwrite`.
    pub id: Option<String>,
    /// Path relative to memory/ (e.g. "projects/exeat.md"). Derived from the title when None.
    pub path: Option<String>,
    pub title: String,
    pub body: String,
    pub kind: Option<String>,
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub confidence: Option<String>,
    /// Provenance: conv_/run_ id, "user", "cli", "mcp:<client>".
    pub source: String,
    pub agent: Option<String>,
    /// Scope this note to one repository: a git remote URL or a path (normalised on write).
    /// None means global.
    pub repo: Option<String>,
    pub overwrite: bool,
    /// For overwrite: refuse unless the file still has this content hash.
    pub expected_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WriteResult {
    pub path: String,
    pub id: String,
    pub hash: String,
    pub created: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppendResult {
    pub path: String,
    pub hash: String,
    pub front_matter_added: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Document {
    pub path: String,
    pub front_matter: Option<Value>,
    pub body: String,
    pub hash: String,
    pub parse_error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SkillWriteReq {
    /// kebab-case; equals the directory name. May be empty when `body` is a full SKILL.md that
    /// carries `name` in its own front matter.
    pub name: String,
    /// Required unless the front matter inside `body` supplies it.
    pub description: Option<String>,
    /// Markdown instructions, or a whole SKILL.md document (front matter is then merged, not nested).
    pub body: String,
    pub version: Option<String>,
    pub tags: Vec<String>,
    pub tools: Vec<String>,
    pub approvals: Vec<String>,
    pub policy: Option<String>,
    pub source: String,
    pub overwrite: bool,
    pub expected_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillWriteResult {
    pub path: String,
    pub name: String,
    pub hash: String,
    pub created: bool,
}

/// One note as `memory.list` tells it.
#[derive(Debug, Clone, Serialize)]
pub struct NoteSummary {
    /// Null for a note written by hand without front matter.
    pub id: Option<String>,
    pub path: String,
    pub title: String,
    pub kind: String,
    pub agent: Option<String>,
    pub source: Option<String>,
    pub repo: Option<String>,
    pub created: Option<String>,
    /// From the front matter, or else when the file last changed.
    pub updated: Option<String>,
    /// How the note begins, on one line, without a heading that repeats the title.
    pub preview: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MemoryDeleteResult {
    pub path: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillDeleteResult {
    pub path: String,
    pub name: String,
    pub deleted: bool,
    /// True when the (now empty) skills/<name>/ directory was removed too.
    pub removed_dir: bool,
    /// Resource files that were left in place (only SKILL.md is deleted).
    pub kept_resources: Vec<String>,
}

/// `source` must match the shared pattern: conv_/run_/tc_ id, user, cli, mcp:<client> or import:<x>.
pub fn check_source(s: &str) -> Result<()> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"^(conv_[0-9A-Za-z]{4,32}|run_[0-9A-Za-z]{4,32}|tc_[0-9A-Za-z]{2,32}|user|cli|mcp:[A-Za-z0-9._-]{1,64}|import:.{1,150})$").unwrap());
    if re.is_match(s) {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "source {s:?} must be a conv_/run_/tc_ id, user, cli, mcp:<client> or import:<what>"
        )))
    }
}

/// When a note without front matter was made, as far as the file says.
fn created_from(abs: &Path, now: &str) -> String {
    fs::metadata(abs)
        .ok()
        .and_then(|m| m.modified().ok())
        .map(crate::ts::local_string)
        .unwrap_or_else(|| now.to_string())
}

pub fn now_ts() -> String {
    crate::ts::now_local_string()
}

/// Content root: `--root`, else `$MUSTERBOOK_HOME`, else `~/Musterbook`.
pub fn default_root(flag: Option<&Path>) -> PathBuf {
    paths::resolve_root(flag, &Env::from_process())
}

impl Store {
    /// Open a root with the cache and extra roots resolved from the process environment.
    pub fn open(root: impl Into<PathBuf>) -> Store {
        Store::open_with_env(root, &Env::from_process())
    }

    pub fn open_with_env(root: impl Into<PathBuf>, env: &Env) -> Store {
        let root = env.expand(&root.into());
        let (extra, config_error) = match paths::extra_roots(&root, env) {
            Ok(e) => (e, None),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        Store {
            root,
            cache_base: paths::cache_base(env),
            extra,
            config_error,
        }
    }

    /// Use a different base cache directory (tests, embedding).
    pub fn with_cache_base(mut self, base: impl Into<PathBuf>) -> Store {
        self.cache_base = base.into();
        self
    }

    /// This root's cache directory: index.sqlite (+ WAL/SHM), musterbook.lock and a `root` marker file.
    pub fn cache_dir(&self) -> PathBuf {
        paths::root_cache_dir(&self.cache_base, &self.root)
    }
    pub fn index_file(&self) -> PathBuf {
        self.cache_dir().join("index.sqlite")
    }
    pub fn lock(&self) -> Result<LockGuard> {
        LockGuard::acquire(&self.cache_dir().join("musterbook.lock"))
    }

    fn ensure_cache(&self) -> Result<()> {
        let dir = self.cache_dir();
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
        }
        // marker so a person can tell which root a cache folder belongs to
        let marker = dir.join("root");
        let want = format!("{}\n", paths::stable_abs(&self.root).display());
        if fs::read_to_string(&marker).ok().as_deref() != Some(want.as_str()) {
            let _ = fs::write(&marker, want);
        }
        Ok(())
    }

    /// Corpora that exist here: the owned ones, plus extra-root corpora (e.g. "plans").
    pub fn corpora(&self) -> Vec<String> {
        let mut v: Vec<String> = OWNED.iter().map(|s| s.to_string()).collect();
        for e in &self.extra {
            let c = e.corpus();
            if !v.contains(&c) {
                v.push(c);
            }
        }
        v
    }

    /// (index prefix, directory) for each extra root. With one root of a kind the prefix is the
    /// corpus ("plans"); with several, each gets "plans/<folder name>[-n]".
    pub fn extra_mounts(&self) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        let mut used = std::collections::HashSet::new();
        for e in &self.extra {
            let c = e.corpus();
            let n = self.extra.iter().filter(|x| x.corpus() == c).count();
            let mut prefix = if n == 1 {
                c.clone()
            } else {
                let name = e
                    .path
                    .file_name()
                    .map(|s| doc::slug(&s.to_string_lossy()))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "root".into());
                format!("{c}/{name}")
            };
            let mut i = 2;
            while !used.insert(prefix.clone()) {
                prefix = format!("{prefix}-{i}");
                i += 1;
            }
            out.push((prefix, e.path.clone()));
        }
        out
    }

    /// Create the folder layout and an empty index. Idempotent; never touches existing files.
    /// Only memory/, skills/ and routines/ are created; extra roots are never created or written.
    pub fn init(&self) -> Result<()> {
        for d in OWNED {
            fs::create_dir_all(self.root.join(d))?;
        }
        self.ensure_cache()?;
        self.sync_index()?;
        Ok(())
    }

    // ---- paths -----------------------------------------------------------------------------

    /// Normalise a user-supplied relative path into "<corpus>/<...>.md", rejecting traversal,
    /// dotfiles and symlinks. `slugify` forces lowercase-kebab components (for new files).
    pub fn resolve(&self, corpus: &str, input: &str, slugify: bool) -> Result<String> {
        let mut s = input.trim().replace('\\', "/");
        if let Some(r) = s.strip_prefix(&format!("{corpus}/")) {
            s = r.to_string();
        }
        if s.is_empty() || s.starts_with('/') || s.contains('\0') {
            return Err(Error::InvalidPath(input.to_string()));
        }
        let mut comps: Vec<String> = Vec::new();
        for c in s.split('/') {
            if c.is_empty()
                || c == "."
                || c == ".."
                || c.starts_with('.')
                || c.chars().any(|ch| ch.is_control())
            {
                return Err(Error::InvalidPath(input.to_string()));
            }
            comps.push(c.to_string());
        }
        let last = comps.pop().unwrap();
        let (stem, ext) = match last.rsplit_once('.') {
            Some((s, e)) if e.eq_ignore_ascii_case("md") => (s.to_string(), "md"),
            _ => (last.clone(), "md"),
        };
        let mut out: Vec<String> = Vec::new();
        for c in comps {
            out.push(if slugify { doc::slug(&c) } else { c });
        }
        let stem = if slugify { doc::slug(&stem) } else { stem };
        if stem.is_empty() || out.iter().any(|c| c.is_empty()) {
            return Err(Error::InvalidPath(input.to_string()));
        }
        out.push(format!("{stem}.{ext}"));
        let rel = format!("{corpus}/{}", out.join("/"));
        if rel.len() > 200 {
            return Err(Error::InvalidPath(format!("{input} (too long)")));
        }
        self.refuse_symlinks(&rel)?;
        Ok(rel)
    }

    fn refuse_symlinks(&self, rel: &str) -> Result<()> {
        let mut p = self.root.clone();
        for c in rel.split('/') {
            p.push(c);
            if let Ok(m) = fs::symlink_metadata(&p) {
                if m.file_type().is_symlink() {
                    return Err(Error::InvalidPath(format!("{rel} (symlink)")));
                }
            }
        }
        Ok(())
    }

    /// Filesystem path for an index path. `plans/...` maps into the extra root it came from.
    pub fn abs(&self, rel: &str) -> PathBuf {
        let mounts = self.extra_mounts();
        let mut best: Option<&(String, PathBuf)> = None;
        for m in &mounts {
            let inside = rel == m.0 || rel.starts_with(&format!("{}/", m.0));
            if inside && best.map(|b| m.0.len() > b.0.len()).unwrap_or(true) {
                best = Some(m);
            }
        }
        if let Some((prefix, dir)) = best {
            let rest = rel[prefix.len()..].trim_start_matches('/');
            return if rest.is_empty() {
                dir.clone()
            } else {
                dir.join(rest)
            };
        }
        self.root.join(rel)
    }

    /// True if an index path belongs to an extra (read-only) root.
    pub fn is_extra(&self, rel: &str) -> bool {
        !OWNED.contains(&rel.split('/').next().unwrap_or(""))
    }

    /// All indexable files, as root-relative paths with forward slashes.
    pub fn scan(&self) -> Vec<String> {
        fn walk(dir: &Path, rel: &str, out: &mut Vec<String>, skills: bool, depth: usize) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            let mut entries: Vec<_> = rd.flatten().collect();
            entries.sort_by_key(|e| e.file_name());
            for e in entries {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let Ok(ft) = e.file_type() else { continue };
                let r = format!("{rel}/{name}");
                if ft.is_dir() && depth < 8 {
                    walk(&e.path(), &r, out, skills, depth + 1);
                } else if ft.is_file() && name.ends_with(".md") {
                    if skills && name != "SKILL.md" {
                        continue;
                    }
                    out.push(r);
                }
            }
        }
        let mut out = Vec::new();
        for c in OWNED {
            walk(&self.root.join(c), c, &mut out, c == "skills", 0);
        }
        for (prefix, dir) in self.extra_mounts() {
            // an extra root of kind plan: every .md file, any depth
            walk(&dir, &prefix, &mut out, false, 0);
        }
        out
    }

    pub fn is_indexable(&self, rel: &str) -> bool {
        let mut it = rel.split('/');
        let Some(c) = it.next() else { return false };
        (OWNED.contains(&c) || self.extra.iter().any(|e| e.corpus() == c))
            && rel.ends_with(".md")
            && !rel.split('/').any(|p| p.starts_with('.'))
            && (c != "skills" || rel.ends_with("/SKILL.md"))
    }

    /// Hidden temp files left by a crashed writer, in the owned folders (extra roots are never written).
    pub fn leftover_temps(&self) -> Vec<PathBuf> {
        fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() && depth < 8 && !crate::atomic::is_tmp_name(&name) {
                    walk(&e.path(), out, depth + 1);
                } else if ft.is_file() && crate::atomic::is_tmp_name(&name) {
                    out.push(e.path());
                }
            }
        }
        let mut out = Vec::new();
        for c in OWNED {
            walk(&self.root.join(c), &mut out, 0);
        }
        out.sort();
        out
    }

    // ---- index -----------------------------------------------------------------------------

    pub fn index(&self) -> Result<Index> {
        self.ensure_cache()?;
        Index::open(&self.cache_dir())
    }

    pub fn sync_index(&self) -> Result<SyncStats> {
        let files: Vec<(String, PathBuf)> = self
            .scan()
            .into_iter()
            .map(|r| {
                let a = self.abs(&r);
                (r, a)
            })
            .collect();
        self.index()?.sync(&files)
    }

    pub fn index_path(&self, rel: &str) -> Result<()> {
        self.index()?.index_path(rel, &self.abs(rel))
    }

    /// Delete this root's cache directory (index.sqlite and WAL/SHM, lock) and rebuild from the files.
    /// The Markdown files are the only source of truth, so nothing is lost.
    pub fn reindex(&self) -> Result<SyncStats> {
        let dir = self.cache_dir();
        for f in ["index.sqlite", "index.sqlite-wal", "index.sqlite-shm"] {
            let _ = fs::remove_file(dir.join(f));
        }
        self.sync_index()
    }

    /// Remove this root's whole cache directory.
    pub fn clear_cache(&self) -> Result<()> {
        match fs::remove_dir_all(self.cache_dir()) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn search(&self, q: &str, o: &SearchOpts) -> Result<Vec<Hit>> {
        self.sync_index()?;
        self.index()?.search(q, o)
    }

    // ---- reading ---------------------------------------------------------------------------

    pub fn read_rel(&self, rel: &str) -> Result<Document> {
        let bytes = fs::read(self.abs(rel)).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::NotFound(rel.to_string())
            } else {
                e.into()
            }
        })?;
        let text = String::from_utf8_lossy(&bytes).to_string();
        let p = doc::parse(&text);
        Ok(Document {
            path: rel.to_string(),
            front_matter: p.fm,
            body: p.body,
            hash: hash_bytes(&bytes),
            parse_error: p.error,
        })
    }

    /// Read by id (mem_…, or a skill/routine name), or by path relative to the root or to a corpus.
    pub fn read(&self, key: &str, corpora: &[&str]) -> Result<Document> {
        let key = key.trim();
        if key.starts_with("mem_") || key.starts_with("plan_") {
            self.sync_index()?;
            if let Some(p) = self.index()?.path_for_id(key)? {
                return self.read_rel(&p);
            }
            return Err(Error::NotFound(key.to_string()));
        }
        for c in corpora {
            if *c == "skills" {
                let name = key
                    .trim_start_matches("skills/")
                    .trim_end_matches("/SKILL.md");
                if !name.contains('/') && !name.is_empty() && !name.starts_with('.') {
                    let rel = format!("skills/{name}/SKILL.md");
                    if self.abs(&rel).is_file() {
                        self.refuse_symlinks(&rel)?;
                        return self.read_rel(&rel);
                    }
                }
            } else if let Ok(rel) = self.resolve(c, key, false) {
                if self.abs(&rel).is_file() {
                    return self.read_rel(&rel);
                }
            }
        }
        Err(Error::NotFound(key.to_string()))
    }

    // ---- writing ---------------------------------------------------------------------------

    fn guard_secrets(&self, pairs: &[(&str, &str)]) -> Result<()> {
        let mut f = Vec::new();
        for (field, text) in pairs {
            f.extend(redact::scan(field, text));
        }
        if f.is_empty() {
            Ok(())
        } else {
            Err(Error::Secret(f))
        }
    }

    fn validate_req(&self, r: &WriteReq) -> Result<()> {
        if r.title.trim().is_empty() || r.title.len() > 200 || r.title.contains('\n') {
            return Err(Error::Invalid(
                "title must be 1-200 characters on one line".into(),
            ));
        }
        if r.body.len() > MAX_BODY {
            return Err(Error::TooLarge(format!(
                "body is {} bytes, max {MAX_BODY}",
                r.body.len()
            )));
        }
        check_source(&r.source)?;
        if let Some(k) = &r.kind {
            if !KINDS.contains(&k.as_str()) {
                return Err(Error::Invalid(format!(
                    "kind must be one of {}",
                    KINDS.join(", ")
                )));
            }
        }
        if let Some(c) = &r.confidence {
            if !["high", "medium", "low"].contains(&c.as_str()) {
                return Err(Error::Invalid(
                    "confidence must be high, medium or low".into(),
                ));
            }
        }
        for t in &r.tags {
            let ok = !t.is_empty()
                && t.len() <= 40
                && t.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_/-".contains(c));
            if !ok {
                return Err(Error::Invalid(format!(
                    "tag {t:?} must be lowercase [a-z0-9_/-], max 40"
                )));
            }
        }
        let mut sec: Vec<(&str, &str)> = vec![
            ("title", &r.title),
            ("body", &r.body),
            ("source", &r.source),
        ];
        for t in &r.tags {
            sec.push(("tags", t));
        }
        for l in &r.links {
            sec.push(("links", l));
        }
        if let Some(x) = &r.repo {
            if x.trim().is_empty() || x.len() > 300 || x.chars().any(|c| c.is_control()) {
                return Err(Error::Invalid(
                    "repo must be 1-300 characters on one line".into(),
                ));
            }
            sec.push(("repo", x));
        }
        self.guard_secrets(&sec)
    }

    /// Create (or, with `overwrite`, replace) a memory file. Atomic; never overwrites by default.
    pub fn write_memory(&self, r: &WriteReq) -> Result<WriteResult> {
        self.validate_req(r)?;
        if let Some(key) = &r.id {
            return self.change_memory(key, r);
        }
        let name = r.path.clone().unwrap_or_else(|| doc::slug(&r.title));
        let rel = self.resolve("memory", &name, true)?;
        let abs = self.abs(&rel);
        let _g = self.lock()?;
        let now = now_ts();
        let mut id = format!("mem_{}", ulid::Ulid::generate());
        let mut created = now.clone();
        let mut expect = Expect::Absent;
        let mut was_new = true;
        match fs::read(&abs) {
            Ok(bytes) => {
                if !r.overwrite {
                    return Err(Error::Exists(rel));
                }
                let p = doc::parse(&String::from_utf8_lossy(&bytes));
                if let Some(fm) = &p.fm {
                    if let Some(n) = fm.get("schema").and_then(|v| v.as_i64()) {
                        if n > doc::SCHEMA {
                            return Err(Error::FutureSchema(rel, n));
                        }
                    }
                    if let Some(v) = fm.get("id").and_then(|v| v.as_str()) {
                        id = v.to_string();
                    }
                    if let Some(v) = fm.get("created").and_then(|v| v.as_str()) {
                        created = v.to_string();
                    }
                }
                let cur = hash_bytes(&bytes);
                if let Some(h) = &r.expected_hash {
                    if *h != cur {
                        return Err(Error::Conflict(rel));
                    }
                }
                expect = Expect::Hash(cur);
                was_new = false;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if r.expected_hash.is_some() {
                    return Err(Error::NotFound(rel));
                }
            }
            Err(e) => return Err(e.into()),
        }
        // Canonical key order (DESIGN.md): title, kind, tags, agent, repo, source, last_source, created,
        // updated, confidence, links, supersedes, id, schema.
        let mut fm = format!(
            "title: {}\nkind: {}\n",
            doc::scalar(r.title.trim()),
            r.kind.as_deref().unwrap_or("fact")
        );
        if !r.tags.is_empty() {
            fm.push_str(&format!("tags: {}\n", doc::flow_list(&r.tags)));
        }
        if let Some(a) = &r.agent {
            fm.push_str(&format!("agent: {}\n", doc::scalar(a)));
        }
        if let Some(x) = &r.repo {
            fm.push_str(&format!(
                "repo: {}\n",
                doc::scalar(&crate::repo::normalize(x))
            ));
        }
        fm.push_str(&format!(
            "source: {}\ncreated: {created}\nupdated: {now}\n",
            doc::scalar(r.source.trim())
        ));
        if let Some(c) = &r.confidence {
            fm.push_str(&format!("confidence: {c}\n"));
        }
        if !r.links.is_empty() {
            fm.push_str(&format!("links: {}\n", doc::flow_list(&r.links)));
        }
        fm.push_str(&format!("id: {id}\nschema: {}\n", doc::SCHEMA));
        let mut body = r.body.trim_end().to_string();
        body.push('\n');
        let content = doc::render(&fm, &body);
        let hash = write_atomic(&abs, content.as_bytes(), &expect)?;
        let _ = self.index_path(&rel);
        Ok(WriteResult {
            path: rel,
            id,
            hash,
            created: was_new,
        })
    }

    /// Every note under `memory/`, newest first.
    pub fn list_memory(&self) -> Vec<NoteSummary> {
        let mut out: Vec<(i64, NoteSummary)> = Vec::new();
        for rel in self.scan() {
            if !rel.starts_with("memory/") {
                continue;
            }
            let abs = self.abs(&rel);
            // Gone since the scan, or not readable: the rest are still listed.
            let Ok(bytes) = fs::read(&abs) else { continue };
            let text = String::from_utf8_lossy(&bytes);
            let a = doc::analyze(&rel, &text);
            let p = doc::parse(&text);
            let fm = p.fm.unwrap_or(Value::Null);
            let s = |k: &str| fm[k].as_str().map(String::from);
            let updated = a.updated.or_else(|| s("created")).or_else(|| {
                let t = fs::metadata(&abs).ok()?.modified().ok()?;
                Some(crate::ts::local_string(t))
            });
            let at = updated
                .as_deref()
                .and_then(crate::ts::parse_rfc3339)
                .map_or(0, |t| t.unix_timestamp());
            let note = NoteSummary {
                id: s("id").filter(|i| i.starts_with("mem_")),
                kind: a.kind.unwrap_or_else(|| "fact".into()),
                agent: s("agent"),
                source: s("source"),
                repo: s("repo"),
                created: s("created"),
                updated,
                preview: doc::preview(&p.body, &a.title),
                title: a.title,
                path: rel,
            };
            out.push((at, note));
        }
        out.sort_by(|(a, x), (b, y)| b.cmp(a).then_with(|| x.path.cmp(&y.path)));
        out.into_iter().map(|(_, n)| n).collect()
    }

    /// `memory/...` for a key that is a `mem_` id or a path.
    fn memory_rel(&self, key: &str) -> Result<String> {
        let rel = if key.starts_with("mem_") {
            self.sync_index()?;
            self.index()?
                .path_for_id(key)?
                .ok_or_else(|| Error::NotFound(key.to_string()))?
        } else {
            self.resolve("memory", key, false)?
        };
        if !rel.starts_with("memory/") {
            return Err(Error::InvalidPath(format!("{rel} is not under memory/")));
        }
        self.refuse_symlinks(&rel)?;
        Ok(rel)
    }

    /// New words for a note that exists. Its path, id, `source` and every front matter key the
    /// request doesn't set stay; `last_source` says who changed it. A person's own change
    /// (`source: user`) leaves `agent` as it was, so the note still says where it came from.
    fn change_memory(&self, key: &str, r: &WriteReq) -> Result<WriteResult> {
        let rel = self.memory_rel(key)?;
        if !r.overwrite {
            return Err(Error::Exists(rel));
        }
        let abs = self.abs(&rel);
        let _g = self.lock()?;
        let bytes = fs::read(&abs).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::NotFound(rel.clone())
            } else {
                e.into()
            }
        })?;
        let cur = hash_bytes(&bytes);
        if r.expected_hash.as_ref().is_some_and(|h| *h != cur) {
            return Err(Error::Conflict(rel));
        }
        let p = doc::parse(&String::from_utf8_lossy(&bytes));
        if let Some(e) = &p.error {
            return Err(Error::Invalid(format!(
                "{rel}: {e}; fix it before changing it"
            )));
        }
        let fm = p.fm.clone().unwrap_or(Value::Null);
        if let Some(n) = fm["schema"].as_i64().filter(|n| *n > doc::SCHEMA) {
            return Err(Error::FutureSchema(rel, n));
        }
        let now = now_ts();
        let source = r.source.trim();
        let mut set: Vec<(&str, String)> = vec![
            ("updated", now.clone()),
            ("last_source", doc::scalar(source)),
        ];
        if fm["title"].as_str() != Some(r.title.trim()) {
            set.push(("title", doc::scalar(r.title.trim())));
        }
        if let Some(k) = &r.kind {
            set.push(("kind", k.clone()));
        }
        if !r.tags.is_empty() {
            set.push(("tags", doc::flow_list(&r.tags)));
        }
        if !r.links.is_empty() {
            set.push(("links", doc::flow_list(&r.links)));
        }
        if let Some(c) = &r.confidence {
            set.push(("confidence", c.clone()));
        }
        if let Some(x) = &r.repo {
            set.push(("repo", doc::scalar(&crate::repo::normalize(x))));
        }
        if let Some(a) = r.agent.as_ref().filter(|_| source != "user") {
            set.push(("agent", doc::scalar(a)));
        }
        let id = fm["id"]
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| format!("mem_{}", ulid::Ulid::generate()));
        let raw = match &p.raw_fm {
            Some(raw) => raw.clone(),
            None => format!("title: {}\nkind: fact\n", doc::scalar(r.title.trim())),
        };
        let raw = doc::edit_keys(
            &raw,
            &set,
            &[
                ("source", doc::scalar(source)),
                ("created", created_from(&abs, &now)),
                ("id", id.clone()),
                ("schema", doc::SCHEMA.to_string()),
            ],
        );
        let content = doc::render(&raw, &format!("{}\n", r.body.trim_end()));
        if let Some(e) = doc::parse(&content).error {
            return Err(Error::Invalid(format!("{rel}: {e}")));
        }
        let hash = write_atomic(&abs, content.as_bytes(), &Expect::Hash(cur))?;
        let _ = self.index_path(&rel);
        Ok(WriteResult {
            path: rel,
            id,
            hash,
            created: false,
        })
    }

    /// Append text to an existing memory file, touching only `updated`/`last_source`/`agent` in the
    /// front matter. Compare-and-swap with retries so a concurrent external edit is never lost.
    pub fn append_memory(
        &self,
        key: &str,
        text: &str,
        source: &str,
        agent: Option<&str>,
        expected_hash: Option<&str>,
    ) -> Result<AppendResult> {
        if text.trim().is_empty() {
            return Err(Error::Invalid("text is empty".into()));
        }
        if text.len() > MAX_BODY {
            return Err(Error::TooLarge(format!("text is {} bytes", text.len())));
        }
        check_source(source)?;
        self.guard_secrets(&[("text", text), ("source", source)])?;
        let rel = if key.starts_with("mem_") {
            self.sync_index()?;
            self.index()?
                .path_for_id(key)?
                .ok_or_else(|| Error::NotFound(key.to_string()))?
        } else {
            self.resolve("memory", key, false)?
        };
        if !rel.starts_with("memory/") {
            return Err(Error::InvalidPath(format!("{rel} is not under memory/")));
        }
        let abs = self.abs(&rel);
        let _g = self.lock()?;
        for attempt in 0..6 {
            let bytes = fs::read(&abs).map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Error::NotFound(rel.clone())
                } else {
                    e.into()
                }
            })?;
            let cur = hash_bytes(&bytes);
            if let Some(h) = expected_hash {
                if attempt == 0 && h != cur {
                    return Err(Error::Conflict(rel));
                }
            }
            let full = String::from_utf8_lossy(&bytes).to_string();
            let p = doc::parse(&full);
            if let Some(e) = &p.error {
                return Err(Error::Invalid(format!(
                    "{rel}: {e}; fix it before appending"
                )));
            }
            if let Some(n) =
                p.fm.as_ref()
                    .and_then(|f| f.get("schema"))
                    .and_then(|v| v.as_i64())
            {
                if n > doc::SCHEMA {
                    return Err(Error::FutureSchema(rel, n));
                }
            }
            let now = now_ts();
            // append keeps the original `source` and records the appender in `last_source`
            // (decided Dec 11). A note without `source` gets one from this append.
            let mut set: Vec<(&str, String)> = vec![
                ("updated", now.clone()),
                ("last_source", doc::scalar(source.trim())),
            ];
            if let Some(a) = agent {
                set.push(("agent", doc::scalar(a)));
            }
            let has_source = p.fm.as_ref().and_then(|f| f.get("source")).is_some();
            let mut body = p.body.trim_end().to_string();
            if !body.is_empty() {
                body.push_str("\n\n");
            }
            body.push_str(text.trim_end());
            body.push('\n');
            let (fm_text, added) = match &p.raw_fm {
                Some(raw) => {
                    let missing = [
                        ("schema", doc::SCHEMA.to_string()),
                        ("id", format!("mem_{}", ulid::Ulid::generate())),
                    ];
                    let mut missing = missing.to_vec();
                    if !has_source {
                        missing.push(("source", doc::scalar(source.trim())));
                    }
                    (doc::edit_keys(raw, &set, &missing), false)
                }
                None => {
                    let stem = std::path::Path::new(&rel)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("note")
                        .to_string();
                    let title = doc::first_h1(&p.body).unwrap_or(stem);
                    let created = created_from(&abs, &now);
                    let mut fm = format!(
                        "title: {}\nkind: fact\nsource: {}\ncreated: {created}\n",
                        doc::scalar(&title),
                        doc::scalar(source.trim())
                    );
                    fm = doc::edit_keys(&fm, &set, &[]);
                    fm.push_str(&format!(
                        "id: mem_{}\nschema: {}\n",
                        ulid::Ulid::generate(),
                        doc::SCHEMA
                    ));
                    (fm, true)
                }
            };
            let content = doc::render(&fm_text, &body);
            match write_atomic(&abs, content.as_bytes(), &Expect::Hash(cur)) {
                Ok(hash) => {
                    let _ = self.index_path(&rel);
                    return Ok(AppendResult {
                        path: rel,
                        hash,
                        front_matter_added: added,
                    });
                }
                Err(Error::Conflict(_)) if attempt < 5 => continue, // an external editor won the race; redo on top of it
                Err(e) => return Err(e),
            }
        }
        Err(Error::Conflict(rel))
    }

    // ---- skills ----------------------------------------------------------------------------

    pub fn list_skills(&self) -> Vec<Value> {
        let mut out = Vec::new();
        let Ok(rd) = fs::read_dir(self.root.join("skills")) else {
            return out;
        };
        let mut dirs: Vec<_> = rd
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .collect();
        dirs.sort_by_key(|e| e.file_name());
        for d in dirs {
            let name = d.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let rel = format!("skills/{name}/SKILL.md");
            let Ok(doc) = self.read_rel(&rel) else {
                continue;
            };
            let fm = doc.front_matter.clone().unwrap_or(json!({}));
            let mut v = json!({
                "name": fm.get("name").cloned().unwrap_or(json!(name)),
                "description": fm.get("description").cloned().unwrap_or(json!("")),
                "path": rel,
            });
            for k in ["tools", "approvals", "policy", "version", "tags"] {
                if let Some(x) = fm.get(k) {
                    v[k] = x.clone();
                }
            }
            if let Some(e) = &doc.parse_error {
                v["parse_error"] = json!(e);
            }
            out.push(v);
        }
        out
    }

    pub fn skill_resources(&self, name: &str) -> Vec<String> {
        fn walk(dir: &Path, rel: &str, out: &mut Vec<String>, depth: usize) {
            let Ok(rd) = fs::read_dir(dir) else { return };
            let mut es: Vec<_> = rd.flatten().collect();
            es.sort_by_key(|e| e.file_name());
            for e in es {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with('.') {
                    continue;
                }
                let r = if rel.is_empty() {
                    n.clone()
                } else {
                    format!("{rel}/{n}")
                };
                match e.file_type() {
                    Ok(t) if t.is_dir() && depth < 4 => walk(&e.path(), &r, out, depth + 1),
                    Ok(t) if t.is_file() && r != "SKILL.md" => out.push(r),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.root.join("skills").join(name), "", &mut out, 0);
        out
    }

    fn skill_name_ok(name: &str) -> Result<()> {
        if name.is_empty() || doc::slug(name) != name {
            return Err(Error::Invalid(format!(
                "skill name {name:?} must be kebab-case ([a-z0-9-], max 64), e.g. \"split-check\""
            )));
        }
        Ok(())
    }

    /// Create (or, with `overwrite`, replace) `skills/<name>/SKILL.md`. Atomic, never overwrites by
    /// default, optional compare-and-swap on `expected_hash`, secrets refused (the whole rendered
    /// document is scanned before anything is written), front matter validated against the skill
    /// schema. On overwrite the existing front matter is the base: keys the request (and any front
    /// matter inside `body`) does not set are kept, including unknown keys. Precedence: explicit
    /// request field > front matter inside body > existing file. Other files in the skill folder
    /// are never touched.
    pub fn write_skill(&self, r: &SkillWriteReq) -> Result<SkillWriteResult> {
        use serde_yaml_ng::{Mapping, Value as Y};
        check_source(&r.source)?;
        if r.body.len() > MAX_BODY {
            return Err(Error::TooLarge(format!(
                "body is {} bytes, max {MAX_BODY}",
                r.body.len()
            )));
        }
        fn mapping_of(raw: &str) -> Option<Mapping> {
            match serde_yaml_ng::from_str::<Y>(raw) {
                Ok(Y::Mapping(m)) => Some(m),
                Ok(Y::Null) => Some(Mapping::new()),
                _ => None,
            }
        }
        fn key(m: &Mapping, k: &str) -> Option<String> {
            m.get(k).and_then(|v| v.as_str()).map(String::from)
        }
        // A body that is itself a SKILL.md (leading block is a mapping with name/description):
        // merge its front matter instead of nesting a second block. Any other leading `---` block
        // (a horizontal rule, notes) stays part of the body.
        let mut inner = Mapping::new();
        let mut body = r.body.clone();
        if let Ok((Some(raw), rest)) = doc::split(&r.body) {
            match mapping_of(raw) {
                Some(m) if m.contains_key("name") || m.contains_key("description") => {
                    inner = m;
                    body = rest.to_string();
                }
                None if raw
                    .lines()
                    .any(|l| l.starts_with("name:") || l.starts_with("description:")) =>
                {
                    return Err(Error::Invalid(
                        "front matter inside body: not a valid YAML mapping".into(),
                    ));
                }
                _ => {}
            }
        }
        let name = if r.name.trim().is_empty() {
            key(&inner, "name").unwrap_or_default()
        } else {
            r.name.trim().to_string()
        };
        Self::skill_name_ok(&name)?;
        if let Some(n) = key(&inner, "name") {
            if n != name {
                return Err(Error::Invalid(format!(
                    "name {name:?} does not match the name {n:?} in the front matter of body"
                )));
            }
        }
        // Keep leading indentation (code blocks); drop only leading blank lines and trailing space.
        let body = body.trim_start_matches(['\n', '\r']).trim_end().to_string();
        if body.trim().is_empty() {
            return Err(Error::Invalid("body is empty".into()));
        }

        let rel = format!("skills/{name}/SKILL.md");
        self.refuse_symlinks(&rel)?;
        let abs = self.abs(&rel);
        let _g = self.lock()?;
        let now = now_ts();
        let mut expect = Expect::Absent;
        let mut was_new = true;
        let mut source = r.source.clone();
        let mut last_source: Option<String> = None;
        let mut merged = Mapping::new();
        let managed = ["source", "last_source", "updated", "schema"];
        match fs::read(&abs) {
            Ok(bytes) => {
                if !r.overwrite {
                    return Err(Error::Exists(rel));
                }
                let p = doc::parse(&String::from_utf8_lossy(&bytes));
                if let Some(fm) = &p.fm {
                    if let Some(n) = fm.get("schema").and_then(|v| v.as_i64()) {
                        if n > doc::SCHEMA {
                            return Err(Error::FutureSchema(rel, n));
                        }
                    }
                    // keep the original provenance; record the editor in last_source
                    if let Some(v) = fm.get("source").and_then(|v| v.as_str()) {
                        if v != r.source {
                            last_source = Some(r.source.clone());
                        }
                        source = v.to_string();
                    }
                }
                if let Some(raw) = p.raw_fm.as_deref() {
                    match mapping_of(raw) {
                        Some(m) => merged = m,
                        None => {
                            return Err(Error::Invalid(format!(
                                "{rel}: existing front matter is not a valid YAML mapping; fix or delete it first"
                            )))
                        }
                    }
                }
                let cur = hash_bytes(&bytes);
                if let Some(h) = &r.expected_hash {
                    if *h != cur {
                        return Err(Error::Conflict(rel));
                    }
                }
                expect = Expect::Hash(cur);
                was_new = false;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if r.expected_hash.is_some() {
                    return Err(Error::NotFound(rel));
                }
            }
            Err(e) => return Err(e.into()),
        }
        for (k, v) in inner {
            merged.insert(k, v);
        }
        for k in managed {
            merged.remove(k);
        }
        let mut set = |k: &str, v: Y| {
            merged.insert(Y::String(k.into()), v);
        };
        let strs = |v: &[String]| Y::Sequence(v.iter().cloned().map(Y::String).collect());
        set("name", Y::String(name.clone()));
        if let Some(d) = &r.description {
            set("description", Y::String(d.trim().to_string()));
        }
        if let Some(v) = &r.version {
            set("version", Y::String(v.clone()));
        }
        for (k, v) in [
            ("tags", &r.tags),
            ("tools", &r.tools),
            ("approvals", &r.approvals),
        ] {
            if !v.is_empty() {
                set(k, strs(v));
            }
        }
        if let Some(p) = &r.policy {
            set("policy", Y::String(p.clone()));
        }
        // the schema wants a string version; keep `2` as "2"
        if let Some(v) = merged.get_mut("version") {
            match v {
                Y::Number(n) => *v = Y::String(n.to_string()),
                Y::Bool(b) => *v = Y::String(b.to_string()),
                _ => {}
            }
        }
        let description = key(&merged, "description")
            .map(|d| d.trim().to_string())
            .unwrap_or_default();
        if description.is_empty()
            || description.chars().count() > 1024
            || description.contains('\n')
        {
            return Err(Error::Invalid(
                "description is required: 1-1024 characters on one line".into(),
            ));
        }
        merged.insert("description".into(), Y::String(description));

        // Render: canonical order for known keys, then unknown keys in order, then managed keys.
        fn kv(k: &Y, v: &Y) -> String {
            if let (Y::String(ks), true) = (
                k,
                matches!(k, Y::String(s) if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')),
            ) {
                match v {
                    Y::String(s) => return format!("{ks}: {}\n", doc::scalar(s)),
                    Y::Sequence(a) if a.iter().all(|x| x.is_string()) => {
                        let items: Vec<String> = a
                            .iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect();
                        return format!("{ks}: {}\n", doc::flow_list(&items));
                    }
                    _ => {}
                }
            }
            let mut m = Mapping::new();
            m.insert(k.clone(), v.clone());
            serde_yaml_ng::to_string(&m).unwrap_or_default()
        }
        let canon = [
            "name",
            "description",
            "version",
            "tags",
            "tools",
            "approvals",
            "policy",
        ];
        let mut fm = String::new();
        for k in canon {
            if let Some(v) = merged.get(k) {
                fm.push_str(&kv(&Y::String(k.into()), v));
            }
        }
        for (k, v) in &merged {
            if !k.as_str().is_some_and(|s| canon.contains(&s)) {
                fm.push_str(&kv(k, v));
            }
        }
        fm.push_str(&format!("source: {}\n", doc::scalar(&source)));
        if let Some(l) = &last_source {
            fm.push_str(&format!("last_source: {}\n", doc::scalar(l)));
        }
        fm.push_str(&format!("updated: {now}\nschema: {}\n", doc::SCHEMA));

        // scan everything that will land on disk, preserved keys included
        self.guard_secrets(&[("front matter", &fm), ("body", &body)])?;
        // The scanner works per line and a flow list is one line, so also scan every key and
        // scalar on its own (list items and nested values included), plus the managed keys.
        fn leaves(v: &Y, out: &mut Vec<String>) {
            match v {
                Y::Null => {}
                Y::Bool(b) => out.push(b.to_string()),
                Y::Number(n) => out.push(n.to_string()),
                Y::String(s) => out.push(s.clone()),
                Y::Sequence(a) => a.iter().for_each(|x| leaves(x, out)),
                Y::Mapping(m) => {
                    for (k, x) in m {
                        leaves(k, out);
                        leaves(x, out);
                    }
                }
                Y::Tagged(t) => leaves(&t.value, out),
            }
        }
        let mut parts = Vec::new();
        leaves(&Y::Mapping(merged.clone()), &mut parts);
        parts.push(source.clone());
        parts.extend(last_source.clone());
        let pairs: Vec<(&str, &str)> = parts.iter().map(|t| ("front matter", t.as_str())).collect();
        self.guard_secrets(&pairs)?;

        // validate what we are about to write
        let parsed = doc::parse(&doc::render(&fm, "x\n"));
        let fmv = parsed
            .fm
            .ok_or_else(|| Error::Invalid(parsed.error.unwrap_or_default()))?;
        let problems = crate::schema::validate(crate::schema::DocType::Skill, &fmv);
        if !problems.is_empty() {
            return Err(Error::Invalid(format!(
                "skill front matter: {}",
                problems.join("; ")
            )));
        }
        let content = doc::render(&fm, &format!("{body}\n"));
        let hash = write_atomic(&abs, content.as_bytes(), &expect)?;
        let _ = self.index_path(&rel);
        Ok(SkillWriteResult {
            path: rel,
            name,
            hash,
            created: was_new,
        })
    }

    /// Delete `skills/<name>/SKILL.md`. The folder is removed only if nothing else is in it; resource
    /// files are never deleted. With `expected_hash`, refuses if the file changed since it was read.
    pub fn delete_skill(
        &self,
        name: &str,
        expected_hash: Option<&str>,
    ) -> Result<SkillDeleteResult> {
        let name = name.trim().trim_start_matches("skills/");
        Self::skill_name_ok(name)?;
        let rel = format!("skills/{name}/SKILL.md");
        self.refuse_symlinks(&rel)?;
        let abs = self.abs(&rel);
        let _g = self.lock()?;
        let bytes = fs::read(&abs).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::NotFound(rel.clone())
            } else {
                e.into()
            }
        })?;
        if let Some(h) = expected_hash {
            if h != hash_bytes(&bytes) {
                return Err(Error::Conflict(rel));
            }
        }
        fs::remove_file(&abs)?;
        let dir = abs.parent().unwrap().to_path_buf();
        let kept = self.skill_resources(name);
        let removed_dir = kept.is_empty() && fs::remove_dir(&dir).is_ok();
        let _ = self.index_path(&rel);
        Ok(SkillDeleteResult {
            path: rel,
            name: name.to_string(),
            deleted: true,
            removed_dir,
            kept_resources: kept,
        })
    }

    /// Delete one note under `memory/`, by id or path. With `expected_hash`, refuses if the file
    /// changed since it was read.
    pub fn delete_memory(
        &self,
        key: &str,
        expected_hash: Option<&str>,
    ) -> Result<MemoryDeleteResult> {
        let rel = self.memory_rel(key)?;
        let abs = self.abs(&rel);
        let _g = self.lock()?;
        let bytes = fs::read(&abs).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                Error::NotFound(rel.clone())
            } else {
                e.into()
            }
        })?;
        if let Some(h) = expected_hash {
            if h != hash_bytes(&bytes) {
                return Err(Error::Conflict(rel));
            }
        }
        fs::remove_file(&abs)?;
        let _ = self.index_path(&rel);
        Ok(MemoryDeleteResult {
            path: rel,
            deleted: true,
        })
    }

    // ---- scaffolding for `musterbook add skill|routine` ---------------------------------------

    pub fn add_skill(
        &self,
        name: &str,
        description: &str,
        body: &str,
        overwrite: bool,
    ) -> Result<String> {
        let n = doc::slug(name);
        if n.is_empty() || n != name {
            return Err(Error::Invalid(format!(
                "skill name must be kebab-case, e.g. {:?}",
                n
            )));
        }
        self.guard_secrets(&[("description", description), ("body", body)])?;
        let rel = format!("skills/{n}/SKILL.md");
        self.refuse_symlinks(&rel)?;
        // Canonical skill order: name, description, version, tools, approvals, policy, schema.
        let fm = format!(
            "name: {n}\ndescription: {}\nschema: {}\n",
            doc::scalar(description),
            doc::SCHEMA
        );
        let content = doc::render(&fm, &format!("{}\n", body.trim_end()));
        let _g = self.lock()?;
        let exp = if overwrite && self.abs(&rel).exists() {
            Expect::Any
        } else {
            Expect::Absent
        };
        write_atomic(&self.abs(&rel), content.as_bytes(), &exp)?;
        let _ = self.index_path(&rel);
        Ok(rel)
    }

    pub fn add_routine(
        &self,
        name: &str,
        schedule: &str,
        skill: Option<&str>,
        body: &str,
        overwrite: bool,
    ) -> Result<String> {
        let n = doc::slug(name);
        if n.is_empty() || n != name {
            return Err(Error::Invalid(format!(
                "routine name must be kebab-case, e.g. {:?}",
                n
            )));
        }
        self.guard_secrets(&[("body", body)])?;
        let rel = format!("routines/{n}.md");
        self.refuse_symlinks(&rel)?;
        // Canonical routine order: name, schedule, enabled, skill, agent, approval, schema.
        let mut fm = format!(
            "name: {n}\nschedule: {}\nenabled: true\n",
            doc::scalar(schedule)
        );
        if let Some(s) = skill {
            fm.push_str(&format!("skill: {}\n", doc::scalar(s)));
        }
        fm.push_str(&format!(
            "agent: default\napproval: ask\nschema: {}\n",
            doc::SCHEMA
        ));
        let content = doc::render(&fm, &format!("{}\n", body.trim_end()));
        let _g = self.lock()?;
        let exp = if overwrite && self.abs(&rel).exists() {
            Expect::Any
        } else {
            Expect::Absent
        };
        write_atomic(&self.abs(&rel), content.as_bytes(), &exp)?;
        let _ = self.index_path(&rel);
        Ok(rel)
    }
}
