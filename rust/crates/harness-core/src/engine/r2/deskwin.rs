// /llm_harness.swarm-readme-intro-desk-suites/rust/crates/harness-core/src/engine/r2/deskwin.rs
// harness.py 11758-12033: where the desk view stands across redraws, the shared desk preferences (guide, layout, zoom, window places), Windows Terminal text-size keys and console fonts, finding this tab's window, and remembering or restoring its place.

use super::deskfeed::*;
use super::deskproxy::*;
use super::desk::*;
use super::pyutil::*;
use super::stubs::*;
use crate::engine::common::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

#[cfg(windows)]
mod win {
    #[repr(C)]
    #[derive(Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }
    #[repr(C)]
    pub struct FontInfoEx {
        pub cb_size: u32,
        pub n_font: u32,
        pub x: i16,
        pub y: i16,
        pub family: u32,
        pub weight: u32,
        pub face: [u16; 32],
    }
    #[link(name = "user32")]
    extern "system" {
        pub fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
        pub fn IsWindowVisible(h: isize) -> i32;
        pub fn GetWindow(h: isize, cmd: u32) -> isize;
        pub fn GetWindowThreadProcessId(h: isize, pid: *mut u32) -> u32;
        pub fn GetWindowTextLengthW(h: isize) -> i32;
        pub fn GetWindowTextW(h: isize, buf: *mut u16, n: i32) -> i32;
        pub fn EnumWindows(cb: unsafe extern "system" fn(isize, isize) -> i32, lp: isize) -> i32;
        pub fn IsIconic(h: isize) -> i32;
        pub fn IsZoomed(h: isize) -> i32;
        pub fn GetWindowRect(h: isize, r: *mut Rect) -> i32;
        pub fn ShowWindow(h: isize, cmd: i32) -> i32;
        pub fn MonitorFromRect(r: *const Rect, flags: u32) -> isize;
        pub fn SetWindowPos(h: isize, after: isize, x: i32, y: i32, w: i32, hh: i32, flags: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetConsoleWindow() -> isize;
        pub fn GetStdHandle(n: u32) -> isize;
        pub fn GetCurrentConsoleFontEx(h: isize, max: i32, info: *mut FontInfoEx) -> i32;
        pub fn SetCurrentConsoleFontEx(h: isize, max: i32, info: *mut FontInfoEx) -> i32;
    }
}

/// What is at the top of the view, kept across redraws: (entry key, line in the entry, row within that line, the entry's time).
pub fn desk_anchor(rows: &[(String, usize, String)], top: i64, entries: &[DeskEntry]) -> Option<(String, usize, usize, f64)> {
    if rows.is_empty() {
        return None;
    }
    let top = top.clamp(0, rows.len() as i64 - 1) as usize;
    let (key, j) = (rows[top].0.clone(), rows[top].1);
    let mut first = top;
    while first > 0 && rows[first - 1].0 == key && rows[first - 1].1 == j {
        first -= 1;
    }
    let at = entries.iter().find(|e| e.key == key).map(|e| e.at).unwrap_or(0.0);
    Some((key, j, top - first, at))
}

/// The top row for an anchor: its line again; the entry's hidden-output line when the line was in an output now hidden; the first entry after it in time when its entry is not in this view.
pub fn desk_find(rows: &[(String, usize, String)], anchor: Option<&(String, usize, usize, f64)>, entries: &[DeskEntry]) -> usize {
    // Comment (decision): the owner wanted toggles not to move the view from where they are (2026-12-10), so the view keeps an entry and a line in it, never a row number
    let Some((key, j, k, at)) = anchor else { return 0 };
    if rows.is_empty() {
        return 0;
    }
    let (mut j, mut k) = (*j, *k);
    let mut firsts: BTreeMap<usize, usize> = BTreeMap::new();
    let mut counts: HashMap<usize, usize> = HashMap::new();
    for (n, r) in rows.iter().enumerate() {
        if &r.0 == key {
            firsts.entry(r.1).or_insert(n);
            *counts.entry(r.1).or_insert(0) += 1;
        }
    }
    if !firsts.is_empty() {
        if !firsts.contains_key(&j) {
            let last = *firsts.keys().max().unwrap();
            let cands: Vec<usize> = firsts.keys().copied().filter(|&l| l <= j && (l != last || firsts.len() == 1)).collect();
            j = cands.iter().max().copied().unwrap_or(*firsts.keys().min().unwrap());
            k = 0;
        }
        return firsts[&j] + k.min(counts[&j] - 1);
    }
    let ats: HashMap<&str, f64> = entries.iter().map(|e| (e.key.as_str(), e.at)).collect();
    for (n, r) in rows.iter().enumerate() {
        if ats.get(r.0.as_str()).copied().unwrap_or(0.0) >= *at {
            return n;
        }
    }
    rows.len() - 1
}

/// Shared desk UI preferences under the harness home (applies across all open desk tabs).
pub fn desk_prefs_path() -> String {
    join(&[&home_dir(), "desk_prefs.json"])
}

fn prefs() -> Value {
    let p = load_json(Path::new(&desk_prefs_path()), json!({}));
    if p.is_object() { p } else { json!({}) }
}

fn guide_of(p: &Value) -> bool {
    match p.get("guide") {
        None => true,
        Some(v) => truthy(v),
    }
}

/// Whether the desk's top keybinding guide is expanded (default True), cached by file mtime.
pub fn desk_guide_open(cache: Option<&mut DeskCache>) -> bool {
    let p = desk_prefs_path();
    let mt = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64());
    if let Some(c) = &cache {
        if c.prefs_mt == Some(mt) {
            return c.prefs_guide;
        }
    }
    let val = if mt.is_some() { guide_of(&prefs()) } else { true };
    if let Some(c) = cache {
        c.prefs_mt = Some(mt);
        c.prefs_guide = val;
    }
    val
}

