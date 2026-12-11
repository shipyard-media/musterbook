//! `musterbook skill install`: put Agent Skills (`<name>/SKILL.md`) where each tool looks.
//!
//! Without `--all` it installs the bundled Musterbook skill into one place. With `--all` it installs
//! every skill in the store (and the bundled one, unless the store has its own) into the skills
//! folder of each tool, by copy or, with `--link`, as a symlink back to the store.
//!
//! Locations (checked against each tool's docs, Dec 2026; see docs/sync.md):
//! - Claude Code: `~/.claude/skills/<name>/SKILL.md` (user), `.claude/skills/<name>/` (project)
//! - Codex:       `~/.agents/skills/<name>/` (user), `.agents/skills/<name>/` (repository; scanned from the
//!   working directory up to the repository root). Cursor and Grok Build also scan `.agents/skills`.
//! - Cursor:      `~/.cursor/skills/<name>/` (user), `.cursor/skills/<name>/` (project)
//! - Grok Build:  `~/.grok/skills/<name>/` (user), `.grok/skills/<name>/` (project)
//! - dir:<path>:  `<path>/<name>/SKILL.md`, for anything else; `store` means this store's skills/ folder.
use crate::atomic::{hash_bytes, write_atomic, Expect};
use crate::error::{Error, Result};
use crate::store::Store;
use crate::sync::targets::{self, Ctx};
use clap::{Args, Subcommand, ValueEnum};
use std::path::{Path, PathBuf};

pub const SKILL_NAME: &str = "musterbook";
pub const SKILL_MD: &str = include_str!("../skills/musterbook/SKILL.md");

#[derive(Args, Debug)]
pub struct SkillArgs {
    #[command(subcommand)]
    pub cmd: SkillCmd,
}

#[derive(Subcommand, Debug)]
pub enum SkillCmd {
    /// Copy skills into a tool's skills folder (the bundled Musterbook skill, or with --all every store skill)
    Install {
        /// claude-code | codex | cursor | grok-build | store | dir:<path> (a skills folder; skills go in <path>/<name>/).
        /// Repeatable. With --all and no --target: every tool found on this machine.
        #[arg(long, required_unless_present = "all")]
        target: Vec<String>,
        /// Install every skill in the store, not just the bundled Musterbook skill
        #[arg(long)]
        all: bool,
        /// With --all: symlink each skill folder to the store instead of copying it (edits show up everywhere)
        #[arg(long, requires = "all")]
        link: bool,
        /// user (home folder, default) or project (this directory)
        #[arg(long, value_enum, default_value = "user")]
        scope: Scope,
        /// Replace an installed copy that differs
        #[arg(long)]
        force: bool,
        /// Show where it would go, change nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Print the bundled skill
    Show,
}

#[derive(ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    User,
    Project,
}

/// Skills folder for a target. `home` and `cwd` are passed in so tests need no environment.
pub fn skills_dir(
    target: &str,
    scope: Scope,
    home: &Path,
    cwd: &Path,
    store: &Store,
) -> Result<PathBuf> {
    let base = match scope {
        Scope::User => home,
        Scope::Project => cwd,
    };
    if let Some(d) = target.strip_prefix("dir:") {
        if d.is_empty() {
            return Err(Error::Invalid(
                "dir: needs a path, e.g. dir:~/my-skills".into(),
            ));
        }
        let p = if let Some(r) = d.strip_prefix("~/") {
            home.join(r)
        } else {
            PathBuf::from(d)
        };
        return Ok(if p.is_relative() { cwd.join(p) } else { p });
    }
    if target == "store" {
        return Ok(store.root.join("skills"));
    }
    match targets::find(target) {
        Some(t) => Ok(base.join(match scope {
            Scope::User => t.skills_user,
            Scope::Project => t.skills_repo,
        })),
        None => Err(Error::Invalid(format!("unknown target {target:?}; use claude-code, codex, cursor, grok-build, store or dir:<path>"))),
    }
}

#[derive(Debug)]
pub struct Installed {
    pub path: PathBuf,
    pub status: &'static str,
}

pub fn install(dir: &Path, force: bool, dry_run: bool) -> Result<Installed> {
    let dest = dir.join(SKILL_NAME).join("SKILL.md");
    if dest.is_symlink() {
        return Err(Error::InvalidPath(format!(
            "{} is a symlink; refusing to write through it",
            dest.display()
        )));
    }
    let want = SKILL_MD.as_bytes();
    let cur = std::fs::read(&dest).ok();
    let (expect, status) = match &cur {
        None => (Expect::Absent, "installed"),
        Some(b) if hash_bytes(b) == hash_bytes(want) => {
            return Ok(Installed {
                path: dest,
                status: "already up to date",
            })
        }
        Some(b) if force => (Expect::Hash(hash_bytes(b)), "replaced"),
        Some(_) => {
            return Err(Error::Exists(format!(
                "{} differs from the bundled skill (pass --force to replace it)",
                dest.display()
            )));
        }
    };
    if dry_run {
        return Ok(Installed {
            path: dest,
            status: if cur.is_some() {
                "would replace"
            } else {
                "would install"
            },
        });
    }
    write_atomic(&dest, want, &expect)?;
    Ok(Installed { path: dest, status })
}

