// /llm_harness/rust/crates/harness-core/src/engine/r3/msgtext.rs
//! The text of an @MESSAGE as its sender wrote it: the receiver from the front, the known options from the end, and all between byte for byte (leader PM-431).
use regex::Regex;
use std::sync::LazyLock;

static WAIT_RX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^wait\s+(ack|reply|both|none)(?:\s+(\d+(?:\.\d+)?)s?)?$").unwrap());

/// An @MESSAGE argument taken apart: who it goes to, its text as written, and its options.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MessageParts {
    pub to: String,
    pub text: String,
    pub behind_ok: bool,
    /// The wait rule ('none', 'ack', 'reply' or 'both') and its seconds, when the message ends with one.
    pub wait: Option<(String, Option<String>)>,
}

fn is_option(seg: &str) -> bool {
    let s = seg.trim().to_lowercase();
    s == "behind ok" || WAIT_RX.is_match(&s)
}

/// Takes an @MESSAGE argument apart without touching its text.
// Comment (decision): leader PM-431, 2026-12-24: the old split cut the text at every bar and joined it back with ' | ', so a Rust closure sent by one chat reached another as '| a, b |'; only the receiver and the known options ('wait ...', 'behind ok') are bars of the directive, the rest is the sender's text
pub fn message_parts(arg: &str) -> MessageParts {
    let (to, mut rest) = match arg.find('|') {
        Some(i) => (arg[..i].trim().to_string(), &arg[i + 1..]),
        None => (arg.trim().to_string(), ""),
    };
    let mut out = MessageParts { to, ..Default::default() };
    while let Some(i) = rest.find('|') {
        if !rest[..i].trim().eq_ignore_ascii_case("behind ok") {
            break;
        }
        out.behind_ok = true;
        rest = &rest[i + 1..];
    }
    while let Some(i) = rest.rfind('|') {
        let tail = rest[i + 1..].trim().to_lowercase();
        if tail == "behind ok" {
            out.behind_ok = true;
        } else if let (None, Some(c)) = (&out.wait, WAIT_RX.captures(&tail)) {
            out.wait = Some((c[1].to_string(), c.get(2).map(|m| m.as_str().to_string())));
        } else {
            break;
        }
        rest = &rest[..i];
    }
    // Comment (invariant): a block's text starts after the bar's line break (block_arg), so its first line keeps its indentation
    out.text = match rest.strip_prefix('\n') {
        Some(body) => body.trim_end().to_string(),
        None => rest.trim().to_string(),
    };
    out
}

/// An '@MESSAGE <to> [| options]' line that opens a block: no text after the receiver, only options. -> (receiver, the options as written, led by ' |').
pub fn block_opener(arg: &str) -> Option<(String, String)> {
    let (to, rest) = match arg.find('|') {
        Some(i) => (arg[..i].trim(), &arg[i + 1..]),
        None => (arg.trim(), ""),
    };
    if to.is_empty() || to.contains(char::is_whitespace) {
        return None;
    }
    if rest.trim().is_empty() {
        return Some((to.to_string(), String::new()));
    }
    rest.split('|').all(is_option).then(|| (to.to_string(), format!(" |{}", rest.trim_end())))
}

/// The one-line argument a block stands for: the receiver, a bar, the lines (blank ones at either end dropped), and the options.
pub fn block_arg(to: &str, body: &[String], opts: &str) -> String {
    let start = body.iter().position(|l| !l.trim().is_empty()).unwrap_or(body.len());
    let end = body.iter().rposition(|l| !l.trim().is_empty()).map_or(start, |e| e + 1);
    format!("{to} |\n{}{opts}", body[start..end].join("\n"))
}

/// Where the block an opener at `i` starts ends: the line of its @END_MESSAGE, when that comes before the next @MESSAGE.
pub fn block_end(lines: &[String], i: usize) -> Option<usize> {
    let next = lines.get(i + 1..)?.iter().position(|l| l.trim() == "@END_MESSAGE" || l.trim_start().starts_with("@MESSAGE")).map(|k| i + 1 + k)?;
    (lines[next].trim() == "@END_MESSAGE").then_some(next)
}

