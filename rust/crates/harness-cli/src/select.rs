// /llm_harness/rust/crates/harness-cli/src/select.rs
//! The menu's selector: a list walked with the arrow keys, whose description follows the pointed option, or the same
//! list with numbers where no key can be read (a pipe, a test).

#[cfg(any(windows, test))]
use harness_core::engine::r2::desktui::next_of_key;
use std::io::{BufRead, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Home,
    End,
    Enter,
    Back,
    Quit,
    Char(char),
    Other,
}

#[derive(Debug, Clone, Default)]
pub struct Row {
    pub label: String,
    /// Short live state shown beside the label, such as a count.
    pub note: String,
    pub help: String,
}

impl Row {
    pub fn new(label: impl Into<String>, note: impl Into<String>, help: impl Into<String>) -> Self {
        Row { label: label.into(), note: note.into(), help: help.into() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    At(usize),
    Back,
    Quit,
}

const HELP_LINES: usize = 3;

fn clip(s: &str, width: usize) -> String {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    if flat.chars().count() <= width {
        return flat;
    }
    flat.chars().take(width.saturating_sub(3)).collect::<String>() + "..."
}

fn wrap(text: &str, width: usize, lines: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in text.split_whitespace() {
        let cur = out.last_mut().unwrap();
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > width {
            out.push(word.to_string());
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    if out.len() > lines {
        let rest = out.split_off(lines - 1).join(" ");
        out.push(rest);
    }
    out.resize(lines, String::new());
    out.iter().map(|l| clip(l, width)).collect()
}

/// The whole screen as lines, narrower than cols and shorter than rows (never under one option).
// Comment (invariant): the description box has a fixed height, so the list never jumps as the pointer moves
pub fn render(title: &str, status: &str, list: &[Row], cursor: usize, cols: usize, rows: usize) -> Vec<String> {
    let width = cols.saturating_sub(1).clamp(20, 90);
    let room = rows.saturating_sub(HELP_LINES + 6).max(1);
    let start = (cursor + 1).saturating_sub(room);
    let pad = list.iter().map(|r| r.label.chars().count()).max().unwrap_or(0).min(34);
    let line = "-".repeat(width);
    let mut out = vec![format!("\x1b[1m{}\x1b[0m", clip(&format!(" {title}   {status}"), width)), String::new()];
    for (i, r) in list.iter().enumerate().skip(start).take(room) {
        let text = clip(&format!(" {} {:pad$}  {}", if i == cursor { '>' } else { ' ' }, clip(&r.label, 34), r.note), width);
        let text = text.trim_end();
        out.push(if i == cursor { format!("\x1b[1;36m{text}\x1b[0m") } else { text.to_string() });
    }
    out.push(format!("\x1b[2m{line}\x1b[0m"));
    let help = list.get(cursor).map_or("", |r| r.help.as_str());
    out.extend(wrap(help, width - 1, HELP_LINES).into_iter().map(|l| format!(" {l}").trim_end().to_string()));
    out.push(format!("\x1b[2m{line}\x1b[0m"));
    let more = if list.len() > room { format!("   {}/{}", cursor + 1, list.len()) } else { String::new() };
    out.push(format!("\x1b[2m{}\x1b[0m", clip(&format!(" Up/Down move   Enter open   Esc back   q quit{more}"), width)));
    out
}

/// Where the pointer goes on a key that only moves it. A letter goes to the next option that starts with it.
pub fn step(key: Key, cursor: usize, list: &[Row]) -> usize {
    let n = list.len();
    if n == 0 {
        return 0;
    }
    match key {
        Key::Up => (cursor + n - 1) % n,
        Key::Down => (cursor + 1) % n,
        Key::Home => 0,
        Key::End => n - 1,
        Key::Char(c) => (1..n + 1).map(|d| (cursor + d) % n).find(|i| list[*i].label.to_lowercase().starts_with(c)).unwrap_or(cursor),
        _ => cursor,
    }
}

/// One key from what the console gave: first, then what follows it at once (None when nothing does).
// Comment (invariant): an escape sequence is read to its end and an unknown one dropped whole, so the tail of a terminal's own reply never counts as keys
pub fn decode(first: char, nxt: &mut dyn FnMut() -> Option<char>) -> Key {
    let named = |c: char| match c {
        'A' => Key::Up,
        'B' => Key::Down,
        'C' => Key::Enter,
        'D' => Key::Back,
        'H' => Key::Home,
        'F' => Key::End,
        _ => Key::Other,
    };
    match first {
        '\0' | '\u{e0}' => match nxt() {
            Some('H') => Key::Up,
            Some('P') => Key::Down,
            Some('M') => Key::Enter,
            Some('K') => Key::Back,
            Some('G') => Key::Home,
            Some('O') => Key::End,
            _ => Key::Other,
        },
        '\x1b' => match nxt() {
            None => Key::Back,
            Some('O') => nxt().map_or(Key::Other, named),
            Some('[') => {
                let mut n = 0;
                while let Some(c) = nxt() {
                    if ('@'..='~').contains(&c) {
                        return if n == 0 { named(c) } else { Key::Other };
                    }
                    n += 1;
                }
                Key::Other
            }
            Some(_) => {
                while nxt().is_some() {}
                Key::Other
            }
        },
        '\r' | '\n' => Key::Enter,
        '\x08' | '\x7f' => Key::Back,
        '\x03' | 'q' | 'Q' => Key::Quit,
        c if c.is_alphanumeric() => Key::Char(c.to_ascii_lowercase()),
        _ => Key::Other,
    }
}

#[cfg(windows)]
mod console {
    extern "C" {
        fn _kbhit() -> i32;
        fn _getwch() -> u16;
    }

    fn one() -> char {
        char::from_u32(unsafe { _getwch() } as u32).unwrap_or('\u{fffd}')
    }

    pub fn read_key() -> super::Key {
        let first = one();
        super::decode(first, &mut || super::next_of_key(first, 0.05, &mut || unsafe { _kbhit() } != 0, &mut one))
    }

    pub fn prepare() {
        // Comment (workaround): starting cmd once leaves the console processing ANSI codes, as the older menu does
        let _ = std::process::Command::new("cmd").args(["/c", ""]).status();
    }
}

#[cfg(not(windows))]
mod console {
    use std::process::{Command, Stdio};

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }
    #[cfg(target_os = "linux")]
    type Nfds = std::ffi::c_ulong;
    #[cfg(not(target_os = "linux"))]
    type Nfds = std::ffi::c_uint;
    extern "C" {
        fn poll(fds: *mut PollFd, n: Nfds, timeout: i32) -> i32;
        fn read(fd: i32, buf: *mut u8, n: usize) -> isize;
    }

    fn stty(args: &[&str]) -> Option<String> {
        let o = Command::new("stty").args(args).stdin(Stdio::inherit()).stderr(Stdio::null()).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
    }

    fn one() -> Option<char> {
        let mut b = [0u8];
        (unsafe { read(0, b.as_mut_ptr(), 1) } == 1).then(|| if b[0] < 0x80 { b[0] as char } else { '\u{fffd}' })
    }

    // Comment (invariant): the terminal is raw only while one key is read, so a question or a command run from the menu always finds it as the user left it
    pub fn read_key() -> super::Key {
        let saved = stty(&["-g"]);
        stty(&["-echo", "-icanon", "-isig", "min", "1", "time", "0"]);
        let key = one().map_or(super::Key::Quit, |first| {
            super::decode(first, &mut || {
                let mut p = PollFd { fd: 0, events: 1, revents: 0 };
                if unsafe { poll(&mut p, 1, 50) } > 0 { one() } else { None }
            })
        });
        if let Some(s) = saved {
            stty(&[s.as_str()]);
        }
        key
    }

    pub fn prepare() {}
}

/// The real keyboard as a key source, after making the console ready for it.
pub fn keyboard() -> Box<dyn FnMut() -> Key> {
    console::prepare();
    Box::new(console::read_key)
}

/// The menu's side of the terminal: lists to pick from, questions and output.
pub struct Ui<'a, R, W> {
    pub input: &'a mut R,
    pub out: &'a mut W,
    /// None: numbered lists answered by a typed line.
    pub keys: Option<Box<dyn FnMut() -> Key>>,
}

impl<R: BufRead, W: Write> Ui<'_, R, W> {
    pub fn say(&mut self, line: &str) {
        let _ = writeln!(self.out, "{line}");
    }

    /// Start an action's own page.
    pub fn page(&mut self, title: &str) {
        if self.keys.is_some() {
            let _ = write!(self.out, "\x1b[2J\x1b[H");
        }
        self.say(&format!("=== {title} ==="));
        let _ = self.out.flush();
    }

    /// A typed answer, or None at the end of the input.
    pub fn ask(&mut self, label: &str) -> Option<String> {
        let _ = write!(self.out, "{label}");
        let _ = self.out.flush();
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(n) if n > 0 => Some(line.trim().to_string()),
            _ => None,
        }
    }

