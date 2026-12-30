// /llm_harness/rust/crates/harness-core/src/engine/r1/tee.rs
//! harness.py L6505-6632: OutputTee (copies a run's output for replays, holds it and pages it under the host's output limit), OUTPUT_BUDGET and HOLD_MAX_S.

use super::io::{load_json, save_json};
use super::pyos::os_path_dirname;
use super::stubs::{cut_results, hold_max_s, page_output, paint_line, split_footer_rules, spool_path};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::io::Write;
use std::sync::{Arc, Mutex};

// Comment (decision): Claude Code keeps a tool output over about 30,000 characters in a file and shows the model only a 2 KB preview, so a new chat's first run (syntax card, workflow and the rules footer, 86-113 KB) never reached it: a swarm worker ran with no rules (live test, 2026-12-13); each output now stays under OUTPUT_BUDGET, and what can wait comes in parts
pub const OUTPUT_BUDGET: usize = 25000;
pub const HOLD_MAX_S: f64 = 20.0;

struct TeeState {
    parts: Vec<String>,
    // what a spill already wrote: the parts it took and their size on screen, so the rest of the run is paged within what is left of the host's limit
    sent: usize,
    spent: usize,
    // the footer a spill found and kept back for release(), which pages it with the cut
    kept: String,
    pending: String,
    // everything the chat was given so far, to tell what of the run's results reached it (r3/ctxview.rs)
    seen: String,
    // Python's self.lock exists once hold() ran
    locked: bool,
    held: bool,
    hold_s: f64,
    // a spill reached what the results may take: the rest of the run's results go to @MORE, its footer is still paged at release()
    cut: bool,
}

/// Copies everything printed during a run, so the output can be replayed when the same script is pasted again.
pub struct OutputTee {
    stream: Mutex<Box<dyn Write + Send>>,
    st: Mutex<TeeState>,
    color: bool,
}

fn now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// Results up to this many characters are shown whole, ahead of the footer's last standing rules.
const RESULTS_FIRST: usize = 4000;

/// The line of a full rules print (a chat's first run, a refresh, the run after a compaction): what was printed before it may be gone from the chat.
const FULL_PRINT: &str = "[L1-Compact] full L1 printed";
/// Lines that only head carried text: they print only with something under them, and never count as printed.
const WRAPS: [&str; 4] = ["=== BRIEF, CONTINUED", "=== FOOTER, CONTINUED", "=== STANDING RULES, CONTINUED", OLDER];

/// An output's parts: each line at column 0 that opens a section ('=== ') or a rule ('['), with the lines under it.
fn parts(text: &str) -> Vec<&str> {
    let (mut out, mut start, mut pos) = (Vec::new(), 0, 0);
    for ln in text.split_inclusive('\n') {
        if pos > start && (ln.starts_with("=== ") || ln.starts_with('[')) {
            out.push(&text[start..pos]);
            start = pos;
        }
        pos += ln.len();
    }
    if pos > start {
        out.push(&text[start..]);
    }
    out
}

/// A part's exact text as a key: one character of difference (a changed rule, a new message, a refused step) is another part.
fn part_key(p: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.trim_end().hash(&mut h);
    format!("{:016x}", h.finish())
}

fn is_wrap(p: &str) -> bool {
    WRAPS.iter().any(|w| p.starts_with(w))
}

