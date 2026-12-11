//! Repository identity for scoping memory: the git remote URL (normalised), falling back to the
//! path. No `git` process is spawned: the repo's `config` file is read directly.
use std::path::{Path, PathBuf};

/// What we know about the repository around a directory.
#[derive(Debug, Clone)]
pub struct RepoInfo {
    /// The directory that was asked about (canonical when possible).
    pub dir: PathBuf,
    /// Top of the working tree, when `dir` is inside a git repository.
    pub root: Option<PathBuf>,
    /// Normalised remote URLs, `origin` first.
    pub remotes: Vec<String>,
}

impl RepoInfo {
    /// The identity written to a memory's `repo` key: the first remote, else the path.
    pub fn primary(&self) -> String {
        self.remotes
            .first()
            .cloned()
            .unwrap_or_else(|| self.base().display().to_string())
    }

    /// Every spelling a memory's `repo` may use to refer to this repository: all remotes and the path.
    pub fn ids(&self) -> Vec<String> {
        let mut v = self.remotes.clone();
        let p = self.base().display().to_string();
        if !v.contains(&p) {
            v.push(p);
        }
        v
    }

    /// Repository root when there is one, else the directory itself.
    pub fn base(&self) -> &Path {
        self.root.as_deref().unwrap_or(&self.dir)
    }
}

/// Normalise a remote URL or a path so that `git@github.com:Acme/Widgets.git`,
/// `https://user@github.com/acme/widgets` and `ssh://git@github.com:22/acme/widgets.git`
/// all become `github.com/acme/widgets`. Absolute paths are kept as they are (minus a trailing slash).
pub fn normalize(s: &str) -> String {
    let t = s.trim();
    if t.starts_with('/') || t == "~" || t.starts_with("~/") {
        let p = t.trim_end_matches('/');
        return if p.is_empty() {
            "/".into()
        } else {
            p.to_string()
        };
    }
    if let Some(rest) = t.strip_prefix("file://") {
        return normalize(rest);
    }
    let (had_scheme, rest) = match t.split_once("://") {
        Some((_, r)) => (true, r),
        None => (false, t),
    };
    // drop user[:password]@ from the authority
    let rest = match (rest.find('@'), rest.find('/')) {
        (Some(at), Some(sl)) if at < sl => &rest[at + 1..],
        (Some(at), None) => &rest[at + 1..],
        _ => rest,
    };
    let mut out = if had_scheme {
        // host[:port]/path -> host/path
        match rest.split_once('/') {
            Some((auth, path)) => format!("{}/{path}", auth.split(':').next().unwrap_or(auth)),
            None => rest.split(':').next().unwrap_or(rest).to_string(),
        }
    } else if let Some((host, path)) = rest.split_once(':') {
        // scp-like: host:owner/name
        format!("{host}/{}", path.trim_start_matches('/'))
    } else {
        rest.to_string()
    };
    out = out.trim_end_matches('/').to_string();
    if let Some(x) = out.strip_suffix(".git") {
        out = x.to_string();
    }
    out.to_lowercase()
}

/// `[remote "name"]` / `url = ...` pairs from a git config file, in file order.
pub fn parse_remotes(config: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    for line in config.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            cur = l
                .strip_prefix("[remote \"")
                .and_then(|r| r.strip_suffix("\"]"))
                .map(|n| n.to_string());
        } else if let (Some(name), Some((k, v))) = (&cur, l.split_once('=')) {
            if k.trim().eq_ignore_ascii_case("url") && !v.trim().is_empty() {
                out.push((name.clone(), v.trim().trim_matches('"').to_string()));
            }
        }
    }
    out
}

/// Find the git working tree around `dir` and read its remotes.
pub fn detect(dir: &Path) -> RepoInfo {
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let mut root = None;
    let mut cur = Some(dir.as_path());
    while let Some(d) = cur {
        if d.join(".git").exists() {
            root = Some(d.to_path_buf());
            break;
        }
        cur = d.parent();
    }
    let mut remotes: Vec<String> = Vec::new();
    if let Some(r) = &root {
        if let Some(cfg) = config_path(r).and_then(|p| std::fs::read_to_string(p).ok()) {
            let mut all = parse_remotes(&cfg);
            // origin first, then the rest in file order
            all.sort_by_key(|(n, _)| n != "origin");
            for (_, url) in all {
                let n = normalize(&url);
                if !n.is_empty() && !remotes.contains(&n) {
                    remotes.push(n);
                }
            }
        }
    }
    RepoInfo { dir, root, remotes }
}

/// `<root>/.git/config`, following a worktree's `.git` file and `commondir`.
fn config_path(root: &Path) -> Option<PathBuf> {
    let dot = root.join(".git");
    if dot.is_dir() {
        return Some(dot.join("config"));
    }
    let t = std::fs::read_to_string(&dot).ok()?;
    let gitdir = t.lines().find_map(|l| l.strip_prefix("gitdir:"))?.trim();
    let gd = if Path::new(gitdir).is_absolute() {
        PathBuf::from(gitdir)
    } else {
        root.join(gitdir)
    };
    let common = std::fs::read_to_string(gd.join("commondir")).ok().map(|c| {
        let c = c.trim();
        if Path::new(c).is_absolute() {
            PathBuf::from(c)
        } else {
            gd.join(c)
        }
    });
    Some(common.unwrap_or(gd).join("config"))
}

/// Resolve a user-supplied `--repo` value: an existing directory means "that repository's
/// identity"; anything else is taken as a remote URL or path and normalised.
pub fn resolve_value(v: &str, cwd: &Path) -> String {
    let p = if let Some(r) = v.strip_prefix("~/") {
        dirs::home_dir()
            .map(|h| h.join(r))
            .unwrap_or_else(|| PathBuf::from(v))
    } else {
        let p = PathBuf::from(v);
        if p.is_absolute() {
            p
        } else {
            cwd.join(p)
        }
    };
    if p.is_dir() {
        detect(&p).primary()
    } else {
        normalize(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_remote_spellings() {
        for u in [
            "git@github.com:Acme/Widgets.git",
            "https://github.com/acme/widgets",
            "https://user:tok@github.com/Acme/Widgets.git/",
            "ssh://git@github.com:22/acme/widgets.git",
            "github.com/acme/widgets",
        ] {
            assert_eq!(normalize(u), "github.com/acme/widgets", "{u}");
        }
        assert_eq!(normalize("/home/a/proj/"), "/home/a/proj");
    }

    #[test]
    fn reads_remotes_origin_first() {
        let cfg = "[core]\n\turl = nope\n[remote \"up\"]\n\turl = git@example.org:team/up.git\n[remote \"origin\"]\n\turl = https://example.org/me/fork.git\n";
        let r = parse_remotes(cfg);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].0, "up");
    }
}
