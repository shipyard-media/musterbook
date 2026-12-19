//! Secret guard. Refuses writes whose content looks like a key, token or private key.
//! Findings never include the matched text, only the kind, field and line.
use regex::Regex;
use serde::Serialize;
use std::borrow::Cow;
use std::sync::OnceLock;

/// Exact stand-ins exeat injects in place of a provider key. Matched as a whole
/// whitespace-delimited token: a longer token, or a real key on the same line, is not covered.
const EGRESS_PLACEHOLDERS: &[&str] = &[
    "exeat-egress-anthropic-placeholder",
    "exeat-egress-openai-placeholder",
    "exeat-egress-xai-placeholder",
];

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SecretFinding {
    pub kind: &'static str,
    pub field: String,
    pub line: usize,
}

struct Rule {
    kind: &'static str,
    re: Regex,
}

fn rules() -> &'static Vec<Rule> {
    static R: OnceLock<Vec<Rule>> = OnceLock::new();
    R.get_or_init(|| {
        let defs: &[(&str, &str)] = &[
            (
                "private-key-block",
                r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY( BLOCK)?-----",
            ),
            ("aws-access-key-id", r"\b(AKIA|ASIA)[0-9A-Z]{16}\b"),
            ("anthropic-key", r"\bsk-ant-[A-Za-z0-9_-]{16,}"),
            (
                "openai-style-key",
                r"\bsk-(proj-|live-|svcacct-)?[A-Za-z0-9_-]{24,}",
            ),
            (
                "github-token",
                r"\b(gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,})",
            ),
            ("slack-token", r"\bxox[abprs]-[A-Za-z0-9-]{10,}"),
            ("google-api-key", r"\bAIza[0-9A-Za-z_-]{35}"),
            ("stripe-key", r"\b[rs]k_(live|test)_[0-9A-Za-z]{16,}"),
            ("xai-key", r"\bxai-[A-Za-z0-9]{32,}"),
            (
                "jwt",
                r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}",
            ),
            ("bearer-token", r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{24,}"),
            (
                "url-credentials",
                r"(?i)\b[a-z][a-z0-9+.-]*://[^\s/:@]+:[^\s/@]{4,}@",
            ),
        ];
        defs.iter()
            .map(|(kind, p)| Rule {
                kind,
                re: Regex::new(p).expect("valid secret regex"),
            })
            .collect()
    })
}

fn op_ref_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r#"op://[^\s)\]`'"]+"#).expect("valid op ref regex"))
}

fn assignment_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(api[_-]?key|secret(?:[_-]?key)?|token|passw(?:or)?d|passwd|private[_-]?key|client[_-]?secret|auth[_-]?token|access[_-]?key)\b["']?\s*[:=]\s*["']?([A-Za-z0-9/+_.=~!@#$%^&*-]{10,})"#,
        )
        .expect("valid assignment regex")
    })
}

fn entropy(s: &str) -> f64 {
    let mut counts = std::collections::HashMap::new();
    for c in s.chars() {
        *counts.entry(c).or_insert(0usize) += 1;
    }
    let n = s.chars().count() as f64;
    counts
        .values()
        .map(|&c| {
            let p = c as f64 / n;
            -p * p.log2()
        })
        .sum()
}

fn is_egress_placeholder(token: &str) -> bool {
    EGRESS_PLACEHOLDERS.contains(&token)
}

/// Blank exact egress-placeholder tokens. The rest of the line stays, so a real key beside
/// one is still scanned. Only a whole whitespace-delimited token matches.
fn blank_egress_placeholders(line: &str) -> Cow<'_, str> {
    if !line.contains("exeat-egress-") {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len());
    let mut changed = false;
    let mut token_start = 0;
    for (i, c) in line.char_indices() {
        if c.is_whitespace() {
            changed |= blank_token(&mut out, &line[token_start..i]);
            out.push(c);
            token_start = i + c.len_utf8();
        }
    }
    changed |= blank_token(&mut out, &line[token_start..]);
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(line)
    }
}

fn legacy_placeholder_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"exeat-placeholder-[A-Za-z0-9.-]*").expect("valid placeholder regex")
    })
}