/// Flip the shared desk guide preference on disk so every open desk tab collapses or expands together. -> new bool.
pub fn desk_guide_toggle() -> bool {
    let mut p = prefs();
    let g = !guide_of(&p);
    p["guide"] = json!(g);
    makedirs(&dirname(&desk_prefs_path()));
    let _ = save_json(Path::new(&desk_prefs_path()), &p);
    g
}

/// Merge values (an object) into the shared desk preferences (desk_prefs.json). -> the preferences after.
pub fn desk_pref_set(kw: &Value) -> Value {
    let mut p = prefs();
    if let Some(m) = kw.as_object() {
        for (k, v) in m {
            p[k.as_str()] = v.clone();
        }
    }
    makedirs(&dirname(&desk_prefs_path()));
    let _ = save_json(Path::new(&desk_prefs_path()), &p);
    p
}

/// The Windows Terminal window name (wt -w) that holds a project's desk tabs.
pub fn desk_window_group(ws: &str) -> String {
    let a = abspath(ws);
    let a = if cfg!(windows) { a.to_lowercase().replace('/', "\\") } else { a };
    format!("llm-desk-{}", &sha1_hex(a.as_bytes())[..8])
}

/// How a new desk tab joins its project's window when another desk tab is open there: 'tabs' (the default) or 'split'.
pub fn desk_join_mode() -> String {
    if vget(&prefs(), "layout").as_str() == Some("split") { "split".into() } else { "tabs".into() }
}

/// The remembered place and size for one desk window: its own entry under 'windows', else the last one saved for any window.
pub fn desk_window_prefs(prefs: &Value, group: Option<&str>) -> Value {
    let own = group.filter(|g| !g.is_empty()).map(|g| vget(vget(prefs, "windows"), g).clone()).unwrap_or(Value::Null);
    if truthy(&own) { own } else { prefs.clone() }
}

/// The Windows Terminal zoom count to replay in one chat's desk tab: its own, else the last one set in any tab.
pub fn desk_tab_zoom(prefs: &Value, session: &str) -> i64 {
    let by = vget(prefs, "zoom_by");
    let v = match by.get(session) {
        Some(v) => v.clone(),
        None => vget(prefs, "zoom").clone(),
    };
    if truthy(&v) { py_int(&v) } else { 0 }
}

