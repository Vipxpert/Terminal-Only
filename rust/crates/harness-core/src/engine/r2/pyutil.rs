// /llm_harness/rust/crates/harness-core/src/engine/r2/pyutil.rs
// Python-semantics helpers for range r2: str lengths and slices in characters, truthiness of JSON values, os.path pieces.
#![allow(dead_code)]

use serde_json::Value;

/// difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes(): (tag, i1, i2, j1, j2) with tag replace / delete / insert / equal.
pub fn sequence_opcodes<T: Eq + std::hash::Hash>(a: &[T], b: &[T]) -> Vec<(&'static str, usize, usize, usize, usize)> {
    let mut b2j: std::collections::HashMap<&T, Vec<usize>> = std::collections::HashMap::new();
    for (j, x) in b.iter().enumerate() {
        b2j.entry(x).or_default().push(j);
    }
    let longest = |alo: usize, ahi: usize, blo: usize, bhi: usize| -> (usize, usize, usize) {
        let (mut bi, mut bj, mut bs) = (alo, blo, 0usize);
        let mut j2len: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for i in alo..ahi {
            let mut new: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
            if let Some(js) = b2j.get(&a[i]) {
                for &j in js {
                    if j < blo {
                        continue;
                    }
                    if j >= bhi {
                        break;
                    }
                    let k = j.checked_sub(1).and_then(|p| j2len.get(&p)).copied().unwrap_or(0) + 1;
                    new.insert(j, k);
                    if k > bs {
                        bi = i + 1 - k;
                        bj = j + 1 - k;
                        bs = k;
                    }
                }
            }
            j2len = new;
        }
        while bi > alo && bj > blo && a[bi - 1] == b[bj - 1] {
            bi -= 1;
            bj -= 1;
            bs += 1;
        }
        while bi + bs < ahi && bj + bs < bhi && a[bi + bs] == b[bj + bs] {
            bs += 1;
        }
        (bi, bj, bs)
    };
    let mut queue = vec![(0, a.len(), 0, b.len())];
    let mut blocks = vec![];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(alo, ahi, blo, bhi);
        if k > 0 {
            blocks.push((i, j, k));
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    blocks.sort();
    let (mut i1, mut j1, mut k1) = (0, 0, 0);
    let mut merged = vec![];
    for (i2, j2, k2) in blocks {
        if i1 + k1 == i2 && j1 + k1 == j2 {
            k1 += k2;
        } else {
            if k1 > 0 {
                merged.push((i1, j1, k1));
            }
            (i1, j1, k1) = (i2, j2, k2);
        }
    }
    if k1 > 0 {
        merged.push((i1, j1, k1));
    }
    merged.push((a.len(), b.len(), 0));
    let (mut i, mut j) = (0, 0);
    let mut out = vec![];
    for (ai, bj, size) in merged {
        let tag = if i < ai && j < bj { "replace" } else if i < ai { "delete" } else if j < bj { "insert" } else { "" };
        if !tag.is_empty() {
            out.push((tag, i, ai, j, bj));
        }
        i = ai + size;
        j = bj + size;
        if size > 0 {
            out.push(("equal", ai, i, bj, j));
        }
    }
    out
}

/// Python's shlex.split(s, posix=posix) (comments off, whitespace_split on); Err carries the ValueError text.
pub fn shlex_split(s: &str, posix: bool) -> Result<Vec<String>, String> {
    let chars: Vec<char> = s.chars().collect();
    let ws = |c: char| matches!(c, ' ' | '\t' | '\r' | '\n');
    let mut i = 0;
    let mut out = vec![];
    loop {
        let mut token = String::new();
        let mut quoted = false;
        let mut state = ' ';
        let mut esc_state = 'a';
        loop {
            let c = chars.get(i).copied();
            if c.is_some() {
                i += 1;
            }
            match state {
                ' ' => match c {
                    None => break,
                    Some(ch) if ws(ch) => {
                        if !token.is_empty() || (posix && quoted) {
                            break;
                        }
                    }
                    Some('\\') if posix => {
                        esc_state = 'a';
                        state = '\\';
                    }
                    Some(q @ ('\'' | '"')) => {
                        if !posix {
                            token.push(q);
                        }
                        state = q;
                    }
                    Some(ch) => {
                        token.push(ch);
                        state = 'a';
                    }
                },
                'a' => match c {
                    None => break,
                    Some(ch) if ws(ch) => {
                        state = ' ';
                        if !token.is_empty() || (posix && quoted) {
                            break;
                        }
                    }
                    Some(q @ ('\'' | '"')) if posix => state = q,
                    Some('\\') if posix => {
                        esc_state = 'a';
                        state = '\\';
                    }
                    Some(ch) => token.push(ch),
                },
                '\\' => {
                    let Some(ch) = c else { return Err("No escaped character".into()) };
                    if (esc_state == '\'' || esc_state == '"') && ch != '\\' && ch != esc_state {
                        token.push('\\');
                    }
                    token.push(ch);
                    state = esc_state;
                }
                q => {
                    quoted = true;
                    let Some(ch) = c else { return Err("No closing quotation".into()) };
                    if ch == q {
                        if !posix {
                            token.push(ch);
                            break;
                        }
                        state = 'a';
                    } else if posix && ch == '\\' && q == '"' {
                        esc_state = q;
                        state = '\\';
                    } else {
                        token.push(ch);
                    }
                }
            }
        }
        if token.is_empty() && !(posix && quoted) {
            return Ok(out);
        }
        out.push(token);
    }
}

pub fn clen(s: &str) -> usize {
    s.chars().count()
}

/// s[:n] in Python (n counts characters).
pub fn cprefix(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// bool(v) in Python.
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(false),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

pub static NULL: Value = Value::Null;

/// d.get(k) for a JSON value (Null when absent or not a dict).
pub fn vget<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&NULL)
}

