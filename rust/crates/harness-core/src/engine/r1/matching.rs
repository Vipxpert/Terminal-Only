// /port-r1/rust/crates/harness-core/src/engine/r1/matching.rs
//! harness.py L603-813 (Stage: Matching): exact, fuzzy and whitespace-blind OLD matching, the elided OLD, range copies
//! and the diagnostics printed for a hunk that missed.

use super::consts::*;
use super::scope::*;
use super::stubs::{print, scope_around};
use regex::Regex;
use std::collections::HashSet;
use std::sync::LazyLock;

pub type Span = (usize, usize);

pub fn kx(s: &str) -> String {
    s.trim_end().replace('\u{a0}', " ")
}

pub fn kf(s: &str) -> String {
    s.trim().replace('\u{a0}', " ")
}

pub fn find_exact(lines: &[String], needle: &[String], lo: usize, hi: usize) -> Vec<Span> {
    let keys: Vec<String> = needle.iter().map(|x| kx(x)).collect();
    let n = keys.len();
    if n == 0 || hi < n {
        return Vec::new();
    }
    (lo..hi + 1 - n).filter(|&i| kx(&lines[i]) == keys[0] && (1..n).all(|k| kx(&lines[i + k]) == keys[k])).map(|i| (i, i + n)).collect()
}

static WS_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());

pub fn kw(s: &str) -> String {
    WS_RUN.replace_all(&kf(s), " ").into_owned()
}

/// Like find_fuzzy, but blind to whitespace inside lines (tabs pasted as spaces, realigned comments).
pub fn find_loose(lines: &[String], needle: &[String], lo: usize, hi: usize) -> Vec<Span> {
    find_fuzzy(lines, needle, lo, hi, kw)
}

/// Indentation-agnostic match that tolerates differing blank lines; returns every candidate span (key defaults to kf).
pub fn find_fuzzy(lines: &[String], needle: &[String], lo: usize, hi: usize, key: fn(&str) -> String) -> Vec<Span> {
    let keys: Vec<String> = needle.iter().filter(|x| !x.trim().is_empty()).map(|x| key(x)).collect();
    let mut out = Vec::new();
    if keys.is_empty() {
        return out;
    }
    for i in lo..hi {
        if key(&lines[i]) != keys[0] {
            continue;
        }
        let (mut j, mut k, mut last) = (i, 0, i);
        while j < hi && k < keys.len() {
            let s = key(&lines[j]);
            if !s.is_empty() {
                if s != keys[k] {
                    break;
                }
                last = j;
                k += 1;
            }
            j += 1;
        }
        if k == keys.len() {
            out.push((i, last + 1));
        }
    }
    out
}

pub fn first_nonblank(xs: &[String]) -> String {
    xs.iter().find(|x| !x.trim().is_empty()).cloned().unwrap_or_default()
}

fn lstrip(s: &str) -> &str {
    s.trim_start()
}

fn char_prefix(s: &str, n: usize) -> &str {
    &s[..s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)]
}

/// Shift replacement lines by the indentation delta between the on-disk block and the payload block.
pub fn reindent(disk_first: &str, needle_first: &str, repl_lines: &[String]) -> Vec<String> {
    let dws = char_prefix(disk_first, indent_of(disk_first));
    let nws = char_prefix(needle_first, indent_of(needle_first));
    if dws == nws {
        return repl_lines.to_vec();
    }
    let tabs = dws.contains('\t');
    let width = |ws: &str| -> i64 { if tabs { ws.replace("    ", "\t").chars().count() as i64 } else { ws.replace('\t', "    ").chars().count() as i64 } };
    let delta = width(dws) - width(nws);
    let unit = if tabs { "\t" } else { " " };
    repl_lines
        .iter()
        .map(|rl| {
            if rl.trim().is_empty() {
                String::new()
            } else {
                let n = (width(char_prefix(rl, indent_of(rl))) + delta).max(0) as usize;
                format!("{}{}", unit.repeat(n), lstrip(rl))
            }
        })
        .collect()
}

