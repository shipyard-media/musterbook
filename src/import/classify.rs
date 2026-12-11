//! Compare candidates with what is already in the store (and with each other).
//!
//! Classes, checked in this order:
//! 1. `duplicate`:      normalized body hash equals an existing memory's (case, punctuation and spacing ignored).
//! 2. `near_duplicate`: word 3-shingle Jaccard >= 0.70, or one text is >= 0.90 contained in the other
//!    (both with at least 4 shingles). The match may be an older or a newer version.
//! 3. `conflict`:       same title (slug) or same `imported_from` key as an existing memory, but a different body.
//! 4. `new`:            none of the above.
use super::adapters::Candidate;
use crate::atomic::hash_bytes;
use crate::doc;
use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

pub const NEAR_JACCARD: f64 = 0.70;
pub const NEAR_CONTAINMENT: f64 = 0.90;
pub const MIN_SHINGLES_FOR_CONTAINMENT: usize = 4;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    New,
    Duplicate,
    NearDuplicate,
    Conflict,
    Refused,
    Invalid,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Class::New => "NEW",
            Class::Duplicate => "DUPLICATE",
            Class::NearDuplicate => "NEAR-DUP",
            Class::Conflict => "CONFLICT",
            Class::Refused => "REFUSED",
            Class::Invalid => "INVALID",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Match {
    /// `memory/...` path, or `(this import) c-xxxxxxxx` for a match inside the same batch.
    pub path: String,
    pub id: Option<String>,
    pub title: String,
    /// sha256 of the matched file when the plan was made (compare-and-swap on replace).
    pub file_hash: Option<String>,
    pub in_batch: bool,
    pub similarity: f64,
    pub reason: String,
}

pub struct Existing {
    pub path: String,
    pub id: Option<String>,
    pub title: String,
    pub title_key: String,
    pub imported_from: Option<String>,
    pub body: String,
    pub file_hash: Option<String>,
    pub in_batch: bool,
    norm_hash: String,
    shingles: HashSet<u64>,
}

