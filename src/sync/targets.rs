//! The target table: one entry per agent tool. Adding a tool means adding a row here.
//!
//! Every path below was checked against the tool's own documentation in December 2026; the
//! sources and what is still unverified are listed in docs/sync.md. A path that cannot be
//! verified is not baked in: it is left out of the table and can be set with `--path`.
use crate::error::{Error, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Text written once, ahead of the managed block, when Musterbook creates a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preamble {
    None,
    /// Cursor rule front matter: `description` and `alwaysApply: true`.
    CursorMdc,
}

impl Preamble {
    pub fn text(self) -> &'static str {
        match self {
            Preamble::None => "",
            Preamble::CursorMdc => "---\ndescription: Standing rules synced from Musterbook (musterbook sync)\nalwaysApply: true\n---\n\n",
        }
    }
}

/// Where a tool keeps its user-level files.
#[derive(Debug, Clone, Copy)]
pub struct ToolHome {
    /// Relative to the home directory.
    pub dir: &'static str,
    /// Environment variable that moves it (CODEX_HOME, GROK_HOME).
    pub env: Option<&'static str>,
}

#[derive(Debug, Clone, Copy)]
pub struct FileSpec {
    pub rel: &'static str,
    pub preamble: Preamble,
}

#[derive(Debug)]
pub struct Target {
    pub name: &'static str,
    pub aliases: &'static [&'static str],
    pub summary: &'static str,
    /// Instruction file inside a repository (relative to the repo root).
    pub repo_file: Option<FileSpec>,
    /// User-level instruction file (relative to `home`). None: the tool has no such file, so
    /// the repo file also carries the global rules.
    pub global_file: Option<&'static str>,
    pub home: ToolHome,
    /// Paths (relative to the repo root) whose presence means the tool is used in this repo.
    pub detect_repo: &'static [&'static str],
    /// Skills folders: inside a repo, and under the home directory.
    pub skills_repo: &'static str,
    pub skills_user: &'static str,
    /// Where the Musterbook MCP server is registered (informational; sync does not edit these).
    pub mcp: &'static str,
}

pub const TARGETS: &[Target] = &[
    Target {
        name: "claude-code",
        aliases: &["claude"],
        summary: "Claude Code: CLAUDE.md in the repo, ~/.claude/CLAUDE.md for everything",
        repo_file: Some(FileSpec { rel: "CLAUDE.md", preamble: Preamble::None }),
        global_file: Some("CLAUDE.md"),
        home: ToolHome { dir: ".claude", env: None },
        detect_repo: &["CLAUDE.md", ".claude"],
        skills_repo: ".claude/skills",
        skills_user: ".claude/skills",
        mcp: "claude mcp add; .mcp.json (project), ~/.claude.json (user)",
    },
    Target {
        name: "codex",
        aliases: &["agents-md"],
        summary: "Codex (and T3 Code when it drives Codex): AGENTS.md in the repo, ~/.codex/AGENTS.md for everything",
        repo_file: Some(FileSpec { rel: "AGENTS.md", preamble: Preamble::None }),
        global_file: Some("AGENTS.md"),
        home: ToolHome { dir: ".codex", env: Some("CODEX_HOME") },
        detect_repo: &["AGENTS.md", ".codex"],
        skills_repo: ".agents/skills",
        skills_user: ".agents/skills",
        mcp: "codex mcp add; [mcp_servers.*] in ~/.codex/config.toml or .codex/config.toml",
    },
    Target {
        name: "cursor",
        aliases: &[],
        summary: "Cursor: .cursor/rules/musterbook.mdc (alwaysApply). Cursor has no user-level rules file, so it carries global rules too",
        repo_file: Some(FileSpec { rel: ".cursor/rules/musterbook.mdc", preamble: Preamble::CursorMdc }),
        global_file: None,
        home: ToolHome { dir: ".cursor", env: None },
        detect_repo: &[".cursor", ".cursorrules"],
        skills_repo: ".cursor/skills",
        skills_user: ".cursor/skills",
        mcp: ".cursor/mcp.json",
    },
    Target {
        name: "grok-build",
        aliases: &["grok", "grok-cli"],
        summary: "Grok Build: AGENTS.md in the repo (shared with Codex), ~/.grok/rules/musterbook.md for everything",
        repo_file: Some(FileSpec { rel: "AGENTS.md", preamble: Preamble::None }),
        global_file: Some("rules/musterbook.md"),
        home: ToolHome { dir: ".grok", env: Some("GROK_HOME") },
        detect_repo: &[".grok"],
        skills_repo: ".grok/skills",
        skills_user: ".grok/skills",
        mcp: "grok mcp add; [mcp_servers.*] in ~/.grok/config.toml or .grok/config.toml",
    },
];

