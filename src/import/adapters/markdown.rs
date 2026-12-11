//! Markdown folders and pasted memory lists.
//! - Basic Memory (docs: NOTE-FORMAT.md): one note per file, front matter `title`, `type`, `tags`,
//!   `permalink`; `## Observations` / `## Relations` lists are plain Markdown and are kept verbatim.
//! - Obsidian vaults: one note per file, optional front matter (`tags`, `created`, `aliases`);
//!   `.obsidian/` and other dot-folders are skipped; `[[wikilinks]]` stay in the text.
//! - A single `.md` / `.txt` file, such as the text ChatGPT or Claude.ai print for "write out your
//!   memories of me": split into one memory per bullet or per `##` section.
//!   (OpenAI documents no saved-memory file in the ChatGPT data export, and Claude.ai exports memory
//!   as text, so this is the supported route for both.)
use super::*;

pub fn parse(path: &Path, opts: &ParseOpts) -> Result<Parsed> {
    if path.is_dir() {
        let files = walk(path, 12, &|_, n| {
            let l = n.to_ascii_lowercase();
            l.ends_with(".md") || l.ends_with(".markdown")
        });
        let mut out = Parsed::default();
        if files.is_empty() {
            out.skipped.push(Skip {
                origin: path.display().to_string(),
                reason: "no .md files found".into(),
            });
        }
        for f in files {
            match note(path, &f) {
                Some(c) => out.candidates.push(c),
                None => out.skipped.push(Skip {
                    origin: label(path, &f),
                    reason: "empty".into(),
                }),
            }
        }
        Ok(out)
    } else {
        single(path, opts.split.as_deref().unwrap_or("auto"))
    }
}

fn kind_of(fm: &Option<serde_json::Value>) -> String {
    let k = fm_str(fm, &["kind", "type"])
        .map(|k| k.to_ascii_lowercase())
        .unwrap_or_default();
    match k.as_str() {
        "fact" | "preference" | "project" | "person" | "decision" => k,
        "preferences" => "preference".into(),
        "people" => "person".into(),
        "projects" => "project".into(),
        "decisions" => "decision".into(),
        _ => "fact".into(),
    }
}

fn note(root: &Path, file: &Path) -> Option<Candidate> {
    let text = read_text(file).ok()?;
    let p = doc::parse(&text);
    let body = p.body.trim().to_string();
    if body.is_empty() {
        return None;
    }
    let lab = label(root, file);
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let title = fm_str(&p.fm, &["title", "name"])
        .or_else(|| doc::first_h1(&body))
        .unwrap_or_else(|| humanize(&stem));
    let rel = lab
        .split_once('/')
        .map(|x| x.1.to_string())
        .unwrap_or(lab.clone());
    let key = fm_str(&p.fm, &["permalink"]).unwrap_or(rel);
    let mtime = mtime_ts(file);
    let created = fm_str(&p.fm, &["created", "created_at", "date"])
        .and_then(|s| norm_ts(&s))
        .or_else(|| mtime.clone());
    let updated = fm_str(
        &p.fm,
        &["modified", "updated", "updated_at", "last_modified"],
    )
    .and_then(|s| norm_ts(&s))
    .or_else(|| mtime.clone());
    let confidence = fm_str(&p.fm, &["confidence"])
        .map(|c| c.to_ascii_lowercase())
        .filter(|c| ["high", "medium", "low"].contains(&c.as_str()));
    Some(Candidate {
        id: String::new(),
        adapter: "markdown".into(),
        origin: lab,
        import_key: format!("markdown:{key}"),
        title,
        body,
        kind: kind_of(&p.fm),
        tags: fm_list(&p.fm, &["tags", "tag"]),
        created,
        updated,
        confidence,
        repo: None,
        path: {
            let (root_name, rest) = lab_for_path(root, file);
            let rest = rest
                .rsplit_once('.')
                .map(|x| x.0.to_string())
                .unwrap_or(rest);
            let _ = root_name;
            rest.split('/')
                .map(doc::slug)
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join("/")
        },
    })
}

fn lab_for_path(root: &Path, file: &Path) -> (String, String) {
    let l = label(root, file);
    match l.split_once('/') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (String::new(), l),
    }
}

