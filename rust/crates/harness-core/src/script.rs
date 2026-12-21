// /llm_harness/rust/crates/harness-core/src/script.rs
//! Declarative `@SCRIPT` payload parser for `llm_harness`.

use crate::hunk::unescape_unicode_tokens;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptHeader {
    pub action_letters: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HunkBody {
    Replace(String),
    LineEdits(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Directive {
    Workspace(String),
    Session { name: String, aim: String },
    Scope { aim: String, paths: Vec<String> },
    ScopeEnd(Option<String>),
    SessionEnd(Option<String>),
    File(String),
    Hunk {
        scope: String,
        label: String,
        old: String,
        body: HunkBody,
    },
    NewFile { path: String, content: String },
    NewFileFrom {
        path: String,
        src: String,
        start: String,
        stop: String,
    },
    TextReplace {
        path: String,
        old: String,
        new: String,
    },
    Redo {
        num: u64,
        corrections: Vec<(String, String)>,
    },
    DeleteFile(String),
    Rename { from: String, to: String },
    Run(String),
    RunAlways(String),
    RunBlock(String),
    Probe { path: String, mode: String, arg: String },
    Grep { pattern: String, filter: Option<String> },
    Find { pattern: String, filter: Option<String> },
    ListDir { path: String, all: bool },
    ListRecursive { path: String, all: bool },
    GitStatus,
    GitCommit { message: String, paths: Vec<String> },
    Desk(String),
    RuleGo(String),
    NoteAdd(String),
    NoteRemove(String),
    Tree(String),
    Help(String),
    Team { action: String, lines: Vec<String> },
    Prefetch { session: String, lines: Vec<String> },
    Other { name: String, rest: String },
}

/// Returns `true` only for strictly read-only directives permitted inside `@PREFETCH ... @END_PREFETCH`.
pub fn is_readonly_prefetch_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("@PROBE ")
        || t.starts_with("@GREP ")
        || t.starts_with("@FIND ")
        || t.starts_with("@LIST_DIR ")
        || t.starts_with("@LIST_RECURSIVE ")
        || t.starts_with("@XREF ")
        || t == "@GIT_STATUS"
        || t.starts_with("@KB ")
        || t.starts_with("@TREE check")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    pub header: Option<ScriptHeader>,
    pub directives: Vec<Directive>,
}

fn parse_header(line: &str) -> Option<ScriptHeader> {
    let rest = line.strip_prefix("@SCRIPT")?.trim();
    if rest.starts_with('[') && rest.ends_with(']') {
        let inner = &rest[1..rest.len() - 1];
        if let Some((letters, title)) = inner.split_once(':') {
            return Some(ScriptHeader {
                action_letters: letters.trim().to_string(),
                title: title.trim().to_string(),
            });
        }
    }
    Some(ScriptHeader {
        action_letters: String::new(),
        title: rest.to_string(),
    })
}

/// Parse a harness script payload into a structured `Script`.
pub fn parse_script(input: &str) -> Result<Script, String> {
    let lines: Vec<&str> = input.lines().map(|l| l.trim_end_matches('\r')).collect();
    let mut header = None;
    let mut directives = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed.starts_with("@SCRIPT") && header.is_none() {
            header = parse_header(trimmed);
            i += 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("@WORKSPACE ") {
            directives.push(Directive::Workspace(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@SESSION ") {
            let (name, aim) = rest
                .split_once('|')
                .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                .unwrap_or_else(|| (rest.trim().to_string(), String::new()));
            directives.push(Directive::Session { name, aim });
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@SCOPE ") {
            let (aim, paths) = match rest.split_once('|') {
                Some((a, p)) => (
                    a.trim().to_string(),
                    p.split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                ),
                None => (rest.trim().to_string(), Vec::new()),
            };
            directives.push(Directive::Scope { aim, paths });
            i += 1;
        } else if trimmed == "@SCOPE_END" || trimmed.starts_with("@SCOPE_END ") {
            let arg = trimmed.strip_prefix("@SCOPE_END").unwrap().trim();
            directives.push(Directive::ScopeEnd(if arg.is_empty() {
                None
            } else {
                Some(arg.to_string())
            }));
            i += 1;
        } else if trimmed == "@SESSION_END" || trimmed.starts_with("@SESSION_END ") {
            let arg = trimmed.strip_prefix("@SESSION_END").unwrap().trim();
            directives.push(Directive::SessionEnd(if arg.is_empty() {
                None
            } else {
                Some(arg.to_string())
            }));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@FILE ") {
            directives.push(Directive::File(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@HUNK ") {
            let (scope, label) = rest
                .split_once('|')
                .map(|(a, b)| (a.trim().to_string(), b.trim().to_string()))
                .unwrap_or_else(|| (rest.trim().to_string(), String::new()));
            i += 1;
            let mut old_lines = Vec::new();
            let mut new_lines = Vec::new();
            let mut mode = 0u8; // 0=before OLD, 1=OLD, 2=NEW, 3=LINE EDITS
            let mut closed = false;
            while i < lines.len() {
                let l = lines[i];
                let t = l.trim();
                if t == "=== OLD ===" || t == "---" {
                    mode = 1;
                } else if t == "=== NEW ===" || t == "+++" {
                    mode = 2;
                } else if t == "=== LINE EDITS ===" {
                    mode = 3;
                } else if t == "=== END ===" || (t == "===" && mode >= 2) {
                    closed = true;
                    i += 1;
                    break;
                } else if mode == 1 {
                    old_lines.push(unescape_unicode_tokens(l));
                } else if mode == 2 || mode == 3 {
                    new_lines.push(unescape_unicode_tokens(l));
                }
                i += 1;
            }
            if !closed {
                return Err(format!("unclosed @HUNK '{label}'"));
            }
            let body = if mode == 3 {
                HunkBody::LineEdits(new_lines)
            } else {
                HunkBody::Replace(new_lines.join("\n"))
            };
            directives.push(Directive::Hunk {
                scope,
                label,
                old: old_lines.join("\n"),
                body,
            });
        } else if let Some(rest) = trimmed.strip_prefix("@NEW_FILE ") {
            let rest_t = rest.trim();
            if let Some((dst, tail)) = rest_t.split_once(" from ") {
                let parts: Vec<&str> = tail.split('|').map(|s| s.trim()).collect();
                let src = parts.first().copied().unwrap_or("").to_string();
                let start = parts.get(1).copied().unwrap_or("").to_string();
                let stop = parts.get(2).copied().unwrap_or("").to_string();
                directives.push(Directive::NewFileFrom {
                    path: dst.trim().to_string(),
                    src,
                    start,
                    stop,
                });
                i += 1;
            } else {
                let path = rest_t.to_string();
                i += 1;
                let mut buf = Vec::new();
                let mut closed = false;
                while i < lines.len() {
                    if lines[i].trim() == "@END_NEW_FILE" {
                        closed = true;
                        i += 1;
                        break;
                    }
                    buf.push(unescape_unicode_tokens(lines[i]));
                    i += 1;
                }
                if !closed {
                    return Err(format!("unclosed @NEW_FILE '{path}'"));
                }
                directives.push(Directive::NewFile {
                    path,
                    content: buf.join("\n") + "\n",
                });
            }
        } else if let Some(rest) = trimmed.strip_prefix("@TEXT_REPLACE ") {
            let path = rest.trim().to_string();
            i += 1;
            let mut old_lines = Vec::new();
            let mut new_lines = Vec::new();
            let mut mode = 0u8;
            let mut closed = false;
            while i < lines.len() {
                let l = lines[i];
                let t = l.trim();
                if t == "=== OLD ===" || t == "---" {
                    mode = 1;
                } else if t == "=== NEW ===" || t == "+++" {
                    mode = 2;
                } else if t == "=== END ===" || (t == "===" && mode == 2) {
                    closed = true;
                    i += 1;
                    break;
                } else if mode == 1 {
                    old_lines.push(unescape_unicode_tokens(l));
                } else if mode == 2 {
                    new_lines.push(unescape_unicode_tokens(l));
                }
                i += 1;
            }
            if !closed {
                return Err(format!("unclosed @TEXT_REPLACE '{path}'"));
            }
            directives.push(Directive::TextReplace {
                path,
                old: old_lines.join("\n"),
                new: new_lines.join("\n"),
            });
        } else if let Some(rest) = trimmed.strip_prefix("@REDO ") {
            let num: u64 = rest
                .trim()
                .parse()
                .map_err(|_| format!("invalid @REDO script number: {rest}"))?;
            i += 1;
            let mut corrections = Vec::new();
            while i < lines.len() && lines[i].trim() == "--- [OLD TEXT] ---" {
                i += 1;
                let mut old_l = Vec::new();
                let mut new_l = Vec::new();
                let mut in_new = false;
                let mut closed = false;
                while i < lines.len() {
                    let l = lines[i];
                    let t = l.trim();
                    if t == "+++ [NEW TEXT] +++" {
                        in_new = true;
                    } else if t == "=== [END TEXT] ===" {
                        closed = true;
                        i += 1;
                        break;
                    } else if in_new {
                        new_l.push(l);
                    } else {
                        old_l.push(l);
                    }
                    i += 1;
                }
                if !closed {
                    return Err(format!("unclosed @REDO {num} correction block"));
                }
                corrections.push((old_l.join("\n"), new_l.join("\n")));
            }
            directives.push(Directive::Redo { num, corrections });
        } else if trimmed == "@RUN_BLOCK" {
            i += 1;
            let mut buf = Vec::new();
            let mut closed = false;
            while i < lines.len() {
                if lines[i].trim() == "@END_RUN_BLOCK" {
                    closed = true;
                    i += 1;
                    break;
                }
                buf.push(lines[i].to_string());
                i += 1;
            }
            if !closed {
                return Err("unclosed @RUN_BLOCK".to_string());
            }
            directives.push(Directive::RunBlock(buf.join("\n")));
        } else if let Some(rest) = trimmed.strip_prefix("@GIT_COMMIT ") {
            let message = rest.trim().to_string();
            i += 1;
            let mut paths = Vec::new();
            let mut closed = false;
            while i < lines.len() {
                let t = lines[i].trim();
                if t == "@END_GIT_COMMIT" {
                    closed = true;
                    i += 1;
                    break;
                }
                if !t.is_empty() {
                    paths.push(t.to_string());
                }
                i += 1;
            }
            if !closed {
                return Err(format!("unclosed @GIT_COMMIT '{message}'"));
            }
            directives.push(Directive::GitCommit { message, paths });
        } else if let Some(rest) = trimmed.strip_prefix("@DELETE_FILE ") {
            directives.push(Directive::DeleteFile(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@RENAME ") {
            let (from, to) = rest
                .split_once("->")
                .ok_or_else(|| format!("invalid @RENAME syntax: {rest}"))?;
            directives.push(Directive::Rename {
                from: from.trim().to_string(),
                to: to.trim().to_string(),
            });
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@RUN_ALWAYS ") {
            directives.push(Directive::RunAlways(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@RUN ") {
            directives.push(Directive::Run(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@PROBE ") {
            let parts: Vec<&str> = rest.splitn(3, '|').map(|s| s.trim()).collect();
            if parts.len() < 3 {
                return Err(format!("invalid @PROBE syntax: {rest}"));
            }
            directives.push(Directive::Probe {
                path: parts[0].to_string(),
                mode: parts[1].to_string(),
                arg: parts[2].to_string(),
            });
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@GREP ") {
            let (pattern, filter) = match rest.split_once('|') {
                Some((p, f)) => (p.trim().to_string(), Some(f.trim().to_string())),
                None => (rest.trim().to_string(), None),
            };
            directives.push(Directive::Grep { pattern, filter });
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@FIND ") {
            let (pattern, filter) = match rest.split_once('|') {
                Some((p, f)) => (p.trim().to_string(), Some(f.trim().to_string())),
                None => (rest.trim().to_string(), None),
            };
            directives.push(Directive::Find { pattern, filter });
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@LIST_DIR ") {
            let (p, all) = match rest.split_once('|') {
                Some((a, b)) => (a.trim().to_string(), b.trim().eq_ignore_ascii_case("all")),
                None => (rest.trim().to_string(), false),
            };
            directives.push(Directive::ListDir { path: p, all });
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@LIST_RECURSIVE ") {
            let (p, all) = match rest.split_once('|') {
                Some((a, b)) => (a.trim().to_string(), b.trim().eq_ignore_ascii_case("all")),
                None => (rest.trim().to_string(), false),
            };
            directives.push(Directive::ListRecursive { path: p, all });
            i += 1;
        } else if trimmed == "@GIT_STATUS" {
            directives.push(Directive::GitStatus);
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@DESK ") {
            directives.push(Directive::Desk(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@RULE_GO ") {
            directives.push(Directive::RuleGo(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@NOTE_ADD ") {
            directives.push(Directive::NoteAdd(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@NOTE_REMOVE ") {
            directives.push(Directive::NoteRemove(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@TREE ") {
            directives.push(Directive::Tree(rest.trim().to_string()));
            i += 1;
        } else if let Some(rest) = trimmed.strip_prefix("@HELP ") {
            directives.push(Directive::Help(rest.trim().to_string()));
            i += 1;
        } else if trimmed == "@TEAM" || trimmed.starts_with("@TEAM ") {
            let rest = trimmed.strip_prefix("@TEAM").unwrap_or("").trim();
            let action = if rest.is_empty() {
                "show".to_string()
            } else {
                rest.to_string()
            };
            i += 1;
            let mut block_lines = Vec::new();
            if action == "propose" || action.starts_with("propose ") {
                let mut closed = false;
                while i < lines.len() {
                    let t = lines[i].trim();
                    if t == "@END_TEAM" {
                        closed = true;
                        i += 1;
                        break;
                    }
                    if !t.is_empty() && !t.starts_with('#') {
                        block_lines.push(unescape_unicode_tokens(t));
                    }
                    i += 1;
                }
                if !closed {
                    return Err("unclosed @TEAM propose block (missing @END_TEAM)".to_string());
                }
            }
            directives.push(Directive::Team {
                action,
                lines: block_lines,
            });
        } else if let Some(rest) = trimmed.strip_prefix("@PREFETCH ") {
            let session = rest.trim().to_string();
            if session.is_empty() {
                return Err("@PREFETCH requires a target session name".to_string());
            }
            i += 1;
            let mut block_lines = Vec::new();
            let mut closed = false;
            while i < lines.len() {
                let t = lines[i].trim();
                if t == "@END_PREFETCH" {
                    closed = true;
                    i += 1;
                    break;
                }
                if !t.is_empty() && !t.starts_with('#') {
                    let unescaped = unescape_unicode_tokens(t);
                    if !is_readonly_prefetch_line(&unescaped) {
                        return Err(format!(
                            "@PREFETCH allows read-only directives only (@PROBE/@GREP/@FIND/@LIST_DIR/@LIST_RECURSIVE/@XREF/@GIT_STATUS/@KB/@TREE check); refused: {unescaped}"
                        ));
                    }
                    block_lines.push(unescaped);
                }
                i += 1;
            }
            if !closed {
                return Err(format!("unclosed @PREFETCH '{session}' (missing @END_PREFETCH)"));
            }
            directives.push(Directive::Prefetch {
                session,
                lines: block_lines,
            });
        } else if trimmed.starts_with('@') {
            let (name, rest) = trimmed
                .split_once(' ')
                .map(|(a, b)| (a.to_string(), b.trim().to_string()))
                .unwrap_or_else(|| (trimmed.to_string(), String::new()));
            directives.push(Directive::Other { name, rest });
            i += 1;
        } else {
            return Err(format!("unexpected non-directive line {}: {}", i + 1, trimmed));
        }
    }

    Ok(Script { header, directives })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hybrid_script_with_hunk_and_commit() {
        let src = r#"@SCRIPT [CG: test script]
@SESSION worker | aim
@FILE /a.txt
@HUNK TOP | edit a
=== OLD ===
hello
=== NEW ===
world
=== END ===
@GIT_COMMIT feat(a): update a
/a.txt
@END_GIT_COMMIT
"#;
        let parsed = parse_script(src).unwrap();
        assert_eq!(parsed.header.as_ref().unwrap().action_letters, "CG");
        assert_eq!(parsed.directives.len(), 4);
    }

    #[test]
    fn parses_team_propose_and_show_directives() {
        let src = "@SCRIPT [P: team]\n@TEAM propose Port M3\nnew port-git | worker | claude-code | port git ops | rust/crates/harness-git/**\nreuse idle-1 | qa | codex | run tests\n@END_TEAM\n@TEAM show\n";
        let parsed = parse_script(src).unwrap();
        assert_eq!(parsed.directives.len(), 2);
        match &parsed.directives[0] {
            Directive::Team { action, lines } => {
                assert_eq!(action, "propose Port M3");
                assert_eq!(lines.len(), 2);
            }
            other => panic!("expected Directive::Team, got {other:?}"),
        }
        assert_eq!(
            parsed.directives[1],
            Directive::Team {
                action: "show".to_string(),
                lines: Vec::new()
            }
        );
    }

    #[test]
    fn parses_readonly_prefetch_and_refuses_mutations() {
        let ok = "@SCRIPT [P: split]\n@PREFETCH worker-2\n@PROBE /README.md | Lines | 1-10\n@GIT_STATUS\n@END_PREFETCH\n";
        let parsed = parse_script(ok).unwrap();
        assert_eq!(
            parsed.directives[0],
            Directive::Prefetch {
                session: "worker-2".to_string(),
                lines: vec![
                    "@PROBE /README.md | Lines | 1-10".to_string(),
                    "@GIT_STATUS".to_string(),
                ],
            }
        );

        let bad = "@SCRIPT [P: bad]\n@PREFETCH worker-2\n@RUN rm -rf /\n@END_PREFETCH\n";
        let err = parse_script(bad).unwrap_err();
        assert!(err.contains("read-only directives only"), "{err}");
    }

    #[test]
    fn parses_text_replace_new_file_from_and_redo() {
        let src = concat!(
            "@TEXT_REPLACE /README.md\n",
            "=== OLD ===\nfoo\n=== NEW ===\nbar\n=== END ===\n",
            "@NEW_FILE /copy.py from /orig.py | 1 | 10\n",
            "@REDO 42\n",
            "--- [OLD TEXT] ---\nbad\n+++ [NEW TEXT] +++\ngood\n=== [END TEXT] ===\n"
        );
        let parsed = parse_script(src).unwrap();
        assert_eq!(parsed.directives.len(), 3);
        assert!(matches!(&parsed.directives[0], Directive::TextReplace { path, old, new } if path == "/README.md" && old == "foo" && new == "bar"));
        assert!(matches!(&parsed.directives[1], Directive::NewFileFrom { path, src, start, stop } if path == "/copy.py" && src == "/orig.py" && start == "1" && stop == "10"));
        assert!(matches!(&parsed.directives[2], Directive::Redo { num: 42, corrections } if corrections == &[("bad".to_string(), "good".to_string())]));
    }
}
