//! Small line diff (LCS) for the review step. No dependency; bounded so a huge pair of files
//! degrades to a one-line summary instead of a slow table.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op<'a> {
    Same(&'a str),
    Del(&'a str),
    Add(&'a str),
}

const MAX_CELLS: usize = 4_000_000;

pub fn ops<'a>(a: &[&'a str], b: &[&'a str]) -> Option<Vec<Op<'a>>> {
    let (n, m) = (a.len(), b.len());
    if n.saturating_mul(m) > MAX_CELLS {
        return None;
    }
    // lcs[i][j] = LCS length of a[i..], b[j..]
    let w = m + 1;
    let mut t = vec![0u32; (n + 1) * w];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i * w + j] = if a[i] == b[j] {
                t[(i + 1) * w + j + 1] + 1
            } else {
                t[(i + 1) * w + j].max(t[i * w + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(n + m);
    while i < n && j < m {
        if a[i] == b[j] {
            out.push(Op::Same(a[i]));
            i += 1;
            j += 1;
        } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
            out.push(Op::Del(a[i]));
            i += 1;
        } else {
            out.push(Op::Add(b[j]));
            j += 1;
        }
    }
    while i < n {
        out.push(Op::Del(a[i]));
        i += 1;
    }
    while j < m {
        out.push(Op::Add(b[j]));
        j += 1;
    }
    Some(out)
}

/// `[-removed-]{+added+}` markers for one changed line, so a small edit to a long line is visible.
pub fn word_diff(old: &str, new: &str) -> Option<String> {
    let a: Vec<&str> = old.split_whitespace().collect();
    let b: Vec<&str> = new.split_whitespace().collect();
    let o = ops(&a, &b)?;
    let mut out: Vec<String> = Vec::new();
    let (mut del, mut add): (Vec<&str>, Vec<&str>) = (vec![], vec![]);
    let flush = |out: &mut Vec<String>, del: &mut Vec<&str>, add: &mut Vec<&str>| {
        if !del.is_empty() {
            out.push(format!("[-{}-]", del.join(" ")));
        }
        if !add.is_empty() {
            out.push(format!("{{+{}+}}", add.join(" ")));
        }
        del.clear();
        add.clear();
    };
    for op in o {
        match op {
            Op::Same(w) => {
                flush(&mut out, &mut del, &mut add);
                out.push(w.to_string());
            }
            Op::Del(w) => del.push(w),
            Op::Add(w) => add.push(w),
        }
    }
    flush(&mut out, &mut del, &mut add);
    Some(out.join(" "))
}

/// Unified-style diff with `ctx` lines of context. Returns None when the texts are identical.
pub fn unified(
    old_label: &str,
    new_label: &str,
    old: &str,
    new: &str,
    ctx: usize,
) -> Option<String> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    if a == b {
        return None;
    }
    let mut out = format!("--- {old_label}\n+++ {new_label}\n");
    let Some(o) = ops(&a, &b) else {
        out.push_str(&format!(
            "(too large to diff line by line: {} lines vs {} lines)\n",
            a.len(),
            b.len()
        ));
        return Some(out);
    };
    // hunks: ranges of ops around changes
    let changed: Vec<usize> = o
        .iter()
        .enumerate()
        .filter(|(_, x)| !matches!(x, Op::Same(_)))
        .map(|(i, _)| i)
        .collect();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for &c in &changed {
        let lo = c.saturating_sub(ctx);
        let hi = (c + ctx + 1).min(o.len());
        match ranges.last_mut() {
            Some(last) if lo <= last.1 => last.1 = hi,
            _ => ranges.push((lo, hi)),
        }
    }
    for (lo, hi) in ranges {
        let (mut ai, mut bi) = (1usize, 1usize);
        for x in &o[..lo] {
            match x {
                Op::Same(_) => {
                    ai += 1;
                    bi += 1
                }
                Op::Del(_) => ai += 1,
                Op::Add(_) => bi += 1,
            }
        }
        let alen = o[lo..hi]
            .iter()
            .filter(|x| !matches!(x, Op::Add(_)))
            .count();
        let blen = o[lo..hi]
            .iter()
            .filter(|x| !matches!(x, Op::Del(_)))
            .count();
        out.push_str(&format!("@@ -{ai},{alen} +{bi},{blen} @@\n"));
        let slice = &o[lo..hi];
        let mut k = 0;
        while k < slice.len() {
            match &slice[k] {
                Op::Same(l) => {
                    out.push_str(&format!("  {l}\n"));
                    k += 1
                }
                _ => {
                    let mut dels = vec![];
                    let mut adds = vec![];
                    while k < slice.len() {
                        match &slice[k] {
                            Op::Del(l) => dels.push(*l),
                            Op::Add(l) => adds.push(*l),
                            Op::Same(_) => break,
                        }
                        k += 1;
                    }
                    for l in &dels {
                        out.push_str(&format!("- {l}\n"));
                    }
                    for l in &adds {
                        out.push_str(&format!("+ {l}\n"));
                    }
                    if dels.len() == 1 && adds.len() == 1 {
                        if let Some(w) = word_diff(dels[0], adds[0]) {
                            if w.contains("[-") || w.contains("{+") {
                                out.push_str(&format!("~ {w}\n"));
                            }
                        }
                    }
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_is_none() {
        assert!(unified("a", "b", "x\ny\n", "x\ny\n", 2).is_none());
    }

    #[test]
    fn single_line_change_has_word_diff() {
        let d = unified(
            "store",
            "import",
            "Use pnpm for all installs.\n",
            "Use npm for all installs.\n",
            2,
        )
        .unwrap();
        assert!(d.contains("- Use pnpm for all installs."), "{d}");
        assert!(d.contains("+ Use npm for all installs."), "{d}");
        assert!(
            d.contains("~ Use [-pnpm-] {+npm+} for all installs."),
            "{d}"
        );
    }

    #[test]
    fn context_and_hunks() {
        let a: String = (1..=20).map(|i| format!("line {i}\n")).collect();
        let b = a
            .replace("line 3\n", "line three\n")
            .replace("line 18\n", "line eighteen\n");
        let d = unified("a", "b", &a, &b, 1).unwrap();
        assert_eq!(d.matches("@@").count(), 4, "two hunks: {d}");
        assert!(!d.contains("line 10"), "{d}");
    }
}