// ---- --all: every store skill, into every tool ---------------------------------------------------

/// One skill to install: its name and every file in it (relative path, bytes).
pub struct SkillSrc {
    pub name: String,
    /// The folder in the store, None for the bundled skill.
    pub dir: Option<PathBuf>,
    pub files: Vec<(String, Vec<u8>)>,
}

fn read_tree(dir: &Path, rel: &str, out: &mut Vec<(String, Vec<u8>)>, depth: usize) -> Result<()> {
    let mut es: Vec<_> = std::fs::read_dir(dir)?.flatten().collect();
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
        let ft = e.file_type()?;
        if ft.is_symlink() {
            continue; // never follow links out of the store
        }
        if ft.is_dir() && depth < 4 {
            read_tree(&e.path(), &r, out, depth + 1)?;
        } else if ft.is_file() {
            out.push((r, std::fs::read(e.path())?));
        }
    }
    Ok(())
}

/// Every skill in the store, plus the bundled Musterbook skill when the store has no skill of that name.
pub fn store_skills(store: &Store) -> Result<Vec<SkillSrc>> {
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(store.root.join("skills")) {
        let mut ds: Vec<_> = rd
            .flatten()
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .collect();
        ds.sort_by_key(|e| e.file_name());
        for d in ds {
            let name = d.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || !d.path().join("SKILL.md").is_file() {
                continue;
            }
            let mut files = Vec::new();
            read_tree(&d.path(), "", &mut files, 0)?;
            v.push(SkillSrc {
                name,
                dir: Some(d.path()),
                files,
            });
        }
    }
    if !v.iter().any(|s| s.name == SKILL_NAME) {
        v.push(SkillSrc {
            name: SKILL_NAME.into(),
            dir: None,
            files: vec![("SKILL.md".into(), SKILL_MD.as_bytes().to_vec())],
        });
    }
    Ok(v)
}

#[derive(Debug, Clone)]
pub struct Placed {
    pub target: String,
    pub skill: String,
    pub path: PathBuf,
    pub status: String,
}

/// Copy one skill folder into `dir/<name>/`. Create-only unless `force`; files outside the skill are never touched.
pub fn copy_skill(dir: &Path, s: &SkillSrc, force: bool, dry_run: bool) -> Result<&'static str> {
    let root = dir.join(&s.name);
    if root.is_symlink() {
        return Err(Error::InvalidPath(format!(
            "{} is a symlink (a linked skill); remove it first or use --link",
            root.display()
        )));
    }
    let mut plan: Vec<(PathBuf, &Vec<u8>, Expect)> = Vec::new();
    let mut differs = false;
    let mut absent = 0;
    for (rel, bytes) in &s.files {
        let dest = root.join(rel);
        if dest.is_symlink() {
            return Err(Error::InvalidPath(format!(
                "{} is a symlink; refusing to write through it",
                dest.display()
            )));
        }
        match std::fs::read(&dest) {
            Ok(cur) if cur == *bytes => {}
            Ok(cur) => {
                differs = true;
                plan.push((dest, bytes, Expect::Hash(hash_bytes(&cur))));
            }
            Err(_) => {
                absent += 1;
                plan.push((dest, bytes, Expect::Absent));
            }
        }
    }
    if plan.is_empty() {
        return Ok("already up to date");
    }
    if differs && !force {
        return Err(Error::Exists(format!(
            "{} differs from the store's copy (pass --force to replace it)",
            root.display()
        )));
    }
    if dry_run {
        return Ok(if differs {
            "would replace"
        } else {
            "would install"
        });
    }
    for (dest, bytes, expect) in plan {
        write_atomic(&dest, bytes, &expect)?;
    }
    Ok(if differs {
        "replaced"
    } else if absent == s.files.len() {
        "installed"
    } else {
        "completed"
    })
}

/// Symlink `dir/<name>` to the store's skill folder.
pub fn link_skill(dir: &Path, s: &SkillSrc, force: bool, dry_run: bool) -> Result<&'static str> {
    let Some(src) = &s.dir else {
        // the bundled skill has no folder in the store to point at
        return copy_skill(dir, s, force, dry_run);
    };
    let src = std::fs::canonicalize(src)?;
    let dest = dir.join(&s.name);
    match std::fs::symlink_metadata(&dest) {
        Ok(m) if m.file_type().is_symlink() => {
            if std::fs::canonicalize(&dest).ok().as_deref() == Some(src.as_path()) {
                return Ok("already linked");
            }
            if !force {
                return Err(Error::Exists(format!(
                    "{} is a link to somewhere else (pass --force to repoint it)",
                    dest.display()
                )));
            }
        }
        Ok(_) => {
            return Err(Error::Exists(format!("{} is a real folder; Musterbook will not replace it with a link (move it, or copy instead)", dest.display())));
        }
        Err(_) => {}
    }
    if dry_run {
        return Ok("would link");
    }
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{}.musterbook-link.tmp", s.name));
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(&src, &tmp)?;
    std::fs::rename(&tmp, &dest)?;
    Ok("linked")
}

