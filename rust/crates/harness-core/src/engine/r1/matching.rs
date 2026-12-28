// /llm_harness/rust/crates/harness-core/src/engine/r1/matching.rs
//! Re-exports pure matching primitives from `scoped-edit::matching` and keeps
//! harness-specific mismatch diagnostics (`diagnose_mismatch`).

use super::scope::*;
use super::stubs::{print, scope_around};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

pub use scoped_edit::matching::*;

static TOKEN3: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z_]\w{2,}").unwrap());

fn chars_upto(s: &str, n: usize) -> &str {
    char_prefix(s, n)
}

/// On-disk excerpt for a failed hunk: Stage A best window, Stage B scope head, Stage C signature TOC.
pub fn print_diagnostics(rel: &str, content: &str, scope: &str, find_s: &str, status: &str, detail: Option<&str>) {
    let lines = split_lines(content);
    let tot = lines.len();
    print(&format!("\n--- [{}] /{} | Scope: {}{} ---", status, rel, scope, detail.filter(|d| !d.is_empty()).map(|d| format!(" | {}", d)).unwrap_or_default()));
    if status == "AMBIGUOUS" || find_s.is_empty() {
        return;
    }
    let (lo, hi, note) = resolve_scope(rel, &lines, Some(scope));
    let scoped = note.is_none() && (lo, hi) != (0, tot);
    let keys: Vec<String> = find_s.split('\n').filter(|l| l.trim().chars().count() >= 4).map(kf).collect();
    let toks: HashSet<&str> = TOKEN3.find_iter(find_s).map(|m| m.as_str()).collect();
    let win = 5.max(find_s.split('\n').count());
    let line_toks: Vec<HashSet<&str>> = lines.iter().map(|l| TOKEN3.find_iter(l).map(|m| m.as_str()).collect()).collect();
    let (mut best, mut best_i) = (0usize, -1i64);
    for i in lo..hi {
        let chunk = i..hi.min(i + win);
        let cl: HashSet<String> = chunk.clone().map(|j| kf(&lines[j])).collect();
        let lh = keys.iter().filter(|k| cl.contains(*k)).count();
        let th = if toks.is_empty() {
            0
        } else {
            let mut u: HashSet<&str> = HashSet::new();
            for j in chunk {
                u.extend(line_toks[j].iter());
            }
            toks.intersection(&u).count()
        };
        if (lh >= 1 || (!toks.is_empty() && th * 2 >= toks.len())) && lh * 4 + th > best {
            best = lh * 4 + th;
            best_i = i as i64;
        }
    }
    let (a, b, stage);
    if best_i >= 0 {
        let bi = best_i as usize;
        (a, b, stage) = (lo.max(bi.saturating_sub(8)), hi.min(bi + win + 12), "A (closest on-disk block)");
    } else if scoped {
        (a, b, stage) = (lo, hi.min(lo + 40), "B (start of resolved scope)");
    } else {
        print(&format!("--- ON-DISK SIGNATURE TOC [Lines 1-{} of {} | Stage: C] ---", tot, tot));
        for (i, l) in lines.iter().enumerate() {
            if is_toc_line(l) {
                print(&format!("  L{}: {}", i + 1, chars_upto(l.trim_end(), 110)));
            }
        }
        return;
    }
    print(&format!("--- ON-DISK CODE [Lines {}-{} of {} | Stage: {}] ---", a + 1, b, tot, stage));
    print(&lines[a..b].join("\n"));
    // Comment (decision): a TOP or wide hunk that missed is usually OLD written from memory over a large span; naming the small scope that holds the closest match (a CSS rule, an @media block, a function, a data constant) turns the retry into a short scoped hunk copied from a Scope probe
    let hit: Vec<usize> = if best_i >= 0 { (best_i as usize..hi.min(best_i as usize + win)).filter(|&j| keys.contains(&kf(&lines[j]))).collect() } else { Vec::new() };
    let around = if hit.is_empty() { None } else { scope_around(rel, &lines, hit[0], hit[hit.len() - 1], lo, hi) };
    if let Some((name, s, e)) = around {
        print(&format!("  -> [SCOPE HINT] the closest match sits in {} (lines {}-{}): resend only this hunk as @HUNK {} | <label>, its OLD copied from @PROBE /{} | Scope | {}", name, s + 1, e, name, rel, name));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split('\n').map(String::from).collect()
    }

    #[test]
    fn matching() {
        let c = "def f():\n    a = 1\n    b = 2\n\ndef g():\n    a = 1";
        assert_eq!(apply_match("x.py", c, Some("f"), "    a = 1", "    a = 3"), ("def f():\n    a = 3\n    b = 2\n\ndef g():\n    a = 1".into(), "OK", None));
        assert_eq!(apply_match("x.py", c, None, "    a = 1", "x").1, "AMBIGUOUS");
        assert_eq!(apply_match("x.py", c, Some("f"), "a = 1\nb = 2", "c = 1\nd = 2").0, "def f():\n    c = 1\n    d = 2\n\ndef g():\n    a = 1");
        assert_eq!(apply_match("x.py", c, Some("EOF"), "", "x = 9"), (format!("{}\nx = 9\n", c), "OK", None));
        assert_eq!(apply_match("x.py", c, Some("g"), "a  =  1", "a = 5").2.unwrap(), "matched ignoring whitespace inside lines");
        assert_eq!(apply_match("x.py", c, None, "b = 2", ""), ("def f():\n    a = 1\n\ndef g():\n    a = 1".into(), "OK", None));
        assert_eq!(apply_match("x.py", "xx = 1", None, "x = 1", "").2.unwrap(), "OLD CODE is only part of line 1; hunks match whole lines, so copy that full line into OLD CODE");
        assert_eq!(apply_match("x.py", "a \u{2014} b", None, "a ? b", "z").2.unwrap()[..30].to_string(), "line 1 matches once each '?' i");
        assert_eq!(apply_elided("a\nb\nc\nd", "a\n=== ... ===\nc", "X"), ("X\nd".into(), "OK", Some("replaced lines 1-3 (3 lines) through the elided OLD".into())));
        assert_eq!(copy_range("x\n  def a\n  b\ndef c", "def a", Some("def c")), (Some("  def a\n  b\n".into()), Some("lines 2-3".into()), None));
        assert_eq!(reindent("        x", "    x", &v("    y\n\n      z")), v("        y\n\n          z"));
        assert_eq!(find_fuzzy(&v("a\n\n  b\nc"), &v("a\nb"), 0, 4, kf), vec![(0, 3)]);
    }
}
