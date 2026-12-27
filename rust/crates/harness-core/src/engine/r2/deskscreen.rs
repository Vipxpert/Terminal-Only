// /llm_harness/rust/crates/harness-core/src/engine/r2/deskscreen.rs
// harness.py 12266-12470: the desk tab's screen: the chat's state chip, the pinned header, one frame of the view with its bar, an entry as plain text, keys that move the view, decoding and assembling console keys, and the key log.

use super::deskact::*;
use super::deskalert::*;
use super::deskfeed::*;
use super::deskguard::*;
use super::deskreview::*;
use super::deskwin::*;
use super::desk::*;
use super::pyutil::*;
use super::sessions::*;
use super::stubs::*;
use crate::engine::common::*;
use regex::Regex;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::Path;
use std::sync::LazyLock;

static ANSI_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());

fn spin() -> char {
    ['|', '/', '-', '\\'][((now() * 2.5) as i64 % 4) as usize]
}

fn mmss(s: i64) -> String {
    if s >= 60 { format!("{}m {:02}s", s / 60, s % 60) } else { format!("{s}s") }
}

/// The desk header's sign of the chat's state: a turning mark while it works, a plain done mark once its turn ended and it waits for the user.
pub fn desk_chat_chip(session: &str) -> String {
    // Comment (decision): the owner could not tell from the tab whether the chat was still thinking or had finished (2026-12-12); the swarm watcher's live status line already did this for workers, so the desk shows the same for its chat
    let Some((word, secs)) = desk_chat_state(session) else { return String::new() };
    let ago = mmss(secs as i64);
    if word == "working" {
        return format!("  {}", paint(&format!(" {} CHAT WORKING {} ", spin(), ago), "1;7;32"));
    }
    if word == "done" {
        return format!("  {}", paint(&format!(" CHAT DONE: your turn ({ago} ago) "), "1;7;37"));
    }
    // Comment (decision): the owner wanted the same working sign for every host, not only Claude Code (2026-12-14); a host with no end-of-turn hook counts as working while its session ran a script within DESK_TURN_QUIET_S, since a chat between scripts is thinking, and as quiet after that
    let la = vget(vget(&load_json(Path::new(&sessions_path()), json!({})), session), "last_active").clone();
    let quiet = now() - if truthy(&la) { py_float(&la) } else { 0.0 };
    if quiet < DESK_TURN_QUIET_S {
        return format!("  {}", paint(&format!(" {} CHAT WORKING {} ", spin(), ago), "1;7;32"));
    }
    format!("  {}", paint(&format!(" chat quiet {} (its host sends no end-of-turn sign) ", mmss(quiet as i64)), "2"))
}

fn st_on(st: &Value, k: &str) -> bool {
    match st.get(k) {
        None => true,
        Some(v) => truthy(v),
    }
}