/// Remember a text size change made with + - 0 in a desk tab: in Windows Terminal the net zoom count, per chat's tab and as the default for new ones; in a console window the font height. -> the preferences after.
pub fn desk_zoom_note(key: &str, wt: bool, font_y: Option<i64>, session: Option<&str>) -> Value {
    // Comment (constraint): Windows Terminal's font zoom acts on the focused pane only (ChatGPT, 2026-12-14, from its AppActionHandlers.cpp), so with desk tabs as panes each tab keeps its own count
    if wt {
        let p = prefs();
        let session = session.filter(|s| !s.is_empty());
        let z = match session {
            Some(s) => desk_tab_zoom(&p, s),
            None => if truthy(vget(&p, "zoom")) { py_int(vget(&p, "zoom")) } else { 0 },
        };
        let nz = if key == "0" { 0 } else { (z + if key == "+" { 1 } else { -1 }).clamp(-20, 20) };
        let mut by = vget(&p, "zoom_by").clone();
        if !by.is_object() {
            by = json!({});
        }
        if let Some(s) = session {
            by[s] = json!(nz);
        }
        return desk_pref_set(&json!({"zoom": nz, "zoom_by": by}));
    }
    desk_pref_set(&json!({"font_y": font_y}))
}

/// Windows Terminal's own text size keys for the window in front: Ctrl+= steps times (steps > 0), Ctrl+- (steps < 0) or Ctrl+0 once (0).
pub fn desk_send_zoom(steps: i64) {
    #[cfg(windows)]
    unsafe {
        let vk: u8 = if steps == 0 { 0x30 } else if steps > 0 { 0xBB } else { 0xBD };
        win::keybd_event(0x11, 0, 0, 0);
        for _ in 0..steps.abs().max(1) {
            win::keybd_event(vk, 0, 0, 0);
            win::keybd_event(vk, 0, 2, 0);
        }
        win::keybd_event(0x11, 0, 2, 0);
    }
    #[cfg(not(windows))]
    let _ = steps;
}

/// A standalone console window's font height (not Windows Terminal's); with new_y, set it. -> the height before, or None when it cannot be read or set.
pub fn desk_console_font(new_y: Option<i64>) -> Option<i64> {
    #[cfg(windows)]
    unsafe {
        let h = win::GetStdHandle((-11i32) as u32);
        let mut info = win::FontInfoEx { cb_size: std::mem::size_of::<win::FontInfoEx>() as u32, n_font: 0, x: 0, y: 0, family: 0, weight: 0, face: [0; 32] };
        if win::GetCurrentConsoleFontEx(h, 0, &mut info) == 0 {
            return None;
        }
        let cur = if info.y != 0 { info.y as i64 } else { 16 };
        if let Some(y) = new_y.filter(|y| *y != 0) {
            info.x = 0;
            info.y = y as i16;
            if win::SetCurrentConsoleFontEx(h, 0, &mut info) == 0 {
                return None;
            }
        }
        return Some(cur);
    }
    #[cfg(not(windows))]
    {
        let _ = new_y;
        None
    }
}

