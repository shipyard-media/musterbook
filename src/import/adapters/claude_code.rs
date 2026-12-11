//! Claude Code. Sources (Anthropic docs, "How Claude remembers your project"):
//! - `CLAUDE.md`, `CLAUDE.local.md`, `.claude/CLAUDE.md` in a project, `~/.claude/CLAUDE.md` for the user
//! - `.claude/rules/**/*.md` and `~/.claude/rules/`, with optional `paths:` front matter
//! - auto memory: `~/.claude/projects/<project>/memory/` holding an index `MEMORY.md` and one
//!   topic file per memory, whose front matter has `type: user|feedback|project|reference`
//!   and a `modified` timestamp that Claude Code writes.
use super::*;
use std::collections::BTreeSet;

const AUTO_TYPES: [&str; 4] = ["user", "feedback", "project", "reference"];

pub fn parse(path: &Path) -> Result<Parsed> {
    let mut out = Parsed::default();
    let files = discover(path);
    if files.is_empty() {
        out.skipped.push(Skip {
            origin: path.display().to_string(),
            reason: "no CLAUDE.md, .claude/rules or auto memory files found here".into(),
        });
    }
    for f in files {
        merge(&mut out, one(path, &f)?);
    }
    Ok(out)
}

fn discover(path: &Path) -> Vec<PathBuf> {
    if path.is_file() {
        return vec![path.to_path_buf()];
    }
    let mut set: BTreeSet<PathBuf> = BTreeSet::new();
    let md = |_: &Path, n: &str| n.ends_with(".md");
    for rel in ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md"] {
        let p = path.join(rel);
        if p.is_file() {
            set.insert(p);
        }
    }
    for rules in [path.join(".claude/rules"), path.join("rules")] {
        if rules.is_dir() {
            set.extend(walk(&rules, 6, &md));
        }
    }
    // ~/.claude/projects/<project>/memory/*.md
    let projects = path.join("projects");
    if projects.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&projects) {
            for e in rd.flatten() {
                let mem = e.path().join("memory");
                if mem.is_dir() {
                    set.extend(walk(&mem, 2, &md));
                }
            }
        }
    }
    // the folder itself is an auto memory folder
    let is_mem_dir = path.file_name().map(|n| n == "memory").unwrap_or(false)
        || path.join("MEMORY.md").is_file();
    if is_mem_dir {
        set.extend(walk(path, 2, &md));
    }
    set.into_iter().collect()
}

fn one(root: &Path, file: &Path) -> Result<Parsed> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let lab = label(root, file);
    if name == "MEMORY.md" {
        let mut p = Parsed::default();
        p.skipped.push(Skip {
            origin: lab,
            reason: "auto memory index (MEMORY.md); its topic files are imported instead".into(),
        });
        return Ok(p);
    }
    let text = read_text(file)?;
    let parsed = doc::parse(&text);
    let ty = fm_str(&parsed.fm, &["type"]).map(|t| t.to_ascii_lowercase());
    let in_mem_dir = file
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n == "memory")
        .unwrap_or(false);
    if ty
        .as_deref()
        .map(|t| AUTO_TYPES.contains(&t))
        .unwrap_or(false)
        && (in_mem_dir || parsed.fm.is_some())
    {
        return Ok(auto_memory(root, file, &lab, &parsed, ty.unwrap()));
    }
    let user = under_home(file, ".claude");
    let kind = if user { "preference" } else { "project" };
    let is_rule = file.components().any(|c| c.as_os_str() == "rules");
    let paths = fm_list(&parsed.fm, &["paths"]);
    let scope = if is_rule && !paths.is_empty() {
        Some(format!("Applies to: {}", paths.join(", ")))
    } else {
        None
    };
    let tags: Vec<&str> = vec![
        "claude-code",
        if user { "user" } else { "project" },
        if is_rule { "rule" } else { "instructions" },
    ];
    instruction_candidates("claude-code", root, file, kind, &tags, scope.as_deref())
}

fn auto_memory(root: &Path, file: &Path, lab: &str, p: &doc::Parsed, ty: String) -> Parsed {
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let title = fm_str(&p.fm, &["name", "title"])
        .or_else(|| doc::first_h1(&p.body))
        .unwrap_or_else(|| humanize(&stem));
    let desc = fm_str(&p.fm, &["description"]);
    let mut body = p.body.trim().to_string();
    if let Some(d) = desc {
        if !body.contains(&d) {
            body = format!("{d}\n\n{body}");
        }
    }
    let kind = match ty.as_str() {
        "user" | "feedback" => "preference",
        "project" => "project",
        _ => "fact",
    };
    let modified = fm_str(&p.fm, &["modified", "updated"])
        .and_then(|s| norm_ts(&s))
        .or_else(|| mtime_ts(file));
    let created = fm_str(&p.fm, &["created"])
        .and_then(|s| norm_ts(&s))
        .or_else(|| modified.clone());
    let mut out = Parsed::default();
    out.candidates.push(Candidate {
        id: String::new(),
        adapter: "claude-code".into(),
        origin: lab.to_string(),
        import_key: format!("claude-code:{lab}"),
        title,
        body,
        kind: kind.into(),
        tags: vec!["claude-code".into(), "auto-memory".into(), ty],
        created,
        updated: modified,
        confidence: None,
        repo: None,
        path: {
            let proj = file
                .parent()
                .and_then(|m| m.parent())
                .and_then(|p| p.file_name())
                .map(|n| doc::slug(&n.to_string_lossy()))
                .unwrap_or_default();
            let stem = doc::slug(&stem);
            if proj.is_empty() {
                stem
            } else {
                format!("{proj}/{stem}")
            }
        },
    });
    let _ = root;
    out
}