/// The keys of the parts this chat was given whole since its last full rules print, as its spool data keeps them.
pub fn seen_parts(data: &Value) -> HashSet<String> {
    data.get("seen").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Carried text (held back, moved on or cut) without the parts the chat already has: given whole since its last full rules print (seen), whole in the output it goes with (here), or earlier in the same carried text.
// Comment (decision): owner, 2026-12-30: "The purpose of a refresh is to give back the exact text that would get lost", so only a part equal to the character is left out; text under a heading line always stays, and a heading line goes only when nothing under it is left
// Comment (decision): a brief a run deferred (the syntax card, the workflow) leads the held text with no heading line, and is what that run asked for, so with all_seen false it is checked against the output it goes with only, never against what was printed before (brief_size_held_output: a second run that defers the card again)
pub fn drop_had(carried: &str, here: &str, seen: &HashSet<String>, all_seen: bool) -> String {
    let have: HashSet<String> = parts(here).into_iter().map(part_key).collect();
    let mut kept: HashSet<String> = HashSet::new();
    let (mut out, mut head) = (String::new(), String::new());
    let mut headed = all_seen;
    for p in parts(carried) {
        if is_wrap(p) {
            headed = true;
            let cut = p.find('\n').map_or(p.len(), |i| i + 1);
            head = p[..cut].to_string();
            if !p[cut..].trim().is_empty() {
                out.push_str(&std::mem::take(&mut head));
                out.push_str(&p[cut..]);
            }
            continue;
        }
        let k = part_key(p);
        if p.trim().is_empty() || (headed && seen.contains(&k)) || have.contains(&k) || !kept.insert(k) {
            continue;
        }
        out.push_str(&std::mem::take(&mut head));
        out.push_str(p);
    }
    out
}

/// Counts the parts of an output the chat is known to have read as printed, for drop_had's seen; a full rules print starts the count again, since what came before it may be gone from the chat.
// Comment (constraint): leader, PM-818: a run's own end never calls this, since the chat sees only that a run the host moved to the background ended (the listener's '@WAIT_MSG inbox' runs there nearly every turn); only a caller that knows the chat got the output, such as a host hook handed the tool's result, may
pub fn note_printed(data: &mut Value, output: &str) {
    let mut seen = if output.contains(FULL_PRINT) { HashSet::new() } else { seen_parts(data) };
    seen.extend(parts(output).into_iter().filter(|p| !is_wrap(p) && !p.trim().is_empty()).map(part_key));
    data["seen"] = json!(seen.iter().collect::<Vec<_>>());
}

/// The try body of _page: page the text against the spool, cut the results, note unread ones, and save what waits.
fn page_spool(text: &str, budget: usize, force: bool, part: bool) -> String {
    // Comment (decision): PM-454 (2026-12-24): split_footer_rules moves the LAST lines of the L1 CONTRACT, and those are this session's own: the given-back items, its expanded rules, the layered rules with its skill's layer, the compaction anchor and the syntax line, so once the plain mode was paged a refresh lost exactly what it is for; only the project-wide standing rules wait for the next run, taken from the end, and every other line stays where it is
    fn split_rules_keeping(text: &str, budget: usize) -> (String, String) {
        const STAYS: [&str; 7] = ["[L1-Restore]", "[L1-Expandable]", "[L1-Layered]", "[L1-Compact]", "[L1-Syntax]", "[L1-Role]", "[R-"];
        if text.len() <= budget {
            return (text.to_string(), String::new());
        }
        let Some(foot) = text.rfind("\n=== THIS SESSION:") else { return (text.to_string(), String::new()) };
        let Some(start) = text[foot..].find("\n=== L1 CONTRACT").map(|i| i + foot) else { return (text.to_string(), String::new()) };
        let Some(body) = text[start + 1..].find('\n').map(|i| i + start + 2) else { return (text.to_string(), String::new()) };
        let end = text[body..].find("\n=== ").map_or(text.len(), |i| i + body + 1);
        // a rule is its '[' line and the indented lines under it
        let mut groups: Vec<String> = Vec::new();
        for ln in text[body..end].split_inclusive('\n') {
            match groups.last_mut() {
                Some(g) if !ln.starts_with('[') => g.push_str(ln),
                _ => groups.push(ln.to_string()),
            }
        }
        let over = text.len() as i64 - budget as i64 + 400;
        let mut gone = vec![false; groups.len()];
        let mut freed = 0i64;
        for i in (0..groups.len()).rev() {
            if freed >= over {
                break;
            }
            if groups[i].starts_with("[L1-") && !STAYS.iter().any(|s| groups[i].starts_with(s)) {
                gone[i] = true;
                freed += groups[i].len() as i64;
            }
        }
        if freed == 0 {
            return (text.to_string(), String::new());
        }
        let late: String = groups.iter().zip(&gone).filter(|(_, g)| **g).map(|(t, _)| t.as_str()).collect();
        let kept: String = groups.iter().zip(&gone).filter(|(_, g)| !**g).map(|(t, _)| t.as_str()).collect();
        let n = gone.iter().filter(|g| **g).count();
        let note = format!("=== RULES CONTINUED: {n} standing rule line(s) ({} characters) did not fit under the host's limit; they lead your next run's output (BRIEF, CONTINUED): read them before acting ===\n", late.chars().count());
        (format!("{}{kept}{note}{}", &text[..body], &text[end..]), "=== STANDING RULES, CONTINUED (the rest of the L1 CONTRACT above) ===\n".to_string() + &late)
    }
    let path = spool_path();
    let mut data = load_json(&path, json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let spool = data.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    // Comment (decision): PM-461: a run that only waits (the listener) pages against nothing, keeps the spool ahead of what it moves itself, and says nothing of unread results, so all of it reaches the chat's next ordinary run in order
    let quiet = crate::engine::r4b::mainrun::WAIT_ONLY.load(std::sync::atomic::Ordering::SeqCst);
    let raw = spool.clone();
    let (spool, held_back) = if quiet { (String::new(), spool) } else { (spool, String::new()) };
    // Comment (constraint): PM-458 (2026-12-24): the host counts the output's bytes as well, and page_output, cut_results and split_footer_rules count characters; text past ASCII takes up to three bytes each, so their budget is scaled to this text's bytes per character, and the guard below measures bytes
    let cb = if text.is_empty() { budget } else { (budget as u128 * text.chars().count() as u128 / text.len() as u128) as usize };
    let (shown, mut rest) = page_output(text, &spool, Some(cb), force, part);
    // Comment (order): a spill happens mid-run, before the footer exists, so only a finished run's results are cut
    // Comment (constraint): what a spill kept back is the footer alone, and cut_results would cut nothing from it but still say results were cut; only split_footer_rules below has work there
    let results = footer_start(shown.trim_start_matches('\n')).map_or(true, |at| at > 0);
    // Comment (order): a footer that fills the budget by itself loses rules to the next run anyway; when the run's results are small it loses them first, since cut_results gave such results no room at all: a new chat's first run showed nothing of what it had asked for (2026-12-23)
    let few = !force && results && footer_start(&shown).is_some_and(|at| shown[..at].chars().count() <= RESULTS_FIRST && at + 600 <= budget);
    let (shown, early) = if few { split_rules_keeping(&shown, budget) } else { (shown, String::new()) };
    rest = early + &rest;
    // Comment (invariant): small results are never cut: when moving rules did not free enough (a refresh's notes and given-back texts stay), the last step below moves the footer's end instead; cutting here held back 186 characters of results behind a 30 KB footer (2026-12-27)
    let (mut shown, more) = if force || !results || few { (shown, None) } else { cut_results(&shown, Some(cb)) };
    // Comment (decision): PM-184 (2026-12-23): a later cut joined after the unread ones, so a plain @MORE gave 150,000 characters of an earlier day's runs before the end of the run just made; a run's own cut now replaces another run's leftovers and names them, since @MORE S-<n> still prints that run whole
    if let Some(m) = &more {
        crate::engine::r3::glossary::lines_cut(m);
        if let Some(n) = more_join(&mut data, m) {
            let first = shown.find('\n').map_or(0, |i| i + 1);
            shown = format!("{}{n}{}", &shown[..first], &shown[first..]);
        }
    }
    // Comment (workaround): 2026-12-13: after a compaction the rules print pushed a probe's result behind @MORE, and a chat that did not send @MORE never saw it; unread results stay saved until a later run's cut, and every finished run until then says they wait
    let pending = if force || quiet || more.is_some() { String::new() } else { data.get("more").and_then(Value::as_str).unwrap_or("").to_string() };
    // Comment (decision): the same notice led every run of a chat for hours (2026-12-22); it is said once for each amount that waits, so a new cut or a part read says it again
    let waits = pending.chars().count() as u64;
    let tell = !pending.is_empty() && !shown.contains("\n=== MORE (") && data.get("told").and_then(Value::as_u64) != Some(waits);
    if tell {
        let first = shown.find('\n').map_or(0, |i| i + 1);
        shown = format!("{}=== UNREAD: {} characters of an earlier run's cut results still wait; send @MORE for them before you rely on what that run did ===\n{}", &shown[..first], pending.chars().count(), &shown[first..]);
    }
    if !force {
        let (s, late) = split_rules_keeping(&shown, budget);
        shown = s;
        if !late.is_empty() {
            rest = late + &rest;
        }
    }
    // Comment (decision): PM-407 (owner via the leader, 2026-12-24): an @L1_REFRESH after a spill wrote 29.7 KB, since split_footer_rules moves only standing rules and keeps three of them, while the notes, the given-back texts and the footer's other lines never move; the output is measured once more as it will be written, and the footer lines past the budget move whole, in order, to lead the next runs
    if !force && shown.len() > budget {
        if let Some(at) = footer_start(&shown) {
            let limit = budget.saturating_sub(360);
            let mut keep = shown[..at].to_string();
            let mut moved = String::new();
            for ln in shown[at..].split_inclusive('\n') {
                if moved.is_empty() && keep.len() + ln.len() <= limit {
                    keep.push_str(ln);
                } else {
                    moved.push_str(ln);
                }
            }
            if !moved.is_empty() {
                keep.push_str(&format!("=== FOOTER CONTINUED: its last {} line(s) ({} characters) did not fit under the host's limit; they lead your next run's output (BRIEF, CONTINUED): read them before acting ===\n", moved.lines().count(), moved.chars().count()));
                rest = format!("=== FOOTER, CONTINUED (the end of the footer above) ===\n{moved}") + &rest;
                shown = keep;
            }
        }
    }
    let (rest, _) = if quiet { (held_back.clone() + &rest, held_back) } else { (rest, spool) };
    // Comment (constraint): leader, PM-818: a run's own end counts nothing as printed (see note_printed): the chat sees only that a run the host moved to the background ended, so in doubt the part prints again
    if rest != raw || more.is_some() || tell {
        if tell {
            data["told"] = json!(waits);
        }
        data["text"] = json!(rest);
        data["at"] = json!(now());
        crate::storage::make_dirs(os_path_dirname(&path)).unwrap_or_else(|e| panic!("OSError: {}", e));
        save_json(&path, &data);
    }
    shown
}

impl OutputTee {
    pub fn new(stream: Box<dyn Write + Send>) -> Self {
        // Comment (decision): owner 2026-12-25: manual chat terminals share the desk tab's paint_line colours automatically when stdout is a TTY (and not agent_mode / NO_COLOR / LLM_HARNESS_COLOR=0), while text() (clipboard, replays, saved runs) stays plain
        let color = match std::env::var("LLM_HARNESS_COLOR").as_deref() {
            Ok("1") => true,
            Ok("0") => false,
            _ => {
                std::env::var("NO_COLOR").is_err()
                    && !crate::engine::agent_mode()
                    && std::io::IsTerminal::is_terminal(&std::io::stdout())
            }
        };
        let st = TeeState { parts: Vec::new(), sent: 0, spent: 0, kept: String::new(), pending: String::new(), locked: false, held: false, hold_s: HOLD_MAX_S, cut: false, seen: String::new() };
        OutputTee { stream: Mutex::new(stream), st: Mutex::new(st), color }
    }

    fn out(&self, s: &str) {
        let _ = self.stream.lock().unwrap().write_all(s.as_bytes());
    }

    pub fn write(&self, s: &str) -> usize {
        let mut st = self.st.lock().unwrap();
        st.parts.push(s.to_string());
        if st.locked || !self.color {
            if !(st.locked && st.held) {
                self.out(s);
            }
            return s.len();
        }
        st.pending.push_str(s);
        let pending = std::mem::take(&mut st.pending);
        let mut done: Vec<&str> = pending.split('\n').collect();
        st.pending = done.pop().unwrap_or("").to_string();
        for line in done {
            self.out(&format!("{}\n", paint_line(line)));
        }
        s.len()
    }

    pub fn flush(&self) {
        let mut st = self.st.lock().unwrap();
        if self.color && !st.pending.is_empty() {
            let p = std::mem::take(&mut st.pending);
            self.out(&paint_line(&p));
        }
        let _ = self.stream.lock().unwrap().flush();
    }

    pub fn text(&self) -> String {
        self.st.lock().unwrap().parts.concat()
    }

    /// Agent mode: keep the run's output until release(), so it can be paged under the host's tool-output limit; a run still going after HOLD_MAX_S seconds spills what it has and streams the rest, so a host that stops a long run still gets its output.
    pub fn hold(self: &Arc<Self>, limit: Option<f64>) {
        if self.color {
            return;
        }
        {
            let mut st = self.st.lock().unwrap();
            st.locked = true;
            st.held = true;
            st.hold_s = limit.unwrap_or_else(hold_max_s);
        }
        self._arm();
    }

    fn _arm(self: &Arc<Self>) {
        let me = Arc::clone(self);
        let secs = self.st.lock().unwrap().hold_s.max(0.0);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f64(secs));
            me.spill();
        });
    }

    /// A run still going: the once-per-chat sections printed so far go to the spool (the whole run's size is not known yet), the rest is written, and the run's later output is held again, so its footer is still paged within what is left of the host's limit.
    pub fn spill(self: &Arc<Self>) {
        // Comment (workaround): 2026-12-13: a 25-second @L1_REFRESH run spilled at HOLD_MAX_S and then streamed, so its 38 KB footer (every standing rule) passed the host's limit and the chat got a 2 KB preview; the output after a spill is held again and paged like any finished run
        let mut st = self.st.lock().unwrap();
        if st.held {
            self._page(&mut st, true, false);
            drop(st);
            self._arm();
        }
    }

    /// Write held output once, paged by page_output: the parts a new chat only needs once (syntax card, workflow) move to a spool when the whole would pass the limit, and the spool's next part rides on a later run that has room.
    pub fn release(&self) {
        {
            let mut st = self.st.lock().unwrap();
            if !st.locked {
                // Comment (invariant): never held means never cut (a manual chat's terminal): the whole text is what the chat gets
                let seen = st.parts.concat();
                drop(st);
                let run: String = RUN_ID.lock().unwrap().clone();
                if !run.is_empty() {
                    crate::engine::r3::ctxview::note_sent(&run, &seen);
                }
                return;
            }
            if st.held {
                st.held = false;
                // Comment (decision): 2026-12-23 (PM-157): with a short hold every run spills once, so a part rode on no run and standing rules a cut moved to the spool never came; page_output measures its room against the budget left, which already counts what a spill wrote
                self._page(&mut st, false, true);
            }
        }
        let run: String = RUN_ID.lock().unwrap().clone();
        let seen: String = std::mem::take(&mut self.st.lock().unwrap().seen);
        if !run.is_empty() {
            crate::engine::r3::ctxview::note_sent(&run, &seen);
        }
        // Comment (order): only now is it known what the cuts kept from the chat: the footer marks were saved before the output was paged, and the messages it showed wait to be marked delivered
        let cut = crate::engine::r3::glossary::settle_cut_lines();
        crate::engine::r3::messages::settle_deliveries(&cut);
        crate::engine::r3::peermsg::settle_peer_deliveries(&cut);
    }

    fn _page(&self, st: &mut TeeState, force: bool, part: bool) {
        let mut text: String = std::mem::take(&mut st.kept) + &st.parts[st.sent..].concat();
        st.sent = st.parts.len();
        // Comment (workaround): 2026-12-23: a run outliving the hold time spills again every HOLD_MAX_S, and a forced page cuts nothing, so a footer printed between two spills went out whole (52 KB for @L1_REFRESH plus a 250-line probe, rename-qa); a spill now stops at the footer and keeps it for release(), which cuts it to the budget
        if force {
            if let Some(at) = footer_start(&text) {
                st.kept = text.split_off(at);
            }
            if text.is_empty() {
                return;
            }
        }
        // Comment (constraint): the host's limit is on the whole tool output, so what a spill already wrote counts against it; the floor keeps room for the footer's session lines
        let budget = 6000usize.max(OUTPUT_BUDGET.saturating_sub(st.spent));
        // Comment (workaround): Python catches any Exception here and writes the run unpaged; a panic (an OSError stand-in or an unported stub) is caught the same way
        let mut shown = page_held(&text, budget, force, part);
        // Comment (invariant): what spills write and the footer release() writes share one budget, so spills stop FOOTER_ROOM short of it and the rest of the results waits for @MORE, as a finished run's would
        if force {
            let room = OUTPUT_BUDGET.saturating_sub(FOOTER_ROOM).saturating_sub(st.spent);
            // Comment (constraint): PM-458: room, spent and the cut are bytes, which the host's limit counts too and which are never fewer than the characters
            if st.cut || shown.len() > room {
                let keep = if st.cut { String::new() } else { cut_at_line(&shown, room) };
                let rest = shown[keep.len()..].to_string();
                let first = !st.cut;
                st.cut = true;
                let dropped = save_more(&rest);
                shown = if first { format!("{keep}=== OUTPUT CUT: this run's results go on past this point, saved for this chat; send @MORE in your next script for the next part (past the host's limit, about 30,000 characters, an output reaches you only as a short preview) ===\n") } else { keep };
                if let Some(d) = dropped {
                    shown.push_str(&d);
                }
                if shown.is_empty() {
                    return;
                }
            }
        }
        st.spent += shown.len();
        st.seen.push_str(&shown);
        self.out(&shown);
        let _ = self.stream.lock().unwrap().flush();
    }
}

