// /llm_harness/rust/crates/harness-core/src/engine/r2/deskview.rs
// harness.py 10998-11256: the desk's view of a script: each hunk placed against the file as it is now with a line diff, code colouring, diff rows, the whole preview, paging, and showing one queued script for the user's key.

use super::desk::*;
use super::deskact::*;
use super::deskopen::*;
use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

fn dpath(p: Option<&str>) -> &str {
    p.unwrap_or("None")
}

/// One OLD/NEW pair of a script placed against the file as it is now (see desk_preview).
pub fn desk_hunk_view(path: Option<&str>, old: &[String], new: &[String], sep: &str, body: Option<&[String]>, text_mode: bool) -> Vec<String> {
    let mut out = vec![];
    let mut old: Vec<String> = old.to_vec();
    while old.last().map(|l| l.trim().is_empty()).unwrap_or(false) {
        old.pop();
    }
    if sep == "=== LINE EDITS ===" {
        out.push(paint(&format!("  line edits by line number in {}, after these lines:", dpath(path)), "33"));
        out.extend(old.iter().map(|l| paint(&format!("  = {l}"), "2")));
        out.extend(new.iter().map(|l| paint(&format!("  {l}"), "33")));
        return out;
    }
    let (mut loose, mut hits): (bool, Vec<usize>) = (false, vec![]);
    let mut at: Option<usize> = None;
    if let Some(body) = body.filter(|_| !old.is_empty()) {
        if text_mode {
            let needle = old.join("\n");
            hits = body.iter().enumerate().filter(|(_, l)| l.contains(&needle)).map(|(n, _)| n).collect();
        } else {
            let cuts: [fn(&str) -> &str; 2] = [|x| x.trim_end(), |x| x.trim()];
            for (ci, cut) in cuts.iter().enumerate() {
                let want: Vec<&str> = old.iter().map(|x| cut(x)).collect();
                let have: Vec<&str> = body.iter().map(|x| cut(x)).collect();
                if have.len() + 1 > want.len() {
                    hits = (0..have.len() + 1 - want.len()).filter(|&n| have[n..n + want.len()] == want[..]).collect();
                }
                if !hits.is_empty() {
                    loose = ci == 1;
                    break;
                }
            }
        }
        at = hits.first().copied();
    }
    if hits.len() > 1 {
        out.push(paint(&format!("  OLD occurs {} times in {} (lines {}): the harness changes the one inside this @HUNK's scope, so the place shown below may not be it", hits.len(), dpath(path), hits.iter().take(8).map(|n| (n + 1).to_string()).collect::<Vec<_>>().join(", ")), "1;33"));
    }
    match (body, at) {
        (None, _) => out.push(paint(&format!("  {} cannot be read now: this edit will be refused", dpath(path)), "1;31")),
        (Some(_), None) => out.push(paint(&format!("  OLD is not found in {} as it is now: the harness may refuse this edit", dpath(path)), "1;33")),
        (Some(_), Some(a)) => out.push(paint(&format!("  at line {} of {}{}", a + 1, dpath(path), if loose { " (matched ignoring indentation)" } else { "" }), "2")),
    }
    let (Some(body), Some(at)) = (body, at) else {
        out.extend(code_lines(&old, path).iter().map(|c| diff_row(None, "-", c)));
        out.extend(code_lines(new, path).iter().map(|c| diff_row(None, "+", c)));
        return out;
    };
    let e = at + if text_mode { 1 } else { old.len() };
    let mut after: Vec<String> = body[..at].to_vec();
    if text_mode {
        after.push(body[at].replacen(&old.join("\n"), &new.join("\n"), 1));
    } else {
        after.extend(new.iter().cloned());
    }
    after.extend(body[e.min(body.len())..].iter().cloned());
    // Comment (constraint): the parser colours a window around the change rather than the whole file, since a long file lexed twice per hunk slowed the desk; 300 lines before it are enough for a docstring or comment that opens above the change
    let w0 = at.saturating_sub(300);
    let sl = |v: &[String], a: usize, b: usize| -> Vec<String> { v[a.min(v.len())..b.min(v.len())].to_vec() };
    let bc = code_lines(&sl(body, w0, e + 300), path);
    let ac = code_lines(&sl(&after, w0, at + if text_mode { e - at } else { new.len() } + 300), path);
    let bcn = |n: usize| bc.get(n - w0).cloned().unwrap_or_default();
    let acn = |n: usize| ac.get(n - w0).cloned().unwrap_or_default();
    for n in at.saturating_sub(2)..at {
        out.push(diff_row(Some(n + 1), " ", &bcn(n)));
    }
    // Comment (decision): the owner saw unchanged lines of a hunk shown as removed and added again (2026-12-10); an editor shows them as plain context, so the rows come from a line diff of the file's text and the new text
    let b_part = sl(body, at, e);
    let a_part = sl(&after, at, (at + after.len() + (e - at)).saturating_sub(body.len()));
    for (tag, i1, i2, j1, j2) in sequence_opcodes(&b_part, &a_part) {
        if tag == "equal" {
            out.extend((i1..i2).map(|i| diff_row(Some(at + i + 1), " ", &bcn(at + i))));
            continue;
        }
        out.extend((i1..i2).map(|i| diff_row(Some(at + i + 1), "-", &bcn(at + i))));
        out.extend((j1..j2).map(|j| diff_row(Some(at + j + 1), "+", &acn(at + j))));
    }
    for n in e..(e + 2).min(body.len()) {
        out.push(diff_row(Some(n + 1), " ", &bcn(n)));
    }
    out
}