/// The guide pinned at the top left of the desk tab: the views, the output switch, the collapsible keybinding guide (default open), and the keys.
pub fn desk_header(session: &str, st: &Value, width: usize) -> Vec<String> {
    let view = vtext(vget(st, "view"));
    let tab = |k: &str, name: &str, v: &str| paint(&format!(" {k} {name} "), if view == v { "1;7;36" } else { "36" });
    let (guide_on, focus_on, outputs, follow) = (st_on(st, "guide"), st_on(st, "focus"), truthy(vget(st, "outputs")), truthy(vget(st, "follow")));
    // Comment (invariant): a read-only window (st.watch) names only the keys it takes: nothing to answer, tell or arrange
    let watch = Some(vget(st, "watch")).filter(|w| truthy(w));
    let desk_only = |text: String| if watch.is_some() { String::new() } else { text };
    let mut l1 = format!(
        "{} {}{}{}{}  {}{}  {}",
        match watch {
            Some(w) => paint(&vtext(vget(w, "head")), "1;7"),
            None => format!("{}{}", paint(&format!(" DESK  chat {session} "), "1;7"), desk_chat_chip(session)),
        },
        tab("1", "changes", "change"),
        tab("2", "thinking", "read"),
        tab("3", "both", "both"),
        desk_only(tab("4", "waits for you", "wait")),
        paint(&format!(" o outputs {} ", if outputs { "on" } else { "off" }), if outputs { "1;7;35" } else { "35" }),
        desk_only(format!("  {}", paint(&format!(" f pop {} ", if focus_on { "on" } else { "off" }), if focus_on { "1;7;32" } else { "32" }))),
        paint(&format!(" h guide {} ", if guide_on { "on" } else { "off" }), if guide_on { "1;7;34" } else { "34" }),
    );
    if !guide_on {
        if !follow {
            l1.push_str(&paint("  [scrolled]", "33"));
        }
        return ansi_wrap(&l1, width);
    }
    let l2 = format!(
        "{}{}",
        paint(&format!(
            "  {}v select+scroll | b mouse-scrollback | c copy | {}+/-/0 text | {}h hide guide | Up/Down PgUp/PgDn Home/End scroll | q close{}",
            watch.map(|w| format!("{} | ", vtext(vget(w, "aim")))).unwrap_or("t tell the chat | ".into()),
            desk_only("y/n answer | s next prompt | g show it in full | ".into()),
            desk_only("l new desks as panes or tabs | ".into()),
            if truthy(vget(st, "pyg")) { "" } else { " | i installs Pygments" }
        ), "2"),
        if follow { String::new() } else { paint("  [scrolled]", "33") }
    );
    let mut out = ansi_wrap(&l1, width);
    out.extend(ansi_wrap(&l2, width));
    out
}

/// The bottom bar cut into rows between words, each row in the bar's own colour; a word wider than a row is cut as any line is.
pub fn bar_wrap(bar: &str, width: usize) -> Vec<String> {
    let style = ANSI_RE.find(bar).filter(|m| m.start() == 0).map_or("", |m| m.as_str());
    let plain = ANSI_RE.replace_all(bar, "");
    let (mut rows, mut cur): (Vec<String>, Option<String>) = (vec![], None);
    for w in plain.split(' ') {
        cur = Some(match cur {
            None => w.to_string(),
            Some(c) if c.trim().is_empty() || w.is_empty() && c.chars().count() < width || c.chars().count() + 1 + w.chars().count() <= width => format!("{c} {w}"),
            Some(c) => {
                rows.push(c);
                format!(" {w}")
            }
        });
    }
    rows.extend(cur.filter(|c| rows.is_empty() || !c.trim().is_empty()));
    rows.iter().flat_map(|r| ansi_wrap(&format!("{style}{r}\x1b[0m"), width)).collect()
}

pub type Anchor = (String, usize, usize, f64);
pub type Rows = Vec<(String, usize, String)>;

/// st["anchor"] (a JSON [key, line, row, at]) as an Anchor.
pub fn anchor_of(v: &Value) -> Option<Anchor> {
    let a = v.as_array().filter(|a| a.len() == 4)?;
    Some((py_str(&a[0]), py_int(&a[1]) as usize, py_int(&a[2]) as usize, py_float(&a[3])))
}

fn anchor_value(a: &Option<Anchor>) -> Value {
    match a {
        Some((k, j, r, at)) => json!([k, j, r, at]),
        None => Value::Null,
    }
}

/// One screen of the desk tab: what Python's desk_frame returns as a dict.
#[derive(Clone, Debug)]
pub struct DeskFrame {
    pub text: String,
    pub rows: Rows,
    pub top: usize,
    pub height: usize,
    pub maxtop: usize,
    pub shown: Vec<DeskEntry>,
    pub waiting: Vec<DeskEntry>,
    pub body: Vec<String>,
    pub header: Vec<String>,
    pub bar: String,
    /// The rows under the body: the pinned prompt when it is out of view, then the bar.
    pub foot: Vec<String>,
    pub ends: HashMap<String, usize>,
    pub win: HashSet<String>,
    pub target: Option<DeskEntry>,
}

