// /llm_harness/rust/crates/scoped-edit/src/scope.rs
//! Multi-language scope resolution: which lines open a definition, where a block ends,
//! and how a scope path (`Class.method`, `Parent > # Stage`, `Anchor +N..+M`, cross-layer
//! ranges, or a tree node path) resolves to a line range.

use regex::Regex;

pub const T_MID: &str = "\u{251c}\u{2500}\u{2500} ";
pub const T_END: &str = "\u{2514}\u{2500}\u{2500} ";
pub const T_BAR: &str = "\u{2502}";
pub static HDR_LIKE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:# |// |-- |:: # )/\S+$|^<!-- /\S+ -->$|^/\* /\S+ \*/$").unwrap());

pub fn is_tree_file(rel: &str) -> bool {
    rel.starts_with("docs/trees/") && rel.ends_with(".txt")
}
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const MOD: &str = r"(?:(?:export|default|public|private|protected|internal|static|abstract|async|final|sealed|partial|virtual|readonly|extern|override|unsafe|open|data|inline|suspend|inner|companion|mutating|synchronized|native|constexpr|operator|infix|tailrec|external|lateinit|pub(?:\([^)]*\))?)\s+)*";
const MOD_WORDS: &[&str] = &[
    "export", "default", "public", "private", "protected", "internal", "static", "abstract", "async", "final", "sealed", "partial", "virtual", "readonly", "extern", "override", "unsafe", "open", "data", "inline", "suspend", "inner", "companion", "mutating", "synchronized", "native", "constexpr", "operator", "infix", "tailrec", "external", "lateinit",
];

fn rx(s: &str) -> Regex {
    Regex::new(s).unwrap()
}