/// A one-line message and the lines of text right under it, as one message; its options may close the first line or the last. -> (the argument, the index of its last line), or None when no text follows.
// Comment (decision): 2026-12-29: a review of 12 findings was sent without @END_MESSAGE, so only its first line went out and the rest was named as stray lines; text under a message can only be meant for it, so it goes along, up to the next directive
pub fn with_text_below(arg: &str, lines: &[String], i: usize) -> Option<(String, usize)> {
    let below = lines.get(i + 1..)?;
    let end = below.iter().position(|l| l.starts_with('@')).unwrap_or(below.len());
    let last = below[..end].iter().rposition(|l| !l.trim().is_empty())?;
    // Comment (constraint): lines starting with '#' alone are a script's own comments, so they join only a message that goes on in plain text
    if below[..=last].iter().all(|l| l.trim().is_empty() || l.starts_with('#')) {
        return None;
    }
    let first = message_parts(arg);
    let mut opts = String::new();
    if let Some((how, secs)) = &first.wait {
        opts = format!(" | wait {how}{}", secs.as_ref().map_or(String::new(), |s| format!(" {s}")));
    }
    if first.behind_ok {
        opts.push_str(" | behind ok");
    }
    let body: Vec<String> = std::iter::once(first.text).chain(below[..=last].iter().cloned()).collect();
    let end_marker = below.get(end).is_some_and(|l| l.trim() == "@END_MESSAGE");
    Some((block_arg(&first.to, &body, &opts), if end_marker { i + 1 + end } else { i + 1 + last }))
}