/// One screen of the desk tab for state st: the pinned guide, the rows of the view from the anchored line (or the bottom when following), and the bar saying what waits for the user.
// Comment (workaround): Python keeps the laid-out rows in st["_lay"]; a JSON state cannot hold them cheaply, so the caller keeps them in lay
pub fn desk_frame(st: &Value, lay: &mut Option<(u64, Rows)>, session: &str, entries: &[DeskEntry], cols: Option<usize>, lines: Option<usize>) -> DeskFrame {
    let envn = |k: &str, d: usize| std::env::var(k).ok().and_then(|v| v.parse::<usize>().ok()).filter(|v| *v > 0).unwrap_or(d);
    let (cols, lines) = match cols {
        Some(c) => (c, lines.unwrap_or(30)),
        None => (envn("COLUMNS", 100), envn("LINES", 30)),
    };
    let width = cols.saturating_sub(1).max(20);
    let view = vtext(vget(st, "view"));
    let (outputs, follow) = (truthy(vget(st, "outputs")), truthy(vget(st, "follow")));
    let shown: Vec<DeskEntry> = entries.iter().filter(|e| desk_in_view(e, &view)).cloned().collect();
    // Comment (decision): scrolling lagged in the owner's tab (2026-12-10): every key wrapped every line of every entry again; the rows are kept until the entries, the output toggle or the width change
    let mut hs = std::collections::hash_map::DefaultHasher::new();
    (outputs, width).hash(&mut hs);
    for e in &shown {
        (&e.key, &e.title, &e.body, &e.out).hash(&mut hs);
    }
    let sig = hs.finish();
    let rows: Rows = match lay {
        Some((s, r)) if *s == sig => r.clone(),
        _ => {
            let r = desk_layout(&shown, outputs, width);
            *lay = Some((sig, r.clone()));
            r
        }
    };
    let header = desk_header(session, st, width);
    let waiting: Vec<DeskEntry> = entries.iter().filter(|e| e.waiting).cloned().collect();
    let anchor = anchor_of(vget(st, "anchor"));
    let place = |height: usize| -> (usize, usize) {
        let maxtop = rows.len().saturating_sub(height);
        // Comment (decision): allowing top > maxtop pushed all scrolling history off-screen into blank rows whenever a short waiting script arrived at the bottom (2026-12-11); clamp to maxtop so history stays visible above it while still scrolling up to the start of a tall script
        let top = if follow { maxtop } else { desk_find(&rows, anchor.as_ref(), &shown).min(maxtop) };
        (maxtop, top)
    };
    let mut height = lines.saturating_sub(header.len() + 1).max(3);
    let (mut maxtop, mut top) = place(height);
    let sel: Option<(i64, i64)> = vget(st, "sel").as_array().filter(|a| a.len() >= 2).map(|a| {
        let v: Vec<i64> = a.iter().map(py_int).collect();
        (*v.iter().min().unwrap(), *v.iter().max().unwrap())
    });
    let (lo, hi) = if let (Some(s), false) = (sel, rows.is_empty()) { s } else { (-1, -1) };
    let render = |t: usize, h: usize| -> Vec<String> {
        if rows.is_empty() {
            let mut b = vec![String::new(); h];
            b[0] = paint(if truthy(vget(st, "watch")) { "  nothing here yet: each script a worker sends shows here as it comes" } else { "  nothing here yet: scripts the chat sends for your answer, and the runs it makes itself, show here as they come" }, "2");
            return b;
        }
        (0..h).map(|i| {
            let n = t + i;
            if n < rows.len() && lo <= n as i64 && n as i64 <= hi {
                format!("\x1b[7m{}\x1b[0m", ANSI_RE.replace_all(&rows[n].2, ""))
            } else if n < rows.len() {
                rows[n].2.clone()
            } else {
                String::new()
            }
        }).collect()
    };
    let mut body = render(top, height);
    let vis = |top: usize, height: usize| -> HashSet<String> { rows[top.min(rows.len())..(top + height).min(rows.len())].iter().map(|r| r.0.clone()).collect() };
    let mut win = vis(top, height);
    let mut ends = HashMap::new();
    for (n, r) in rows.iter().enumerate() {
        ends.insert(r.0.clone(), n);
    }
    // Comment (invariant): y and n act on the anchored waiting script when its first line is on screen, else the one owning the top row, else one whose first line is on screen, never one seen only by its tail; the bar names it
    let heads: HashSet<String> = rows[top.min(rows.len())..(top + height).min(rows.len())].iter().filter(|r| r.1 == 0).map(|r| r.0.clone()).collect();
    let waits: HashMap<&str, &DeskEntry> = shown.iter().filter(|e| e.waiting).map(|e| (e.key.as_str(), e)).collect();
    let anc_key = if follow { None } else { anchor.as_ref().map(|a| a.0.clone()) };
    // Comment (decision): owner 2026-12-23: the prompt stays at the bottom while the content above it scrolls, and s goes to the next one; so a pinned prompt is the answer's target wherever the view is, and what the view does not show of it is shown above the bar
    let pinned: Option<DeskEntry> = waiting.iter().find(|e| vget(st, "pin").as_str() == Some(e.key.as_str())).cloned();
    let mut panel: Vec<String> = Vec::new();
    if let Some(p) = pinned.as_ref().filter(|p| !heads.contains(&p.key) && rows.get(top).map_or(true, |r| r.0 != p.key)) {
        let cap = (lines / 3).clamp(2, 10);
        let all: Vec<String> = std::iter::once(&p.title).chain(p.body.iter()).flat_map(|l| ansi_wrap(l, width)).collect();
        panel.push(paint(&"\u{2500}".repeat(width), "2"));
        panel.extend(all.iter().take(cap).cloned());
        if all.len() > cap {
            panel.push(paint(&format!("  ... {} more line(s); g shows it in full", all.len() - cap), "2"));
        }
    }
    let mut target: Option<DeskEntry> = pinned.or_else(|| anc_key.filter(|k| heads.contains(k)).and_then(|k| waits.get(k.as_str()).map(|e| (*e).clone())));
    if target.is_none() && !rows.is_empty() {
        target = waits.get(rows[top].0.as_str()).map(|e| (*e).clone());
    }
    if target.is_none() {
        target = shown.iter().find(|e| e.waiting && heads.contains(&e.key)).cloned();
    }
    let running = entries.iter().find(|e| e.running);
    let item_of = |e: &DeskEntry| e.item.clone().unwrap_or(Value::Null);
    // Comment (decision): owner 2026-12-23: a run no longer blocks what does not touch the same, so the bar asks for the answer first and only counts the runs; the note says why a key was not taken, which nothing showed while something waited or ran
    let also = match entries.iter().filter(|e| e.running).count() { 0 => String::new(), n => format!(" | {n} running") };
    let said = if truthy(vget(st, "note")) { format!(" {} |", py_str(vget(st, "note"))) } else { String::new() };
    let bar = if let (Some(_), false) = (sel, rows.is_empty()) {
        paint(&format!(" SELECTING {} line(s): Up/Down/wheel extends | c copies selection | Esc or v cancels ", hi - lo + 1), "1;7;35")
    } else if truthy(vget(st, "watch")) {
        let note = vget(st, "note");
        if truthy(note) { paint(&format!(" {} ", py_str(note)), "1;32") } else { paint(&format!(" {} ", vtext(vget(vget(st, "watch"), "status"))), "1;7") }
    } else if let Some(t) = &target {
        let it = item_of(t);
        paint(&format!("{said} {} waits for you: {}{}{also} ", cprefix(&desk_item_summary(&it), 70), crate::engine::r2::deskreview::desk_keys_hint(&it), if waiting.len() > 1 { format!(" | {} more wait, s shows the next", waiting.len() - 1) } else { String::new() }), "1;7;33")
    } else if !waiting.is_empty() {
        paint(&format!("{said} {} script(s) wait for you (off-screen) \u{2014} press g to jump to it{also} ", waiting.len()), "1;7;33")
    } else if let Some(r) = running {
        paint(&format!("{said} RUNNING {}: its output is added under it as it comes (End follows it); e stops it; y and n wait until it ends ", cprefix(&desk_item_summary(&item_of(r)), 60)), "1;7;36")
    } else if truthy(vget(st, "note")) {
        paint(&format!(" {} ", py_str(vget(st, "note"))), "1;32")
    } else {
        paint("  nothing waits for your answer", "2")
    };
    // Comment (decision): truncating the bottom bar with [0] hid keys like 'n cancels it' on narrow windows (2026-12-11); wrap it and shrink body height to keep the pinned header fixed
    let mut bar_rows = panel;
    bar_rows.extend(bar_wrap(&bar, width));
    if bar_rows.len() > 1 {
        height = lines.saturating_sub(header.len() + bar_rows.len()).max(3);
        (maxtop, top) = place(height);
        body = render(top, height);
        win = vis(top, height);
    }
    let mut text = String::from("\x1b[H");
    for l in header.iter().chain(body.iter()).chain(bar_rows[..bar_rows.len() - 1].iter()) {
        text.push_str(&format!("{l}\x1b[0m\x1b[K\r\n"));
    }
    text.push_str(&format!("{}\x1b[0m\x1b[K\x1b[J", bar_rows[bar_rows.len() - 1]));
    DeskFrame { text, rows, top, height, maxtop, shown, waiting, body, header, bar, foot: bar_rows, ends, win, target }
}