/// Whether a window title names this chat as a whole name ('msg-visibility' or 'chat msg-visibility'), not as part of a longer one such as 'msg-visibility-2'.
// Comment (workaround): Python's (?<![\w-]) and (?![\w-]) lookarounds are checked by hand, since Rust's regex has none
pub fn desk_title_names(title: &str, session: &str) -> bool {
    if session.is_empty() {
        return false;
    }
    let edge = |c: Option<char>| c.map(|c| c.is_alphanumeric() || c == '_' || c == '-').unwrap_or(false);
    let mut from = 0;
    while let Some(off) = title[from..].find(session) {
        let at = from + off;
        if !edge(title[..at].chars().next_back()) && !edge(title[at + session.len()..].chars().next()) {
            return true;
        }
        from = at + title[at..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
    }
    false
}

#[cfg(windows)]
struct FindState {
    session: String,
    ancs: std::collections::HashSet<u32>,
    exact: Vec<isize>,
    same_pid: Vec<isize>,
    title_only: Vec<isize>,
}

#[cfg(windows)]
unsafe extern "system" fn find_enum(h: isize, lp: isize) -> i32 {
    let st = &mut *(lp as *mut FindState);
    if win::IsWindowVisible(h) == 0 || win::GetWindow(h, 4) != 0 {
        return 1;
    }
    let mut pid: u32 = 0;
    win::GetWindowThreadProcessId(h, &mut pid);
    let n = win::GetWindowTextLengthW(h);
    let mut title = String::new();
    if n > 0 {
        let mut buf = vec![0u16; n as usize + 1];
        let got = win::GetWindowTextW(h, buf.as_mut_ptr(), n + 1);
        title = String::from_utf16_lossy(&buf[..got.max(0) as usize]);
    }
    // Comment (decision): a plain substring test let chat msg-visibility take the window of chat msg-visibility-2, and with split panes the zoom keys go to whatever window that finds (2026-12-14)
    let matched = desk_title_names(&title, &st.session);
    if st.ancs.contains(&pid) {
        if matched { st.exact.push(h) } else { st.same_pid.push(h) }
    } else if matched {
        st.title_only.push(h);
    }
    1
}

#[cfg(test)]
pub static TEST_FIND_WIN: std::sync::Mutex<Option<(i64, bool)>> = std::sync::Mutex::new(None);
#[cfg(test)]
pub static TEST_WIN_RECT: std::sync::Mutex<Option<Option<Value>>> = std::sync::Mutex::new(None);

/// The window this desk tab shows in: with Windows Terminal the visible window whose title names the session, else this console's own window. -> (hwnd, titled); (0, false) off Windows.
pub fn desk_find_window(session: &str) -> (i64, bool) {
    #[cfg(test)]
    if let Some(found) = *TEST_FIND_WIN.lock().unwrap_or_else(|e| e.into_inner()) {
        return found;
    }
    #[cfg(windows)]
    unsafe {
        if std::env::var("WT_SESSION").map(|v| v.is_empty()).unwrap_or(true) {
            let h = win::GetConsoleWindow();
            return if h != 0 { (h as i64, true) } else { (0, false) };
        }
        // Comment (decision): all Windows Terminal windows share one WindowsTerminal.exe PID (2026-12-11); prefer the visible WT window whose title matches this session so we surface the right desk window instead of an unrelated PowerShell window
        let mut st = FindState { session: session.to_string(), ancs: ancestors(std::process::id(), &process_parents()), exact: vec![], same_pid: vec![], title_only: vec![] };
        win::EnumWindows(find_enum, &mut st as *mut FindState as isize);
        if let Some(h) = st.exact.first().or(st.title_only.first()) {
            return (*h as i64, true);
        }
        if let Some(h) = st.same_pid.first() {
            return (*h as i64, false);
        }
        let h = win::GetConsoleWindow();
        return if h != 0 { (h as i64, false) } else { (0, false) };
    }
    #[cfg(not(windows))]
    {
        let _ = session;
        (0, false)
    }
}

/// -> {"max": true} for a maximised window, {"max": false, "rect": [x, y, w, h]} for a normal one, or None when it is minimised or cannot be read.
pub fn desk_window_rect(hwnd: i64) -> Option<Value> {
    #[cfg(test)]
    if let Some(rect) = TEST_WIN_RECT.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return rect;
    }
    #[cfg(windows)]
    unsafe {
        let h = hwnd as isize;
        if win::IsIconic(h) != 0 {
            return None;
        }
        if win::IsZoomed(h) != 0 {
            return Some(json!({"max": true}));
        }
        let mut r = win::Rect::default();
        if win::GetWindowRect(h, &mut r) == 0 || r.right - r.left < 100 || r.bottom - r.top < 60 {
            return None;
        }
        return Some(json!({"max": false, "rect": [r.left, r.top, r.right - r.left, r.bottom - r.top]}));
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        None
    }
}

/// Put a desk window where the remembered preference says: maximised, or at the saved place and size when that still lies on a screen.
pub fn desk_window_restore(hwnd: i64, prefs: &Value) {
    #[cfg(windows)]
    unsafe {
        let h = hwnd as isize;
        if truthy(vget(prefs, "max")) {
            win::ShowWindow(h, 3);
            return;
        }
        let Some(r) = vget(prefs, "rect").as_array().filter(|r| r.len() == 4) else { return };
        let v: Vec<i32> = r.iter().map(|x| py_int(x) as i32).collect();
        let (x, y, w, hh) = (v[0], v[1], v[2], v[3]);
        let rect = win::Rect { left: x, top: y, right: x + w, bottom: y + hh };
        if win::MonitorFromRect(&rect, 0) == 0 {
            return;
        }
        if win::IsZoomed(h) != 0 {
            win::ShowWindow(h, 9);
        }
        win::SetWindowPos(h, 0, x, y, w, hh, 0x0004 | 0x0010);
    }
    #[cfg(not(windows))]
    let _ = (hwnd, prefs);
}

