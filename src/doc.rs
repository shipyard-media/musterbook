//! Front matter split / parse / minimal textual edit, and per-document analysis for the index.
use serde_json::Value;

pub const SCHEMA: i64 = 1;

/// Split `text` into (raw front matter, body). Front matter must start on line 1 with `---`.
/// Returns `(None, text)` when there is none; `Err` text when the block is never closed.
/// Readers accept `---` or `...` as the closing line, which must be within the first 1,000 lines
/// of the file (Hashmark's rule; line 1 is the opening `---`). Writers only ever emit `---`.
pub const MAX_FRONT_MATTER_LINES: usize = 1000;

pub fn is_close(trimmed: &str) -> bool {
    trimmed == "---" || trimmed == "..."
}
pub fn split(text: &str) -> Result<(Option<&str>, &str), String> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = if let Some(r) = t.strip_prefix("---\n") {
        r
    } else if let Some(r) = t.strip_prefix("---\r\n") {
        r
    } else {
        return Ok((None, t));
    };
    let mut pos = 0usize;
    // lines consumed by line 1 (opening ---): the loop starts at file line 2
    for (i, line) in rest.split_inclusive('\n').enumerate() {
        if i + 2 > MAX_FRONT_MATTER_LINES {
            break;
        }
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if is_close(trimmed) {
            let fm = &rest[..pos];
            let body = &rest[pos + line.len()..];
            return Ok((Some(fm), body));
        }
        pos += line.len();
    }
    Err(format!("front matter block opened with --- is not closed by --- or ... within {MAX_FRONT_MATTER_LINES} lines"))
}

#[derive(Debug, Clone, Default)]
pub struct Parsed {
    pub raw_fm: Option<String>,
    pub fm: Option<Value>,
    pub body: String,
    pub error: Option<String>,
}

pub fn parse(text: &str) -> Parsed {
    match split(text) {
        Err(e) => Parsed {
            body: text.to_string(),
            error: Some(e),
            ..Default::default()
        },
        Ok((None, body)) => Parsed {
            body: body.to_string(),
            ..Default::default()
        },
        Ok((Some(raw), body)) => {
            let mut p = Parsed {
                raw_fm: Some(raw.to_string()),
                body: body.to_string(),
                ..Default::default()
            };
            match serde_yaml_ng::from_str::<serde_yaml_ng::Value>(raw) {
                Ok(serde_yaml_ng::Value::Null) => p.fm = Some(Value::Object(Default::default())),
                Ok(v) => match serde_json::to_value(&v) {
                    Ok(j @ Value::Object(_)) => p.fm = Some(j),
                    Ok(_) => p.error = Some("front matter is not a mapping".into()),
                    Err(e) => p.error = Some(format!("front matter: {e}")),
                },
                Err(e) => p.error = Some(format!("front matter: {e}")),
            }
            p
        }
    }
}

/// Render a YAML scalar for a string, plain when obviously safe, otherwise quoted by serde.
pub fn scalar(s: &str) -> String {
    let reserved = [
        "true", "false", "null", "yes", "no", "on", "off", "~", "y", "n",
    ];
    let plain = !s.is_empty()
        && s.len() <= 120
        && s.chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || " _.,/()'-:".contains(c))
        && !s.contains(": ")
        && !s.ends_with(':')
        && !s.ends_with(' ')
        && !reserved.contains(&s.to_ascii_lowercase().as_str())
        && s.parse::<f64>().is_err()
        && !s.starts_with("0x");
    if plain {
        s.to_string()
    } else {
        // serde_yaml_ng emits a quoted or block scalar followed by newline.
        let y = serde_yaml_ng::to_string(s).unwrap_or_else(|_| format!("{s:?}"));
        let y = y.trim_end().to_string();
        if y.contains('\n') {
            serde_json::to_string(s).unwrap()
        } else {
            y
        }
    }
}