/// What a spill leaves for the footer of the same run.
const FOOTER_ROOM: usize = 7000;

/// The longest start of text, at most room characters, that ends at a line.
fn cut_at_line(text: &str, room: usize) -> String {
    if text.len() <= room {
        return text.to_string();
    }
    let mut end = room;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let keep = &text[..end];
    keep[..keep.rfind('\n').map_or(0, |i| i + 1)].to_string()
}

/// Save results a spill cut for @MORE, after this run's earlier cut. -> the note naming another run's unread results it replaced.
fn save_more(rest: &str) -> Option<String> {
    if rest.is_empty() {
        return None;
    }
    crate::engine::r3::glossary::lines_cut(rest);
    std::panic::catch_unwind(|| {
        let path = spool_path();
        let mut data = load_json(&path, json!({}));
        if !data.is_object() {
            data = json!({});
        }
        let dropped = more_join(&mut data, rest);
        // Comment (constraint): this run's own cut note says the results wait, so the footer does not say it again as an earlier run's
        data["told"] = json!(data["more"].as_str().unwrap_or("").chars().count() as u64);
        let _ = crate::storage::make_dirs(os_path_dirname(&path));
        save_json(&path, &data);
        dropped
    })
    .ok()
    .flatten()
}

/// The run (S-<n>) whose cut results the saved @MORE text holds.
static RUN_ID: Mutex<String> = Mutex::new(String::new());