/// Where OLD would match if each '?' in it were one non-ASCII character lost on the way in (Windows PowerShell 5.1 pipes a script to Python as ASCII, so box glyphs, accents and emoji arrive as '?'): the 0-based line, or None.
pub fn lost_chars_line(lines: &[String], needle: &[String]) -> Option<usize> {
    let rows: Vec<&str> = needle.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    if rows.is_empty() || !rows.iter().any(|r| r.contains('?')) {
        return None;
    }
    // Comment (workaround): was one regex per row, '?' as (?:\?|[^\x00-\x7f]) and every other character escaped; compared character by character here
    let row_match = |r: &str, g: &str| -> bool {
        let (a, b): (Vec<char>, Vec<char>) = (r.chars().collect(), g.chars().collect());
        a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| if *x == '?' { *y == '?' || (*y as u32) > 0x7f } else { x == y })
    };
    let body: Vec<(usize, &str)> = lines.iter().enumerate().map(|(i, l)| (i, l.trim())).filter(|(_, l)| !l.is_empty()).collect();
    if body.len() < rows.len() {
        return None;
    }
    for k in 0..=body.len() - rows.len() {
        let got: Vec<&str> = (0..rows.len()).map(|j| body[k + j].1).collect();
        if rows.iter().zip(got.iter()).all(|(p, g)| row_match(p, g)) && got.iter().any(|g| g.chars().any(|c| (c as u32) > 127)) {
            return Some(body[k].0);
        }
    }
    None
}

fn split_lines(s: &str) -> Vec<String> {
    s.split('\n').map(String::from).collect()
}

/// Scope-first unique matching. -> (new_content, status, detail); status is OK / ALREADY APPLIED / MISMATCH / AMBIGUOUS.
pub fn apply_match(rel: &str, content: &str, scope: Option<&str>, find_s: &str, repl_s: &str) -> (String, &'static str, Option<String>) {
    let lines = split_lines(content);
    let repl: Vec<String> = if repl_s.is_empty() { Vec::new() } else { split_lines(repl_s) };
    if scope.unwrap_or("").trim().to_uppercase() == "EOF" {
        if !find_s.is_empty() {
            return (content.into(), "MISMATCH", Some("scope EOF appends to the file: OLD CODE must be empty".into()));
        }
        if repl.is_empty() {
            return (content.into(), "MISMATCH", Some("scope EOF with empty NEW CODE".into()));
        }
        if !find_exact(&lines, &repl, 0, lines.len()).is_empty() {
            return (content.into(), "ALREADY APPLIED", None);
        }
        let base = content.trim_end_matches('\n');
        return (format!("{}{}\n", if base.is_empty() { String::new() } else { format!("{}\n", base) }, repl_s), "OK", None);
    }
    if find_s.is_empty() {
        return (content.into(), "MISMATCH", Some("empty OLD CODE (use scope EOF to append, or include the lines to replace)".into()));
    }
    let needle = split_lines(find_s);
    let (lo, hi, note) = resolve_scope(rel, &lines, scope);
    let mut spans: Vec<Span> = if note.is_none() && (lo, hi) != (0, lines.len()) { vec![(lo, hi)] } else { Vec::new() };
    spans.push((0, lines.len()));
    let nspans = spans.len();
    for (idx, &(a, b)) in spans.iter().enumerate() {
        for f in 0..3 {
            let hits = match f {
                0 => find_exact(&lines, &needle, a, b),
                1 => find_fuzzy(&lines, &needle, a, b, kf),
                _ => find_loose(&lines, &needle, a, b),
            };
            let fuzzy = f > 0;
            if hits.len() == 1 {
                let (s, e) = hits[0];
                let block = if fuzzy { reindent(&lines[s], &first_nonblank(&needle), &repl) } else { repl.clone() };
                let mut wh = if idx == 1 && nspans == 2 { Some(format!("matched outside the named scope, at line {}", s + 1)) } else { note.clone() };
                if f == 2 {
                    let parts: Vec<String> = [wh.clone(), Some("matched ignoring whitespace inside lines".to_string())].into_iter().flatten().filter(|x| !x.is_empty()).collect();
                    wh = Some(parts.join("; "));
                }
                let mut out: Vec<String> = lines[..s].to_vec();
                out.extend(block);
                out.extend_from_slice(&lines[e..]);
                return (out.join("\n"), "OK", wh);
            }
            if hits.len() > 1 {
                let wh: Vec<String> = hits.iter().take(8).map(|h| (h.0 + 1).to_string()).collect();
                let tip = note.clone().unwrap_or_else(|| "add distinguishing context lines or a narrower scope".into());
                return (content.into(), "AMBIGUOUS", Some(format!("OLD CODE matches {} places (lines {}); {}", hits.len(), wh.join(", "), tip)));
            }
        }
    }
    if !repl.is_empty() {
        for &(a, b) in &spans {
            let mut rh = find_exact(&lines, &repl, a, b);
            if rh.is_empty() {
                rh = find_fuzzy(&lines, &repl, a, b, kf);
            }
            if rh.len() == 1 {
                return (content.into(), "ALREADY APPLIED", None);
            }
        }
    }
    // Comment (decision): a '?' that stands where the file has a non-ASCII character means the script lost it on the way in, not that the AI misread the file; saying so stops the AI from resending the same OLD again
    if let Some(lost) = lost_chars_line(&lines, &needle) {
        return (content.into(), "MISMATCH", Some(format!("line {} matches once each '?' in OLD stands for one non-ASCII character: the script's non-ASCII text arrived as '?' (Windows PowerShell 5.1 pipes it to Python as ASCII), so keep OLD and NEW ASCII: anchor on an ASCII-only line, @TEXT_REPLACE an ASCII piece of the line, and in a tree file write |-- and `-- for the connectors", lost + 1)));
    }
    if needle.len() == 1 && !needle[0].trim().is_empty() {
        let t = needle[0].trim();
        let part: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.contains(t) && l.trim() != t).map(|(i, _)| i).collect();
        if part.len() == 1 {
            return (content.into(), "MISMATCH", Some(format!("OLD CODE is only part of line {}; hunks match whole lines, so copy that full line into OLD CODE", part[0] + 1)));
        }
    }
    (content.into(), "MISMATCH", note)
}