/// Plain-text (ANSI-stripped) representation of one desk entry (title, body, and full output) for one-key clipboard copy.
pub fn desk_entry_plain(entry: &DeskEntry) -> String {
    let lines: Vec<String> = std::iter::once(&entry.title).chain(entry.body.iter()).chain(entry.out.iter()).map(|l| ANSI_RE.replace_all(l, "").replace('\r', "")).collect();
    lines.join("\n").trim().to_string()
}

/// Apply one key to the desk's view state: 1-4 pick the view, o shows or hides outputs, g goes to what waits, and the scroll keys move the anchor (End follows new scripts again).
pub fn desk_step(st: &mut Value, key: &str, frame: &DeskFrame) {
    if let Some(v) = match key { "1" => Some("change"), "2" => Some("read"), "3" => Some("both"), "4" => Some("wait"), _ => None } {
        st["view"] = json!(v);
        return;
    }
    if key == "o" {
        st["outputs"] = json!(!truthy(vget(st, "outputs")));
        return;
    }
    if key == "g" {
        if let Some(w) = frame.target.as_ref().or(frame.waiting.first()) {
            desk_show(st, w);
        }
        return;
    }
    if key == "end" {
        st["follow"] = json!(true);
        return;
    }
    let (h, top, maxtop) = (frame.height as i64, frame.top as i64, frame.maxtop as i64);
    let mut mv: Option<i64> = match key { "up" | "k" => Some(-1), "down" | "j" => Some(1), "pgup" => Some(-(h - 1)), "pgdn" => Some(h - 1), _ => None };
    if ["up", "down", "k", "j"].contains(&key) {
        let mul = vget(st, "_mul");
        let mul = if truthy(mul) { py_int(mul) } else { 1 };
        mv = mv.map(|m| m * mul.min(h / 2).max(1));
    }
    let new = if key == "home" {
        0
    } else if let Some(m) = mv {
        (top + m).min(maxtop.max(top)).max(0)
    } else {
        return;
    };
    st["follow"] = json!(!frame.rows.is_empty() && new >= maxtop && key != "home");
    st["anchor"] = anchor_value(&desk_anchor(&frame.rows, new, &frame.shown));
    st["_auto"] = json!(false);
}

