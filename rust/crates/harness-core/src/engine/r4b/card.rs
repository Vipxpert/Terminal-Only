// /llm_harness/rust/crates/harness-core/src/engine/r4b/card.rs
// harness.py 24304-24445: the syntax card, the rules file printed once by the handshake, and the rules print for the chat or agent mode.

use super::stubs::*;
#[allow(unused_imports)]
use super::*;
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::*;
use crate::engine::r3::*;

// Comment (workaround): the card's two long literals are harness.py lines 24325-24418 and 24419-24424, copied verbatim (with @NEW_FILE ... from, under a path header line) into card_directives.txt and card_tail.txt and decoded here as Python decodes them, so the 21,000 characters stay byte for byte without being retyped
const CARD_DIRECTIVES_SRC: &str = include_str!("card_directives.txt");
const CARD_TAIL_SRC: &str = include_str!("card_tail.txt");

/// Python's decoding of the escapes these literals use (\n, \t, \\, \', \"); any other backslash stays as it is.
pub fn py_unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.peek().copied() {
            Some('n') => { out.push('\n'); it.next(); }
            Some('t') => { out.push('\t'); it.next(); }
            Some('\\') => { out.push('\\'); it.next(); }
            Some('\'') => { out.push('\''); it.next(); }
            Some('"') => { out.push('"'); it.next(); }
            _ => out.push('\\'),
        }
    }
    out
}

fn body(src: &str) -> Vec<&str> {
    // the first line is the path header the harness writes into every file
    src.lines().skip(1).collect()
}

/// The text of the card's directive block: the git part is GIT_CARD in git mode, else the @GIT_INIT line.
pub fn card_text(git: bool) -> String {
    let mut s = String::from("Directives:\n");
    s.push_str(&py_unescape(&body(CARD_DIRECTIVES_SRC).join("\n")));
    s.push('\n');
    let tail = body(CARD_TAIL_SRC);
    let first = tail.first().copied().unwrap_or("");
    if git {
        s.push_str(&GIT_CARD);
        s.push_str(crate::engine::r2::githolder::HOLDER_CARD);
    } else {
        let a = first.find("else \"").map(|i| i + 6).unwrap_or(0);
        let b = first.find("\") + \"\"\"").unwrap_or(first.len());
        s.push_str(&py_unescape(&first[a..b]));
    }
    let start = first.find("+ \"\"\"").map(|i| i + 5).unwrap_or(first.len());
    let mut rest = vec![&first[start..]];
    rest.extend(tail.iter().skip(1).copied());
    let joined = rest.join("\n");
    s.push_str(&py_unescape(joined.strip_suffix("\"\"\")").unwrap_or(&joined)));
    s
}

/// The whole payload grammar, printed once per session by the handshake.
pub fn print_card(shell: &str, workspace: &str) {
    let call = harness_call(shell);
    println!("=== SYNTAX CARD (shown once per session; everything else is explained by harness output when it happens) ===");
    println!("Wrap every script in one code fence, exactly like this:");
    if shell == "powershell" {
        println!("  $OutputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); @'");
    } else {
        println!("  {call} << 'HARNESS_EOF'");
    }
    println!("  @SCRIPT [<ACT>: <short title>]                 no number: the harness assigns one and prints [ASSIGNED]");
    println!("  @SESSION <short name> | <this chat's own aim>   the same line on every script of this chat");
    println!("  @SCOPE <aim> | <path or glob>, ...              (optional) the files this session will change; an overlap with another session's scope is refused");
    println!("  @WORKSPACE {workspace}");
    println!("  <directives>");
    if shell == "powershell" {
        println!("  '@ | {call}");
        println!("No payload line may begin with '@.");
    } else {
        println!("  HARNESS_EOF");
        println!("HARNESS_EOF alone on the last line ends the script.");
    }
    println!("{}", card_text(g(&MODE) == "git"));
    println!("Notes are the user's: add, edit or remove them only when the user explicitly asks. They are stored in .llm_harness/notes.md, may ride along with any script, and are not reversed by @UNDO.");
    println!("Inside a fence write {} for three consecutive backticks, {} for a line's leading quote-at (a PowerShell here-string's end, which would end the script's own) and https:// for a URL scheme; all are decoded before matching.", SENT_BT3, SENT_HSEND);
    println!("Lines beginning with '->' in harness output are instructions for your next turn.");
}

/// The whole workflow_commands.txt, printed once by the handshake.
pub fn print_rules_file() {
    let Ok(b) = std::fs::read(g(&RULES_PATH)) else { return };
    let text = String::from_utf8_lossy(&b).replace('\r', "");
    let text = text.trim_matches('\n');
    println!("\n=== WORKFLOW AND RULES (workflow_commands.txt, printed once per chat; the footers repeat the standing rules after every run) ===");
    println!("{}", rules_for_mode(text, agent_mode()));
}