/// Whether a tool looks present for this scope (so `--all` does not litter folders of tools you do not use).
fn present(t: &targets::Target, scope: Scope, ctx: &Ctx) -> bool {
    match scope {
        Scope::User => {
            targets::exists(&ctx.tool_home(t))
                || ctx
                    .home
                    .join(t.skills_user)
                    .parent()
                    .is_some_and(targets::exists)
        }
        Scope::Project => t
            .detect_repo
            .iter()
            .any(|d| targets::exists(&ctx.cwd.join(d))),
    }
}

/// Install every store skill into each chosen tool's skills folder.
pub fn install_all(
    store: &Store,
    ctx: &Ctx,
    tools: &[String],
    scope: Scope,
    link: bool,
    force: bool,
    dry_run: bool,
) -> Result<(Vec<Placed>, Vec<String>)> {
    let skills = store_skills(store)?;
    let mut dests: Vec<(String, PathBuf)> = Vec::new();
    if tools.is_empty() {
        for t in targets::TARGETS {
            if present(t, scope, ctx) {
                dests.push((
                    t.name.to_string(),
                    skills_dir(t.name, scope, &ctx.home, &ctx.cwd, store)?,
                ));
            }
        }
    } else {
        for t in tools {
            for sel in if t == "store" || t.starts_with("dir:") {
                vec![None]
            } else {
                targets::parse_one(t, ctx)?.into_iter().map(Some).collect()
            } {
                let name = sel.as_ref().map(|s| s.name()).unwrap_or_else(|| t.clone());
                let key = match &sel {
                    Some(targets::Sel::Tool(tt)) => tt.name.to_string(),
                    _ => t.clone(),
                };
                let d = skills_dir(&key, scope, &ctx.home, &ctx.cwd, store)?;
                if !dests.iter().any(|(_, x)| *x == d) {
                    dests.push((name, d));
                }
            }
        }
    }
    let mut placed = Vec::new();
    let mut errors = Vec::new();
    for (name, dir) in &dests {
        if dir == &store.root.join("skills") {
            continue; // the store is the source
        }
        for s in &skills {
            let r = if link {
                link_skill(dir, s, force, dry_run)
            } else {
                copy_skill(dir, s, force, dry_run)
            };
            match r {
                Ok(status) => placed.push(Placed {
                    target: name.clone(),
                    skill: s.name.clone(),
                    path: dir.join(&s.name),
                    status: status.into(),
                }),
                Err(e) => errors.push(format!("{name}: {}: {e}", s.name)),
            }
        }
    }
    Ok((placed, errors))
}

pub fn run(store: &Store, a: SkillArgs) -> Result<i32> {
    match a.cmd {
        SkillCmd::Show => print!("{SKILL_MD}"),
        SkillCmd::Install {
            target,
            all,
            link,
            scope,
            force,
            dry_run,
        } => {
            let ctx = Ctx::from_process()?;
            if all {
                let (placed, errors) =
                    install_all(store, &ctx, &target, scope, link, force, dry_run)?;
                if placed.is_empty() && errors.is_empty() {
                    println!("no agent tools found on this machine; name them with --target (claude-code, codex, cursor, grok-build, dir:<path>)");
                }
                for p in &placed {
                    println!(
                        "{:18} {:18} {}  [{}]",
                        p.status,
                        p.skill,
                        p.path.display(),
                        p.target
                    );
                }
                for e in &errors {
                    println!("not installed: {e}");
                }
                if !placed.is_empty() {
                    println!("{} skill folder(s) placed. The agents also need the Musterbook MCP server (see examples/).", placed.iter().filter(|p| !p.status.starts_with("already")).count());
                }
                return Ok(if errors.is_empty() { 0 } else { 1 });
            }
            if target.len() != 1 {
                return Err(Error::Invalid(
                    "pass exactly one --target (or use --all)".into(),
                ));
            }
            let dir = skills_dir(&target[0], scope, &ctx.home, &ctx.cwd, store)?;
            let r = install(&dir, force, dry_run)?;
            println!("{}: {}", r.status, r.path.display());
            if r.status.contains("install") || r.status == "replaced" {
                println!("The skill tells the agent to use the Musterbook MCP server; add it to the tool too (see examples/).");
            }
        }
    }
    Ok(0)
}
