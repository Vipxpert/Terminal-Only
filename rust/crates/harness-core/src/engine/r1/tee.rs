// /llm_harness/rust/crates/harness-core/src/engine/r1/tee.rs
//! harness.py L6505-6632: OutputTee (copies a run's output for replays, holds it and pages it under the host's output limit), OUTPUT_BUDGET and HOLD_MAX_S.

use super::io::{load_json, save_json};
use super::pyos::os_path_dirname;
use super::stubs::{cut_results, hold_max_s, page_output, paint_line, split_footer_rules, spool_path};
use serde_json::{json, Value};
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
    // Python's self.lock exists once hold() ran
    locked: bool,
    held: bool,
    hold_s: f64,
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

/// The try body of _page: page the text against the spool, cut the results, note unread ones, and save what waits.
fn page_spool(text: &str, budget: usize, force: bool, part: bool) -> String {
    let path = spool_path();
    let mut data = load_json(&path, json!({}));
    if !data.is_object() {
        data = json!({});
    }
    let spool = data.get("text").and_then(Value::as_str).unwrap_or("").to_string();
    let (shown, mut rest) = page_output(text, &spool, Some(budget), force, part);
    // Comment (order): a spill happens mid-run, before the footer exists, so only a finished run's results are cut
    let (mut shown, more) = if force { (shown, None) } else { cut_results(&shown, Some(budget)) };
    // Comment (workaround): 2026-12-13: after a compaction the rules print pushed a probe's result behind @MORE, and a chat that did not send @MORE never saw it, while the next cut run overwrote it; unread results now stay saved, a later cut joins them, and every finished run says they wait
    let pending = if force { String::new() } else { data.get("more").and_then(Value::as_str).unwrap_or("").to_string() };
    // Comment (decision): the same notice led every run of a chat for hours (2026-12-22); it is said once for each amount that waits, so a new cut or a part read says it again
    let waits = pending.chars().count() as u64;
    let tell = !pending.is_empty() && !shown.contains("\n=== MORE (") && data.get("told").and_then(Value::as_u64) != Some(waits);
    if tell {
        let first = shown.find('\n').map_or(0, |i| i + 1);
        shown = format!("{}=== UNREAD: {} characters of an earlier run's cut results still wait; send @MORE for them before you rely on what that run did ===\n{}", &shown[..first], pending.chars().count(), &shown[first..]);
    }
    if !force {
        let (s, late) = split_footer_rules(&shown, Some(budget));
        shown = s;
        if !late.is_empty() {
            rest = late + &rest;
        }
    }
    if rest != spool || more.is_some() || tell {
        if tell {
            data["told"] = json!(waits);
        }
        data["text"] = json!(rest);
        data["at"] = json!(now());
        if let Some(more) = more {
            data["more"] = json!(if pending.is_empty() { more } else { format!("{}=== (the results cut from a later run) ===\n{}", pending, more) });
        }
        std::fs::create_dir_all(os_path_dirname(&path)).unwrap_or_else(|e| panic!("OSError: {}", e));
        save_json(&path, &data);
    }
    shown
}

impl OutputTee {
    pub fn new(stream: Box<dyn Write + Send>) -> Self {
        // Comment (decision): only a run the desk tab starts sets LLM_HARNESS_COLOR; the colour goes to the screen line by line, while text() (replays, the record the chat reads) stays plain
        let color = std::env::var("LLM_HARNESS_COLOR").map_or(false, |v| v == "1");
        let st = TeeState { parts: Vec::new(), sent: 0, spent: 0, kept: String::new(), pending: String::new(), locked: false, held: false, hold_s: HOLD_MAX_S };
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
        let mut st = self.st.lock().unwrap();
        if !st.locked {
            return;
        }
        if st.held {
            st.held = false;
            let part = st.spent == 0;
            self._page(&mut st, false, part);
        }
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
        let shown = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| page_spool(&text, budget, force, part))).unwrap_or_else(|_| text.clone());
        st.spent += shown.chars().count();
        self.out(&shown);
        let _ = self.stream.lock().unwrap().flush();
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
}
