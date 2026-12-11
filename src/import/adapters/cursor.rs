//! Cursor. Sources (Cursor docs, "Rules"): project rules are `.mdc` files in `.cursor/rules/`
//! (subfolders allowed) with `description`, `globs` and `alwaysApply` front matter; plain `.md`
//! there is ignored by Cursor. The legacy single `.cursorrules` file is still read.
//! User Rules live in Cursor's settings, not on disk, so they cannot be imported from files.
use super::*;

pub fn parse(path: &Path) -> Result<Parsed> {
    let mut out = Parsed::default();
    let files: Vec<PathBuf> = if path.is_file() {
        vec![path.to_path_buf()]
    } else {
        let mut v = walk(path, 6, &|p, n| {
            n == ".cursorrules"
                || (n.ends_with(".mdc")
                    && p.to_string_lossy().replace('\\', "/").contains("rules/"))
        });
        if v.is_empty() {
            // a bare folder of .mdc files
            v = walk(path, 3, &|_, n| n.ends_with(".mdc"));
        }
        v
    };
    if files.is_empty() {
        out.skipped.push(Skip {
            origin: path.display().to_string(),
            reason: "no .cursor/rules/*.mdc or .cursorrules found".into(),
        });
    }
    for f in files {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if name == ".cursorrules" {
            merge(
                &mut out,
                instruction_candidates(
                    "cursor",
                    path,
                    &f,
                    "project",
                    &["cursor", "legacy-rules"],
                    None,
                )?,
            );
        } else {
            merge(&mut out, rule(path, &f)?);
        }
    }
    Ok(out)
}

/// Front matter as written by Cursor often is not valid YAML (`globs: **/*.ts` starts with `*`),
/// so fall back to reading `key: value` lines.
fn lenient(raw: &str) -> Vec<(String, String)> {
    raw.lines()
        .filter_map(|l| {
            let (k, v) = l.split_once(':')?;
            let k = k.trim();
            if k.is_empty() || k.contains(' ') || l.starts_with(' ') {
                return None;
            }
            Some((
                k.to_string(),
                v.trim().trim_matches(['"', '\'']).to_string(),
            ))
        })
        .collect()
}

fn rule(root: &Path, file: &Path) -> Result<Parsed> {
    let text = read_text(file)?;
    let lab = label(root, file);
    let mut out = Parsed::default();
    let (raw, body) = match doc::split(&text) {
        Ok((raw, body)) => (raw.map(|r| r.to_string()), body.to_string()),
        Err(_) => (None, text.clone()),
    };
    let kv = raw.as_deref().map(lenient).unwrap_or_default();
    let get = |k: &str| {
        kv.iter()
            .find(|(a, _)| a == k)
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    let stem = file
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let heading = doc::first_h1(&body).unwrap_or_else(|| humanize(&stem));
    let mut head = String::new();
    if let Some(d) = get("description") {
        head.push_str(&format!("_{d}_\n\n"));
    }
    let always = get("alwaysApply")
        .map(|v| v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if always {
        head.push_str("Always applied.\n\n");
    } else if let Some(g) = get("globs") {
        head.push_str(&format!("Applies to: {g}\n\n"));
    }
    let ts = mtime_ts(file);
    out.candidates.push(Candidate {
        id: String::new(),
        adapter: "cursor".into(),
        origin: lab.clone(),
        import_key: format!("cursor:{lab}"),
        title: format!("{lab}: {heading}"),
        body: format!("{head}{}", body.trim()),
        kind: "project".into(),
        tags: vec!["cursor".into(), "rule".into()],
        created: ts.clone(),
        updated: ts,
        confidence: None,
        repo: None,
        path: path_hint(&lab, ""),
    });
    Ok(out)
}