fn is_bullet(l: &str) -> Option<&str> {
    let t = l.trim_start();
    if l.len() - t.len() > 1 {
        return None; // nested
    }
    for m in ["- ", "* ", "+ "] {
        if let Some(r) = t.strip_prefix(m) {
            // task list checkboxes are not memories
            if r.starts_with("[ ]") || r.starts_with("[x]") {
                return None;
            }
            return Some(r.trim());
        }
    }
    // "1. text" / "1) text"
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && digits <= 3 {
        let rest = &t[digits..];
        if let Some(r) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            return Some(r.trim());
        }
    }
    None
}

fn single(path: &Path, split: &str) -> Result<Parsed> {
    let text = read_text(path)?;
    let p = doc::parse(&text);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let mtime = mtime_ts(path);
    let body = p.body.clone();
    let mode = match split {
        "auto" => detect(&body),
        "file" | "bullets" | "headings" | "paragraphs" => split,
        other => {
            return Err(Error::Invalid(format!(
                "--split must be auto, file, bullets, headings or paragraphs (got {other:?})"
            )))
        }
    };
    let mut out = Parsed::default();
    let mut push = |n: usize, title: String, text: String, tags: Vec<String>| {
        out.candidates.push(Candidate {
            id: String::new(),
            adapter: "markdown".into(),
            origin: format!("{name}#{n}"),
            import_key: format!("markdown:{name}#{n}"),
            title,
            body: text,
            kind: "fact".into(),
            tags,
            created: mtime.clone(),
            updated: mtime.clone(),
            confidence: None,
            repo: None,
            path: String::new(),
        });
    };
    match mode {
        "file" => {
            if let Some(c) = note(path, path) {
                out.candidates.push(c);
            }
        }
        "headings" => {
            for (i, s) in sections(&body, &humanize(name.trim_end_matches(".md")))
                .into_iter()
                .enumerate()
            {
                push(i + 1, s.heading.clone(), s.text, vec![]);
            }
        }
        "paragraphs" => {
            for (i, para) in body
                .split("\n\n")
                .map(str::trim)
                .filter(|x| x.len() > 3)
                .enumerate()
            {
                push(
                    i + 1,
                    one_line(para.trim_start_matches('#').trim(), 80),
                    para.to_string(),
                    vec![],
                );
            }
        }
        _ => {
            let mut heading: Option<String> = None;
            let mut items: Vec<(Option<String>, String)> = Vec::new();
            let mut cur: Option<String> = None;
            for line in body.lines() {
                let t = line.trim();
                if t.starts_with('#') {
                    if let Some(c) = cur.take() {
                        items.push((heading.clone(), c));
                    }
                    heading = Some(t.trim_start_matches('#').trim().to_string());
                } else if let Some(b) = is_bullet(line) {
                    if let Some(c) = cur.take() {
                        items.push((heading.clone(), c));
                    }
                    cur = Some(b.to_string());
                } else if t.is_empty() {
                    if let Some(c) = cur.take() {
                        items.push((heading.clone(), c));
                    }
                } else if let Some(c) = cur.as_mut() {
                    c.push('\n');
                    c.push_str(t);
                }
            }
            if let Some(c) = cur.take() {
                items.push((heading.clone(), c));
            }
            for (i, (h, t)) in items.into_iter().enumerate() {
                if t.len() < 3 {
                    continue;
                }
                let first = t.lines().next().unwrap_or("").to_string();
                push(i + 1, one_line(&first, 80), t, h.into_iter().collect());
            }
        }
    }
    Ok(out)
}

/// bullets when most of the text is a list, headings when there are 2+ H2s, else the whole file.
fn detect(body: &str) -> &'static str {
    let lines: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let bullets = body.lines().filter(|l| is_bullet(l).is_some()).count();
    if bullets >= 2 && bullets * 10 >= lines.len() * 6 {
        return "bullets";
    }
    let mut fenced = false;
    let mut h2 = 0;
    for l in body.lines() {
        if l.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if !fenced && l.starts_with("## ") {
            h2 += 1;
        }
    }
    if h2 >= 2 {
        "headings"
    } else {
        "file"
    }
}