/// Name the run that is printing, once its number is assigned.
pub fn set_run_id(id: &str) {
    *RUN_ID.lock().unwrap() = id.to_string();
}

/// The line before an earlier run's unread cut results, which a later run's own cut goes ahead of.
const OLDER: &str = "=== (cut results of ";

/// Join a cut of this run into the saved @MORE text: after its own earlier cut, ahead of an earlier run's unread results of the same prompt; an older prompt's are dropped and named, since @MORE S-<n> prints that run whole. -> the note naming what was dropped
pub fn more_join(data: &mut Value, new: &str) -> Option<String> {
    let had = data.get("more").and_then(Value::as_str).unwrap_or("").to_string();
    let from = data.get("more_run").and_then(Value::as_str).unwrap_or("").to_string();
    let then = data.get("more_mark").and_then(Value::as_str).unwrap_or("").to_string();
    let run = RUN_ID.lock().unwrap().clone();
    let now = crate::engine::r4::host::prompt_mark();
    data["more_run"] = json!(run);
    data["more_mark"] = json!(now);
    let who = if from.is_empty() { "an earlier run".to_string() } else { from.clone() };
    let (text, note) = if had.is_empty() {
        (new.to_string(), None)
    } else if from == run {
        match had.find(OLDER) {
            Some(at) => (format!("{}{new}{}", &had[..at], &had[at..]), None),
            None => (had + new, None),
        }
    } else if then == now {
        (format!("{new}{OLDER}{who}, an earlier run of this prompt, not read yet) ===\n{had}"), None)
    } else {
        let again = if from.is_empty() { "@MORE runs lists this chat's runs, and @MORE S-<n> prints one again".to_string() } else { format!("@MORE {from} prints that run again") };
        (new.to_string(), Some(format!("=== EARLIER CUT DROPPED: {} characters of {who}'s results, from an earlier prompt, were still unread and are no longer in @MORE; {again} ===\n", had.chars().count())))
    };
    data["more"] = json!(text);
    note
}