/// Elided match (an OLD of first lines, one ELIDE_M line, last lines): replaces the span from the one match of the first lines through the next match of the last lines. -> (new_content, status, detail)
pub fn apply_elided(content: &str, find_s: &str, repl_s: &str) -> (String, &'static str, Option<String>) {
    let (lines, needle) = (split_lines(content), split_lines(find_s));
    let cut: Vec<usize> = needle.iter().enumerate().filter(|(_, x)| x.trim() == ELIDE_M).map(|(i, _)| i).collect();
    let (head, tail): (Vec<String>, Vec<String>) = if cut.len() == 1 { (needle[..cut[0]].to_vec(), needle[cut[0] + 1..].to_vec()) } else { (Vec::new(), Vec::new()) };
    if head.concat().trim().is_empty() || tail.concat().trim().is_empty() {
        return (content.into(), "MISMATCH", Some(format!("an elided OLD is its first line(s), one '{}' line, then its last line(s)", ELIDE_M)));
    }
    let hits = find_exact(&lines, &head, 0, lines.len());
    if hits.len() != 1 {
        let st = if hits.is_empty() { "MISMATCH" } else { "AMBIGUOUS" };
        return (content.into(), st, Some(format!("the lines before '{}' match {} places; they must match exactly once", ELIDE_M, hits.len())));
    }
    let s = hits[0].0;
    let ends = find_exact(&lines, &tail, hits[0].1, lines.len());
    if ends.is_empty() {
        return (content.into(), "MISMATCH", Some(format!("the lines after '{}' do not appear after line {}", ELIDE_M, s + 1)));
    }
    let e = ends[0].1;
    let repl = if repl_s.is_empty() { Vec::new() } else { split_lines(repl_s) };
    let mut out: Vec<String> = lines[..s].to_vec();
    out.extend(repl);
    out.extend_from_slice(&lines[e..]);
    (out.join("\n"), "OK", Some(format!("replaced lines {}-{} ({} lines) through the elided OLD", s + 1, e, e - s)))
}

/// Range copy: the lines from the one line that starts with first up to, not including, the next line that starts with stop (to the end when stop is None). -> (text, span, error)
pub fn copy_range(text: &str, first: &str, stop: Option<&str>) -> (Option<String>, Option<String>, Option<String>) {
    let lines = split_lines(text);
    let at: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.trim().starts_with(first)).map(|(i, _)| i).collect();
    if at.len() != 1 {
        return (None, None, Some(format!("{} lines start with '{}'; it must be exactly one", at.len(), first)));
    }
    let (s, mut e) = (at[0], lines.len());
    if let Some(stop) = stop.filter(|x| !x.is_empty()) {
        match (s + 1..lines.len()).find(|&i| lines[i].trim().starts_with(stop)) {
            Some(i) => e = i,
            None => return (None, None, Some(format!("no line after line {} starts with '{}'", s + 1, stop))),
        }
    }
    (Some(format!("{}\n", lines[s..e].join("\n").trim_end_matches('\n'))), Some(format!("lines {}-{}", s + 1, e)), None)
}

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