pub fn norm_words(body: &str, title: &str) -> Vec<String> {
    let mut lines = body.lines();
    let mut text = String::new();
    let tk = doc::slug(title);
    let mut first = true;
    for l in lines.by_ref() {
        if first && l.trim().is_empty() {
            continue;
        }
        if first {
            first = false;
            if let Some(h) = l.strip_prefix("# ") {
                if doc::slug(h) == tk {
                    continue; // a leading H1 that repeats the title
                }
            }
        }
        text.push_str(l);
        text.push('\n');
    }
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

fn shingles(words: &[String]) -> HashSet<u64> {
    let k = 3.min(words.len());
    let mut set = HashSet::new();
    if k == 0 {
        return set;
    }
    for w in words.windows(k) {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        w.hash(&mut h);
        set.insert(h.finish());
    }
    set
}

fn hash_words(words: &[String]) -> String {
    hash_bytes(words.join(" ").as_bytes())
}

impl Existing {
    pub fn build(
        path: String,
        id: Option<String>,
        title: String,
        imported_from: Option<String>,
        body: String,
        file_hash: Option<String>,
        in_batch: bool,
    ) -> Existing {
        let w = norm_words(&body, &title);
        Existing {
            title_key: doc::slug(&title),
            norm_hash: hash_words(&w),
            shingles: shingles(&w),
            path,
            id,
            title,
            imported_from,
            body,
            file_hash,
            in_batch,
        }
    }
}

/// Load every memory in the store (reads the files, not the index, so it is never stale).
pub fn load_existing(store: &Store) -> Vec<Existing> {
    let mut out = Vec::new();
    for rel in store.scan() {
        if !rel.starts_with("memory/") {
            continue;
        }
        let Ok(d) = store.read_rel(&rel) else {
            continue;
        };
        let fm = d.front_matter.clone().unwrap_or_default();
        let s = |k: &str| fm.get(k).and_then(|v| v.as_str()).map(String::from);
        let title = s("title")
            .or_else(|| doc::first_h1(&d.body))
            .unwrap_or_else(|| {
                std::path::Path::new(&rel)
                    .file_stem()
                    .map(|x| x.to_string_lossy().to_string())
                    .unwrap_or_default()
            });
        out.push(Existing::build(
            rel,
            s("id"),
            title,
            s("imported_from"),
            d.body,
            Some(d.hash),
            false,
        ));
    }
    out
}

pub struct Probe {
    pub norm_hash: String,
    pub shingles: HashSet<u64>,
    pub title_key: String,
}

pub fn probe(c: &Candidate) -> Probe {
    let w = norm_words(&c.body, &c.title);
    Probe {
        norm_hash: hash_words(&w),
        shingles: shingles(&w),
        title_key: doc::slug(&c.title),
    }
}

fn sim(a: &HashSet<u64>, b: &HashSet<u64>) -> (f64, f64) {
    if a.is_empty() || b.is_empty() {
        return (0.0, 0.0);
    }
    let inter = a.intersection(b).count() as f64;
    let union = (a.len() + b.len()) as f64 - inter;
    (inter / union, inter / a.len().min(b.len()) as f64)
}

/// Classify one candidate against `existing`. Returns (class, best match).
pub fn classify(c: &Candidate, existing: &[Existing]) -> (Class, Option<Match>) {
    let p = probe(c);
    let mk = |e: &Existing, similarity: f64, reason: String| Match {
        path: e.path.clone(),
        id: e.id.clone(),
        title: e.title.clone(),
        file_hash: e.file_hash.clone(),
        in_batch: e.in_batch,
        similarity,
        reason,
    };
    if let Some(e) = existing.iter().find(|e| e.norm_hash == p.norm_hash) {
        return (
            Class::Duplicate,
            Some(mk(
                e,
                1.0,
                "same text after normalizing case, punctuation and spacing".into(),
            )),
        );
    }
    let mut best: Option<(&Existing, f64, f64)> = None;
    for e in existing {
        let (j, cont) = sim(&p.shingles, &e.shingles);
        let enough = p.shingles.len().min(e.shingles.len()) >= MIN_SHINGLES_FOR_CONTAINMENT;
        let near = j >= NEAR_JACCARD || (enough && cont >= NEAR_CONTAINMENT);
        if near
            && best
                .map(|b| j.max(cont * 0.99) > b.1.max(b.2 * 0.99))
                .unwrap_or(true)
        {
            best = Some((e, j, cont));
        }
    }
    if let Some((e, j, cont)) = best {
        let why = if j >= NEAR_JACCARD {
            format!(
                "{:.0}% of word triples shared (threshold {:.0}%)",
                j * 100.0,
                NEAR_JACCARD * 100.0
            )
        } else {
            format!(
                "{:.0}% of the shorter text is contained in the other (threshold {:.0}%)",
                cont * 100.0,
                NEAR_CONTAINMENT * 100.0
            )
        };
        return (Class::NearDuplicate, Some(mk(e, j, why)));
    }
    if let Some(e) = existing
        .iter()
        .find(|e| e.imported_from.as_deref() == Some(c.import_key.as_str()))
    {
        let (j, _) = sim(&p.shingles, &e.shingles);
        return (
            Class::Conflict,
            Some(mk(
                e,
                j,
                "imported from the same place before, text changed".into(),
            )),
        );
    }
    if let Some(e) = existing
        .iter()
        .find(|e| !p.title_key.is_empty() && e.title_key == p.title_key)
    {
        let (j, _) = sim(&p.shingles, &e.shingles);
        return (
            Class::Conflict,
            Some(mk(e, j, "same title, different text".into())),
        );
    }
    (Class::New, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(title: &str, body: &str, key: &str) -> Candidate {
        Candidate {
            id: "c-0".into(),
            adapter: "t".into(),
            origin: "o".into(),
            import_key: key.into(),
            title: title.into(),
            body: body.into(),
            kind: "fact".into(),
            tags: vec![],
            created: None,
            updated: None,
            confidence: None,
            repo: None,
            path: String::new(),
        }
    }
    fn ex(title: &str, body: &str) -> Existing {
        Existing::build(
            "memory/x.md".into(),
            Some("mem_1".into()),
            title.into(),
            None,
            body.into(),
            Some("h".into()),
            false,
        )
    }

    #[test]
    fn exact_ignores_case_and_punctuation() {
        let (c, m) = classify(
            &cand("A", "Use pnpm, not npm!", "k"),
            &[ex("B", "use PNPM not npm")],
        );
        assert_eq!(c, Class::Duplicate);
        assert_eq!(m.unwrap().similarity, 1.0);
    }

    #[test]
    fn near_duplicate_threshold() {
        let old = "Always run the full test suite before pushing to main and never skip the linter step in CI";
        let new = "Always run the full test suite before pushing to main and never skip the linter step in CI today";
        assert_eq!(
            classify(&cand("A", new, "k"), &[ex("B", old)]).0,
            Class::NearDuplicate
        );
        let other = "Deploys go out on Tuesdays after the release checklist is complete and the on-call is notified";
        assert_eq!(
            classify(&cand("A", other, "k"), &[ex("B", old)]).0,
            Class::New
        );
    }

    #[test]
    fn same_title_different_body_is_conflict() {
        let (c, _) = classify(
            &cand(
                "Package manager",
                "We use yarn workspaces everywhere in this monorepo.",
                "k",
            ),
            &[ex(
                "Package manager",
                "Use pnpm for every install, never npm or yarn, in all repositories.",
            )],
        );
        assert_eq!(c, Class::Conflict);
    }

    #[test]
    fn leading_h1_repeating_title_is_ignored() {
        let (c, _) = classify(
            &cand("Editor", "Prefers Neovim with the default theme.", "k"),
            &[ex(
                "Editor",
                "# Editor\n\nPrefers Neovim with the default theme.",
            )],
        );
        assert_eq!(c, Class::Duplicate);
    }
}