/// page_spool for held text, or the text unpaged when paging panics.
// Comment (workaround): 2026-12-23 (PM-157): text a spill kept back starts at its footer, while cut_results and split_footer_rules find a footer only after a newline, so release() wrote the whole footer uncut (52 KB for @L1_REFRESH plus a 250-line probe); such text is paged with a newline put before it and taken off again
fn page_held(text: &str, budget: usize, force: bool, part: bool) -> String {
    let lead = text.starts_with("=== THIS SESSION:");
    let paged: String = if lead { format!("\n{text}") } else { text.to_string() };
    let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| page_spool(&paged, budget, force, part))).unwrap_or_else(|_| paged.clone());
    match shown.strip_prefix('\n') {
        Some(s) if lead => s.to_string(),
        _ => shown,
    }
}

/// Where a run's footer begins in held text: its first line starting '=== THIS SESSION:', the line cut_results and split_footer_rules page from.
fn footer_start(text: &str) -> Option<usize> {
    if text.starts_with("=== THIS SESSION:") {
        return Some(0);
    }
    text.find("\n=== THIS SESSION:").map(|i| i + 1)
}

/// The tee stdout writes through while a run is captured (Python's sys.stdout when it is an OutputTee).
pub static STDOUT_TEE: Mutex<Option<Arc<OutputTee>>> = Mutex::new(None);

/// sys.stdout.text() when stdout is the tee, else None.
pub fn stdout_text() -> Option<String> {
    STDOUT_TEE.lock().unwrap().as_ref().map(|t| t.text())
}

/// The stream a tee writes to: the tee it was put over (Python's OutputTee(sys.stdout) when stdout already was one), else the real stdout.
struct Under(Option<Arc<OutputTee>>);
impl Write for Under {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        let s = String::from_utf8_lossy(b);
        match &self.0 {
            Some(t) => {
                t.write(&s);
            }
            None => crate::engine::common::real_write(&s),
        }
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(t) = &self.0 {
            t.flush();
        }
        Ok(())
    }
}

// Comment (decision): readme-intro's brief: the print layer (common::write_out) is Python's sys.stdout, so a tee is two things kept together: STDOUT_TEE (what text(), hold and release reach) and the closure common::set_tee gives write_out
fn put_tee(tee: Option<Arc<OutputTee>>) -> Option<Arc<OutputTee>> {
    let sink: Option<crate::engine::common::Tee> = tee.clone().map(|t| Box::new(move |s: &str| {
        t.write(s);
    }) as crate::engine::common::Tee);
    let old = std::mem::replace(&mut *STDOUT_TEE.lock().unwrap(), tee);
    crate::engine::common::set_tee(sink);
    old
}

/// Write a full-screen view's text (the desk tab) to the terminal at once, past the tee.
pub fn screen_write(s: &str) {
    // Comment (constraint): at a terminal the tee keeps the text after the last newline until the line ends, to colour whole lines; a screen's last row has no newline, so the desk tab showed the last row of the frame before (seen twice on 2026-12-27: "nothing waits for your answer", then an earlier bar's end); the tee also kept every frame for as long as the tab was open
    if crate::engine::common::write_captured(s) {
        return;
    }
    if let Some(t) = current_tee() {
        t.flush();
    }
    crate::engine::common::real_write(s);
}

fn current_tee() -> Option<Arc<OutputTee>> {
    STDOUT_TEE.lock().unwrap().clone()
}

/// tee = sys.stdout if isinstance(sys.stdout, OutputTee) else OutputTee(sys.stdout); sys.stdout = tee
pub fn tee_install() {
    if current_tee().is_none() {
        put_tee(Some(Arc::new(OutputTee::new(Box::new(Under(None))))));
    }
}

/// sys.stdout.hold() when stdout is the tee.
pub fn tee_hold() {
    if let Some(t) = current_tee() {
        t.hold(None);
    }
}

/// Whether stdout is a tee still holding the run's output (agent mode, before release()).
pub fn tee_held() -> bool {
    current_tee().is_some_and(|t| {
        let st = t.st.lock().unwrap();
        st.locked && st.held
    })
}

/// sys.stdout.release() when stdout is the tee.
pub fn tee_release() {
    if let Some(t) = current_tee() {
        t.release();
    }
}