/// `t3-code` has no files of its own: it runs other agents. It expands to the two it drives.
pub const T3_CODE: [&str; 2] = ["claude-code", "codex"];

pub fn find(name: &str) -> Option<&'static Target> {
    let n = name.trim().to_ascii_lowercase();
    TARGETS
        .iter()
        .find(|t| t.name == n || t.aliases.contains(&n.as_str()))
}

/// What a `--target` value stands for.
#[derive(Debug, Clone)]
pub enum Sel {
    Tool(&'static Target),
    /// `dir:<path>`: a plain Markdown file `<path>/musterbook.md`, for any other tool.
    Dir(PathBuf),
}

impl Sel {
    pub fn name(&self) -> String {
        match self {
            Sel::Tool(t) => t.name.to_string(),
            Sel::Dir(p) => format!("dir:{}", p.display()),
        }
    }
}

/// Where things are: home, working directory and the few environment variables that move a tool's folder.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub home: PathBuf,
    pub cwd: PathBuf,
    pub env: BTreeMap<String, String>,
}

impl Ctx {
    pub fn from_process() -> Result<Ctx> {
        let home = dirs::home_dir()
            .ok_or_else(|| Error::Invalid("cannot find the home directory".into()))?;
        let mut env = BTreeMap::new();
        for k in ["CODEX_HOME", "GROK_HOME"] {
            if let Ok(v) = std::env::var(k) {
                if !v.is_empty() {
                    env.insert(k.to_string(), v);
                }
            }
        }
        Ok(Ctx {
            home,
            cwd: std::env::current_dir()?,
            env,
        })
    }

    /// `~` and relative paths resolved against this context.
    pub fn resolve(&self, p: &str) -> PathBuf {
        let q = if p == "~" {
            self.home.clone()
        } else if let Some(r) = p.strip_prefix("~/") {
            self.home.join(r)
        } else {
            PathBuf::from(p)
        };
        if q.is_relative() {
            self.cwd.join(q)
        } else {
            q
        }
    }

    pub fn tool_home(&self, t: &Target) -> PathBuf {
        match t.home.env.and_then(|e| self.env.get(e)) {
            Some(v) => self.resolve(v),
            None => self.home.join(t.home.dir),
        }
    }

    pub fn global_path(&self, t: &Target) -> Option<PathBuf> {
        t.global_file.map(|f| self.tool_home(t).join(f))
    }

    pub fn skills_dir(&self, t: &Target, user: bool) -> PathBuf {
        if user {
            self.home.join(t.skills_user)
        } else {
            self.cwd.join(t.skills_repo)
        }
    }
}

/// Resolve one `--target` value (a tool name, an alias, `t3-code` or `dir:<path>`).
pub fn parse_one(v: &str, ctx: &Ctx) -> Result<Vec<Sel>> {
    if let Some(d) = v.strip_prefix("dir:") {
        if d.is_empty() {
            return Err(Error::Invalid(
                "dir: needs a path, e.g. dir:~/agent-rules".into(),
            ));
        }
        return Ok(vec![Sel::Dir(ctx.resolve(d))]);
    }
    let n = v.trim().to_ascii_lowercase();
    if n == "t3-code" || n == "t3" {
        return Ok(T3_CODE
            .iter()
            .filter_map(|x| find(x))
            .map(Sel::Tool)
            .collect());
    }
    match find(&n) {
        Some(t) => Ok(vec![Sel::Tool(t)]),
        None => Err(Error::Invalid(format!(
            "unknown target {v:?}; use {}, t3-code or dir:<path>",
            TARGETS
                .iter()
                .map(|t| t.name)
                .collect::<Vec<_>>()
                .join(", ")
        ))),
    }
}

/// True when `p` exists (file or folder).
pub fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}
