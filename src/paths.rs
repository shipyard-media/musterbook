//! Where things live, resolved without reading the process environment so it can be tested
//! directly. Musterbook stands alone: the content root is `~/Musterbook`, and all derived state
//! (index.sqlite, the writer lock) lives in the user cache directory, keyed by the root path.
use crate::atomic::hash_bytes;
use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

pub const CONFIG_FILE: &str = ".musterbook.toml";

/// The subset of the environment that affects paths.
#[derive(Debug, Clone, Default)]
pub struct Env {
    pub home: Option<PathBuf>,
    pub musterbook_home: Option<PathBuf>,
    pub musterbook_cache: Option<PathBuf>,
    /// `MUSTERBOOK_EXTRA_ROOTS`: read-only plan folders, separated like `PATH` (`:` on Unix).
    pub extra_roots: Option<String>,
    /// Platform cache directory: ~/Library/Caches on macOS, $XDG_CACHE_HOME or ~/.cache on Linux.
    pub platform_cache: Option<PathBuf>,
}

fn non_empty(k: &str) -> Option<PathBuf> {
    std::env::var_os(k)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

impl Env {
    pub fn from_process() -> Env {
        Env {
            home: non_empty("HOME").or_else(dirs::home_dir),
            musterbook_home: non_empty("MUSTERBOOK_HOME"),
            musterbook_cache: non_empty("MUSTERBOOK_CACHE"),
            extra_roots: std::env::var("MUSTERBOOK_EXTRA_ROOTS")
                .ok()
                .filter(|v| !v.is_empty()),
            platform_cache: dirs::cache_dir(),
        }
    }

    /// Expand a leading `~/` against HOME.
    pub fn expand(&self, p: &Path) -> PathBuf {
        if let Some(s) = p.to_str() {
            if let Some(rest) = s.strip_prefix("~/") {
                if let Some(h) = &self.home {
                    return h.join(rest);
                }
            }
            if s == "~" {
                if let Some(h) = &self.home {
                    return h.clone();
                }
            }
        }
        p.to_path_buf()
    }
}

/// Content root: `--root`, else `$MUSTERBOOK_HOME`, else `~/Musterbook`.
pub fn resolve_root(flag: Option<&Path>, env: &Env) -> PathBuf {
    if let Some(r) = flag {
        return env.expand(r);
    }
    if let Some(h) = &env.musterbook_home {
        return env.expand(h);
    }
    env.home
        .clone()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Musterbook")
}

/// Cache base: `$MUSTERBOOK_CACHE`, else `<platform cache>/Musterbook`.
pub fn cache_base(env: &Env) -> PathBuf {
    if let Some(c) = &env.musterbook_cache {
        return env.expand(c);
    }
    let base = env
        .platform_cache
        .clone()
        .or_else(|| env.home.as_ref().map(|h| h.join(".cache")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Musterbook")
}

/// Absolute, lexically normalised path; canonical (symlinks resolved) when it exists, so the
/// same folder reached through a symlink or `..` maps to the same cache.
pub fn stable_abs(p: &Path) -> PathBuf {
    if let Ok(c) = p.canonicalize() {
        return c;
    }
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(p))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Per-root cache directory: `<cache base>/<first 16 hex of sha256(stable root path)>`.
pub fn root_cache_dir(base: &Path, root: &Path) -> PathBuf {
    let key = stable_abs(root);
    let h = hash_bytes(key.as_os_str().as_encoded_bytes());
    base.join(&h[..16])
}

/// An extra read-only folder to index, e.g. planloop's plan folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtraRoot {
    pub path: PathBuf,
    /// Document kind: only "plan" is supported in v0.1.
    pub kind: String,
    pub readonly: bool,
}

impl ExtraRoot {
    /// Corpus name used in index paths and search scopes ("plan" -> "plans").
    pub fn corpus(&self) -> String {
        match self.kind.as_str() {
            "plan" => "plans".into(),
            k => k.to_string(),
        }
    }
}

/// Parse `<root>/.musterbook.toml`:
/// ```toml
/// [[extra_roots]]
/// path = "~/Planloop/plans"
/// kind = "plan"
/// readonly = true
/// ```
pub fn parse_config(text: &str, env: &Env, root: &Path) -> Result<Vec<ExtraRoot>> {
    let v: toml::Value =
        toml::from_str(text).map_err(|e| Error::Invalid(format!("{CONFIG_FILE}: {e}")))?;
    let mut out = Vec::new();
    if let Some(t) = v.get("extra_roots") {
        let arr = t.as_array().ok_or_else(|| {
            Error::Invalid(format!(
                "{CONFIG_FILE}: extra_roots must be [[extra_roots]] tables"
            ))
        })?;
        for e in arr {
            let p = e.get("path").and_then(|x| x.as_str()).ok_or_else(|| {
                Error::Invalid(format!("{CONFIG_FILE}: extra_roots entry needs path"))
            })?;
            let kind = e
                .get("kind")
                .and_then(|x| x.as_str())
                .unwrap_or("plan")
                .to_string();
            let readonly = e.get("readonly").and_then(|x| x.as_bool()).unwrap_or(true);
            if kind != "plan" {
                return Err(Error::Invalid(format!(
                    "{CONFIG_FILE}: extra root kind {kind:?} is not supported (only \"plan\")"
                )));
            }
            if !readonly {
                return Err(Error::Invalid(format!(
                    "{CONFIG_FILE}: extra roots are always read-only"
                )));
            }
            let mut path = env.expand(Path::new(p));
            if path.is_relative() {
                path = root.join(path);
            }
            out.push(ExtraRoot {
                path,
                kind,
                readonly,
            });
        }
    }
    Ok(out)
}

/// Extra roots from the config file (if present) plus `MUSTERBOOK_EXTRA_ROOTS`, de-duplicated.
pub fn extra_roots(root: &Path, env: &Env) -> Result<Vec<ExtraRoot>> {
    let mut out = Vec::new();
    let cfg = root.join(CONFIG_FILE);
    match std::fs::read_to_string(&cfg) {
        Ok(t) => out.extend(parse_config(&t, env, root)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    if let Some(list) = &env.extra_roots {
        for p in std::env::split_paths(list).filter(|p| !p.as_os_str().is_empty()) {
            let mut path = env.expand(&p);
            if path.is_relative() {
                path = root.join(path);
            }
            out.push(ExtraRoot {
                path,
                kind: "plan".into(),
                readonly: true,
            });
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|e| seen.insert(stable_abs(&e.path)));
    Ok(out)
}
