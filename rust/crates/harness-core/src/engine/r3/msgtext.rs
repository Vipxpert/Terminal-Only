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

#[cfg(test)]
mod tests {
    use super::*;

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