/// real = sys.stdout; sys.stdout = OutputTee(real); try: f() finally: sys.stdout = real
pub fn with_output_tee(f: &dyn Fn()) {
    let outer = current_tee();
    let old = put_tee(Some(Arc::new(OutputTee::new(Box::new(Under(outer))))));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
    put_tee(old);
    if let Err(e) = r {
        std::panic::resume_unwind(e);
    }
}

/// sys.stdout.parts.append(text): text the run's record keeps without printing it.
pub fn tee_parts_append(text: &str) {
    if let Some(t) = current_tee() {
        t.st.lock().unwrap().parts.push(text.to_string());
    }
}

/// sys.stdout.text() when stdout is the tee.
pub fn tee_text() -> Option<String> {
    stdout_text()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn small_results_come_through_whole_ahead_of_a_footer_no_rule_can_leave() {
        let note = format!("=== NOTE N001 (the user's): {} ===\n", "word ".repeat(60));
        let text = format!("=== GREP ===\n  the needle\n=== THIS SESSION: s1 | aim: refresh ===\n{}", note.repeat(60));
        // Comment (workaround): page_held writes the spool, so outside its own home this test raced the other spool tests and took their held parts (a note lost in a parallel run, CR-12766)
        let shown = in_home("tee_small", || page_held(&text, 7000, false, false));
        assert!(shown.contains("the needle") && !shown.contains("OUTPUT CUT"), "{}", &shown[..400]);
        assert!(shown.contains("=== FOOTER CONTINUED") && shown.len() <= 7000, "{}", shown.len());
    }

    #[test]
    fn tee_copies_holds_and_releases() {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let tee = Arc::new(OutputTee::new(Box::new(Sink(buf.clone()))));
        if tee.color {
            return;
        }
        let seen = || String::from_utf8(buf.lock().unwrap().clone()).unwrap();
        // Comment (order): the harness holds the tee before the run prints anything; a release writes every part since the last page, so output written before hold() would be written twice, as in Python
        tee.hold(Some(3600.0));
        tee.write("a\n");
        tee.write("b");
        assert_eq!((tee.text(), seen()), ("a\nb".to_string(), String::new()));
        // the r2 paging stubs panic, so release writes the held text unpaged, as Python's except branch does
        tee.release();
        assert_eq!(seen(), "a\nb");
        tee.write("c");
        assert_eq!((tee.text(), seen()), ("a\nbc".to_string(), "a\nbc".to_string()));
        let plain = OutputTee::new(Box::new(Sink(Arc::new(Mutex::new(Vec::new())))));
        plain.write("x");
        plain.release();
        assert_eq!(plain.text(), "x");
        assert_eq!(super::super::probe::line_slice(&["x".into(), "y".into()], -1, 5), "x\ny");
        assert_eq!(footer_start("a\n=== RUN: x ===\nb\n=== THIS SESSION: s ===\nrules"), Some(19));
        assert_eq!(footer_start("=== THIS SESSION: s"), Some(0));
        assert_eq!(footer_start("results only\n"), None);
    }

    #[test]
    fn a_runs_own_cut_replaces_and_names_an_earlier_runs_leftovers() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let now = crate::engine::r4::host::prompt_mark();
        set_run_id("S-2");
        let mut d = json!({"more": "old\n", "more_run": "S-1", "more_mark": "an older prompt"});
        assert!(more_join(&mut d, "new\n").unwrap().contains("4 characters of S-1's results, from an earlier prompt, were still unread and are no longer in @MORE; @MORE S-1 prints that run again"));
        assert_eq!((d["more"].as_str(), d["more_run"].as_str(), d["more_mark"].as_str()), (Some("new\n"), Some("S-2"), Some(now.as_str())));
        let mut d = json!({"more": "old\n", "more_run": "S-1", "more_mark": now});
        assert_eq!(more_join(&mut d, "new\n"), None);
        assert_eq!(d["more"], "new\n=== (cut results of S-1, an earlier run of this prompt, not read yet) ===\nold\n", "this prompt's earlier cut follows the run's own");
        assert_eq!(more_join(&mut d, "more\n"), None);
        assert!(d["more"].as_str().unwrap().starts_with("new\nmore\n=== (cut results of S-1"), "a run's later cut joins its own, ahead of the earlier run's");
        assert!(more_join(&mut json!({"more": "x", "more_mark": "an older prompt"}), "y").unwrap().contains("@MORE runs lists"), "leftovers of no named run are dropped too");
        let mut e = json!({});
        assert_eq!((more_join(&mut e, "z"), e["more"].as_str()), (None, Some("z")));
        set_run_id("");
    }

    #[test]
    fn a_footer_kept_back_by_a_spill_is_cut_to_what_is_left_of_the_budget() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("tee_footer_home_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
        }
        let rules: String = (0..20).map(|i| format!("[L1-R{i}] {}\n", "r".repeat(1400))).collect();
        let footer = format!("=== THIS SESSION: s1 | aim: x ===\n=== RUN TIME: 0.1s ===\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n{rules}=== UNFINISHED WORK: none ===\n");
        let shown = page_held(&footer, 6000, false, false);
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(cut_at_line("ab\ncd\nef", 7), "ab\ncd\n");
        assert_eq!(cut_at_line("ab\ncd\n", 9), "ab\ncd\n");
        assert!(footer.chars().count() > 28000);
        assert!(shown.chars().count() <= 6000 && shown.starts_with("=== THIS SESSION: s1") && shown.contains("=== RULES CONTINUED") && shown.contains("=== UNFINISHED WORK"), "{} chars: {}", shown.chars().count(), &shown[..shown.len().min(400)]);
    }

    // PM-458: a lone @L1_REFRESH wrote 30.9 KB although it cut its results and said so: the budget was counted in characters, while text past ASCII takes up to three bytes each
    #[test]
    fn a_spilled_run_and_its_footer_stay_under_the_budget_in_bytes() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("tee_bytes_home_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
            std::env::remove_var("CLAUDE_CODE_SESSION_ID");
        }
        let buf = Arc::new(Mutex::new(Vec::new()));
        let tee = Arc::new(OutputTee::new(Box::new(Sink(buf.clone()))));
        let color = tee.color;
        if !color {
            tee.hold(Some(3600.0));
            let results: String = (0..400).map(|i| format!("line {i:04} {}\n", "\u{2014}x".repeat(40))).collect();
            tee.write(&results);
            tee.spill();
            let rules: String = (0..30).map(|i| format!("[L1-R{i}] {}\n", "r\u{2014} ".repeat(300))).collect();
            tee.write(&format!("=== THIS SESSION: s1 | aim: x ===\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Restore] given back\n{rules}=== UNFINISHED WORK: none ===\n"));
            tee.release();
        }
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        if color {
            return;
        }
        let out = buf.lock().unwrap().clone();
        let text = String::from_utf8_lossy(&out).to_string();
        assert!(out.len() <= OUTPUT_BUDGET, "{} bytes ({} characters) written past the budget of {}", out.len(), text.chars().count(), OUTPUT_BUDGET);
        assert!(text.contains("=== OUTPUT CUT") && text.contains("[L1-Restore] given back") && text.contains("=== THIS SESSION: s1"), "the cut is said and the footer's head arrives: {}", &text[text.len().saturating_sub(600)..]);
    }

    // PM-407: a refresh after a spill had about 7,000 characters left, while its notes, the given-back texts and the three rule lines split_footer_rules always keeps came to far more, so the whole output passed the host's limit and reached the chat as a 2 KB preview
    #[test]
    fn a_footer_bigger_than_what_a_spill_left_moves_whole_lines_on_and_every_line_comes_once() {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("tee_overflow_home_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
            std::env::remove_var("CLAUDE_CODE_SESSION_ID");
        }
        let notes: Vec<String> = (0..8).map(|i| format!("=== NOTE N{i:03} (the user's): {}===", format!("n{i} ").repeat(400))).collect();
        let kb: Vec<String> = (0..6).map(|i| format!("  KB k{i} (t): {}", format!("k{i} ").repeat(400))).collect();
        let rules: Vec<String> = (0..20).map(|i| format!("[L1-R{i}] {}", format!("r{i} ").repeat(450))).collect();
        let footer = format!("=== THIS SESSION: s1 | aim: x ===\n=== RUN TIME: 0.1s ===\n{}\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n[L1-Restore] given back in full\n{}\n{}\n=== UNFINISHED WORK: none ===\n", notes.join("\n"), kb.join("\n"), rules.join("\n"));
        let mut outs = vec![page_held(&footer, 7000, false, true)];
        for n in 0..12 {
            outs.push(page_held(&format!("=== THIS SESSION: s1 | aim: run {n} ===\n=== RUN TIME: 0.1s ===\n"), OUTPUT_BUDGET, false, true));
        }
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        assert!(footer.chars().count() > 40000);
        assert!(outs[0].chars().count() <= 7000, "the run after a spill wrote {} characters past its 7000: {}", outs[0].chars().count(), &outs[0][..outs[0].len().min(300)]);
        assert!(outs[1..].iter().all(|o| o.chars().count() <= OUTPUT_BUDGET), "a later run passed the budget");
        let all = outs.concat();
        for line in notes.iter().chain(kb.iter()).chain(rules.iter()) {
            assert_eq!(all.matches(line.as_str()).count(), 1, "comes once, whole: {}", &line[..40]);
        }
    }

    /// Runs f with a throwaway harness home, so the spool it reads and writes is its own.
    fn in_home<T>(name: &str, f: impl FnOnce() -> T) -> T {
        let _g = crate::engine::suite_ports::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let home = std::env::temp_dir().join(format!("{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        crate::storage::make_dirs(&home).unwrap();
        let old_home = std::env::var("LLM_HARNESS_HOME").ok();
        #[allow(unused_unsafe)]
        unsafe {
            std::env::set_var("LLM_HARNESS_HOME", &home);
            std::env::remove_var("CLAUDE_CODE_SESSION_ID");
        }
        let r = f();
        #[allow(unused_unsafe)]
        unsafe {
            match &old_home {
                Some(h) => std::env::set_var("LLM_HARNESS_HOME", h),
                None => std::env::remove_var("LLM_HARNESS_HOME"),
            }
        }
        let _ = std::fs::remove_dir_all(&home);
        r
    }

    /// @MORE from the spool, after the "more" and "text" given are saved there.
    fn more_with(more: &str, held: &str) -> String {
        let path = spool_path();
        let mut d = load_json(&path, json!({}));
        d["more"] = json!(more);
        d["text"] = json!(held);
        let _ = save_json(&path, &d);
        let mut d = load_json(&path, json!({}));
        crate::engine::r2::output::more_part(&mut d)
    }

    fn notes_and_rules(changed: Option<usize>) -> (Vec<String>, Vec<String>) {
        let notes = (0..8).map(|i| format!("=== NOTE N{i:03} (the user's): {}===", format!("{}{i} ", if Some(i) == changed { "changed" } else { "n" }).repeat(330))).collect();
        let rules = (0..20).map(|i| format!("[L1-R{i}] {}", format!("r{i} ").repeat(450))).collect();
        (notes, rules)
    }

    // 2026-12-30 (S-12485 to S-12493): after a compaction the notes and the session lists came whole twice in a row: footer lines moved on to the next run were put in front of that run's own footer, which prints them again
    #[test]
    fn a_footer_part_moved_on_is_not_printed_beside_the_same_part_of_the_next_footer() {
        let (notes, rules) = notes_and_rules(None);
        let first = format!("=== THIS SESSION: s1 | aim: x ===\n=== RUN TIME: 0.1s ===\n{}\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n{}\n=== UNFINISHED WORK: none ===\n", notes.join("\n"), rules.join("\n"));
        let again = format!("=== THIS SESSION: s1 | aim: y ===\n=== RUN TIME: 0.2s ===\n{}\n", notes.join("\n"));
        let (a, b) = in_home("tee_twice", || (page_held(&first, 7000, false, true), page_held(&again, 60000, false, true)));
        assert!(a.contains("=== FOOTER CONTINUED"), "the first run moves footer lines on: {}", &a[a.len().saturating_sub(400)..]);
        for n in &notes {
            assert_eq!(b.matches(n.as_str()).count(), 1, "the next run prints {} once", &n[..24]);
        }
        for r in &rules {
            assert_eq!(b.matches(r.as_str()).count(), 1, "a rule that did not fit still comes: {}", &r[..12]);
        }
    }

    // NEVER drop a changed rule, proposal or message as a repeat: a carried part that differs in one character still prints
    #[test]
    fn a_carried_part_that_changed_since_still_prints() {
        let (notes, rules) = notes_and_rules(None);
        let (now, _) = notes_and_rules(Some(7));
        let first = format!("=== THIS SESSION: s1 | aim: x ===\n=== RUN TIME: 0.1s ===\n{}\n=== L1 CONTRACT (standing rules; apply, never echo) ===\n{}\n=== UNFINISHED WORK: none ===\n", notes.join("\n"), rules.join("\n"));
        let again = format!("=== THIS SESSION: s1 | aim: y ===\n=== RUN TIME: 0.2s ===\n{}\n", now.join("\n"));
        let (a, b) = in_home("tee_changed", || (page_held(&first, 7000, false, true), page_held(&again, 60000, false, true)));
        assert!(a.contains("=== FOOTER CONTINUED") && !a.contains(notes[7].as_str()), "the first run moved the last note on");
        assert!(b.contains(notes[7].as_str()) && b.contains(now[7].as_str()), "the carried note and the changed one both print");
    }

    // 2026-12-30: one @MORE gave PM-631 whole several times, while the rules the chat needed stayed behind old cut results
    #[test]
    fn more_gives_the_held_rules_first_and_a_part_once() {
        let msg = "=== PEER MESSAGES FOR THIS SESSION ===\n  [PM-631] from x: the same message\n";
        let part = in_home("tee_more", || {
            let cut = format!("{msg}=== GREP: b ===\n  only the cut holds this\n{msg}=== (cut results of S-1, an earlier run of this prompt, not read yet) ===\n{msg}");
            more_with(&cut, "=== STANDING RULES, CONTINUED (the rest of the L1 CONTRACT above) ===\n[L1-Late] a rule that did not fit\n")
        });
        assert_eq!(part.matches("[PM-631]").count(), 1, "a part comes once in one @MORE: {part}");
        assert!(part.contains("only the cut holds this"), "a cut result keeps what only it holds: {part}");
        let (rule, cut) = (part.find("[L1-Late]"), part.find("only the cut holds this"));
        assert!(rule.is_some() && rule < cut, "the held rules come before the cut results: {part}");
    }

    // leader, PM-818 (2): a chat never sees the output of a run the host moved to the background, so a run's own end counts nothing as printed; only a caller that knows the chat read an output may
    #[test]
    fn a_part_counts_as_printed_only_when_the_chat_is_known_to_have_read_it() {
        let msg = "=== PEER MESSAGES FOR THIS SESSION ===\n  [PM-632] from x: a message\n";
        let again = format!("{msg}=== GREP: c ===\n  x\n");
        let (a, b, c) = in_home("tee_seen", || {
            page_held(&format!("=== GREP: d ===\n{msg}=== THIS SESSION: s1 | aim: x ===\n"), OUTPUT_BUDGET, false, true);
            let a = more_with(&again, "");
            let note = |out: &str| {
                let path = spool_path();
                let mut d = load_json(&path, json!({}));
                note_printed(&mut d, out);
                let _ = save_json(&path, &d);
            };
            note(&format!("=== GREP: d ===\n{msg}"));
            let b = more_with(&again, "");
            note("[L1-Compact] full L1 printed (reason: refresh)\n");
            let c = more_with(&again, "");
            (a, b, c)
        });
        assert!(a.contains("[PM-632]"), "a run's own end does not count its output as read: {a}");
        assert!(!b.contains("[PM-632]"), "known to be read, it is not printed again: {b}");
        assert!(c.contains("[PM-632]"), "after a full rules print it prints again: {c}");
    }

    // leader, PM-818 (1): a script that only waits (@WAIT_MSG, often in the host's background) takes no held part with it and counts nothing as printed
    #[test]
    fn the_listener_takes_no_held_part_and_counts_nothing() {
        use std::sync::atomic::Ordering::SeqCst;
        let wait = &crate::engine::r4b::mainrun::WAIT_ONLY;
        let note = "=== NOTE N009 (the user's): held for the chat ===\n";
        let msg = "=== PEER MESSAGES FOR THIS SESSION ===\n  [PM-633] from x: woke the listener\n";
        let (shown, held, more) = in_home("tee_wait", || {
            let path = spool_path();
            let mut d = load_json(&path, json!({}));
            d["text"] = json!(format!("=== FOOTER, CONTINUED (the end of the footer above) ===\n{note}"));
            let _ = save_json(&path, &d);
            wait.store(true, SeqCst);
            let shown = page_held(&format!("=== WAIT ===\n{msg}=== THIS SESSION: s1 | aim: x ===\n"), OUTPUT_BUDGET, false, true);
            wait.store(false, SeqCst);
            let held = load_json(&path, json!({}))["text"].as_str().unwrap_or("").to_string();
            (shown, held.clone(), more_with(msg, &held))
        });
        assert!(!shown.contains("N009") && held.contains(note), "the held note waits for a run the chat reads: {shown} | {held}");
        assert!(more.contains("[PM-633]") && more.contains("N009"), "what the listener printed still counts as not read: {more}");
    }
}
