//! `musterbook sync` command line.
use super::targets::{Ctx, TARGETS};
use super::{apply, import_drift, plan, Opts, Planned, Report, ScopeSel, State};
use crate::error::{Error, Result};
use crate::store::Store;
use clap::{Args, ValueEnum};
use serde_json::json;
use std::path::PathBuf;

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeArg {
    /// Files inside the repository only
    Repo,
    /// User-level files only (~/.claude/CLAUDE.md, ~/.codex/AGENTS.md, ~/.grok/rules/musterbook.md)
    Global,
    /// Both (default)
    Both,
}

#[derive(Args, Debug)]
pub struct SyncArgs {
    /// Tool to sync, repeatable: claude-code, codex, cursor, grok-build, t3-code (= claude-code + codex)
    /// or dir:<path> (writes <path>/musterbook.md). Default: every tool detected here.
    #[arg(long = "target", value_name = "TARGET")]
    pub target: Vec<String>,
    /// Every known tool, detected or not
    #[arg(long, conflicts_with = "target")]
    pub all: bool,
    /// Which files: repo, global or both
    #[arg(long, value_enum, default_value = "both")]
    pub scope: ScopeArg,
    /// Repository to sync (default: the current directory)
    #[arg(long, value_name = "DIR")]
    pub repo: Option<PathBuf>,
    /// Use another repo-relative file for a tool, e.g. --path claude-code=CLAUDE.local.md
    #[arg(long = "path", value_name = "TARGET=FILE")]
    pub path: Vec<String>,
    /// Show what would change as a diff; write nothing
    #[arg(long)]
    pub dry_run: bool,
    /// List each target, its file and whether it is in sync, out of date, drifted or missing
    #[arg(long, conflicts_with_all = ["dry_run", "force", "import_drift"])]
    pub status: bool,
    /// Overwrite a block that was edited by hand (the edits are lost)
    #[arg(long, conflicts_with = "import_drift")]
    pub force: bool,
    /// Keep hand edits: stage them as an import plan for review (`musterbook import show`, then `apply`)
    #[arg(long)]
    pub import_drift: bool,
    /// Print JSON
    #[arg(long)]
    pub json: bool,
}

fn opts_of(a: &SyncArgs) -> Result<Opts> {
    let mut paths = Vec::new();
    for p in &a.path {
        let (t, f) = p
            .split_once('=')
            .ok_or_else(|| Error::Invalid(format!("--path wants TARGET=FILE, got {p:?}")))?;
        if super::targets::find(t).is_none() {
            return Err(Error::Invalid(format!("--path: unknown target {t:?}")));
        }
        if f.is_empty() || f.starts_with('/') || f.split('/').any(|c| c == "..") {
            return Err(Error::Invalid(format!(
                "--path: {f:?} must be a relative path inside the repository"
            )));
        }
        paths.push((t.to_string(), f.to_string()));
    }
    Ok(Opts {
        targets: a.target.clone(),
        all: a.all,
        scope: match a.scope {
            ScopeArg::Repo => ScopeSel::Repo,
            ScopeArg::Global => ScopeSel::Global,
            ScopeArg::Both => ScopeSel::Both,
        },
        repo: a.repo.clone(),
        paths,
        dry_run: a.dry_run,
        force: a.force,
        status: a.status,
    })
}

fn short(p: &std::path::Path, ctx: &Ctx) -> String {
    if let Ok(r) = p.strip_prefix(&ctx.cwd) {
        return if r.as_os_str().is_empty() {
            ".".into()
        } else {
            r.display().to_string()
        };
    }
    if let Ok(r) = p.strip_prefix(&ctx.home) {
        return format!("~/{}", r.display());
    }
    p.display().to_string()
}

fn header(p: &Planned) -> String {
    format!(
        "repo   {}{}\nrules  {} global, {} for this repo\n",
        p.repo_id,
        if p.repo_root.is_none() {
            "  (not a git repository)"
        } else {
            ""
        },
        p.global_rules,
        p.repo_rules
    )
}