/// Lines of a file coloured as an editor colours them, each with only foreground colours (so a diff row's background stays).
// Comment (workaround): Python uses Pygments when it is installed (pyg_color, _PYG_LEXERS); the Rust port has no lexer library, so it always takes Python's no-Pygments path: code_paint line by line
pub fn code_lines(lines: &[String], path: Option<&str>) -> Vec<String> {
    let lang = code_lang(path);
    lines.iter().map(|l| code_paint(l, lang, "")).collect()
}

pub static CODE_LANGS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| {
    [(".py", "py"), (".pyw", "py"), (".sh", "sh"), (".bash", "sh"), (".yml", "sh"), (".yaml", "sh"), (".toml", "sh"), (".rb", "sh"), (".ps1", "ps"), (".psm1", "ps"), (".sql", "sql"), (".lua", "sql")].into_iter().collect()
});
pub static CODE_C_EXTS: LazyLock<HashSet<&'static str>> = LazyLock::new(|| ".js .jsx .ts .tsx .mjs .cjs .go .rs .java .cs .c .h .cpp .hpp .cc .kt .kts .swift .dart .php .scala .vue .json .css .scss".split_whitespace().collect());
pub static CODE_KEYWORDS: LazyLock<HashMap<&'static str, HashSet<&'static str>>> = LazyLock::new(|| {
    let set = |s: &'static str| s.split_whitespace().collect::<HashSet<_>>();
    HashMap::from([
        ("py", set("False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield self")),
        ("c", set("auto break case char const continue default do double else enum extern float for goto if int long return short signed sizeof static struct switch typedef union unsigned void volatile while class public private protected internal virtual new delete namespace using template typename this true false null nullptr undefined bool string var let const function async await import export from package func go defer interface type map chan range fn impl trait mut pub use mod match loop where crate self Self extends implements throws throw try catch finally final abstract override val fun object when is in as readonly static")),
        ("sh", set("if then else elif fi for while do done case esac function in return local export true false null")),
        ("ps", set("if else elseif foreach for while do switch function param return try catch finally throw begin process end")),
        ("sql", set("select from where insert into update delete create table alter drop join left right inner outer on group by order having limit and or not null as values set index primary key local function end then if else return")),
    ])
});
pub static CODE_COLORS: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| HashMap::from([("kw", "38;5;176"), ("str", "38;5;173"), ("com", "38;5;71"), ("num", "38;5;151"), ("fn", "38;5;222"), ("type", "38;5;79")]));

/// The colour family of a file by its extension, or None for a file type the desk colours as plain text.
pub fn code_lang(path: Option<&str>) -> Option<&'static str> {
    let ext = splitext_ext(path.unwrap_or("")).to_lowercase();
    CODE_LANGS.get(ext.as_str()).copied().or(if CODE_C_EXTS.contains(ext.as_str()) { Some("c") } else { None })
}