/// int(v) in Python, 0 where Python would raise.
pub fn py_int(v: &Value) -> i64 {
    match v {
        Value::Bool(b) => *b as i64,
        Value::Number(n) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0).trunc() as i64),
        Value::String(s) => s.trim().parse().unwrap_or(0),
        _ => 0,
    }
}

/// float(v) in Python, 0.0 where Python would raise.
pub fn py_float(v: &Value) -> f64 {
    match v {
        Value::Bool(b) => *b as i64 as f64,
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// str(v) in Python for a JSON value.
pub fn vstr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True".into() } else { "False".into() },
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

/// `str(v or "")`: the text of a value, or "" when it is falsy.
pub fn vtext(v: &Value) -> String {
    if truthy(v) { vstr(v) } else { String::new() }
}

pub const SEP: char = std::path::MAIN_SEPARATOR;

fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

fn is_abs(p: &str) -> bool {
    if cfg!(windows) {
        p.starts_with('/') || p.starts_with('\\') || (p.len() >= 2 && p.as_bytes()[1] == b':')
    } else {
        p.starts_with('/')
    }
}

/// os.path.join.
pub fn join(parts: &[&str]) -> String {
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i == 0 || is_abs(p) {
            out = p.to_string();
        } else if out.is_empty() || out.ends_with(is_sep) {
            out.push_str(p);
        } else {
            out.push(SEP);
            out.push_str(p);
        }
    }
    out
}

/// os.path.basename.
pub fn basename(p: &str) -> &str {
    match p.rfind(is_sep) {
        Some(i) => &p[i + 1..],
        None => p,
    }
}

/// os.path.dirname.
pub fn dirname(p: &str) -> String {
    match p.rfind(is_sep) {
        Some(i) => {
            let head = &p[..i + 1];
            let t = head.trim_end_matches(is_sep);
            if t.is_empty() { head.to_string() } else { t.to_string() }
        }
        None => String::new(),
    }
}

/// os.path.abspath.
pub fn abspath(p: &str) -> String {
    std::path::absolute(p).map(|x| x.to_string_lossy().into_owned()).unwrap_or_else(|_| p.to_string())
}

pub fn isfile(p: &str) -> bool {
    std::path::Path::new(p).is_file()
}

pub fn isdir(p: &str) -> bool {
    std::path::Path::new(p).is_dir()
}

/// os.makedirs(p, exist_ok=True), errors ignored.
pub fn makedirs(p: &str) {
    let _ = crate::storage::make_dirs(std::path::Path::new(p));
}

/// os.environ.get(name).
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// `os.environ.get(name) or ""`.
pub fn env_or(name: &str) -> String {
    env(name).unwrap_or_default()
}

/// str.splitlines(keepends) with Python's line boundaries.
pub fn splitlines_keep(s: &str, keepends: bool) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let brk = matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}');
        if brk {
            let mut end = i + c.len_utf8();
            if c == '\r' {
                if let Some(&(j, '\n')) = it.peek() {
                    end = j + 1;
                    it.next();
                }
            }
            out.push(if keepends { &s[start..end] } else { &s[start..i] });
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

pub fn splitlines(s: &str) -> Vec<&str> {
    splitlines_keep(s, false)
}

/// `str(d.get(k, default))`: the value's text when the key is there (None prints "None"), else the default.
pub fn vget_or(v: &Value, k: &str, default: &str) -> String {
    match v.get(k) {
        Some(x) => vstr(x),
        None => default.to_string(),
    }
}

/// d.pop(k, None) on a JSON object.
pub fn vpop(v: &mut Value, k: &str) -> Value {
    v.as_object_mut().and_then(|o| o.remove(k)).unwrap_or(Value::Null)
}

/// `k in d` for a JSON object.
pub fn has(v: &Value, k: &str) -> bool {
    v.as_object().map(|o| o.contains_key(k)).unwrap_or(false)
}

/// A string module global, whichever way its range keeps it (Mutex, RwLock, plain LazyLock).
pub trait StrGlobal {
    fn get_str(&self) -> String;
}

impl StrGlobal for std::sync::Mutex<String> {
    fn get_str(&self) -> String {
        self.lock().unwrap().clone()
    }
}

impl StrGlobal for std::sync::RwLock<String> {
    fn get_str(&self) -> String {
        self.read().unwrap().clone()
    }
}

impl StrGlobal for String {
    fn get_str(&self) -> String {
        self.clone()
    }
}

impl<T: StrGlobal + ?Sized> StrGlobal for &T {
    fn get_str(&self) -> String {
        (**self).get_str()
    }
}

impl<T: StrGlobal, F: FnOnce() -> T> StrGlobal for std::sync::LazyLock<T, F> {
    fn get_str(&self) -> String {
        (**self).get_str()
    }
}

/// A global String, read once.
pub fn g<T: StrGlobal + ?Sized>(m: &T) -> String {
    m.get_str()
}

/// os.path.splitext(p)[1]: the extension of the last component, leading dots not counted.
pub fn splitext_ext(p: &str) -> String {
    let base = basename(p);
    let stripped = base.trim_start_matches('.');
    match stripped.rfind('.') {
        Some(i) => stripped[i..].to_string(),
        None => String::new(),
    }
}

/// subprocess text=True: bytes decoded (errors=replace) with universal newlines.
pub fn text_out(b: &[u8]) -> String {
    String::from_utf8_lossy(b).replace("\r\n", "\n").replace('\r', "\n")
}

/// str(OSError) as Python prints it for a failed process start.
pub fn py_oserror(e: &std::io::Error, prog: &str) -> String {
    let msg = e.to_string();
    let msg = match msg.find(" (os error") {
        Some(i) => msg[..i].to_string(),
        None => msg,
    };
    match e.raw_os_error() {
        Some(n) if cfg!(windows) => format!("[WinError {n}] {msg}"),
        Some(n) => format!("[Errno {n}] {msg}: {}", py_repr(prog)),
        None => msg,
    }
}

/// Python's "%g" of a float (6 significant digits, trailing zeros dropped).
pub fn fmt_g(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    let exp = v.abs().log10().floor() as i32;
    let sci = format!("{:.5e}", v);
    let (m, e) = sci.split_once('e').unwrap();
    let e: i32 = e.parse().unwrap_or(exp);
    if e < -4 || e >= 6 {
        let m = if m.contains('.') { m.trim_end_matches('0').trim_end_matches('.') } else { m };
        format!("{}e{}{:02}", m, if e < 0 { '-' } else { '+' }, e.abs())
    } else {
        let s = format!("{:.*}", (5 - e).max(0) as usize, v);
        if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
    }
}

fn has_magic(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

/// glob.glob(pattern) (not recursive: '**' acts as '*'); hidden names match only a pattern part that starts with '.'.
pub fn py_glob(pattern: &str) -> Vec<String> {
    if !has_magic(pattern) {
        return if std::fs::symlink_metadata(pattern).is_ok() { vec![pattern.to_string()] } else { vec![] };
    }
    let norm = if cfg!(windows) { pattern.replace('\\', "/") } else { pattern.to_string() };
    let abs = norm.starts_with('/');
    let parts: Vec<&str> = norm.split('/').filter(|p| !p.is_empty()).collect();
    let mut cur: Vec<String> = vec![if abs { "/".to_string() } else { String::new() }];
    for (i, part) in parts.iter().enumerate() {
        let last = i == parts.len() - 1;
        let mut next = vec![];
        for base in &cur {
            let dir = if base.is_empty() { ".".to_string() } else { base.clone() };
            if has_magic(part) {
                let Ok(rd) = std::fs::read_dir(&dir) else { continue };
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().into_owned();
                    if name.starts_with('.') && !part.starts_with('.') {
                        continue;
                    }
                    if crate::engine::common::fnmatch(&name, part) {
                        let p = if base.is_empty() { name } else if base.ends_with('/') { format!("{base}{name}") } else { format!("{base}/{name}") };
                        if last || isdir(&p) {
                            next.push(p);
                        }
                    }
                }
            } else {
                let p = if base.is_empty() { part.to_string() } else if base.ends_with('/') { format!("{base}{part}") } else { format!("{base}/{part}") };
                if (last && std::fs::symlink_metadata(&p).is_ok()) || isdir(&p) {
                    next.push(p);
                }
            }
        }
        cur = next;
    }
    cur
}

/// The text of a Python float with %.Nf.
pub fn fmt_f(v: f64, n: usize) -> String {
    format!("{:.*}", n, v)
}

/// Python's str(x) for JSON values: a string as it is, None / True / False and numbers as Python spells them (lists and dicts approximate, as JSON).
pub fn py_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        _ => v.to_string(),
    }
}