fn print_status(p: &Planned, ctx: &Ctx) {
    print!("{}", header(p));
    if p.jobs.is_empty() {
        println!("no agent files detected here; use --all or --target <name> (see `musterbook sync --help`)");
        return;
    }
    let w = p
        .jobs
        .iter()
        .map(|j| j.targets.join("+").len())
        .max()
        .unwrap_or(6)
        .max(6);
    let pw = p
        .jobs
        .iter()
        .map(|j| short(&j.path, ctx).len())
        .max()
        .unwrap_or(4)
        .max(4);
    println!("{:w$}  {:6}  {:pw$}  STATE", "TARGET", "SCOPE", "FILE");
    for j in &p.jobs {
        let mut st = j.state.label().to_string();
        if let Some(d) = &j.detail {
            st = format!("{st}: {d}");
        }
        if !j.detected && j.state == State::Missing {
            st.push_str(" (tool not detected here)");
        }
        println!(
            "{:w$}  {:6}  {:pw$}  {st}",
            j.targets.join("+"),
            j.scope,
            short(&j.path, ctx)
        );
    }
    for n in &p.notes {
        println!("note: {n}");
    }
    if p.jobs.iter().any(|j| j.state == State::Drifted) {
        println!("drifted: a block was edited by hand. `musterbook sync --import-drift` keeps the edits as notes; `musterbook sync --force` replaces them.");
    }
}

fn print_report(r: &Report, p: &Planned, ctx: &Ctx) {
    print!("{}", header(p));
    if r.dry_run {
        println!("dry run: nothing is written");
    }
    for o in &r.outcomes {
        println!(
            "{:11} {}  [{}]{}",
            o.action,
            short(&o.path, ctx),
            o.targets.join("+"),
            o.detail
                .as_ref()
                .map(|d| format!("  {d}"))
                .unwrap_or_default()
        );
        if let Some(d) = &o.diff {
            if r.dry_run || o.action == "skipped" {
                for l in d.lines() {
                    println!("    {l}");
                }
            }
        }
    }
    if r.outcomes.is_empty() {
        println!("nothing to do: no agent files detected here (use --all or --target <name>)");
    }
    for n in &p.notes {
        println!("note: {n}");
    }
}

pub fn run(store: &Store, a: SyncArgs) -> Result<i32> {
    let ctx = Ctx::from_process()?;
    run_with(store, &ctx, a)
}

/// `run` with an explicit home and working directory (tests).
pub fn run_with(store: &Store, ctx: &Ctx, a: SyncArgs) -> Result<i32> {
    let o = opts_of(&a)?;
    let p = plan(store, ctx, &o)?;
    if a.status {
        if a.json {
            println!(
                "{}",
                serde_json::to_string_pretty(
                    &json!({"repo": p.repo_id, "global_rules": p.global_rules, "repo_rules": p.repo_rules, "targets": p.jobs, "notes": p.notes})
                )?
            );
        } else {
            print_status(&p, ctx);
        }
        return Ok(
            if p.jobs
                .iter()
                .any(|j| matches!(j.state, State::Drifted | State::Broken))
            {
                1
            } else {
                0
            },
        );
    }
    if a.import_drift {
        let staged = import_drift(store, &p)?;
        if a.json {
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({"staged": staged}))?
            );
        } else if staged.is_empty() {
            println!("no drifted blocks; nothing to import");
        } else {
            for s in &staged {
                println!(
                    "staged {} ({} section(s) from {})",
                    s.plan,
                    s.items,
                    short(&s.path, ctx)
                );
            }
            println!("review:  musterbook import show");
            println!("apply:   musterbook import apply            (new sections become new rules)");
            println!("         musterbook import apply --only <id> --resolve replace   (a changed rule updates its note)");
            println!("then:    musterbook sync            (refreshes the block from the store; add --force only if it still differs from your edits)");
        }
        return Ok(0);
    }
    let r = apply(&p, &o)?;
    if a.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({"report": r, "notes": p.notes}))?
        );
    } else {
        print_report(&r, &p, ctx);
        if r.drifted > 0 {
            println!("{} file(s) left alone because their block was edited by hand: run `musterbook sync --import-drift` to keep the edits, or `--force` to replace them.", r.drifted);
        }
    }
    Ok(if r.drifted > 0 || r.failed > 0 { 1 } else { 0 })
}

/// For the README and `--help`: one line per known tool.
pub fn target_lines() -> Vec<String> {
    TARGETS
        .iter()
        .map(|t| format!("{:12} {}", t.name, t.summary))
        .collect()
}