pub static DEF_KW: LazyLock<Regex> = LazyLock::new(|| rx(&format!(r"^\s*{}(class|def|func|function|fn|type|interface|struct|enum|trait|impl|namespace)\b\*?\s*(?:\(([^)]*)\)\s*)?([A-Za-z_$][\w$]*)?", MOD)));
// Comment (workaround): regex crate has no lookaround; was r"^\s*" + _MOD + r"(?:get\s+|set\s+)?(?!(?:if|for|while|switch|catch|return|else|do|try|with|function|await|new|throw|typeof)\b)(?!(?:synchronized|using|lock|foreach|fixed|checked|unchecked)\s+\()([A-Za-z_$][\w$]*)\s*\([^()]*\)\s*(?::\s*[^={;]+)?\{\s*$"; js_method checks both lookaheads on the name the match found (backtracking to fewer modifiers can only make a modifier the name, which then needs '(' right after it, so no other match exists)
pub static JS_METHOD: LazyLock<Regex> = LazyLock::new(|| rx(&format!(r"^\s*{}(?:get\s+|set\s+)?([A-Za-z_$][\w$]*)\s*\([^()]*\)\s*(?::\s*[^={{;]+)?\{{\s*$", MOD)));
pub static JS_ASSIGN: LazyLock<Regex> = LazyLock::new(|| rx(&format!(r"^\s*{}(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*(?:async\s*)?(?:function\b|\([^()]*\)\s*(?::[^=]+)?=>|[A-Za-z_$][\w$]*\s*=>)", MOD)));
pub static JS_PROP: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*([A-Za-z_$][\w$]*)\s*:\s*(?:async\s*)?(?:function\b|\([^()]*\)\s*=>|[A-Za-z_$][\w$]*\s*=>)"));
pub static VUE_OPT: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(methods|computed|watch|props|emits|components)\s*:\s*[\{\[]"));
pub static SFC_BLOCK: LazyLock<Regex> = LazyLock::new(|| rx(r"^<(template|script|style)\b"));
// Comment (decision): CSS rules (in .css, .scss and .less files and inside <style> blocks of HTML and Vue files) and data constants such as const GAMES = [ ... ] are scopes too; listing them in the TOC and ending them at their own closing bracket keeps an AI from falling back to TOP hunks with large OLD blocks copied from memory, which drift
pub static CSS_RULE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*[^\s{}/*;][^{};]*\{\s*$"));
pub const CSS_EXTS: &[&str] = &[".css", ".scss", ".less"];
pub static DATA_DEF: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*[\[{]\s*$"));
// Comment (decision): a data constant whose value goes on after its opening bracket on the same line (var LEVEL = { goal: 7, ... }; in pla's trial A, or { rows: 5, on the first of several lines) is a scope too, ending where its bracket closes; it is tried only when DATA_DEF finds nothing, so every scope DATA_DEF finds stays exactly as it was
pub static DATA_DEF_INLINE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(?:export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*[\[{]"));
// Comment (decision): harness.py's own stage comments carry a run of dashes ("# ----- Stage: IO helpers") and workflow_commands.txt sections are "#* Heading" lines; the plain pattern never matched either, so every tree node for them read as stale
pub static ANCHOR_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(?:(?:#|//|<!--|--|;|::)\s*#?\s*[-=*]*\s*(?:(?:Stage|Step)\b|(?:stage|step)\s*(?::|\d+\b))|#\*\s+\S)"));
pub static TOC_EXTRA: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*@\w|\b(?:HandleFunc|Handle|GET|POST|PUT|PATCH|DELETE)\(|\b(?:app|router)\.(?:get|post|put|patch|delete|use)\("));
pub static IDENT: LazyLock<Regex> = LazyLock::new(|| rx(r"^[A-Za-z_$][\w$]*(?:\(\))?$"));
pub static DOTTED: LazyLock<Regex> = LazyLock::new(|| rx(r"^[A-Za-z_$][\w$]*(?:(?:\.|::)[A-Za-z_$][\w$]*)+(?:\(\))?$"));
pub const SKIPPABLE: &[&str] = &["#", "//", "/*", "*/", "<!--"];
pub const CLOSERS: &[&str] = &["}", ")", "]", "</"];
// Comment (decision): Java, C#, Kotlin, Swift, C and C++ declare methods as '[modifiers] ReturnType name(args)', which the keyword patterns above cannot see; a line counts as such a definition only with a modifier (constructors too), or with a type-shaped return type and a parameter list shaped like 'Type name' (so Unity's 'void Start()' with the brace on the next line is found), and never when it begins with a control-flow word or reads like prose, so calls, conditions and Python or JS statements are not mistaken for definitions
pub static BRACE_TYPE: LazyLock<Regex> = LazyLock::new(|| rx(&format!(r"^\s*{}(?:record|object|protocol|extension|mod|actor)\s+(?:<[^>]*>\s*)?([A-Za-z_]\w*)((?:\s*<[^<>]*>)?(?:\s*\([^()]*\))?(?:\s*:[^{{;]*)?(?:\s+where\s+[^{{;]+)?\s*[{{;]?\s*)$", MOD)));
static LINE_COMMENT_TAIL: LazyLock<Regex> = LazyLock::new(|| rx(r"\s+//.*$"));
static BRACE_CHAR: LazyLock<Regex> = LazyLock::new(|| rx(r"[{;]"));

/// str.startswith with a tuple of prefixes.
pub fn starts_any(s: &str, prefixes: &[&str]) -> bool {
    prefixes.iter().any(|p| s.starts_with(p))
}

/// Python's \w for one character.
pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// (name, None) for 'object Config {', 'record Point(int x)', 'mod tests;' and similar; a lowercase name needs a '{' or ';' after it, so prose that starts with 'object' or 'record' is not a definition.
pub fn brace_type(line: &str) -> Option<(String, Option<String>)> {
    let code = LINE_COMMENT_TAIL.replace(line, "");
    let m = BRACE_TYPE.captures(&code)?;
    if m[1].chars().next().map_or(false, char::is_uppercase) || BRACE_CHAR.is_match(&m[2]) {
        return Some((m[1].to_string(), None));
    }
    None
}

pub static KOTLIN_FUN: LazyLock<Regex> = LazyLock::new(|| rx(&format!(r"^\s*{}fun\s+(?:<[^>]*>\s*)?(?:[\w<>?,]+\.)*([A-Za-z_]\w*)\s*\(", MOD)));
const NOT_WORDS: &[&str] = &[
    "return", "new", "await", "throw", "yield", "else", "case", "using", "lock", "foreach", "for", "while", "if", "switch", "catch", "do", "assert", "print", "del", "raise", "elif", "import", "from", "with", "global", "nonlocal", "goto", "delete", "typeof", "sizeof", "var", "let", "const", "in", "is", "as", "not", "and", "or", "go", "defer", "select", "func", "type", "chan", "range", "package", "map", "def", "class", "fn", "fun", "struct", "enum", "interface", "try", "finally", "except", "lambda", "pass", "break", "continue", "extends", "implements", "where", "match", "loop", "when", "unless", "until", "elsif", "None", "True", "False", "null", "nil", "true", "false", "this", "self", "super", "base",
];
// Comment (workaround): regex crate has no lookaround; was BRACE_METHOD = r"^(\s*)(" + _MOD + r")((?:" + _NOT_WORD + r"(?=\S*\w)[\w<>\[\],.?*&:]+\s+)*)(?:[\w$]+::)*" + _NOT_WORD + r"([A-Za-z_]\w*)\s*(?:<[^>()]*>)?\s*\(((?:[^;{}()]|\([^()]*\))*)\)..."; brace_method_match walks the modifiers and type words by hand, trying the longest first as Python's backtracking does, and this pattern matches what follows them
static BRACE_TAIL: LazyLock<Regex> = LazyLock::new(|| rx(r"^(?:[\w$]+::)*([A-Za-z_]\w*)\s*(?:<[^>()]*>)?\s*\(((?:[^;{}()]|\([^()]*\))*)\)(?:\s+(?:const|noexcept|override|final|volatile))*(?:\s+throws\s+[\w.,\s]+)?(?:\s+where\s+[^{;=]+)?(?:\s*:[^;{=]*)?\s*(?:=>[^;]*;?|\{\s*)?$"));
pub static ATTR_LINE: LazyLock<Regex> = LazyLock::new(|| rx(r"^\[[A-Za-z_][\w.]*(?:\(.*\))?(?:\s*,\s*[A-Za-z_][\w.]*(?:\(.*\))?)*\]$"));
static TYPE_SHAPE: LazyLock<Regex> = LazyLock::new(|| rx(r"^(?:void|int|long|short|byte|char|float|double|bool|boolean|string|decimal|object|var|auto|unsigned|signed|\w+_t|[A-Z][\w.]*(?:<[^<>]*>)?(?:\[\])*\??\*?|\w+<[^<>]*>\??|\w+\*+|\w+\[\])$"));
static PARAM_ITEM: LazyLock<Regex> = LazyLock::new(|| rx(r"^\s*(?:\[[^\]]*\]\s*|@\w+(?:\([^)]*\))?\s+)*(?:(?:ref|out|in|params|final|const|this)\s+)*[\w.?*&:]+(?:<[^<>]*>)?(?:\[\])*\??\*?\s+[A-Za-z_]\w*\s*(?:=\s*.*)?$"));

fn ws_len(s: &str) -> usize {
    s.chars().take_while(|c| c.is_whitespace()).map(char::len_utf8).sum()
}

/// True where Python's (?!(?:<words>)\b) would refuse: s starts with one of the words followed by a word boundary.
fn starts_word(s: &str, words: &[&str]) -> bool {
    words.iter().any(|w| s.starts_with(w) && !s[w.len()..].chars().next().map_or(false, is_word))
}

/// Byte offsets after 0, 1, 2, ... modifiers (_MOD) from p.
fn mod_ends(s: &str, mut p: usize) -> Vec<usize> {
    let mut ends = vec![p];
    loop {
        let rest = &s[p..];
        let ws_after = |l: usize| rest[l..].chars().next().map_or(false, char::is_whitespace);
        let mut adv = MOD_WORDS.iter().find(|w| rest.starts_with(**w) && ws_after(w.len())).map(|w| w.len());
        if adv.is_none() && rest.starts_with("pub") {
            if rest[3..].starts_with('(') {
                if let Some(close) = rest[3..].find(')') {
                    if ws_after(3 + close + 1) {
                        adv = Some(3 + close + 1);
                    }
                }
            }
            if adv.is_none() && ws_after(3) {
                adv = Some(3);
            }
        }
        match adv {
            None => return ends,
            Some(l) => {
                p += l + ws_len(&rest[l..]);
                ends.push(p);
            }
        }
    }
}

/// Byte offsets after 0, 1, 2, ... return-type words of BRACE_METHOD from p.
fn type_token_ends(s: &str, mut p: usize) -> Vec<usize> {
    let mut ends = vec![p];
    loop {
        let rest = &s[p..];
        if starts_word(rest, NOT_WORDS) {
            return ends;
        }
        let run: usize = rest.chars().take_while(|c| is_word(*c) || "<>[],.?*&:".contains(*c)).map(char::len_utf8).sum();
        if run == 0 || !rest[..run].chars().any(is_word) {
            return ends;
        }
        let ws = ws_len(&rest[run..]);
        if ws == 0 {
            return ends;
        }
        p += run + ws;
        ends.push(p);
    }
}

/// BRACE_METHOD.match(code) -> (modifiers, type words, name, args).
pub fn brace_method_match(code: &str) -> Option<(String, String, String, String)> {
    let ind = ws_len(code);
    for &pm in mod_ends(code, ind).iter().rev() {
        for &pt in type_token_ends(code, pm).iter().rev() {
            if let Some(c) = BRACE_TAIL.captures(&code[pt..]) {
                let name = c.get(1).unwrap();
                if starts_word(&code[pt + name.start()..], NOT_WORDS) {
                    continue;
                }
                return Some((code[ind..pm].to_string(), code[pm..pt].to_string(), name.as_str().to_string(), c[2].to_string()));
            }
        }
    }
    None
}

/// JS_METHOD.match(line).group(1), with its two lookaheads checked by hand.
pub fn js_method(line: &str) -> Option<String> {
    let c = JS_METHOD.captures(line)?;
    let name = c.get(1).unwrap();
    let at = &line[name.start()..];
    let kw1 = ["if", "for", "while", "switch", "catch", "return", "else", "do", "try", "with", "function", "await", "new", "throw", "typeof"];
    if starts_word(at, &kw1) {
        return None;
    }
    for w in ["synchronized", "using", "lock", "foreach", "fixed", "checked", "unchecked"] {
        if at.starts_with(w) {
            let r = &at[w.len()..];
            let ws = ws_len(r);
            if ws > 0 && r[ws..].starts_with('(') {
                return None;
            }
        }
    }
    Some(name.as_str().to_string())
}

/// True for an empty parameter list or one whose items all read 'Type name' (with optional attributes, ref/out and a default value).
pub fn params_ok(args: &str) -> bool {
    if args.trim().is_empty() {
        return true;
    }
    let (mut items, mut depth, mut cur) = (Vec::new(), 0i64, String::new());
    for ch in args.chars() {
        depth += "<([".contains(ch) as i64 - ">)]".contains(ch) as i64;
        if ch == ',' && depth <= 0 {
            items.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    items.push(cur);
    items.iter().all(|i| PARAM_ITEM.is_match(i))
}

static EXPORT_DEFAULT: LazyLock<Regex> = LazyLock::new(|| rx(r"\b(?:export|default)\b"));

/// (name, None) for a Java/C#/Kotlin/C/C++ style method or constructor line, else None.
pub fn brace_def(line: &str) -> Option<(String, Option<String>)> {
    let code = LINE_COMMENT_TAIL.replace(line, "").into_owned();
    let (mods, types, name, args) = brace_method_match(&code)?;
    if !params_ok(&args) {
        return None;
    }
    if !EXPORT_DEFAULT.replace_all(&mods, "").trim().is_empty() {
        return Some((name, None));
    }
    let toks: Vec<&str> = types.split_whitespace().collect();
    let c = code.trim();
    if (1..=2).contains(&toks.len()) && c.chars().count() <= 140 && !c.contains("  ") && TYPE_SHAPE.is_match(toks[toks.len() - 1]) {
        return Some((name, None));
    }
    None
}

pub type DefInfo = Option<(String, Option<String>)>;

static DEF_CACHE: LazyLock<Mutex<HashMap<String, DefInfo>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static BRACKETED: LazyLock<Regex> = LazyLock::new(|| rx(r"\[.*?\]"));
static IDENT_WORD: LazyLock<Regex> = LazyLock::new(|| rx(r"[A-Za-z_]\w*"));

// Comment (decision): def_info depends only on the line's text (constant patterns, no state) and returns an immutable tuple, so caching it per line is safe; one script scanned a large file's lines two or three times (scope resolution, the inspection log, the TOC), which was most of a probe's run time
/// (defined_name, receiver_type) when the line opens a class/function/method/SFC block, else None.
pub fn def_info(line: &str) -> DefInfo {
    if let Some(v) = DEF_CACHE.lock().unwrap().get(line) {
        return v.clone();
    }
    let v = def_info_uncached(line);
    let mut c = DEF_CACHE.lock().unwrap();
    if c.len() >= 1 << 17 {
        c.clear();
    }
    c.insert(line.to_string(), v.clone());
    v
}

fn def_info_uncached(line: &str) -> DefInfo {
    if let Some(m) = SFC_BLOCK.captures(line) {
        return Some((m[1].to_string(), None));
    }
    if let Some(m) = DEF_KW.captures(line) {
        let name = m.get(3)?;
        let mut recv = None;
        if let Some(g2) = m.get(2) {
            let cleaned = BRACKETED.replace_all(g2.as_str(), "");
            recv = IDENT_WORD.find_iter(&cleaned).last().map(|x| x.as_str().to_string());
        }
        return Some((name.as_str().to_string(), recv));
    }
    if let Some(n) = js_method(line) {
        return Some((n, None));
    }
    for r in [&*JS_ASSIGN, &*JS_PROP, &*VUE_OPT, &*KOTLIN_FUN] {
        if let Some(m) = r.captures(line) {
            return Some((m[1].to_string(), None));
        }
    }
    brace_type(line).or_else(|| brace_def(line))
}

pub fn is_toc_line(line: &str) -> bool {
    def_info(line).is_some() || ANCHOR_RE.is_match(line) || TOC_EXTRA.is_match(line)
}

/// len(line) - len(line.lstrip()), in characters as Python counts them.
pub fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

pub fn norm_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

static CODE_STRIP: LazyLock<Regex> = LazyLock::new(|| rx(r#"("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|/\*.*?\*/|//.*$)"#));
static CODE_STRIP_HASH: LazyLock<Regex> = LazyLock::new(|| rx(r#"("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|/\*.*?\*/|#.*$|//.*$)"#));

/// A line without its strings and comments (escaped quotes, backtick strings and one-line /* */ handled), so names and braces inside them are not counted.
pub fn code_only(ln: &str, hash_comments: bool) -> String {
    (if hash_comments { &*CODE_STRIP_HASH } else { &*CODE_STRIP }).replace_all(ln, " ").into_owned()
}

/// For a brace-language definition (its header reaches a line ending in an opening or closing brace within 8 lines, with no line ending in ':' or ';' before it) the line after its matching closing brace; None for anything else (Python, or braces that never balance), so the indentation rule decides there.
pub fn brace_block_end(lines: &[String], i: usize) -> Option<usize> {
    let n = lines.len();
    let mut opened = false;
    for j in i..(i + 8).min(n) {
        let c = code_only(&lines[j], false);
        let s = c.trim_end();
        if s.ends_with('{') || s.ends_with('}') {
            opened = true;
            break;
        }
        if s.ends_with(':') || s.ends_with(';') {
            return None;
        }
    }
    if !opened {
        return None;
    }
    let (mut depth, mut seen) = (0i64, false);
    for j in i..n {
        for ch in code_only(&lines[j], false).chars() {
            if ch == '{' {
                depth += 1;
                seen = true;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        if seen && depth <= 0 {
            return Some(j + 1);
        }
    }
    None
}

/// The line after the bracket that closes the first (, [ or { opened at line i or below, skipping strings and comments; None when they never balance.
pub fn bracket_block_end(lines: &[String], i: usize) -> Option<usize> {
    let (mut depth, mut seen) = (0i64, false);
    for j in i..lines.len() {
        for ch in code_only(&lines[j], false).chars() {
            if "([{".contains(ch) {
                depth += 1;
                seen = true;
            } else if ")]}".contains(ch) {
                depth -= 1;
            }
        }
        if seen && depth <= 0 {
            return Some(j + 1);
        }
    }
    None
}

/// Line range [start, end) of the block opened at line i (a definition, or a '# Stage' style anchor).
pub fn block_bounds(lines: &[String], i: usize, anchor: bool) -> (usize, usize) {
    let (n, base) = (lines.len(), indent_of(&lines[i]));
    if let Some(m) = SFC_BLOCK.captures(&lines[i]) {
        let close = format!("</{}", &m[1]);
        for j in i + 1..n {
            if lines[j].starts_with(&close) {
                return (i, j + 1);
            }
        }
        return (i, n);
    }
    let mut end = n;
    // Comment (decision): in a brace language a line at the definition's own indent can continue its header (a C# where clause) or sit in its body (a C label), so the indentation rule ended the block too early; the matching closing brace decides there, and the indentation rule stays for Python and for braces that never balance
    let braced = if anchor { None } else { brace_block_end(lines, i) };
    if let Some(b) = braced {
        end = b;
    }
    let stop = if braced.is_some() { i + 1 } else { n };
    for j in i + 1..stop {
        let s = lines[j].trim();
        if s.is_empty() {
            continue;
        }
        let ind = indent_of(&lines[j]);
        if anchor {
            if (ind <= base && ANCHOR_RE.is_match(&lines[j])) || (ind < base && !starts_any(s, SKIPPABLE)) {
                end = j;
                break;
            }
        } else if !starts_any(s, SKIPPABLE) && (ind < base || (ind == base && !(starts_any(s, CLOSERS) || s == "{"))) {
            end = j;
            break;
        }
    }
    let mut start = i;
    let skip_at = |s: &str| starts_any(s, SKIPPABLE) || s.starts_with('@');
    if !anchor {
        while braced.is_none() && end - 1 > i && {
            let l = &lines[end - 1];
            let s = l.trim();
            s.is_empty() || (indent_of(l) <= base && (skip_at(s) || ATTR_LINE.is_match(s)))
        } {
            end -= 1;
        }
        while start > 0 && {
            let l = &lines[start - 1];
            let s = l.trim();
            let d = indent_of(l) as i64 - base as i64;
            (skip_at(s) || s.starts_with('*') || ATTR_LINE.is_match(s)) && (0..=1).contains(&d)
        } {
            start -= 1;
        }
    } else {
        while end - 1 > i && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
    }
    (start, end)
}

static CALL_PARENS: LazyLock<Regex> = LazyLock::new(|| rx(r"\(\)$"));
static DOT_OR_COLONS: LazyLock<Regex> = LazyLock::new(|| rx(r"\.|::"));

pub fn split_scope(scope: &str) -> Vec<String> {
    let mut segs = Vec::new();
    for part in scope.split(" > ") {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if DOTTED.is_match(part) {
            let p = CALL_PARENS.replace(part, "");
            segs.extend(DOT_OR_COLONS.split(&p).filter(|x| !x.is_empty()).map(String::from));
        } else {
            segs.push(part.to_string());
        }
    }
    segs
}

static REL_RANGE_RE: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^(?P<base>.+?)\s+(?P<off1>[+-]\d+)\s*\.\.(?P<excl><)?\s*(?P<off2>[+-]\d+)$"));
static REL_OFF_RE: LazyLock<Regex> =
    LazyLock::new(|| rx(r"^(?P<base>.+?)\s+(?P<off>[+-]\d+)$"));
static BARE_OFF_RE: LazyLock<Regex> = LazyLock::new(|| rx(r"^[+-]\d+$"));

fn clamp_line(base: usize, off: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let idx = base as isize + off;
    if idx < 0 {
        0
    } else if idx as usize >= len {
        len - 1
    } else {
        idx as usize
    }
}

/// Resolve one endpoint: a plain symbol/anchor path or `<path> [+-]N`.
/// Returns `(lo, hi, base_lo, note)`.
fn resolve_code_endpoint(lines: &[String], expr: &str) -> (usize, usize, usize, Option<String>) {
    let expr = expr.trim();
    let n = lines.len();
    if let Some(c) = REL_OFF_RE.captures(expr) {
        let base = c.name("base").unwrap().as_str().trim();
        let off: isize = c.name("off").unwrap().as_str().parse().unwrap_or(0);
        let (blo, _bhi, note) = resolve_code_scope_path(lines, base);
        if note.is_some() {
            return (0, n, 0, note);
        }
        let target = clamp_line(blo, off, n);
        let end = if n == 0 { 0 } else { (target + 1).min(n) };
        return (target, end, blo, None);
    }
    let (lo, hi, note) = resolve_code_scope_path(lines, expr);
    (lo, hi, lo, note)
}

/// Scope path -> (start, end, note). note is None when every segment resolved to exactly one block.
/// Supports `<top>`/`top`, single symbol/anchor paths (`Class.method`, `Parent > # Stage`),
/// anchor-relative lines (`Anchor +N`, `Anchor -N`, `Anchor +N..+M`, `Anchor +N..<+M`), and
/// cross-layer anchor-to-anchor ranges (`AnchorA .. AnchorB` inclusive, `AnchorA ..< AnchorB` exclusive).
pub fn resolve_code_scope(lines: &[String], scope: &str) -> (usize, usize, Option<String>) {
    let trimmed = scope.trim();
    let t = trimmed.to_lowercase();
    if t == "<top>" || t == "top" {
        return (0, lines.len(), None);
    }
    let n = lines.len();

    if let Some(c) = REL_RANGE_RE.captures(trimmed) {
        let base = c.name("base").unwrap().as_str().trim();
        let off1: isize = c.name("off1").unwrap().as_str().parse().unwrap_or(0);
        let off2: isize = c.name("off2").unwrap().as_str().parse().unwrap_or(0);
        let excl = c.name("excl").is_some();
        let (blo, _bhi, note) = resolve_code_scope_path(lines, base);
        if note.is_some() {
            return (0, n, note);
        }
        if off1 > off2 {
            return (0, n, Some(format!("relative range '{}..{}' starts after its end", off1, off2)));
        }
        let start = clamp_line(blo, off1, n);
        let end_line = clamp_line(blo, off2, n);
        let end = if n == 0 {
            0
        } else if excl {
            end_line
        } else {
            (end_line + 1).min(n)
        };
        if start > end {
            return (0, n, Some(format!("relative range '{}' resolved to inverted span", trimmed)));
        }
        return (start, end, None);
    }

    let range_split = if let Some((l, r)) = trimmed.split_once(" ..< ") {
        Some((l.trim(), r.trim(), true))
    } else if let Some((l, r)) = trimmed.split_once(" .. ") {
        Some((l.trim(), r.trim(), false))
    } else {
        None
    };
    if let Some((left_s, right_s, excl)) = range_split {
        if left_s.is_empty() || right_s.is_empty() {
            return (0, n, Some("range scope needs both start and end anchors".into()));
        }
        let (l_lo, _l_hi, l_base, l_note) = resolve_code_endpoint(lines, left_s);
        if l_note.is_some() {
            return (0, n, l_note);
        }
        let (r_lo, r_hi) = if BARE_OFF_RE.is_match(right_s) {
            let off: isize = right_s.parse().unwrap_or(0);
            let target = clamp_line(l_base, off, n);
            let end = if n == 0 { 0 } else { (target + 1).min(n) };
            (target, end)
        } else {
            let (r_lo, r_hi, _r_base, r_note) = resolve_code_endpoint(lines, right_s);
            if r_note.is_some() {
                return (0, n, r_note);
            }
            (r_lo, r_hi)
        };
        let hi = if excl { r_lo } else { r_hi };
        if l_lo > r_lo || l_lo > hi {
            return (
                0,
                n,
                Some(format!(
                    "range scope '{}' starts after its end '{}' (line {} > line {})",
                    left_s,
                    right_s,
                    l_lo + 1,
                    r_lo + 1
                )),
            );
        }
        return (l_lo, hi, None);
    }

    let (lo, hi, _base, note) = resolve_code_endpoint(lines, trimmed);
    (lo, hi, note)
}

fn resolve_code_scope_path(lines: &[String], scope: &str) -> (usize, usize, Option<String>) {
    let segs = split_scope(scope);
    let (mut lo, mut hi, n, mut k) = (0usize, lines.len(), lines.len(), 0usize);
    while k < segs.len() {
        let seg = &segs[k];
        let mut data = false;
        let hits: Vec<usize>;
        let anchor;
        if IDENT.is_match(seg) {
            let name = CALL_PARENS.replace(seg, "").into_owned();
            if k + 1 < segs.len() && IDENT.is_match(&segs[k + 1]) {
                let nxt = CALL_PARENS.replace(&segs[k + 1], "").into_owned();
                let want = Some((nxt, Some(name.clone())));
                let pair: Vec<usize> = (lo..hi).filter(|&j| def_info(&lines[j]) == want).collect();
                if pair.len() == 1 {
                    (lo, hi) = block_bounds(lines, pair[0], false);
                    k += 2;
                    continue;
                }
            }
            let mut h: Vec<usize> = (lo..hi).filter(|&j| def_info(&lines[j]).map_or(false, |d| d.0 == name)).collect();
            if h.is_empty() && k > 0 {
                let py_re = rx(&format!(r"^\s*(?:async\s+)?def\s+{}\s*\(", regex::escape(&name)));
                h = (lo..hi).filter(|&j| py_re.is_match(&lines[j])).collect();
            }
            if h.is_empty() {
                h = (lo..hi).filter(|&j| DATA_DEF.captures(&lines[j]).map_or(false, |m| m[1] == *name)).collect();
                if h.is_empty() {
                    h = (lo..hi).filter(|&j| DATA_DEF_INLINE.captures(&lines[j]).map_or(false, |m| m[1] == *name)).collect();
                }
                data = !h.is_empty();
            }
            hits = h;
            anchor = false;
        } else {
            let key = norm_ws(seg);
            let h: Vec<usize> = (lo..hi).filter(|&j| norm_ws(&lines[j]).contains(&key)).collect();
            let skip: Vec<usize> = h.iter().cloned().filter(|&j| starts_any(lines[j].trim(), SKIPPABLE)).collect();
            hits = if skip.is_empty() { h } else { skip };
            anchor = true;
        }
        if hits.is_empty() {
            return (0, n, Some(format!("scope segment '{}' not found", seg)));
        }
        if hits.len() > 1 {
            let wh: Vec<String> = hits.iter().take(6).map(|j| (j + 1).to_string()).collect();
            return (0, n, Some(format!("scope segment '{}' matches {} places (lines {}); qualify it as Parent > {}", seg, hits.len(), wh.join(", "), seg)));
        }
        let j = hits[0];
        // Comment (decision): a text scope on a line that opens a brace (a CSS rule such as .tile:hover or #modal .banner, an @media block, a call taking a callback) is a block, not a # Stage anchor: the indentation rule ran it on through the rules after it
        let end = if data || (anchor && code_only(&lines[j], false).trim_end().ends_with('{')) { bracket_block_end(lines, j) } else { None };
        (lo, hi) = match end {
            Some(e) => (j, e),
            None => block_bounds(lines, j, anchor),
        };
        k += 1;
    }
    (lo, hi, None)
}

pub fn tree_split(line: &str) -> (usize, String) {
    let s = line.trim_start_matches(' ');
    let pad = line.len() - s.len();
    for c in [T_MID, T_END, "|-- ", "\\-- "] {
        if let Some(r) = s.strip_prefix(c) {
            return (pad / 4 + 1, r.trim().to_string());
        }
    }
    (pad / 4, s.trim().to_string())
}

pub type TreeNode = (usize, usize, String);

/// [(line_index, depth, label)] for every node line of a tree file (Line-1 header and blanks skipped).
pub fn tree_nodes(lines: &[String]) -> Vec<TreeNode> {
    let mut out = Vec::new();
    for (i, ln) in lines.iter().enumerate() {
        if ln.trim().is_empty() || (i == 0 && HDR_LIKE.is_match(ln)) {
            continue;
        }
        let (d, label) = tree_split(ln);
        out.push((i, d, label));
    }
    out
}

static TREE_KEY_HEAD: LazyLock<Regex> = LazyLock::new(|| rx(r"^(?:->|\(\))\s*"));

pub fn tree_key(label: &str) -> String {
    let k = label.split(" (").next().unwrap_or("").trim();
    let k = TREE_KEY_HEAD.replace(k, "");
    CALL_PARENS.replace(&k, "").trim().to_string()
}

pub fn tree_path(nodes: &[TreeNode], k: usize) -> String {
    let mut out = vec![tree_key(&nodes[k].2)];
    let mut d = nodes[k].1;
    for j in (0..k).rev() {
        if nodes[j].1 < d {
            d = nodes[j].1;
            out.push(tree_key(&nodes[j].2));
        }
    }
    out.reverse();
    out.join(" > ")
}

/// For a tree node that was not found: where the search looked and the names at that level, so a selector is copied instead of guessed.
pub fn tree_children_hint(nodes: &[TreeNode], lo: usize, hi: usize, cur: Option<usize>) -> String {
    if lo >= hi {
        return String::new();
    }
    let top = (lo..hi).map(|j| nodes[j].1).min().unwrap();
    let names: Vec<String> = (lo..hi).filter(|&j| nodes[j].1 == top).map(|j| tree_key(&nodes[j].2)).collect();
    let wh = cur.map(|c| format!(" under {}", tree_path(nodes, c))).unwrap_or_default();
    let more = if names.len() > 12 { format!(" +{} more", names.len() - 12) } else { String::new() };
    format!("{}; the nodes there are: {}{}", wh, names[..names.len().min(12)].join(", "), more)
}

/// Node path -> (start, end, note, (nodes, first, stop)). Segments may skip levels but must be unique.
pub fn resolve_tree_scope(lines: &[String], scope: &str) -> (usize, usize, Option<String>, Option<(Vec<TreeNode>, usize, usize)>) {
    let nodes = tree_nodes(lines);
    let (mut lo, mut hi, mut cur) = (0usize, nodes.len(), None::<usize>);
    for seg in scope.split(" > ").map(str::trim).filter(|s| !s.is_empty()) {
        let key = tree_key(seg);
        let cands: Vec<usize> = (lo..hi).filter(|&j| nodes[j].2.contains(seg) || nodes[j].2.contains(&key)).collect();
        let exact: Vec<usize> = cands
            .iter()
            .cloned()
            .filter(|&j| {
                let tk = tree_key(&nodes[j].2);
                tk == key || tk.split(" / ").next().unwrap_or("") == key
            })
            .collect();
        let cands = if exact.is_empty() { cands } else { exact };
        // Comment (decision): a segment may skip levels, so under '/llm_harness' the name '/tests' also matched harness-cli's /tests deep below, and the ambiguity note asked for 'Parent > /tests', the very path given; the shallowest match wins when it alone sits nearest the parent
        let cands = match cands.iter().map(|&j| nodes[j].1).min() {
            Some(top) if cands.len() > 1 && cands.iter().filter(|&&j| nodes[j].1 == top).count() == 1 => cands.into_iter().filter(|&j| nodes[j].1 == top).collect(),
            _ => cands,
        };
        if cands.is_empty() {
            return (0, lines.len(), Some(format!("node '{}' not found{}", seg, tree_children_hint(&nodes, lo, hi, cur))), None);
        }
        if cands.len() > 1 {
            let paths: Vec<String> = cands.iter().take(6).map(|&j| tree_path(&nodes, j)).collect();
            return (0, lines.len(), Some(format!("node '{}' matches {} places ({}); qualify it as Parent > {}", seg, cands.len(), paths.join("; "), seg)), None);
        }
        let c = cands[0];
        cur = Some(c);
        let mut end = c + 1;
        while end < nodes.len() && nodes[end].1 > nodes[c].1 {
            end += 1;
        }
        (lo, hi) = (c + 1, end);
    }
    let Some(c) = cur else {
        let len = nodes.len();
        return (0, lines.len(), None, Some((nodes, 0, len)));
    };
    let stop_line = if hi < nodes.len() { nodes[hi].0 } else { lines.len() };
    (nodes[c].0, stop_line, None, Some((nodes, c, hi)))
}

pub fn resolve_scope(rel: &str, lines: &[String], scope: Option<&str>) -> (usize, usize, Option<String>) {
    let scope = scope.unwrap_or("").trim();
    if scope.is_empty() || scope.to_uppercase() == "TOP" {
        return (0, lines.len(), None);
    }
    if is_tree_file(rel) {
        let (a, b, c, _) = resolve_tree_scope(lines, scope);
        return (a, b, c);
    }
    resolve_code_scope(lines, scope)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split('\n').map(String::from).collect()
    }

    fn d(name: &str) -> DefInfo {
        Some((name.to_string(), None))
    }

    #[test]
    fn definitions() {
        assert_eq!(def_info("def foo(x):"), d("foo"));
        assert_eq!(def_info("    async def bar():"), d("bar"));
        assert_eq!(def_info("pub(crate) fn baz() {"), d("baz"));
        assert_eq!(def_info("func (s *Server) Run() {"), Some(("Run".into(), Some("Server".into()))));
        assert_eq!(def_info("  render(h) {"), d("render"));
        assert_eq!(def_info("  if (x) {"), None);
        assert_eq!(def_info("  synchronized (lock) {"), None);
        assert_eq!(def_info("const f = (a) => {"), d("f"));
        assert_eq!(def_info("public static void Main(string[] args)"), d("Main"));
        assert_eq!(def_info("void Start()"), d("Start"));
        assert_eq!(def_info("return foo(bar);"), None);
        assert_eq!(def_info("std::string Widget::name() const {"), None);
        assert_eq!(def_info("  public Widget(int a) {"), d("Widget"));
        assert_eq!(def_info("object Config {"), d("Config"));
        assert_eq!(def_info("<template>"), d("template"));
        assert_eq!(def_info("x = 1"), None);
        assert!(is_toc_line("# ----- Stage: IO helpers") && is_toc_line("@app.get('/x')"));
        assert!(params_ok("int a, List<string> b = null") && !params_ok("a + b"));
    }

    #[test]
    fn blocks_and_scopes() {
        let py = v("class A:\n    def f(self):\n        return 1\n\n    # Stage: two\n    def g(self):\n        pass\n\nx = 1");
        assert_eq!(resolve_code_scope(&py, "A.g"), (4, 7, None));
        assert_eq!(resolve_code_scope(&py, "A"), (0, 7, None));
        assert_eq!(resolve_code_scope(&py, "A > # Stage: two"), (4, 7, None));
        assert_eq!(resolve_code_scope(&py, "nope").2.unwrap(), "scope segment 'nope' not found");
        let js = v("function a() {\n  if (x) {\n  }\n}\nconst DATA = [\n  1,\n];\nfunction b() {}");
        assert_eq!(resolve_code_scope(&js, "a"), (0, 4, None));
        assert_eq!(resolve_code_scope(&js, "DATA"), (4, 7, None));
        assert_eq!(code_only("a = \"{\" // }", true), "a =    ");
        assert_eq!(norm_ws("  a \t b "), "a b");
        assert_eq!(split_scope("A.b() > C::d"), vec!["A", "b", "C", "d"]);
    }

    #[test]
    fn data_constants_on_one_line_are_scopes() {
        // pla's trial A: the line that was "scope segment 'LEVEL' not found"
        let page = v("<html><body>\n<script>\n  var LEVEL = { goal: 7, seconds: 20, color: \"#16a34a\", bg: \"#101420\", radius: 42 };\n  start(LEVEL);\n</script>\n</body></html>");
        assert_eq!(resolve_scope("base.html", &page, Some("LEVEL")), (2, 3, None));
        // the two cases of mcptrial-qa's e3399ad
        let page = v("<html><body>\n<script>\n  var LEVEL = {\"rows\": 5, \"cols\": 7};\n  start(LEVEL);\n</script>\n</body></html>");
        assert_eq!(resolve_scope("base.html", &page, Some("LEVEL")), (2, 3, None));
        let page = v("<script>\n  var LEVEL = { rows: 5,\n    cols: 7 };\n  start(LEVEL);\n</script>");
        assert_eq!(resolve_scope("base.html", &page, Some("LEVEL")), (1, 3, None));
        // arrays, export, a trailing comment, brackets inside strings
        let js = v("export const ROWS = [1, \"]\", 3]; // ] [ not the end\nlet GRID = [[1, 2], [3, 4]];\nconst S = { a: \"}\", b: '{',\n  c: `]` };\nfoo(S);");
        assert_eq!(resolve_scope("a.js", &js, Some("ROWS")), (0, 1, None));
        assert_eq!(resolve_scope("a.js", &js, Some("GRID")), (1, 2, None));
        assert_eq!(resolve_scope("a.js", &js, Some("S")), (2, 4, None));
        // a constant whose line ends at the bracket keeps its scope, also beside a one-line one of the same name
        let js = v("var X = { a: 1 };\nfunction f() {\n  var X = {\n    b: 2\n  };\n}");
        assert_eq!(resolve_scope("a.js", &js, Some("X")), (2, 5, None));
        assert_eq!(resolve_scope("a.js", &v("const DATA = [\n  1,\n];"), Some("DATA")), (0, 3, None));
        // a value that is no bracket is still no scope
        assert!(resolve_scope("a.js", &v("const N = 5;"), Some("N")).2.is_some());
    }

    #[test]
    fn relative_and_range_scopes() {
        let py = v(
            "class A:\n    def f(self):\n        x = 1\n        return x\n\n# Stage: mid\ndef mid():\n    return 2\n\nclass B:\n    def h(self):\n        return 3",
        );
        // Line indices:
        // 0: class A:
        // 1:     def f(self):
        // 2:         x = 1
        // 3:         return x
        // 4:
        // 5: # Stage: mid
        // 6: def mid():
        // 7:     return 2
        // 8:
        // 9: class B:
        // 10:    def h(self):
        // 11:        return 3

        // Single anchor relative offsets
        assert_eq!(resolve_code_scope(&py, "A.f +0"), (1, 2, None));
        assert_eq!(resolve_code_scope(&py, "A.f +1"), (2, 3, None));
        assert_eq!(resolve_code_scope(&py, "A.f -1"), (0, 1, None));
        assert_eq!(resolve_code_scope(&py, "A.f -50"), (0, 1, None));
        assert_eq!(resolve_code_scope(&py, "B.h +50"), (11, 12, None));

        // Single anchor relative ranges
        assert_eq!(resolve_code_scope(&py, "A.f +1..+2"), (2, 4, None));
        assert_eq!(resolve_code_scope(&py, "A.f +1..<+2"), (2, 3, None));
        assert_eq!(resolve_code_scope(&py, "A.f +1 .. +2"), (2, 4, None));

        // Cross-layer anchor-to-anchor inclusive & exclusive (# Stage: mid runs to EOF since no later stage follows)
        assert_eq!(resolve_code_scope(&py, "A.f .. # Stage: mid"), (1, 12, None));
        assert_eq!(resolve_code_scope(&py, "A.f ..< # Stage: mid"), (1, 5, None));
        assert_eq!(resolve_code_scope(&py, "A.f .. mid"), (1, 8, None));
        assert_eq!(resolve_code_scope(&py, "A.f .. B.h"), (1, 12, None));
        assert_eq!(resolve_code_scope(&py, "# Stage: mid .. B.h"), (5, 12, None));
        assert_eq!(resolve_code_scope(&py, "A ..< B"), (0, 9, None));

        // Combined anchor + offset ranges
        assert_eq!(resolve_code_scope(&py, "A.f +1 .. B.h -1"), (2, 10, None));
        assert_eq!(resolve_code_scope(&py, "A.f +1 ..< B.h"), (2, 10, None));

        // Error cases: reversed range, reversed relative range, missing endpoint
        assert!(resolve_code_scope(&py, "B.h .. A.f").2.unwrap().contains("starts after its end"));
        assert!(resolve_code_scope(&py, "A.f +3..+1").2.unwrap().contains("starts after its end"));
        assert!(resolve_code_scope(&py, "A.f .. nope").2.unwrap().contains("not found"));
    }

    // Comment (decision): def_info and block_bounds are compared with harness.py itself, line by line over real files, so a pattern rewritten by hand (no lookaround in the regex crate) cannot drift unseen; skipped where python3 is missing
    #[test]
    fn def_info_matches_python() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
        for f in ["archive/harness.py", "adapters/opencode/terminal-only/index.ts", "rust/crates/harness-core/src/engine/common.rs"] {
            let path = format!("{}/{}", root, f);
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let script = format!(
                "import sys, json; sys.path.insert(0, {r:?} + '/archive'); import harness as h\nL = open({p:?}, encoding='utf-8').read().split('\\n')\nprint(json.dumps([h.def_info(x) for x in L]))\nprint(json.dumps([list(h.block_bounds(L, i, False)) for i, x in enumerate(L) if h.def_info(x)]))",
                r = root,
                p = path
            );
            let Ok(out) = std::process::Command::new("python3").arg("-c").arg(&script).output() else { return };
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            let out = String::from_utf8(out.stdout).unwrap();
            let mut parts = out.lines();
            let want: Vec<serde_json::Value> = serde_json::from_str(parts.next().unwrap()).unwrap();
            let lines: Vec<String> = text.split('\n').map(String::from).collect();
            for (i, l) in lines.iter().enumerate() {
                let got = match def_info(l) {
                    None => serde_json::Value::Null,
                    Some((a, b)) => serde_json::json!([a, b]),
                };
                assert_eq!(got, want[i], "{} line {}: {}", f, i + 1, l);
            }
            let want_b: Vec<(usize, usize)> = serde_json::from_str(parts.next().unwrap()).unwrap();
            let got_b: Vec<(usize, usize)> = (0..lines.len()).filter(|&i| def_info(&lines[i]).is_some()).map(|i| block_bounds(&lines, i, false)).collect();
            assert_eq!(got_b, want_b, "{} block_bounds", f);
        }
    }

    #[test]
    fn tree_scopes() {
        let t = v(&format!("# /p/docs/trees/t.txt\n/p (Root)\n    {m}src (Code)\n        {e}a.py (A)\n    {e}docs (Docs)", m = T_MID, e = T_END));
        assert_eq!(tree_key("-> Foo (role)"), "Foo");
        assert_eq!(tree_key("() run() (x)"), "run");
        assert_eq!(resolve_tree_scope(&t, "src").0..resolve_tree_scope(&t, "src").1, 2..4);
        let r = resolve_tree_scope(&t, "/p > zz");
        assert_eq!(r.2.unwrap(), "node 'zz' not found under /p; the nodes there are: src, docs");
        assert_eq!(resolve_scope("docs/trees/t.txt", &t, Some("a.py")), (3, 4, None));
        assert_eq!(resolve_scope("x.py", &t, Some(" top ")), (0, 5, None));
    }
}
