//! The managed block: the only part of a file `musterbook sync` ever writes.
//!
//! ```text
//! <!-- musterbook:begin v1 hash=0123456789abcdef -->
//! ...generated text...
//! <!-- musterbook:end -->
//! ```
//!
//! `hash` is the first 16 hex digits of the SHA-256 of the text between the two marker lines
//! (line endings normalised to LF). If the text no longer hashes to the recorded value, somebody
//! edited the block by hand: that is drift, and sync will not overwrite it without `--force`.
//! Markers inside fenced code blocks are ignored, so a document that shows them stays intact.
use crate::atomic::hash_bytes;

pub const VERSION: u32 = 1;
const BEGIN: &str = "<!-- musterbook:begin";
const END: &str = "<!-- musterbook:end -->";

/// Hash recorded in the begin marker.
pub fn short_hash(inner: &str) -> String {
    hash_bytes(inner.replace("\r\n", "\n").as_bytes())[..16].to_string()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Byte range of the whole block, begin line through end line (including its newline).
    pub start: usize,
    pub end: usize,
    /// Text between the marker lines, LF-normalised.
    pub inner: String,
    /// `hash=` from the begin marker, if it had one.
    pub recorded: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scan {
    None,
    One(Found),
    /// Unusable: unterminated, duplicated or written by a newer Musterbook. Never modified.
    Bad(String),
}

fn parse_begin(line: &str) -> Option<Result<Option<String>, String>> {
    let t = line.trim();
    let rest = t.strip_prefix(BEGIN)?.strip_suffix("-->")?;
    let mut version = None;
    let mut hash = None;
    for tok in rest.split_whitespace() {
        if let Some(v) = tok.strip_prefix('v') {
            version = v.parse::<u32>().ok();
        } else if let Some(h) = tok.strip_prefix("hash=") {
            hash = Some(h.to_string());
        }
    }
    Some(match version {
        Some(v) if v <= VERSION => Ok(hash),
        Some(v) => Err(format!(
            "block version v{v} is newer than this Musterbook (v{VERSION})"
        )),
        None => Err("begin marker has no version".into()),
    })
}

pub fn scan(text: &str) -> Scan {
    let mut fenced = false;
    let mut pos = 0usize;
    let mut begin: Option<(usize, Option<String>, usize)> = None; // (line start, hash, inner start)
    let mut found: Option<Found> = None;
    for line in text.split_inclusive('\n') {
        let start = pos;
        pos += line.len();
        let t = line.trim_start();
        if t.starts_with("```") || t.starts_with("~~~") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        if let Some(b) = parse_begin(line) {
            if begin.is_some() || found.is_some() {
                return Scan::Bad("more than one musterbook:begin marker".into());
            }
            match b {
                Ok(h) => begin = Some((start, h, pos)),
                Err(e) => return Scan::Bad(e),
            }
        } else if line.trim() == END {
            let Some((bstart, hash, istart)) = begin.take() else {
                return Scan::Bad("musterbook:end without musterbook:begin".into());
            };
            if found.is_some() {
                return Scan::Bad("more than one block".into());
            }
            found = Some(Found {
                start: bstart,
                end: pos,
                inner: text[istart..start].replace("\r\n", "\n"),
                recorded: hash,
            });
        }
    }
    if begin.is_some() {
        return Scan::Bad("musterbook:begin without musterbook:end".into());
    }
    match found {
        Some(f) => Scan::One(f),
        None => Scan::None,
    }
}

/// The two marker lines around `inner` (which must end with a newline).
pub fn render(inner: &str, nl: &str) -> String {
    let body = if nl == "\r\n" {
        inner.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        inner.to_string()
    };
    format!(
        "{BEGIN} v{VERSION} hash={} -->{nl}{body}{END}{nl}",
        short_hash(inner)
    )
}

pub fn newline_of(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

/// Put `inner` in place of an existing block; everything else is copied byte for byte.
pub fn replace(text: &str, f: &Found, inner: &str) -> String {
    let nl = newline_of(&text[f.start..f.end]);
    format!(
        "{}{}{}",
        &text[..f.start],
        render(inner, nl),
        &text[f.end..]
    )
}

/// Add a block at the end of a file that has none.
pub fn append(text: &str, inner: &str) -> String {
    let nl = newline_of(text);
    let mut out = text.to_string();
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push_str(nl);
        }
        if !out.ends_with("\n\n") && !out.ends_with("\r\n\r\n") {
            out.push_str(nl);
        }
    }
    out.push_str(&render(inner, nl));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_hash() {
        let doc = append("# Notes\n\nmine\n", "hello\n");
        let Scan::One(f) = scan(&doc) else {
            panic!("{doc}")
        };
        assert_eq!(f.inner, "hello\n");
        assert_eq!(f.recorded.as_deref(), Some(short_hash("hello\n").as_str()));
        assert!(doc.starts_with("# Notes\n\nmine\n\n<!-- musterbook:begin v1 hash="));
        let again = replace(&doc, &f, "bye\n");
        assert!(again.starts_with("# Notes\n\nmine\n\n"));
        assert!(again.contains("bye\n<!-- musterbook:end -->"));
    }

    #[test]
    fn fenced_markers_are_ignored_and_bad_blocks_reported() {
        let fenced = "```\n<!-- musterbook:begin v1 hash=ab -->\n```\n";
        assert_eq!(scan(fenced), Scan::None);
        assert!(matches!(
            scan("<!-- musterbook:begin v1 hash=ab -->\nx\n"),
            Scan::Bad(_)
        ));
        assert!(matches!(
            scan("<!-- musterbook:begin v9 hash=ab -->\nx\n<!-- musterbook:end -->\n"),
            Scan::Bad(_)
        ));
    }

    #[test]
    fn crlf_files_stay_crlf_and_hash_the_same() {
        let doc = append("a\r\nb\r\n", "x\ny\n");
        assert!(doc.contains("x\r\ny\r\n<!-- musterbook:end -->\r\n"));
        let Scan::One(f) = scan(&doc) else { panic!() };
        assert_eq!(f.recorded.unwrap(), short_hash(&f.inner));
    }
}
