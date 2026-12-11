//! AGENTS.md (Codex and others). Sources (OpenAI Codex docs, "Custom instructions with AGENTS.md"):
//! `~/.codex/AGENTS.override.md` or `~/.codex/AGENTS.md` globally, and one of
//! `AGENTS.override.md` / `AGENTS.md` per directory from the repository root down.
use super::*;

pub fn parse(path: &Path) -> Result<Parsed> {
    let mut out = Parsed::default();
    let files: Vec<PathBuf> = if path.is_file() {
        vec![path.to_path_buf()]
    } else {
        let depth = if path.file_name().map(|n| n == ".codex").unwrap_or(false) {
            0
        } else {
            4
        };
        walk(path, depth, &|_, n| {
            n == "AGENTS.md" || n == "AGENTS.override.md"
        })
    };
    if files.is_empty() {
        out.skipped.push(Skip {
            origin: path.display().to_string(),
            reason: "no AGENTS.md or AGENTS.override.md found".into(),
        });
    }
    for f in files {
        let name = f
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let user = under_home(&f, ".codex");
        let mut tags = vec!["agents-md", if user { "user" } else { "project" }];
        if name == "AGENTS.override.md" {
            tags.push("override");
        }
        merge(
            &mut out,
            instruction_candidates(
                "agents-md",
                path,
                &f,
                if user { "preference" } else { "project" },
                &tags,
                None,
            )?,
        );
    }
    Ok(out)
}