    /// A typed answer that is not empty; None means cancelled.
    pub fn ask_text(&mut self, label: &str) -> Option<String> {
        self.ask(&format!("{label} (Enter cancels): ")).filter(|s| !s.is_empty())
    }

    pub fn confirm(&mut self, question: &str) -> bool {
        matches!(self.ask(&format!("{question} [y/N]: ")).unwrap_or_default().to_lowercase().as_str(), "y" | "yes")
    }

    pub fn pause(&mut self) {
        if self.keys.is_some() {
            let _ = self.ask("\n press Enter to go back ");
        }
    }

    pub fn choose(&mut self, title: &str, status: &str, list: &[Row], start: usize) -> Pick {
        if self.keys.is_none() {
            return self.choose_numbered(title, status, list);
        }
        let mut cursor = start.min(list.len().saturating_sub(1));
        // Comment (workaround): a program run from the menu can leave a scroll region behind, so it is reset before drawing
        let _ = write!(self.out, "\x1b[r\x1b[2J");
        loop {
            let (cols, rows) = harness_core::engine::r2::desktui::term_size();
            let mut frame = String::from("\x1b[?25l\x1b[H");
            for l in render(title, status, list, cursor, cols, rows) {
                frame.push_str(&l);
                frame.push_str("\x1b[K\r\n");
            }
            frame.push_str("\x1b[J");
            let _ = write!(self.out, "{frame}");
            let _ = self.out.flush();
            let key = self.keys.as_mut().map_or(Key::Quit, |k| k());
            let done = match key {
                Key::Enter if !list.is_empty() => Some(Pick::At(cursor)),
                Key::Back => Some(Pick::Back),
                Key::Quit => Some(Pick::Quit),
                k => {
                    cursor = step(k, cursor, list);
                    None
                }
            };
            if let Some(p) = done {
                let _ = write!(self.out, "\x1b[?25h");
                let _ = self.out.flush();
                return p;
            }
        }
    }

