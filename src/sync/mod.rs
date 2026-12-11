//! `musterbook sync`: Musterbook stays the source of truth, and each agent tool's own instruction file
//! gets a generated copy of your rules, inside a managed block (see `block`).
//!
//! What it never does: touch a byte outside the block, overwrite a block somebody edited by
//! hand (that is drift), write through a symlink, write text the secret tripwire flags, or write
//! anything without an atomic rename. `--dry-run` shows the diff and changes nothing.
pub mod block;
pub mod cli;
pub mod rules;
pub mod targets;

use crate::atomic::{hash_bytes, write_atomic, Expect};
use crate::error::{Error, Result};
use crate::import::{
    self,
    adapters::{ParseOpts, Stamp},
    diff,
};
use crate::repo::{self, RepoInfo};
use crate::store::Store;
use block::Scan;
use rules::Rule;
use serde::Serialize;
use std::path::{Path, PathBuf};
use targets::{Ctx, Preamble, Sel, Target};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeSel {
    /// Repo files only.
    Repo,
    /// User-level files only.
    Global,
    Both,
}

#[derive(Clone, Debug)]
pub struct Opts {
    /// `--target` values. Empty: every tool detected here (see `all`).
    pub targets: Vec<String>,
    /// Every known tool, detected or not.
    pub all: bool,
    pub scope: ScopeSel,
    /// Repository directory (default: the working directory).
    pub repo: Option<PathBuf>,
    /// `--path <target>=<file>`: a different repo-relative file for a tool.
    pub paths: Vec<(String, String)>,
    pub dry_run: bool,
    pub force: bool,
    /// For `--status`: list every known tool when none was chosen.
    pub status: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            targets: vec![],
            all: false,
            scope: ScopeSel::Both,
            repo: None,
            paths: vec![],
            dry_run: false,
            force: false,
            status: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    /// The block holds exactly what the store would produce.
    InSync,
    /// Untouched since the last sync, but the store has changed: run sync.
    OutOfDate,
    /// Somebody edited the block by hand.
    Drifted,
    /// No file, or a file with no block yet.
    Missing,
    /// No rules for this scope and nothing written: nothing to do.
    Empty,
    /// The file cannot be managed (broken markers, symlink, not text).
    Broken,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::InSync => "in sync",
            State::OutOfDate => "out of date",
            State::Drifted => "drifted",
            State::Missing => "missing",
            State::Empty => "no rules",
            State::Broken => "broken",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Job {
    pub targets: Vec<String>,
    /// repo | global | dir
    pub scope: &'static str,
    pub path: PathBuf,
    pub state: State,
    pub detail: Option<String>,
    pub rules: usize,
    pub detected: bool,
    #[serde(skip)]
    pub preamble_is_mdc: bool,
    /// Text between the markers that the store would produce.
    #[serde(skip)]
    pub desired: String,
    /// Current file text, None when the file does not exist.
    #[serde(skip)]
    pub current: Option<String>,
    /// Text between the markers as found (when drifted).
    #[serde(skip)]
    pub found_inner: Option<String>,
    /// Whole file as it would be written, when a write is needed.
    #[serde(skip)]
    pub new_text: Option<String>,
    /// Rule label used in the block header.
    #[serde(skip)]
    pub scope_label: String,
    /// Repo identity of drifted block's rules (for --import-drift).
    #[serde(skip)]
    pub repo_scope: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Planned {
    pub repo_dir: PathBuf,
    pub repo_root: Option<PathBuf>,
    pub repo_id: String,
    pub global_rules: usize,
    pub repo_rules: usize,
    pub jobs: Vec<Job>,
    pub notes: Vec<String>,
    #[serde(skip)]
    pub used: Vec<Rule>,
}

fn path_key(p: &Path) -> PathBuf {
    std::fs::canonicalize(p.parent().unwrap_or(Path::new("/")))
        .map(|d| d.join(p.file_name().unwrap_or_default()))
        .unwrap_or_else(|_| p.to_path_buf())
}

/// Work out what each selected target's file should contain and where it stands now.
pub fn plan(store: &Store, ctx: &Ctx, o: &Opts) -> Result<Planned> {
    let all_rules = rules::collect(store);
    let repo_dir = o
        .repo
        .as_ref()
        .map(|r| ctx.resolve(&r.to_string_lossy()))
        .unwrap_or_else(|| ctx.cwd.clone());
    let info: RepoInfo = repo::detect(&repo_dir);
    // Repo-level files need a repository (or a directory named with --repo).
    let base: Option<PathBuf> = info.root.clone().or_else(|| {
        if o.repo.is_some() && repo_dir.is_dir() {
            Some(info.dir.clone())
        } else {
            None
        }
    });
    let ids = info.ids();
    let global = rules::global(&all_rules);
    let scoped = rules::scoped(&all_rules, &ids);

    // which tools
    let explicit = !o.targets.is_empty();
    let mut sels: Vec<Sel> = Vec::new();
    for t in &o.targets {
        for s in targets::parse_one(t, ctx)? {
            if !sels.iter().any(|x| x.name() == s.name()) {
                sels.push(s);
            }
        }
    }
    let every = o.all || (o.status && !explicit);
    if every {
        for t in targets::TARGETS {
            if !sels.iter().any(|x| x.name() == t.name) {
                sels.push(Sel::Tool(t));
            }
        }
    }
    let detect_mode = !explicit && !every;
    if detect_mode {
        for t in targets::TARGETS {
            let repo_hit = base
                .as_ref()
                .map(|b| t.detect_repo.iter().any(|d| targets::exists(&b.join(d))))
                .unwrap_or(false);
            let home_hit = targets::exists(&ctx.tool_home(t));
            if repo_hit || home_hit {
                sels.push(Sel::Tool(t));
            }
        }
    }

    struct Spec {
        targets: Vec<String>,
        scope: &'static str,
        path: PathBuf,
        preamble: Preamble,
        with_global: bool,
        with_repo: bool,
        detected: bool,
    }
    let mut specs: Vec<Spec> = Vec::new();
    let add = |specs: &mut Vec<Spec>, s: Spec| {
        if let Some(x) = specs
            .iter_mut()
            .find(|x| path_key(&x.path) == path_key(&s.path))
        {
            for t in s.targets {
                if !x.targets.contains(&t) {
                    x.targets.push(t);
                }
            }
            x.with_global |= s.with_global;
            x.with_repo |= s.with_repo;
            x.detected |= s.detected;
        } else {
            specs.push(s);
        }
    };
    for s in &sels {
        match s {
            Sel::Tool(t) => {
                let repo_hit = base
                    .as_ref()
                    .map(|b| t.detect_repo.iter().any(|d| targets::exists(&b.join(d))))
                    .unwrap_or(false);
                let home_hit = targets::exists(&ctx.tool_home(t));
                if o.scope != ScopeSel::Global {
                    if let (Some(b), Some(f)) = (&base, t.repo_file) {
                        let over = o
                            .paths
                            .iter()
                            .find(|(n, _)| targets::find(n).map(|x| x.name) == Some(t.name));
                        let (rel, pre) = match over {
                            Some((_, p)) => (
                                p.clone(),
                                if p.ends_with(".mdc") {
                                    Preamble::CursorMdc
                                } else {
                                    Preamble::None
                                },
                            ),
                            None => (f.rel.to_string(), f.preamble),
                        };
                        if !detect_mode || repo_hit {
                            add(
                                &mut specs,
                                Spec {
                                    targets: vec![t.name.to_string()],
                                    scope: "repo",
                                    path: b.join(rel),
                                    preamble: pre,
                                    with_global: t.global_file.is_none(),
                                    with_repo: true,
                                    detected: repo_hit,
                                },
                            );
                        }
                    }
                }
                if o.scope != ScopeSel::Repo {
                    if let Some(g) = ctx.global_path(t) {
                        if !detect_mode || home_hit || repo_hit {
                            add(
                                &mut specs,
                                Spec {
                                    targets: vec![t.name.to_string()],
                                    scope: "global",
                                    path: g,
                                    preamble: Preamble::None,
                                    with_global: true,
                                    with_repo: false,
                                    detected: home_hit,
                                },
                            );
                        }
                    }
                }
            }
            Sel::Dir(d) => add(
                &mut specs,
                Spec {
                    targets: vec![s.name()],
                    scope: "dir",
                    path: d.join("musterbook.md"),
                    preamble: Preamble::None,
                    with_global: o.scope != ScopeSel::Repo,
                    with_repo: o.scope != ScopeSel::Global && base.is_some(),
                    detected: true,
                },
            ),
        }
    }

    let mut used: Vec<Rule> = Vec::new();
    let mut jobs = Vec::new();
    for sp in specs {
        let mut rs: Vec<&Rule> = Vec::new();
        if sp.with_global {
            rs.extend(global.iter().copied());
        }
        if sp.with_repo {
            rs.extend(scoped.iter().copied());
        }
        rs.sort_by(|a, b| a.path.cmp(&b.path));
        for r in &rs {
            if !used.iter().any(|u| u.path == r.path) {
                used.push((*r).clone());
            }
        }
        let label = match (sp.with_global, sp.with_repo) {
            (true, true) => format!("global and repo {}", info.primary()),
            (false, true) => format!("repo {}", info.primary()),
            _ => "global".to_string(),
        };
        let desired = rules::render_inner(&rs, &label);
        let mut job = Job {
            targets: sp.targets,
            scope: sp.scope,
            path: sp.path,
            state: State::Empty,
            detail: None,
            rules: rs.len(),
            detected: sp.detected,
            preamble_is_mdc: sp.preamble == Preamble::CursorMdc,
            desired,
            current: None,
            found_inner: None,
            new_text: None,
            scope_label: label,
            repo_scope: if sp.with_repo && !sp.with_global {
                Some(info.primary())
            } else {
                None
            },
        };
        evaluate(&mut job, sp.preamble);
        jobs.push(job);
    }
    jobs.sort_by(|a, b| (a.scope, &a.path).cmp(&(b.scope, &b.path)));

    let mut notes = Vec::new();
    let has = |n: &str| {
        jobs.iter()
            .any(|j| j.scope == "repo" && j.targets.iter().any(|t| t == n))
    };
    let agents_md = jobs.iter().any(|j| {
        j.scope == "repo"
            && j.path
                .file_name()
                .map(|f| f == "AGENTS.md")
                .unwrap_or(false)
    });
    if has("grok-build") && has("claude-code") {
        notes.push("Grok Build reads both CLAUDE.md and AGENTS.md, so it sees the repo rules twice (harmless, just longer context).".to_string());
    }
    if has("cursor") && agents_md {
        notes.push("Cursor reads both .cursor/rules/musterbook.mdc and AGENTS.md, so it sees the repo rules twice (harmless, just longer context).".to_string());
    }
    if base.is_none() && o.scope != ScopeSel::Global {
        notes.push("not inside a git repository: only user-level files were considered (pass --repo <dir> to sync a folder anyway)".to_string());
    }
    for j in &jobs {
        let len = j
            .new_text
            .as_ref()
            .or(j.current.as_ref())
            .map(|t| t.len())
            .unwrap_or(0);
        if j.targets.iter().any(|t| t == "codex") && len > 32 * 1024 {
            notes.push(format!("{} is {} KiB; Codex stops reading project instructions at 32 KiB (project_doc_max_bytes) unless you raise it", j.path.display(), len / 1024));
        }
    }
    Ok(Planned {
        repo_dir: info.dir.clone(),
        repo_root: info.root.clone(),
        repo_id: info.primary(),
        global_rules: global.len(),
        repo_rules: scoped.len(),
        jobs,
        notes,
        used,
    })
}

/// Fill in `state`, `current`, `found_inner` and `new_text` for one file.
fn evaluate(j: &mut Job, pre: Preamble) {
    match std::fs::symlink_metadata(&j.path) {
        Ok(m) if m.file_type().is_symlink() => {
            j.state = State::Broken;
            j.detail = Some("is a symlink; Musterbook will not write through it".into());
            return;
        }
        Ok(m) if !m.is_file() => {
            j.state = State::Broken;
            j.detail = Some("is not a regular file".into());
            return;
        }
        Ok(_) => match std::fs::read(&j.path).map(String::from_utf8) {
            Ok(Ok(t)) => j.current = Some(t),
            Ok(Err(_)) => {
                j.state = State::Broken;
                j.detail = Some("is not valid UTF-8 text".into());
                return;
            }
            Err(e) => {
                j.state = State::Broken;
                j.detail = Some(format!("cannot be read: {e}"));
                return;
            }
        },
        Err(_) => {}
    }
    let no_rules = j.rules == 0;
    let text = j.current.clone().unwrap_or_default();
    match block::scan(&text) {
        Scan::Bad(why) => {
            j.state = State::Broken;
            j.detail = Some(why);
        }
        Scan::None => {
            if no_rules {
                j.state = State::Empty;
            } else {
                j.state = State::Missing;
                let base = if j.current.is_none() {
                    pre.text().to_string()
                } else {
                    text
                };
                j.new_text = Some(block::append(&base, &j.desired));
            }
        }
        Scan::One(f) => {
            let actual = block::short_hash(&f.inner);
            let intact = f.recorded.as_deref() == Some(actual.as_str());
            if f.inner == j.desired {
                if intact {
                    j.state = State::InSync;
                } else {
                    // right text, damaged marker: rewriting it is harmless
                    j.state = State::OutOfDate;
                    j.new_text = Some(block::replace(&text, &f, &j.desired));
                }
            } else if intact {
                j.state = State::OutOfDate;
                j.new_text = Some(block::replace(&text, &f, &j.desired));
            } else {
                j.state = State::Drifted;
                j.found_inner = Some(f.inner.clone());
                j.new_text = Some(block::replace(&text, &f, &j.desired));
            }
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    pub targets: Vec<String>,
    pub path: PathBuf,
    /// created | updated | unchanged | would create | would update | skipped | refused | failed
    pub action: String,
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub dry_run: bool,
    pub outcomes: Vec<Outcome>,
    /// Drifted files left alone.
    pub drifted: usize,
    pub failed: usize,
}

/// Write what `plan` decided. Everything is scanned for secrets first; nothing is written if any rule trips it.
pub fn apply(p: &Planned, o: &Opts) -> Result<Report> {
    let used: Vec<&Rule> = p.used.iter().collect();
    rules::guard(&used)?;
    let mut rep = Report {
        dry_run: o.dry_run,
        outcomes: vec![],
        drifted: 0,
        failed: 0,
    };
    for j in &p.jobs {
        let mut out = Outcome {
            targets: j.targets.clone(),
            path: j.path.clone(),
            action: "unchanged".into(),
            detail: None,
            diff: None,
        };
        match j.state {
            State::InSync | State::Empty => {}
            State::Broken => {
                out.action = "refused".into();
                out.detail = j.detail.clone();
                rep.failed += 1;
            }
            State::Drifted if !o.force => {
                out.action = "skipped".into();
                out.diff = diff::unified(
                    &format!("{} (hand-edited)", j.path.display()),
                    &format!("{} (what --force would write)", j.path.display()),
                    j.current.as_deref().unwrap_or(""),
                    j.new_text.as_deref().unwrap_or(""),
                    2,
                );
                out.detail = Some("the block was edited by hand; `musterbook sync --import-drift` keeps your edits as notes, `--force` overwrites them".into());
                rep.drifted += 1;
            }
            State::Missing | State::OutOfDate | State::Drifted => {
                let new = j.new_text.as_deref().unwrap_or("");
                let verb = if j.current.is_none() {
                    "create"
                } else {
                    "update"
                };
                out.diff = diff::unified(
                    &format!("{} (now)", j.path.display()),
                    &format!("{} (synced)", j.path.display()),
                    j.current.as_deref().unwrap_or(""),
                    new,
                    3,
                );
                if o.dry_run {
                    out.action = format!("would {verb}");
                } else {
                    let expect = match &j.current {
                        Some(t) => Expect::Hash(hash_bytes(t.as_bytes())),
                        None => Expect::Absent,
                    };
                    match write_atomic(&j.path, new.as_bytes(), &expect) {
                        Ok(_) => {
                            out.action = if j.current.is_none() {
                                "created".into()
                            } else {
                                "updated".into()
                            }
                        }
                        Err(e) => {
                            out.action = "failed".into();
                            out.detail = Some(e.to_string());
                            rep.failed += 1;
                        }
                    }
                    if j.state == State::Drifted && out.action == "updated" {
                        out.detail = Some("hand edits in the block were replaced (--force)".into());
                    }
                }
            }
        }
        rep.outcomes.push(out);
    }
    Ok(rep)
}

#[derive(Clone, Debug, Serialize)]
pub struct DriftPlan {
    pub target: String,
    pub path: PathBuf,
    pub plan: String,
    pub items: usize,
}

/// Stage what was typed into drifted blocks as an import plan: the importer classifies each
/// section against the store (new / duplicate / near duplicate / conflict), a person reviews it
/// with `musterbook import show`, and applies it. Nothing in the store changes here.
pub fn import_drift(store: &Store, p: &Planned) -> Result<Vec<DriftPlan>> {
    let mut out = Vec::new();
    for j in p.jobs.iter().filter(|j| j.state == State::Drifted) {
        let Some(inner) = &j.found_inner else {
            continue;
        };
        let text = rules::strip_header(inner);
        let secret: Vec<_> = crate::redact::scan("block", &text);
        if !secret.is_empty() {
            return Err(Error::Secret(secret));
        }
        let name = format!(
            "{}-{}",
            j.targets.join("+"),
            j.path
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default()
        );
        let dir = store.cache_dir().join("sync");
        std::fs::create_dir_all(&dir)?;
        let staged = dir.join(format!("drift-{}", name.replace(['/', ':'], "_")));
        write_atomic(&staged, text.as_bytes(), &Expect::Any)?;
        let label = format!(
            "sync-{}",
            j.targets
                .first()
                .cloned()
                .unwrap_or_default()
                .replace(['/', ':', ' '], "-")
        );
        let opts = ParseOpts {
            split: Some("headings".into()),
            stamp: Some(Stamp {
                kind: "rule".into(),
                tags: vec!["rule".into()],
                repo: j.repo_scope.clone(),
                folder: "rules".into(),
                label,
            }),
        };
        let plan = import::preview(store, "markdown", &staged, &opts)?;
        out.push(DriftPlan {
            target: j.targets.join(", "),
            path: j.path.clone(),
            plan: plan.id.clone(),
            items: plan.items.len(),
        });
    }
    Ok(out)
}

/// Targets as a table, for `--help`-style listings and docs.
pub fn table() -> Vec<&'static Target> {
    targets::TARGETS.iter().collect()
}