/// workflow_commands.txt without the [L1-Harness] rule of the other mode.
pub fn rules_for_mode(text: &str, agent: bool) -> String {
    // Comment (decision): a live claude-code worker got the chat rule (its fixed 11-part reply) three brief parts before the agent rule that replaces it, and could follow the wrong one in between (2026-12-13)
    let drop = if agent { "`[L1-Harness]` (chat)" } else { "`[L1-Harness]` (agent)" };
    text.split('\n').filter(|l| !l.contains(drop)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn card_bits() {
        let t = card_text(false);
        assert!(t.starts_with("Directives:\n  @GOAL <text>"));
        assert!(t.contains("\n  @AGENT_ALLOW <program>"));
        assert!(t.contains("  @GIT_INIT [Name <email>]") && t.contains("even in the same script\nScopes: TOP | EOF"));
        assert!(t.contains("write |-- and \\-- connectors"));
        assert!(t.ends_with("comment as its first line automatically."));
        // Comment (decision): card_directives.txt grew by +9 chars replacing "on this machine" with "in .llm_harness/git.json" for single-state work_mode (frozen harness.py reference, N035).
        assert!(t.contains("in .llm_harness/git.json"));
        // Comment (decision): and by +554 for @RELEASE and the wording of @SCOPE and @ROLE (2026-12-22)
        assert!(t.contains("@RELEASE"));
        // Comment (decision): and by +52 for a swarm worker's model in @SPLIT and @BRAKE (2026-12-22)
        assert!(t.contains("run <host>[:<model>]") && t.contains("'| model <model>'"));
        // Comment (decision): and by +99 for '| reopen' in @SPLIT, which brings a closed worker back (2026-12-22)
        assert!(t.contains("'| reopen' instead brings a closed worker back"));
        // Comment (decision): and by +277 for the @CONFIRM line (2026-12-22)
        assert!(t.contains("\n  @CONFIRM <reason> ... @END_CONFIRM"));
        // Comment (decision): @TEAM and @DESK had no line, so @HELP said no such directive (2026-12-22); @TEXT_REPLACE takes several lines
        // Comment (decision): and by the '@HANDSHAKE <session>' line, which prints an unclaimed session's first script again (PM-223, 2026-12-23)
        let added: usize = ["  @TEAM ", "  @GROUP ", "  @DESK ", "  @HANDSHAKE <session>", "  @SAID ", "  @SESSION_NAME ", "  @CONTEXT held "].iter().map(|d| t.lines().find(|l| l.starts_with(d)).unwrap().chars().count() + 1).sum::<usize>() + "exact text of one or more lines, whose first and last may be part of a line".len() - "one line of text each".len();
        // Comment (decision): +117 for @XREF intelligence providers (f77e667b, 2026-12-24) and +83 for @REDO/@DROP shorthand (33fe321d, 2026-12-24), +157 for copying from another project (@NEW_FILE ... from, === NEW FROM ===; 511809c0)
        // Comment (decision): +73 for '| desk' in @WAIT_MSG inbox, which wakes a chat on the user's key (2026-12-28)
        // Comment (decision): +83 for the third work mode, one-machine (2026-12-29)
        assert!(t.contains("@WORK_MODE one-machine | solo | collab"));
        assert_eq!(t.chars().count() - added, 83 + 73 + 781 + 22177 + 99 + 277 + 117 + 83 + 157 + t.lines().find(|l| l.starts_with("  @PREFETCH ")).unwrap().chars().count() + 1 + "; '@MORE runs' lists this chat's finished runs and '@MORE S-<n> [| <part>]' prints what one printed, such as a run the host moved to the background".len() + t.lines().find(|l| l.starts_with("  @DUTY <state>")).unwrap().chars().count() + 1 + 111 /* the conditions of @SCOPE_END, @SESSION_END and @MESSAGE (2026-12-22) */ + "  @GIT_INIT [Name <email>]                        makes this folder a git repository (main, default .gitignore, numbering and undo carried over, optional identity for this repository only); other git directives work from then on, even in the same script\n".chars().count() + ", its text kept as written, bars too (a longer one: '@MESSAGE <to> [| wait none]', its lines, then '@END_MESSAGE')".len() /* the exact text and block form of @MESSAGE (PM-431, 2026-12-24) */);
        assert_eq!(py_unescape(r"a\nb\\c\x"), "a\nb\\c\\x");
        assert_eq!(rules_for_mode("x\n`[L1-Harness]` (chat) y\nz", true), "x\nz");
    }
}