/// Bring the view to one entry's first line.
fn desk_show(st: &mut Value, e: &DeskEntry) {
    if vget(st, "view").as_str() == Some("read") {
        st["view"] = json!("both");
    }
    st["follow"] = json!(false);
    st["anchor"] = json!([e.key, 0, 0, e.at]);
    st["_auto"] = json!(true);
}

/// Pin the prompt the answer keys act on. The view goes to it only when the user has not scrolled away; the pinned rows show it either way.
pub fn desk_pin(st: &mut Value, e: Option<&DeskEntry>) {
    st["pin"] = e.map_or(Value::Null, |e| json!(e.key));
    if let Some(e) = e {
        if truthy(vget(st, "follow")) || truthy(vget(st, "_auto")) {
            desk_show(st, e);
        }
    }
}

/// The waiting prompt after the pinned one, going round: a skipped prompt always comes back. None when no other waits.
pub fn desk_next_prompt<'a>(st: &Value, waiting: &'a [DeskEntry]) -> Option<&'a DeskEntry> {
    match waiting.iter().position(|e| vget(st, "pin").as_str() == Some(e.key.as_str())) {
        Some(_) if waiting.len() < 2 => None,
        Some(i) => waiting.get((i + 1) % waiting.len()),
        None => waiting.first(),
    }
}