    fn choose_numbered(&mut self, title: &str, status: &str, list: &[Row]) -> Pick {
        self.say(&format!("\n=== {title}   {status}"));
        for (i, r) in list.iter().enumerate() {
            let note = if r.note.is_empty() { String::new() } else { format!(" [{}]", r.note) };
            self.say(&format!("  {}) {}{note} - {}", i + 1, r.label, r.help));
        }
        loop {
            let Some(a) = self.ask("choose a number, b to go back, q to quit: ") else { return Pick::Quit };
            match a.to_lowercase().as_str() {
                "q" | "quit" | "exit" => return Pick::Quit,
                "b" | "back" | "" => return Pick::Back,
                s => match s.parse::<usize>() {
                    Ok(n) if n >= 1 && n <= list.len() => return Pick::At(n - 1),
                    _ => self.say(&format!("  '{s}' is not on the list")),
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn rows() -> Vec<Row> {
        vec![Row::new("Alpha", "2", "first help"), Row::new("Beta", "", "second help"), Row::new("Gamma", "", "third help")]
    }

    fn visible(l: &str) -> usize {
        let mut n = 0;
        let mut code = false;
        for c in l.chars() {
            match c {
                '\x1b' => code = true,
                'm' if code => code = false,
                _ if !code => n += 1,
                _ => {}
            }
        }
        n
    }

    #[test]
    fn description_follows_the_pointer_and_the_frame_keeps_its_height() {
        let list = rows();
        let a = render("t", "s", &list, 0, 80, 24);
        let b = render("t", "s", &list, 1, 80, 24);
        assert!(a.join("\n").contains("first help") && !a.join("\n").contains("second help"));
        assert!(b.join("\n").contains("second help") && !b.join("\n").contains("first help"));
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn small_windows_scroll_and_never_overflow() {
        let list: Vec<Row> = (0..40).map(|i| Row::new(format!("Option {i} with a rather long label indeed"), "note", "word ".repeat(80))).collect();
        for cursor in [0, 20, 39] {
            let f = render("title", "status", &list, cursor, 40, 14);
            assert!(f.len() < 14, "{}", f.len());
            assert!(f.iter().any(|l| l.contains(&format!("> Option {cursor} "))));
            assert!(f.iter().all(|l| visible(l) < 40));
        }
    }

    #[test]
    fn keys_from_windows_pairs_and_escape_sequences() {
        let key = |s: &str| {
            let mut it = s.chars();
            let first = it.next().unwrap();
            decode(first, &mut || it.next())
        };
        for (s, want) in [("\u{e0}H", Key::Up), ("\u{e0}P", Key::Down), ("\x1b[A", Key::Up), ("\x1bOB", Key::Down), ("\r", Key::Enter), ("\x1b", Key::Back), ("q", Key::Quit), ("\x03", Key::Quit), ("S", Key::Char('s')), ("\x1b[?2026;2$y", Key::Other)] {
            assert_eq!(key(s), want, "{s:?}");
        }
    }

    #[test]
    fn an_arrow_is_one_key_though_windows_does_not_announce_its_second_half() {
        let key = |first: char, code: char| {
            let mut reads = 0;
            let k = decode(first, &mut || {
                next_of_key(first, 0.0, &mut || false, &mut || {
                    reads += 1;
                    code
                })
            });
            (k, reads)
        };
        for first in ['\0', '\u{e0}'] {
            assert_eq!(key(first, 'H'), (Key::Up, 1));
            assert_eq!(key(first, 'P'), (Key::Down, 1));
        }
        assert_eq!(key('\x1b', '['), (Key::Back, 0));
        assert_eq!(key('p', 'x'), (Key::Char('p'), 0));
    }

    #[test]
    fn arrows_wrap_and_letters_jump() {
        let list = rows();
        for (k, from, to) in [(Key::Up, 0, 2), (Key::Down, 2, 0), (Key::Char('g'), 0, 2), (Key::Char('z'), 1, 1)] {
            assert_eq!(step(k, from, &list), to, "{k:?}");
        }
    }

    #[test]
    fn choose_with_keys_and_with_numbers() {
        let (mut input, mut out) = (Cursor::new(Vec::new()), Vec::new());
        let mut script = vec![Key::Down, Key::Enter].into_iter();
        let mut ui = Ui { input: &mut input, out: &mut out, keys: Some(Box::new(move || script.next().unwrap_or(Key::Quit))) };
        assert_eq!(ui.choose("t", "", &rows(), 0), Pick::At(1));
        assert_eq!(ui.choose("t", "", &rows(), 0), Pick::Quit);
        let mut input = Cursor::new(b"9\n3\nb\n".to_vec());
        let mut ui = Ui { input: &mut input, out: &mut out, keys: None };
        for want in [Pick::At(2), Pick::Back, Pick::Quit] {
            assert_eq!(ui.choose("t", "", &rows(), 0), want);
        }
    }
}