/// A message's text in the footer: its first line after the header, every further line indented under it with its own indentation, bars and empty lines kept; past `max` lines it folds and says how much is hidden and how to open it.
// Comment (decision): leader PM-463: a several-line message printed raw started its lines at the footer's left edge, where they read as harness lines (an '=== ' or '@RUN' line of a quoted script); the indent keeps them inside the message
pub fn footer_text(text: &str, id: &str, max: usize) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.len() == 1 {
        return text.to_string();
    }
    let shown = if lines.len() > max { max.saturating_sub(1).max(1) } else { lines.len() };
    let mut out = lines[0].to_string();
    for l in &lines[1..shown] {
        out.push_str("\n      ");
        out.push_str(l);
    }
    if shown < lines.len() {
        out.push_str(&format!("\n      ... {} more line(s) hidden: @MORE {id} prints the whole message", lines.len() - shown));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_footer_keeps_a_messages_lines_inside_it_and_folds_a_long_one() {
        assert_eq!(footer_text("one line | with bars", "M-1", 40), "one line | with bars");
        assert_eq!(footer_text("first\n  indented |a| b\n\n| x | y |", "M-1", 40), "first\n        indented |a| b\n      \n      | x | y |");
        let long: Vec<String> = (1..=50).map(|n| format!("line {n}")).collect();
        let f = footer_text(&long.join("\n"), "PM-7", 40);
        assert_eq!(f.lines().count(), 40);
        assert!(f.ends_with("... 11 more line(s) hidden: @MORE PM-7 prints the whole message") && f.contains("\n      line 39\n"), "{f}");
    }

    #[test]
    fn the_desk_tab_shows_a_message_block_as_text_and_never_as_a_run() {
        let v = crate::engine::r2::deskview::desk_preview("@SESSION s | x\n@MESSAGE lead | wait none\n    let f = |a| a;\n\n@RUN echo inside\n@END_MESSAGE\n@RUN echo outside\n", ".");
        let plain: Vec<String> = v.iter().map(|l| regex::Regex::new("\x1b\\[[0-9;]*m").unwrap().replace_all(l, "").into_owned()).collect();
        assert!(plain.iter().any(|l| l == "        let f = |a| a;") && plain.iter().any(|l| l == "    @RUN echo inside"), "{plain:#?}");
        assert!(plain.iter().any(|l| l.contains("a message of 3 line(s)")), "{plain:#?}");
        assert_eq!(plain.iter().filter(|l| l.contains("RUNS ON THIS COMPUTER")).count(), 1, "only the @RUN outside the message runs: {plain:#?}");
    }

    #[test]
    fn text_under_a_one_line_message_goes_along_and_a_directive_ends_it() {
        let lines = |s: &str| s.split('\n').map(String::from).collect::<Vec<_>>();
        let s = lines("@MESSAGE lead | 12 findings: | wait none\n1. | a bar\n\n# heading\n2. two\n\n@RUN ls");
        let (arg, last) = with_text_below("lead | 12 findings: | wait none", &s, 0).unwrap();
        let m = message_parts(&arg);
        assert_eq!((m.to.as_str(), m.text.as_str(), last), ("lead", "12 findings:\n1. | a bar\n\n# heading\n2. two", 4));
        assert_eq!(m.wait, Some(("none".into(), None)));
        let s = lines("@MESSAGE lead | first\nsecond | wait ack 30\n@END_MESSAGE\n@RUN ls");
        let (arg, last) = with_text_below("lead | first", &s, 0).unwrap();
        let m = message_parts(&arg);
        assert_eq!((m.text.as_str(), m.wait, last), ("first\nsecond", Some(("ack".into(), Some("30".into()))), 2));
        for alone in ["@MESSAGE lead | hi\n@RUN ls\nstray", "@MESSAGE lead | hi\n\n# a comment\n@RUN ls", "@MESSAGE lead | hi"] {
            assert_eq!(with_text_below("lead | hi", &lines(alone), 0), None, "{alone}");
        }
    }

    #[test]
    fn a_one_line_message_keeps_its_bars_and_still_takes_its_options() {
        assert_eq!(message_parts("lead | hi"), MessageParts { to: "lead".into(), text: "hi".into(), ..Default::default() });
        let m = message_parts("x | let f = |a, b| a || b; | wait none");
        assert_eq!((m.to.as_str(), m.text.as_str(), m.wait), ("x", "let f = |a, b| a || b;", Some(("none".into(), None))));
        let m = message_parts("x | behind ok | hi | wait reply 30s");
        assert_eq!((m.text.as_str(), m.behind_ok, m.wait), ("hi", true, Some(("reply".into(), Some("30".into())))));
        assert_eq!(message_parts("x | | a | b |").text, "| a | b |", "a table row stays a table row");
        assert_eq!(message_parts("x|a|b").text, "a|b", "no space is added around a bar");
        assert_eq!(message_parts("x | wait none").text, "wait none", "a text that is only an option word is still the text, as before");
    }

    #[test]
    fn a_block_carries_its_lines_byte_for_byte() {
        let body: Vec<String> = ["", "    let f = |a, b| a || b;", "| col | col |", "|---|---|", "@RUN cargo test", ""].iter().map(|s| s.to_string()).collect();
        let (to, opts) = block_opener("lead | wait none").unwrap();
        let m = message_parts(&block_arg(&to, &body, &opts));
        assert_eq!(m.text, "    let f = |a, b| a || b;\n| col | col |\n|---|---|\n@RUN cargo test");
        assert_eq!((m.to.as_str(), m.wait), ("lead", Some(("none".into(), None))));
        assert_eq!(block_opener("lead"), Some(("lead".into(), String::new())));
        assert_eq!(block_opener("lead | hi"), None, "a line with text is a one-line message");
    }

    #[test]
    fn the_parser_reads_a_block_and_runs_nothing_inside_it() {
        let p = crate::engine::r1::payload::parse_payload("@SESSION s | x\n@MESSAGE lead | wait none\n  let f = |a| a;\n| a | b |\n@RUN echo inside\n@END_MESSAGE\n@MESSAGE lead | hi | there | wait none\n");
        let msgs = p["msgs"].as_array().unwrap();
        assert_eq!(msgs.len(), 2, "{msgs:?}");
        assert_eq!(message_parts(msgs[0][1].as_str().unwrap()).text, "  let f = |a| a;\n| a | b |\n@RUN echo inside");
        assert_eq!(message_parts(msgs[1][1].as_str().unwrap()).text, "hi | there");
        assert!(p.get("runs").and_then(|r| r.as_array()).map_or(true, |r| r.is_empty()), "the @RUN line belongs to the message");
    }
}