/// Blank `exeat-placeholder-*` tokens only, so the rest of the line is still scanned. A match
/// is left alone (and so scanned) when glued to a word character on either side, e.g.
/// `exeat-placeholder-x_<key>` or `Xexeat-placeholder-x`.
fn blank_legacy_placeholders(line: &str) -> Cow<'_, str> {
    if !line.contains("exeat-placeholder-") {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len());
    let mut last = 0;
    for m in legacy_placeholder_re().find_iter(line) {
        let before = line[..m.start()].chars().next_back();
        let after = line[m.end()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if word(before) || word(after) {
            continue;
        }
        out.push_str(&line[last..m.start()]);
        out.push(' ');
        last = m.end();
    }
    out.push_str(&line[last..]);
    Cow::Owned(out)
}

fn blank_token(out: &mut String, token: &str) -> bool {
    if is_egress_placeholder(token) {
        out.push(' ');
        true
    } else {
        out.push_str(token);
        false
    }
}

fn looks_placeholder(v: &str) -> bool {
    let l = v.to_ascii_lowercase();
    l.contains("placeholder")
        || l.contains("example")
        || l.contains("your_")
        || l.contains("your-")
        || l.contains("xxxx")
        || l.contains("changeme")
        || l.contains("redacted")
        || l.starts_with('<')
        || l.starts_with("${")
        || l.starts_with("$(")
        || l.chars().all(|c| c == '*' || c == '.' || c == 'x')
}

/// Scan `text` (labelled `field`, e.g. "body" or "title") and return findings.
pub fn scan(field: &str, text: &str) -> Vec<SecretFinding> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let ln = i + 1;
        // 1Password references (op://vault/item/field) name a secret without containing it: allowed.
        let without_op = op_ref_re().replace_all(line, " ");
        // Exact egress placeholders name a slot. Blank only that token; a real key on the
        // same line, or a longer token that merely contains one, is still refused.
        let without_placeholders = blank_egress_placeholders(&without_op);
        // The older exeat-placeholder-* form is blanked the same way, token only.
        let without_placeholders = blank_legacy_placeholders(&without_placeholders).into_owned();
        let line: &str = &without_placeholders;
        for r in rules() {
            if r.re.is_match(line) {
                out.push(SecretFinding {
                    kind: r.kind,
                    field: field.to_string(),
                    line: ln,
                });
            }
        }
        for cap in assignment_re().captures_iter(line) {
            let v = &cap[2];
            let has_digit = v.chars().any(|c| c.is_ascii_digit());
            let has_alpha = v.chars().any(|c| c.is_ascii_alphabetic());
            if has_digit && has_alpha && !looks_placeholder(v) && entropy(v) >= 3.0 {
                out.push(SecretFinding {
                    kind: "credential-assignment",
                    field: field.to_string(),
                    line: ln,
                });
            }
        }
    }
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn egress_placeholders_are_exact_tokens() {
        for p in EGRESS_PLACEHOLDERS {
            assert!(
                scan("body", &format!("Bearer {p}")).is_empty(),
                "{p} alone is allowed"
            );
            assert!(
                !scan("body", &format!("Bearer {p}X")).is_empty(),
                "a suffix on {p} is a different token"
            );
            assert!(
                !scan("body", &format!("Bearer X{p}")).is_empty(),
                "a prefix on {p} is a different token"
            );
        }
        assert!(scan(
            "body",
            "Bearer exeat-egress-anthropic-placeholder exeat-egress-openai-placeholder"
        )
        .is_empty());
    }

    #[test]
    fn legacy_placeholder_does_not_hide_a_real_key() {
        let tok = ["ghp", "_", &"a1B2c3D4e5".repeat(4)].concat();
        let ph = ["exeat-placeholder-", "a.b"].concat();
        assert!(scan("body", &format!("Bearer {ph}")).is_empty());
        assert!(scan("body", &ph).is_empty());
        assert!(scan("body", &format!("[{ph}, {ph}]")).is_empty());
        assert!(scan("body", &format!("\"{ph}\",")).is_empty());
        for line in [
            format!("{ph} {tok}"),
            format!("[{ph},{tok}]"),
            format!("[{ph}, {tok}.x]"),
            format!("notes: \"{ph} {tok}\""),
        ] {
            assert!(!scan("body", &line).is_empty(), "{line}");
        }
    }
}