/// A key the desk acts on, from what the console gave: a Windows pair (prefix \x00 or \xe0 and a code), an escape sequence, or one character.
pub fn desk_key_decode(seq: &str) -> Option<String> {
    let mut cs = seq.chars();
    let first = cs.next()?;
    let rest: String = cs.collect();
    if first == '\x00' || first == '\u{e0}' {
        let code: String = rest.chars().take(1).collect();
        return DESK_WIN_KEYS.get(code.as_str()).map(|s| s.to_string());
    }
    if first == '\x1b' {
        return if rest.is_empty() { Some("esc".into()) } else { DESK_VT_KEYS.get(rest.as_str()).map(|s| s.to_string()) };
    }
    let ch = seq.to_lowercase();
    match ch.as_str() {
        " " => Some("pgdn".into()),
        "b" => Some("pgup".into()),
        "\x03" => Some("q".into()),
        "=" => Some("+".into()),
        _ if ch.chars().count() == 1 && "1234oyngqikjcpdrmxthfsv+-0".contains(ch.as_str()) => Some(ch),
        _ => None,
    }
}

/// The whole of one console input that begins with first, reading on with nxt(seconds) -> the next character, or None when none comes in that time.
pub fn desk_key_assemble(first: char, nxt: &mut dyn FnMut(f64) -> Option<char>) -> String {
    // Comment (decision): owner 2026-12-15: y keys the owner never pressed approved desk scripts three times; the reader cut an escape sequence at 6 characters or at the first moment nothing waited, so the rest of a longer terminal reply (a mode report ends in $y) came through one character at a time and its last y could read as an approval; a sequence is now read whole, and one the desk does not know is dropped whole
    if first == '\x00' || first == '\u{e0}' {
        let mut s = first.to_string();
        s.extend(nxt(0.05));
        return s;
    }
    if first != '\x1b' {
        return first.to_string();
    }
    let Some(c) = nxt(0.05) else { return first.to_string() };
    let mut seq: String = [first, c].iter().collect();
    let n = |s: &String| s.chars().count();
    if c == '[' {
        while n(&seq) < 256 {
            let Some(c) = nxt(0.05) else { break };
            seq.push(c);
            if ('\x40'..='\x7e').contains(&c) {
                break;
            }
        }
    } else if c == 'O' {
        seq.extend(nxt(0.05));
    } else if [']', 'P', '_', '^', 'X'].contains(&c) {
        while n(&seq) < 4096 {
            let Some(c) = nxt(0.05) else { break };
            seq.push(c);
            if c == '\x07' || seq.ends_with("\x1b\\") {
                break;
            }
        }
    }
    seq
}

fn keys_log() -> String {
    join(&[&home_dir(), "desk_keys.log"])
}

/// One line in desk_keys.log in the harness home, with no effect on the key timing desk_note_raw keeps.
pub fn desk_log_line(text: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(keys_log()) {
        let _ = writeln!(f, "{} {}", strftime("%Y-%m-%d %H:%M:%S", &localtime(now())), text);
    }
}