/// subprocess.list2cmdline: one Windows command line from an argument list, quoted the way the MS C runtime reads it.
pub fn list2cmdline(args: &[String]) -> String {
    let mut out = String::new();
    for arg in args {
        let mut bs = String::new();
        if !out.is_empty() {
            out.push(' ');
        }
        let needquote = arg.contains(' ') || arg.contains('\t') || arg.is_empty();
        if needquote {
            out.push('"');
        }
        for c in arg.chars() {
            match c {
                '\\' => bs.push(c),
                '"' => {
                    out.push_str(&"\\".repeat(bs.len() * 2));
                    bs.clear();
                    out.push_str("\\\"");
                }
                _ => {
                    out.push_str(&bs);
                    bs.clear();
                    out.push(c);
                }
            }
        }
        out.push_str(&bs);
        if needquote {
            out.push_str(&bs);
            out.push('"');
        }
    }
    out
}

/// subprocess.run(..., stdout=PIPE, timeout=secs): (status, stdout), or None when it could not start or ran past the timeout (then it is killed). The caller sets stdin and stderr.
pub fn run_timeout(cmd: &mut std::process::Command, secs: f64) -> Option<(std::process::ExitStatus, Vec<u8>)> {
    use std::io::Read;
    let mut child = cmd.stdout(std::process::Stdio::piped()).spawn().ok()?;
    let mut out = child.stdout.take();
    let h = std::thread::spawn(move || {
        let mut b = vec![];
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_end(&mut b);
        }
        b
    });
    let t0 = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return Some((st, h.join().unwrap_or_default())),
            Ok(None) => {}
            Err(_) => return None,
        }
        if t0.elapsed().as_secs_f64() > secs {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// A JSON list of strings as a Vec (empty for anything else).
pub fn strs(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(vstr).collect()).unwrap_or_default()
}