pub fn flow_list(items: &[String]) -> String {
    format!(
        "[{}]",
        items
            .iter()
            .map(|s| scalar(s))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn key_of(line: &str) -> Option<&str> {
    if line.starts_with(' ') || line.starts_with('\t') || line.starts_with('#') {
        return None;
    }
    let idx = line.find(':')?;
    let k = &line[..idx];
    if k.is_empty() || k.contains(' ') {
        None
    } else {
        Some(k)
    }
}

/// Minimal textual edit of top-level scalar keys in a raw front matter block.
/// `set` replaces or appends; `if_missing` only appends when the key is absent.
/// Comments, key order and every other line stay exactly as they were.
pub fn edit_keys(raw: &str, set: &[(&str, String)], if_missing: &[(&str, String)]) -> String {
    let nl = if raw.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = raw
        .split_inclusive('\n')
        .map(|l| l.trim_end_matches(['\n', '\r']).to_string())
        .collect();
    let find = |lines: &Vec<String>, k: &str| lines.iter().position(|l| key_of(l) == Some(k));
    for (k, v) in set {
        let new = format!("{k}: {v}");
        match find(&lines, k) {
            Some(i) => {
                // drop continuation lines of a previous multi-line value
                let mut j = i + 1;
                while j < lines.len()
                    && (lines[j].starts_with(' ') || lines[j].starts_with('\t'))
                    && key_of(&lines[j]).is_none()
                    && !lines[j].trim_start().starts_with("- ")
                {
                    j += 1;
                }
                lines.splice(i..j, [new]);
            }
            None => lines.push(new),
        }
    }
    for (k, v) in if_missing {
        if find(&lines, k).is_none() {
            lines.push(format!("{k}: {v}"));
        }
    }
    let mut out = lines.join(nl);
    out.push_str(nl);
    out
}

pub fn render(raw_fm: &str, body: &str) -> String {
    let fm = if raw_fm.ends_with('\n') {
        raw_fm.to_string()
    } else {
        format!("{raw_fm}\n")
    };
    format!("---\n{fm}---\n{body}")
}

pub fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    let t = out.trim_end_matches('-');
    let t: String = t.chars().take(64).collect();
    t.trim_end_matches('-').to_string()
}

pub fn first_h1(body: &str) -> Option<String> {
    let mut fenced = false;
    for l in body.lines() {
        if l.trim_start().starts_with("```") || l.trim_start().starts_with("~~~") {
            fenced = !fenced;
        }
        if !fenced {
            if let Some(r) = l.strip_prefix("# ") {
                return Some(r.trim().to_string());
            }
        }
    }
    None
}

/// How a note begins, on one line of at most 240 characters, for a list. A first heading that
/// only repeats the title is left out.
pub fn preview(body: &str, title: &str) -> String {
    const MAX: usize = 240;
    let mut lines = body
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();
    if lines
        .peek()
        .and_then(|l| l.strip_prefix("# "))
        .is_some_and(|h| h.trim() == title.trim())
    {
        lines.next();
    }
    let mut out = String::new();
    let mut n = 0;
    for l in lines {
        if n >= MAX {
            break;
        }
        if n > 0 {
            out.push(' ');
            n += 1;
        }
        for c in l.chars().take(MAX - n.min(MAX)) {
            out.push(c);
            n += 1;
        }
    }
    out
}

/// Split a Markdown body into (heading, text) chunks of at most ~1200 chars.
pub fn chunk(body: &str) -> Vec<(String, String)> {
    const MAX: usize = 1200;
    // Single-line HTML comments (plan step markers like <!-- step:s1 -->) are not searchable text.
    static COMMENT: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = COMMENT.get_or_init(|| regex::Regex::new(r"<!--.*?-->").unwrap());
    let cleaned = re.replace_all(body, "");
    let body = cleaned.as_ref();
    let mut sections: Vec<(String, String)> = vec![(String::new(), String::new())];
    let mut fenced = false;
    for line in body.lines() {
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
        }
        if !fenced && line.starts_with('#') {
            let hashes = line.chars().take_while(|c| *c == '#').count();
            if hashes <= 6 && line[hashes..].starts_with(' ') {
                sections.push((line[hashes..].trim().to_string(), String::new()));
                continue;
            }
        }
        let cur = &mut sections.last_mut().unwrap().1;
        cur.push_str(line);
        cur.push('\n');
    }
    let mut out = Vec::new();
    for (h, text) in sections {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let mut buf = String::new();
        for para in text.split("\n\n") {
            if !buf.is_empty() && buf.len() + para.len() + 2 > MAX {
                out.push((h.clone(), std::mem::take(&mut buf)));
            }
            if para.len() > MAX {
                // hard split on char boundaries
                let mut s = para;
                while s.len() > MAX {
                    let mut cut = MAX;
                    while !s.is_char_boundary(cut) {
                        cut -= 1;
                    }
                    out.push((h.clone(), s[..cut].to_string()));
                    s = &s[cut..];
                }
                buf.push_str(s);
            } else {
                if !buf.is_empty() {
                    buf.push_str("\n\n");
                }
                buf.push_str(para);
            }
        }
        if !buf.is_empty() {
            out.push((h.clone(), buf));
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct Analyzed {
    pub corpus: String,
    pub doc_id: Option<String>,
    pub kind: Option<String>,
    pub title: String,
    pub tags: String,
    pub front_json: String,
    pub updated: Option<String>,
    pub error: Option<String>,
    pub chunks: Vec<(String, String)>,
}

pub fn corpus_of(rel: &str) -> &str {
    rel.split('/').next().unwrap_or("")
}

pub fn analyze(rel: &str, text: &str) -> Analyzed {
    let p = parse(text);
    let fm = p.fm.clone().unwrap_or(Value::Object(Default::default()));
    let s = |k: &str| fm.get(k).and_then(|v| v.as_str()).map(|x| x.to_string());
    let stem = std::path::Path::new(rel)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(rel);
    let stem = if stem == "SKILL" {
        rel.split('/').nth(1).unwrap_or(stem)
    } else {
        stem
    };
    let title = s("title")
        .or_else(|| s("name"))
        .or_else(|| first_h1(&p.body))
        .unwrap_or_else(|| stem.to_string());
    let doc_id = s("id").or_else(|| s("name"));
    let tags = fm
        .get("tags")
        .and_then(|t| t.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    let mut chunks = chunk(&p.body);
    if let Some(d) = s("description") {
        chunks.insert(0, ("description".into(), d));
    }
    if chunks.is_empty() {
        chunks.push((String::new(), String::new()));
    }
    Analyzed {
        corpus: corpus_of(rel).to_string(),
        doc_id,
        kind: s("kind"),
        title,
        tags,
        front_json: fm.to_string(),
        updated: s("updated"),
        error: p.error,
        chunks,
    }
}

/// Step ids from `<!-- step:sN -->` markers that appear more than once in a plan body.
pub fn duplicate_step_ids(body: &str) -> Vec<String> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"<!--\s*step:([A-Za-z0-9_-]+)\s*-->").unwrap());
    let mut seen = std::collections::HashSet::new();
    let mut dup = Vec::new();
    for c in re.captures_iter(body) {
        if !seen.insert(c[1].to_string()) && !dup.contains(&c[1].to_string()) {
            dup.push(c[1].to_string());
        }
    }
    dup
}