/// Keep what the console gave the desk: the time of the input before this one, the last reads for the answer record, and a line in desk_keys.log in the harness home.
pub fn desk_note_raw(seq: &str, key: Option<&str>, now_t: Option<f64>) {
    let t = now_t.unwrap_or_else(now);
    {
        let mut raw = DESK_RAW.lock().unwrap();
        let same_answer = raw.log.last().map(|l| l.1 == seq).unwrap_or(false) && ["y", "n"].contains(&seq.to_lowercase().as_str());
        // Comment (decision): owner 2026-12-15: the records showed the owner pressing y two or three times, each press within the burst window of the one before and so refused; the same answer key pressed again is the same answer, not typing, so it keeps the time of the input before the first press
        if !same_answer {
            raw.prev = raw.last;
        }
        raw.last = t;
        raw.log.push((t, seq.to_string(), json!(key)));
        let n = raw.log.len();
        if n > 20 {
            raw.log.drain(..n - 20);
        }
    }
    let p = keys_log();
    if std::fs::metadata(&p).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&p, format!("{p}.old"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{}.{:03} {} -> {}", strftime("%Y-%m-%d %H:%M:%S", &localtime(t)), (t * 1000.0) as i64 % 1000, py_repr(seq), key.map(py_repr).unwrap_or_else(|| "None".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(key: &str, at: f64, waiting: bool) -> DeskEntry {
        DeskEntry { key: key.into(), kind: "ask", cat: "change".into(), at, title: format!("T{key}"), body: vec!["b".into()], out: vec![], waiting, running: false, queued: false, item: Some(json!({"id": key, "script": ""})) }
    }

    #[test]
    fn the_bar_is_cut_between_words_and_keeps_every_word() {
        let said = " the harness command --trust review waits for you: k, c, p or d answers it here, y opens the whole review | THE CHAT RECOMMENDS c | n cancels it ";
        for width in [20, 40, 62, 63, 80, 200] {
            let rows = bar_wrap(&paint(said, "1;7;33"), width);
            let plain: Vec<String> = rows.iter().map(|r| ANSI_RE.replace_all(r, "").into_owned()).collect();
            assert!(plain.iter().all(|r| r.chars().count() <= width), "{width}: {plain:?}");
            assert_eq!(plain.join(" ").split_whitespace().collect::<Vec<_>>(), said.split_whitespace().collect::<Vec<_>>(), "no word is lost or cut at {width}");
            assert!(rows.iter().all(|r| r.starts_with("\x1b[1;7;33m")), "each row has the bar's colour");
        }
        assert!(bar_wrap(&"x".repeat(50), 20).iter().all(|r| ANSI_RE.replace_all(r, "").chars().count() <= 20), "a word wider than a row is still cut");
    }

    #[test]
    fn keys_and_frames() {
        assert_eq!(desk_key_decode("\u{e0}H").as_deref(), Some("up"));
        assert_eq!(desk_key_decode("\x1b[5~").as_deref(), Some("pgup"));
        assert_eq!(desk_key_decode("\x1b").as_deref(), Some("esc"));
        assert_eq!(desk_key_decode("Y").as_deref(), Some("y"));
        assert_eq!(desk_key_decode(" ").as_deref(), Some("pgdn"));
        assert_eq!(desk_key_decode("z"), None);
        let mut feed = "[?1;2$y".chars().collect::<Vec<_>>().into_iter();
        let mut nxt = |_w: f64| feed.next();
        assert_eq!(desk_key_assemble('\x1b', &mut nxt), "\x1b[?1;2$y");
        let mut none = |_w: f64| None;
        assert_eq!(desk_key_assemble('y', &mut none), "y");
        // Comment (constraint): desk_frame's header reads agent_turn_path, an r4 stub that panics until merge, so the frame here is built by hand from desk_layout
        let st = json!({"view": "both", "outputs": true, "follow": true, "guide": false, "focus": true});
        let es = vec![entry("a", 1.0, false), entry("b", 2.0, true)];
        let rows = desk_layout(&es, true, 79);
        let f = DeskFrame { text: String::new(), maxtop: rows.len().saturating_sub(3), top: rows.len().saturating_sub(3), height: 3, rows, shown: es.clone(), waiting: vec![es[1].clone()], body: vec![], header: vec![], bar: String::new(), foot: vec![], ends: HashMap::new(), win: HashSet::new(), target: None };
        let mut st2 = st.clone();
        desk_step(&mut st2, "g", &f);
        assert_eq!(anchor_of(&st2["anchor"]).map(|a| a.0), Some("b".to_string()));
        desk_step(&mut st2, "home", &f);
        assert_eq!(st2["follow"], json!(false));
        assert_eq!(anchor_of(&st2["anchor"]).map(|a| a.0), Some("a".to_string()));
        desk_step(&mut st2, "2", &f);
        assert_eq!(st2["view"], json!("read"));
        assert_eq!(desk_entry_plain(&es[0]), "Ta\nb");
    }
}