/// Whether another chat's desk tab of this project is open, so this tab shares its window and must not move or resize it.
pub fn desk_other_tab_alive(session: &str) -> bool {
    let d = desk_dir();
    let Ok(rd) = std::fs::read_dir(&d) else { return false };
    let tab = desk_tab_path(session);
    let mine = basename(&tab).to_string();
    rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).any(|n| {
        n.starts_with("_tab_") && n.ends_with(".json") && n != mine && {
            let r = load_json(Path::new(&join(&[&d, &n])), json!({}));
            desk_tab_alive(if truthy(&r) { &r } else { &Value::Null })
        }
    })
}

/// Save where this desk tab's window is and how big, or that it is maximised, under that window's name (group) and as the default for new windows, when that changed. -> True when saved.
pub fn desk_window_remember(session: &str, group: Option<&str>) -> bool {
    // Comment (decision): the owner wants the memory to follow what is on screen, one entry per desk window rather than one for all (2026-12-14)
    let (hwnd, titled) = desk_find_window(session);
    if hwnd == 0 || !titled {
        return false;
    }
    let Some(geo) = desk_window_rect(hwnd) else { return false };
    let p = prefs();
    let mut wins = vget(&p, "windows").clone();
    if !wins.is_object() {
        wins = json!({});
    }
    let group = group.filter(|g| !g.is_empty());
    let cur = match group {
        Some(g) => vget(&wins, g).clone(),
        None => p.clone(),
    };
    let geo_m = geo.as_object().cloned().unwrap_or_default();
    if geo_m.iter().all(|(k, v)| cur.get(k) == Some(v)) {
        return false;
    }
    let mut kw = geo.clone();
    if let Some(g) = group {
        let mut own = vget(&wins, g).clone();
        if !own.is_object() {
            own = json!({});
        }
        for (k, v) in &geo_m {
            own[k.as_str()] = v.clone();
        }
        wins[g] = own;
        kw["windows"] = wins;
    }
    desk_pref_set(&kw);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, at: f64) -> DeskEntry {
        DeskEntry { key: key.into(), kind: "run", cat: "read".into(), at, title: String::new(), body: vec![], out: vec![], waiting: false, running: false, item: None }
    }

    #[test]
    fn anchor_find_and_names() {
        let rows: Vec<(String, usize, String)> = vec![("a".into(), 0, "t".into()), ("a".into(), 1, "x".into()), ("a".into(), 1, "y".into()), ("b".into(), 0, "t".into())];
        let es = vec![entry("a", 1.0), entry("b", 2.0)];
        let an = desk_anchor(&rows, 2, &es).unwrap();
        assert_eq!(an, ("a".to_string(), 1, 1, 1.0));
        assert_eq!(desk_find(&rows, Some(&an), &es), 2);
        assert_eq!(desk_find(&rows, Some(&("a".into(), 5, 0, 1.0)), &es), 0);
        assert_eq!(desk_find(&rows, Some(&("z".into(), 0, 0, 1.5)), &es), 3);
        assert!(desk_title_names("chat msg-visibility", "msg-visibility"));
        assert!(!desk_title_names("chat msg-visibility-2", "msg-visibility"));
        assert!(desk_title_names("x msg-visibility-2 | msg-visibility", "msg-visibility"));
        assert_eq!(desk_tab_zoom(&json!({"zoom": 3, "zoom_by": {"s": -2}}), "s"), -2);
        assert_eq!(desk_tab_zoom(&json!({"zoom": 3}), "t"), 3);
        assert_eq!(desk_window_prefs(&json!({"rect": 1, "windows": {"g": {"max": true}}}), Some("g")), json!({"max": true}));
        assert_eq!(desk_window_group("/x").len(), "llm-desk-".len() + 8);
        assert_eq!(desk_find_window("s"), (0, false));
    }
}
