// /llm_harness/rust/crates/harness-core/src/engine/r1/pyos.rs
//! The os.path pieces r1 needs (posixpath on Linux and macOS, ntpath on Windows), kept to the behaviour harness.py relies on.
//! Comment (decision): engine::common has no os.path layer; these stay r1's own (pub(crate)) until the leader moves them there.

use std::path::Path;

#[cfg(windows)]
pub const SEP: char = '\\';
#[cfg(not(windows))]
pub const SEP: char = '/';

pub fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// The drive part of a Windows path ("C:", or "\\server\share" of a network path), "" elsewhere.
fn drive(p: &str) -> (&str, &str) {
    drive_in(p, cfg!(windows))
}

// Comment (decision): 2026-12-24: only "C:" counted as a drive, so a network path lost one of its two leading backslashes in os_path_normpath; Antigravity's sandbox runs a chat on a mapped SSHFS drive under its network path, and its first script was refused for a folder that does not exist
fn drive_in(p: &str, win: bool) -> (&str, &str) {
    let b = p.as_bytes();
    let sep = |i: usize| b.get(i).is_some_and(|c| matches!(c, b'/' | b'\\'));
    let mut n = 0;
    if win && b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        n = 2;
    } else if win && sep(0) && sep(1) && b.len() > 2 && !sep(2) {
        let next = |from: usize| (from..b.len()).find(|i| sep(*i)).unwrap_or(b.len());
        let server = next(2);
        n = if server < b.len() { next(server + 1) } else { server };
    }
    (&p[..n], &p[n..])
}

pub fn os_path_isabs(p: &str) -> bool {
    let (d, rest) = drive(p);
    rest.starts_with(is_sep) || d.starts_with(is_sep)
}

/// os.path.join
// Comment (constraint): ntpath.join keeps the drive of an earlier part when a later one is rooted without a drive; harness.py only joins relative parts, so a rooted part simply restarts the path here
pub fn os_path_join(parts: &[&str]) -> String {
    let mut out = String::new();
    for (i, p) in parts.iter().enumerate() {
        if i == 0 || os_path_isabs(p) || !drive(p).0.is_empty() {
            out = p.to_string();
        } else if out.is_empty() || out.ends_with(is_sep) || out.ends_with(':') {
            out.push_str(p);
        } else {
            out.push(SEP);
            out.push_str(p);
        }
    }
    out
}

/// os.path.split
pub fn os_path_split(p: &str) -> (String, String) {
    let (d, rest) = drive(p);
    let i = rest.rfind(is_sep).map(|i| i + 1).unwrap_or(0);
    let (head, tail) = (&rest[..i], &rest[i..]);
    let trimmed = head.trim_end_matches(is_sep);
    let head = if trimmed.is_empty() { head } else { trimmed };
    (format!("{}{}", d, head), tail.to_string())
}

pub fn os_path_dirname(p: &str) -> String {
    os_path_split(p).0
}

pub fn os_path_basename(p: &str) -> String {
    os_path_split(p).1
}

/// os.path.splitext: (root, ext), where a basename's leading dots never start the extension.
pub fn os_path_splitext(p: &str) -> (String, String) {
    let base_start = p.rfind(is_sep).map(|i| i + 1).unwrap_or(0);
    if let Some(dot) = p.rfind('.') {
        if dot > base_start && p[base_start..dot].chars().any(|c| c != '.') {
            return (p[..dot].to_string(), p[dot..].to_string());
        }
    }
    (p.to_string(), String::new())
}

/// os.path.normpath
pub fn os_path_normpath(p: &str) -> String {
    normpath_in(p, cfg!(windows))
}

fn normpath_in(p: &str, win: bool) -> String {
    if p.is_empty() {
        return ".".into();
    }
    let sep_char = if win { '\\' } else { '/' };
    let is_sep = |c: char| c == '/' || (win && c == '\\');
    let (d, rest) = drive_in(p, win);
    let d = if win { d.replace('/', "\\") } else { d.to_string() };
    let lead = rest.chars().take_while(|c| is_sep(*c)).count();
    let root = if win {
        if lead > 0 { "\\".to_string() } else { String::new() }
    } else if lead == 2 {
        "//".to_string()
    } else if lead > 0 {
        "/".to_string()
    } else {
        String::new()
    };
    let mut comps: Vec<&str> = Vec::new();
    for c in rest.split(is_sep) {
        if c.is_empty() || c == "." {
            continue;
        }
        if c == ".." {
            if comps.last().map_or(false, |l| *l != "..") {
                comps.pop();
                continue;
            }
            if !root.is_empty() {
                continue;
            }
        }
        comps.push(c);
    }
    let body = comps.join(&sep_char.to_string());
    let out = format!("{}{}{}", d, root, body);
    if out.is_empty() { ".".into() } else { out }
}

#[cfg(test)]
mod network_path_tests {
    use super::{drive_in, normpath_in};