/// repr() of a Python str (the quoting Python picks, backslashes doubled).
pub fn py_repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
    let mut out = String::new();
    out.push(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => { out.push('\\'); out.push(c); }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

/// sys.argv while run_cli_as has put a command's arguments in place for a call (None: the process's own).
pub static SYS_ARGV: std::sync::Mutex<Option<Vec<String>>> = std::sync::Mutex::new(None);

/// sys.argv: the arguments run_cli_as put in place, else the process's own.
// Comment (workaround): Python's menu reassigns sys.argv around a CLI call (run_cli_as); a Rust process cannot change its own arguments, so every CLI reads them through this
/// The command that starts this engine in a new process.
// Comment (invariant): llm_harness (the menu and the web page) runs engine code too, and started without --engine it reads a script with its own small runner, so an install the user had approved ended with 'cmd.exe: not found' (2026-12-22)
pub fn engine_cmd() -> Vec<String> {
    let exe = std::env::current_exe().unwrap_or_default();
    let text = |p: &std::path::Path| p.to_string_lossy().into_owned();
    if exe.file_stem().map_or(true, |s| !s.eq_ignore_ascii_case("llm_harness")) {
        return vec![text(&exe)];
    }
    let engine = exe.with_file_name(if cfg!(windows) { "llm_harness_engine.exe" } else { "llm_harness_engine" });
    if engine.is_file() { vec![text(&engine)] } else { vec![text(&exe), "--engine".into()] }
}

pub fn sys_argv() -> Vec<String> {
    if let Some(v) = SYS_ARGV.lock().unwrap().clone() {
        return v;
    }
    std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect()
}