static PAINT_RES: LazyLock<HashMap<&'static str, Regex>> = LazyLock::new(|| {
    ["#", "--", "//"].into_iter().map(|c| (c, Regex::new(&format!(r#"(?P<com>{}.*$)|(?P<str>"(?:[^"\\]|\\.)*"?|'(?:[^'\\]|\\.)*'?|`[^`]*`?)|(?P<num>\b\d[\w.]*)|(?P<word>[A-Za-z_$][\w$]*)"#, regex::escape(c))).unwrap())).collect()
});

/// One line of code coloured the way an editor's dark theme roughly colours it, on the diff's background; plain for a file type it does not know.
pub fn code_paint(text: &str, lang: Option<&str>, bg: &str) -> String {
    // Comment (decision): the owner asked for the desk's code to look like an editor's view of the real file (2026-12-10); Pygments is not in the standard library, so a small tokenizer per language family does it line by line
    let (head, tail) = if bg.is_empty() { (String::new(), "") } else { (format!("\x1b[{bg}m"), "\x1b[0m") };
    let Some(lang) = lang else { return format!("{head}{text}{tail}") };
    let com = match lang {
        "py" | "sh" | "ps" => "#",
        "sql" => "--",
        _ => "//",
    };
    let empty = HashSet::new();
    let kws = CODE_KEYWORDS.get(lang).unwrap_or(&empty);
    let mut out = head;
    let mut pos = 0;
    for m in PAINT_RES[com].captures_iter(text) {
        let g = m.get(0).unwrap();
        let word = g.as_str();
        let mut kind = ["com", "str", "num", "word"].into_iter().find(|k| m.name(k).is_some()).unwrap_or("word");
        if kind == "word" {
            if kws.contains(word) || (lang == "sql" && kws.contains(word.to_lowercase().as_str())) {
                kind = "kw";
            } else if text[g.end()..].trim_start().starts_with('(') {
                kind = "fn";
            } else if lang == "c" && word.chars().next().map(|c| c.is_uppercase()).unwrap_or(false) {
                kind = "type";
            } else {
                continue;
            }
        }
        out.push_str(&text[pos..g.start()]);
        out.push_str(&format!("\x1b[{}m{}\x1b[39m", CODE_COLORS[kind], word));
        pos = g.end();
    }
    out.push_str(&text[pos..]);
    out.push_str(tail);
    out
}

/// One row of the desk's diff: the real file's line number, - or +, and the code (already coloured by code_lines) on a red (removed) or green (added) background.
pub fn diff_row(num: Option<usize>, mark: &str, colored: &str) -> String {
    let n = num.map(|n| n.to_string()).unwrap_or_default();
    let gutter = paint(&format!("{n:>5} {mark} "), match mark { "-" => "1;31", "+" => "1;32", _ => "2" });
    let bg = match mark { "-" => "48;5;52", "+" => "48;5;22", _ => "" };
    if bg.is_empty() { format!("{gutter}{colored}") } else { format!("{gutter}\x1b[{bg}m{colored}\x1b[0m") }
}

fn first_word(s: &str) -> (&str, &str) {
    match s.find(char::is_whitespace) {
        Some(i) => (&s[..i], s[i..].trim()),
        None => (s, ""),
    }
}

/// The desk's view of a script, every line of it: hunks against the file as it is now, new files in green, @RUN commands marked as running on this computer, git lines in blue and a push in red.
pub fn desk_preview(script: &str, ws: &str) -> Vec<String> {
    let lines: Vec<String> = script.replace('\r', "").split('\n').map(String::from).collect();
    let n = lines.len();
    let sl = |a: usize, b: usize| -> &[String] { &lines[a.min(n)..b.min(n).max(a.min(n))] };
    let body = |path: Option<&str>| -> Option<Vec<String>> {
        let p = path.filter(|p| !p.is_empty())?;
        let b = std::fs::read(join(&[ws, p.trim().trim_start_matches(['/', '\\'])])).ok()?;
        Some(String::from_utf8_lossy(&b).replace('\r', "").split('\n').map(String::from).collect())
    };
    let (mut out, mut i, mut cur, mut text_mode): (Vec<String>, usize, Option<String>, bool) = (vec![], 0, None, false);
    while i < n {
        let ln = &lines[i];
        let s = ln.trim();
        let (word, rest) = first_word(s);
        if word == "@FILE" || word == "@TEXT_REPLACE" {
            cur = Some(rest.to_string());
            text_mode = word == "@TEXT_REPLACE";
            out.push(paint(ln, "1;36"));
        } else if word == "@DELETE_FILE" {
            out.push(paint(&format!("{ln}   <- deletes this file"), "1;31"));
        } else if s == "=== OLD ===" {
            let mut j = i + 1;
            while j < n && !["=== NEW ===", "=== LINE EDITS ===", "=== END ==="].contains(&lines[j].trim()) {
                j += 1;
            }
            let sep = if j < n { lines[j].trim().to_string() } else { String::new() };
            let mut k = j;
            if sep == "=== NEW ===" || sep == "=== LINE EDITS ===" {
                k = j + 1;
                while k < n && lines[k].trim() != "=== END ===" {
                    k += 1;
                }
            }
            let b = body(cur.as_deref());
            out.extend(desk_hunk_view(cur.as_deref(), sl(i + 1, j), sl(j + 1, k), &sep, b.as_deref(), text_mode));
            i = k + 1;
            continue;
        } else if word == "@NEW_FILE" {
            let mut j = i + 1;
            while j < n && lines[j].trim() != "@END_NEW_FILE" {
                j += 1;
            }
            let exists = body(Some(rest)).is_some();
            out.push(paint(&format!("{}{}", ln, if exists { "   <- REPLACES the file that is there now" } else { "   <- new file" }), if exists { "1;31" } else { "1;36" }));
            out.extend(code_lines(sl(i + 1, j), Some(rest)).iter().enumerate().map(|(k, c)| diff_row(Some(k + 1), "+", c)));
            out.extend(sl(j, j + 1).iter().map(|l| paint(l, "36")));
            i = j + 1;
            continue;
        } else if word == "@RUN" || word == "@RUN_BLOCK" {
            let mut j = i;
            if word == "@RUN_BLOCK" {
                j = i + 1;
                while j < n && lines[j].trim() != "@END_RUN_BLOCK" {
                    j += 1;
                }
            }
            out.push(paint("  RUNS ON THIS COMPUTER AS YOU, outside any sandbox:", "1;33"));
            out.extend(sl(i, j + 1).iter().map(|l| paint(&format!("  {l}"), "1;35")));
            i = j + 1;
            continue;
        } else if let Some(j) = (word == "@MESSAGE" && crate::engine::r3::msgtext::block_opener(rest).is_some()).then(|| crate::engine::r3::msgtext::block_end(&lines, i)).flatten() {
            // Comment (decision): leader PM-463: a message block's lines are its text, so an @RUN or @GIT_PUSH quoted in it shows as text, never as something that runs
            out.push(paint(&format!("{ln}   <- a message of {} line(s), shown as written; nothing in it runs", j - i - 1), "36"));
            out.extend(sl(i + 1, j).iter().map(|l| format!("    {l}")));
            out.extend(sl(j, j + 1).iter().map(|l| paint(l, "36")));
            i = j + 1;
            continue;
        } else if word.starts_with("@GIT_") {
            let push = word == "@GIT_PUSH";
            out.push(paint(&format!("{}{}", ln, if push { "   <- publishes to the remote" } else { "" }), if push { "1;31" } else { "1;34" }));
        } else if word.starts_with('@') {
            out.push(paint(ln, "36"));
        } else {
            out.push(ln.clone());
        }
        i += 1;
    }
    out
}

/// Print the preview whole; at a console a long one stops each screenful. -> Some(true) when all of it was shown, Some(false) when cancelled, None when no one can answer.
// Comment (workaround): shutil.get_terminal_size reads LINES, then the console; this reads LINES and falls back to 40 rows
pub fn desk_page(lines: &[String]) -> Option<bool> {
    use std::io::IsTerminal;
    let rows: i64 = if std::io::stdout().is_terminal() { std::env::var("LINES").ok().and_then(|v| v.parse::<i64>().ok()).filter(|v| *v > 0).unwrap_or(40) - 3 } else { 0 };
    for (n, l) in lines.iter().enumerate() {
        if rows > 5 && n > 0 && n as i64 % rows == 0 {
            let k = ask_key(&paint("  -- more: Space or Enter, n cancels --", "7"), "mn", &[(" ", "m"), ("\r", "m"), ("\n", "m")])?;
            if k != "m" {
                return Some(false);
            }
        }
        print(l);
    }
    Some(true)
}

/// Show one queued script and act on the user's key: y runs it as a pasted script runs, n or Esc cancels. -> "ran", "cancelled", or None when no one can answer.
pub fn desk_handle(item: &Value, stdout_piped: bool) -> Option<String> {
    // Comment (invariant): the preview and the run both use this one string, read once from the queue file, so what the user approves is exactly what runs
    let sc = vget(item, "script");
    let script = if truthy(sc) { py_str(sc) } else { String::new() };
    let w = vget(item, "ws");
    let ws = if truthy(w) { py_str(w) } else { std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() };
    let at = vget(item, "at");
    let t = now();
    let mins = (f64::max(0.0, t - if truthy(at) { py_float(at) } else { t }) / 60.0).floor() as i64;
    print(&format!("\n{}", paint(&"=".repeat(72), "36")));
    let host = vget(item, "host");
    print(&paint(&format!("SCRIPT {} from chat {}{}, sent {}", py_str(vget(item, "id")), py_str(vget(item, "session")), if truthy(host) { format!(" (host {})", py_str(host)) } else { String::new() }, if mins != 0 { format!("{mins} min ago") } else { "just now".to_string() }), "1;36"));
    if let Some(w) = super::deskguard::desk_age_warning(item, t) {
        print(&paint(&w, "1;31"));
    }
    print(&paint("  red rows: what it replaces | green rows: what it writes | numbers: lines of the real file as it is now | purple: commands that run on this computer", "2"));
    let rows = if truthy(vget(item, "argv")) { desk_cmd_rows(item) } else { desk_preview(&script, &ws) };
    let shown = desk_page(&rows)?;
    let key = if shown { ask_key(&format!("\n{} ", paint("  y = run it here as you    n = cancel ", "1;7")), "yn", &[])? } else { "n".to_string() };
    Some(desk_act(item, &key, stdout_piped, None, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcodes_match_difflib() {
        let a: Vec<char> = "abxcd".chars().collect();
        let b: Vec<char> = "abcd".chars().collect();
        assert_eq!(sequence_opcodes(&a, &b), vec![("equal", 0, 2, 0, 2), ("delete", 2, 3, 2, 2), ("equal", 3, 5, 2, 4)]);
        assert_eq!(sequence_opcodes(&["a"], &["c"]), vec![("replace", 0, 1, 0, 1)]);
        assert_eq!(splitext_ext("/x/a.RS"), ".RS");
        assert_eq!(splitext_ext("/x/.bashrc"), "");
    }

    #[test]
    fn hunk_view_and_paint() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let body = s(&["x", "old", "y"]);
        let rows = desk_hunk_view(Some("/f.txt"), &s(&["old"]), &s(&["new"]), "=== NEW ===", Some(&body), false);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0], paint("  at line 2 of /f.txt", "2"));
        assert_eq!(rows[2], format!("{}\x1b[48;5;52mold\x1b[0m", paint("    2 - ", "1;31")));
        assert_eq!(rows[3], format!("{}\x1b[48;5;22mnew\x1b[0m", paint("    2 + ", "1;32")));
        assert_eq!(code_paint("let x = foo(1); // hi", Some("c"), ""), "\x1b[38;5;176mlet\x1b[39m x = \x1b[38;5;222mfoo\x1b[39m(\x1b[38;5;151m1\x1b[39m); \x1b[38;5;71m// hi\x1b[39m");
        let pv = desk_preview("@FILE /f.txt\n=== OLD ===\nold\n=== NEW ===\nnew\n=== END ===\n@RUN ls", "/nonexistent-ws");
        assert_eq!(pv.len(), 6);
        assert_eq!(pv[1], paint("  /f.txt cannot be read now: this edit will be refused", "1;31"));
    }
}