    #[test]
    fn a_network_path_keeps_its_server_and_share() {
        for (given, want) in [
            (r"\\sshfs.k\me@192.168.1.30\proj", r"\\sshfs.k\me@192.168.1.30\proj"),
            (r"//sshfs.k/me@192.168.1.30/proj/./a/../b", r"\\sshfs.k\me@192.168.1.30\proj\b"),
            (r"\\srv\share\..\..\x", r"\\srv\share\x"),
            (r"\\srv\share", r"\\srv\share"),
            (r"C:\a\..\b", r"C:\b"),
            (r"y:/proj/", r"y:\proj"),
            (r"\a\\b", r"\a\b"),
            (r"a/b", r"a\b"),
        ] {
            assert_eq!(normpath_in(given, true), want, "{given}");
        }
        assert_eq!(normpath_in("//a/b/../c", false), "//a/c", "Linux paths stay as they were");
        assert_eq!(drive_in(r"\\srv\share\x", true), (r"\\srv\share", r"\x"));
        assert_eq!(drive_in(r"\\srv\share\x", false).0, "");
    }
}

pub fn getcwd() -> String {
    std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| ".".into())
}

pub fn os_path_abspath(p: &str) -> String {
    if os_path_isabs(p) {
        os_path_normpath(p)
    } else {
        os_path_normpath(&os_path_join(&[&getcwd(), p]))
    }
}

fn canon(p: &str) -> Option<String> {
    let c = std::fs::canonicalize(p).ok()?.to_string_lossy().into_owned();
    // Comment (workaround): Windows canonicalize returns a verbatim path (\\?\C:\...), which os.path.realpath does not
    if let Some(r) = c.strip_prefix(r"\\?\UNC\") {
        return Some(format!(r"\\{}", r));
    }
    Some(c.strip_prefix(r"\\?\").map(String::from).unwrap_or(c))
}

/// os.path.realpath: symlinks resolved for the part of the path that exists, the rest appended as written.
pub fn os_path_realpath(p: &str) -> String {
    let abs = os_path_abspath(p);
    let mut head = abs.clone();
    let mut tail: Vec<String> = Vec::new();
    loop {
        if let Some(c) = canon(&head) {
            let mut parts: Vec<&str> = vec![&c];
            for t in tail.iter().rev() {
                parts.push(t);
            }
            return os_path_normpath(&os_path_join(&parts));
        }
        let (h, t) = os_path_split(&head);
        if h == head || t.is_empty() {
            return abs;
        }
        tail.push(t);
        head = h;
    }
}

fn comps_of(p: &str) -> (String, Vec<String>) {
    let (d, rest) = drive(p);
    (d.to_string(), rest.split(is_sep).filter(|c| !c.is_empty()).map(String::from).collect())
}

/// os.path.commonpath((root, full)) == root for two absolute, normalized paths; None where Python raises ValueError (different drives).
pub fn commonpath_is_root(root: &str, full: &str) -> Option<bool> {
    let (d1, a) = comps_of(root);
    let (d2, b) = comps_of(full);
    let n = super::super::common::normcase;
    if n(&d1) != n(&d2) {
        return None;
    }
    Some(a.len() <= b.len() && a.iter().zip(b.iter()).all(|(x, y)| n(x) == n(y)))
}

/// os.path.relpath(path, start)
pub fn os_path_relpath(path: &str, start: &str) -> String {
    let n = super::super::common::normcase;
    let (_, a) = comps_of(&os_path_abspath(start));
    let (_, b) = comps_of(&os_path_abspath(path));
    let mut i = 0;
    while i < a.len() && i < b.len() && n(&a[i]) == n(&b[i]) {
        i += 1;
    }
    let mut parts: Vec<String> = vec!["..".into(); a.len() - i];
    parts.extend(b[i..].iter().cloned());
    if parts.is_empty() { ".".into() } else { parts.join(&SEP.to_string()) }
}

pub fn os_path_isfile(p: &str) -> bool {
    Path::new(p).is_file()
}

pub fn os_path_getsize(p: &str) -> std::io::Result<u64> {
    std::fs::metadata(p).map(|m| m.len())
}

/// os.makedirs(p, exist_ok=True); like Python it fails on "".
pub fn makedirs(p: &str) -> std::io::Result<()> {
    crate::storage::make_dirs(p)
}

/// What a file opened in Python's text mode without newline= writes for this text: os.linesep for each "\n".
pub fn py_text_nl(s: &str) -> String {
    if cfg!(windows) { s.replace('\n', "\r\n") } else { s.to_string() }
}

/// str.splitlines()
pub fn py_splitlines(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                if it.peek() == Some(&'\n') {
                    it.next();
                }
                out.push(std::mem::take(&mut cur));
            }
            '\n' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_path_pieces() {
        assert_eq!(os_path_splitext("a/b.c.TXT"), ("a/b.c".into(), ".TXT".into()));
        assert_eq!(os_path_splitext(".bashrc"), (".bashrc".into(), String::new()));
        assert_eq!(os_path_splitext("a/..x"), ("a/..x".into(), String::new()));
        assert_eq!(os_path_dirname("x"), "");
        assert_eq!(os_path_basename("a/b/c.rs"), "c.rs");
        assert_eq!(os_path_normpath("a/./b/../c/"), format!("a{}c", SEP));
        assert_eq!(py_splitlines("a\r\nb\rc\n\nd\n"), vec!["a", "b", "c", "", "d"]);
        let cwd = getcwd();
        assert_eq!(os_path_relpath(&os_path_join(&[&cwd, "x", "y"]), &cwd), format!("x{}y", SEP));
        assert_eq!(commonpath_is_root(&cwd, &os_path_join(&[&cwd, "x"])), Some(true));
    }
}
