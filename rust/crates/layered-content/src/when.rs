// /llm_harness/rust/crates/layered-content/src/when.rs
//! Hybrid boolean exit evaluator: combines host code signals and AI-reported `words`
//! using `all`, `any`, `none`, `xor`, and `not` (up to 2 list levels deep).

use crate::engine::py_str;
use serde_json::Value;

pub const WHEN_KEYS: &[&str] = &["any", "none", "words", "all", "xor", "not"];
const WHEN_LISTS: usize = 2;

fn node(w: &Value) -> Option<(&str, &Value)> {
    w.as_object()
        .filter(|m| m.len() == 1)
        .and_then(|m| m.iter().next())
        .map(|(k, v)| (k.as_str(), v))
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// False for the plain single-level forms: `{"words": "..."}`, `{"any": ["sig"]}`, `{"none": ["sig"]}`.
pub fn when_compound(w: &Value) -> bool {
    match node(w) {
        Some(("words", _)) => false,
        Some(("any" | "none", v)) => items(v).iter().any(Value::is_object),
        _ => true,
    }
}

fn leaves(w: &Value, signals: &mut Vec<String>, words: &mut Vec<String>) {
    match (w.as_str(), node(w)) {
        (Some(s), _) => signals.push(s.to_string()),
        (_, Some(("words", v))) => words.push(py_str(v)),
        (_, Some(("not", v))) => leaves(v, signals, words),
        (_, Some((_, v))) => items(v).iter().for_each(|x| leaves(x, signals, words)),
        _ => {}
    }
}

/// All signal names referenced anywhere in `w`.
pub fn when_signals(w: &Value) -> Vec<String> {
    let (mut s, mut t) = (Vec::new(), Vec::new());
    leaves(w, &mut s, &mut t);
    s
}

/// All AI-reported `words` texts referenced anywhere in `w`.
pub fn when_words(w: &Value) -> Vec<String> {
    let (mut s, mut t) = (Vec::new(), Vec::new());
    leaves(w, &mut s, &mut t);
    t
}

/// Evaluate `w` against a host signal callback (`None` = unknown/not yet observed) and reported `said` words.
pub fn when_eval(w: &Value, sig: &dyn Fn(&str) -> Option<bool>, said: &[String]) -> Option<bool> {
    if let Some(s) = w.as_str() {
        return sig(s);
    }
    let (k, v) = node(w)?;
    if k == "words" {
        return Some(said.contains(&py_str(v)));
    }
    if k == "not" {
        return when_eval(v, sig, said).map(|b| !b);
    }
    let vals: Vec<Option<bool>> = items(v).iter().map(|x| when_eval(x, sig, said)).collect();
    let yes = vals.iter().filter(|x| **x == Some(true)).count();
    let unknown = vals.contains(&None);
    let any = if yes > 0 {
        Some(true)
    } else if unknown {
        None
    } else {
        Some(false)
    };
    match k {
        "any" => any,
        "none" => any.map(|b| !b),
        "all" => {
            if vals.contains(&Some(false)) {
                Some(false)
            } else if unknown {
                None
            } else {
                Some(true)
            }
        }
        "xor" => {
            if yes > 1 {
                Some(false)
            } else if unknown {
                None
            } else {
                Some(yes == 1)
            }
        }
        _ => None,
    }
}

/// Human-readable rendering of `w`.
pub fn when_text(w: &Value) -> String {
    let Some((k, v)) = node(w) else { return py_str(w) };
    let part = |x: &Value| {
        if node(x).map_or(false, |(k, v)| ["all", "any"].contains(&k) && items(v).len() > 1) {
            format!("({})", when_text(x))
        } else {
            when_text(x)
        }
    };
    let join = |sep: &str| items(v).iter().map(part).collect::<Vec<_>>().join(sep);
    match k {
        "words" => format!("\"{}\"", py_str(v)),
        "not" => format!("not {}", part(v)),
        "all" => join(" and "),
        "any" => join(" or "),
        "xor" => format!("exactly one of ({})", join(", ")),
        _ => format!("none of ({})", join(", ")),
    }
}

/// Diagnostic string of what still needs to change for `w` to become `want` (`""` when already `want`).
pub fn when_open(w: &Value, want: bool, sig: &dyn Fn(&str) -> Option<bool>, said: &[String]) -> String {
    if when_eval(w, sig, said) == Some(want) {
        return String::new();
    }
    if let Some(s) = w.as_str() {
        return format!("signal({})={}", s, !want);
    }
    let Some((k, v)) = node(w) else { return String::new() };
    let join = |to: bool, sep: &str| {
        let parts: Vec<String> = items(v)
            .iter()
            .map(|x| when_open(x, to, sig, said))
            .filter(|t| !t.is_empty())
            .collect();
        let many = parts.len() > 1;
        parts
            .into_iter()
            .map(|t| if many && sep == " and " && t.contains(" or ") { format!("({t})") } else { t })
            .collect::<Vec<_>>()
            .join(sep)
    };
    match (k, want) {
        ("words", _) => format!("\"{}\"{}", py_str(v), if want { " not reported" } else { " reported" }),
        ("not", _) => when_open(v, !want, sig, said),
        ("all", true) => join(true, " and "),
        ("any", false) | ("none", true) => join(false, " and "),
        ("any", true) | ("none", false) => join(true, " or "),
        ("all", false) => join(false, " or "),
        _ => format!("{}={}", when_text(w), !want),
    }
}

/// Validate a condition using a host-supplied signal predicate and optional known-signal hint text.
pub fn when_problems_with(
    w: &Value,
    is_signal_known: &dyn Fn(&Value) -> bool,
    known_hint: &str,
) -> Vec<String> {
    let mut out = Vec::new();
    part_problems(w, WHEN_LISTS, is_signal_known, known_hint, &mut out);
    if out.is_empty() && when_signals(w).is_empty() && when_eval(w, &|_| None, &[]) == Some(true) {
        out.push("holds before anything was reported, so it could never fire".into());
    }
    out
}

fn part_problems(
    w: &Value,
    lists: usize,
    is_signal_known: &dyn Fn(&Value) -> bool,
    known_hint: &str,
    out: &mut Vec<String>,
) {
    if w.is_string() {
        if !is_signal_known(w) {
            if known_hint.is_empty() {
                out.push(format!("waits for unknown signal {}", py_str(w)));
            } else {
                out.push(format!("waits for the signal {}, which the code never sends ({})", py_str(w), known_hint));
            }
        }
        return;
    }
    match node(w) {
        Some(("words", v)) => {
            if !v.as_str().map_or(false, |s| !s.trim().is_empty()) {
                out.push("has empty words".into());
            }
        }
        Some(("not", v)) => {
            if matches!(node(v), Some(("not", _))) {
                out.push("puts not inside not".into());
            } else {
                part_problems(v, lists, is_signal_known, known_hint, out);
            }
        }
        Some((k, v)) if WHEN_KEYS.contains(&k) => {
            if items(v).len() < if k == "xor" { 2 } else { 1 } {
                out.push(format!(
                    "needs a list of {} in {}",
                    if k == "xor" { "two or more conditions" } else { "conditions" },
                    k
                ));
            } else if lists == 0 {
                out.push(format!("nests its lists more than {} deep: split the rule instead", WHEN_LISTS));
            } else {
                items(v)
                    .iter()
                    .for_each(|x| part_problems(x, lists - 1, is_signal_known, known_hint, out));
            }
        }
        _ => out.push(format!(
            "holds a part that is neither a signal nor exactly one of {}",
            WHEN_KEYS.join(", ")
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    LParen,
    RParen,
    Comma,
    Not,
    And,
    Or,
    Xor,
    Nor,
    Words(String),
    Ident(String),
}

fn tokenize_when(input: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        match c {
            '(' => {
                out.push(Tok::LParen);
                i += 1;
            }
            ')' => {
                out.push(Tok::RParen);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '!' => {
                out.push(Tok::Not);
                i += 1;
            }
            '^' => {
                out.push(Tok::Xor);
                i += 1;
            }
            '&' if i + 1 < chars.len() && chars[i + 1] == '&' => {
                out.push(Tok::And);
                i += 2;
            }
            '|' if i + 1 < chars.len() && chars[i + 1] == '|' => {
                out.push(Tok::Or);
                i += 2;
            }
            '"' | '\'' => {
                let quote = c;
                i += 1;
                let mut s = String::new();
                let mut closed = false;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        s.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    if ch == quote {
                        closed = true;
                        i += 1;
                        break;
                    }
                    s.push(ch);
                    i += 1;
                }
                if !closed {
                    return Err(format!("unclosed {quote} string in exit expression"));
                }
                if s.trim().is_empty() {
                    return Err("empty quoted words condition in exit expression".into());
                }
                out.push(Tok::Words(s));
            }
            _ if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric()
                        || matches!(chars[i], '_' | '-' | ':' | '.' | '/'))
                {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                match word.to_ascii_lowercase().as_str() {
                    "not" => out.push(Tok::Not),
                    "and" => out.push(Tok::And),
                    "or" => out.push(Tok::Or),
                    "xor" => out.push(Tok::Xor),
                    "nor" => out.push(Tok::Nor),
                    _ => out.push(Tok::Ident(word)),
                }
            }
            other => return Err(format!("unexpected character '{other}' at position {i}")),
        }
    }
    Ok(out)
}

struct WhenParser {
    toks: Vec<Tok>,
    pos: usize,
}

impl WhenParser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    fn parse_or(&mut self) -> Result<Value, String> {
        let first = self.parse_xor()?;
        match self.peek() {
            Some(Tok::Or) => {
                let mut parts = vec![first];
                while matches!(self.peek(), Some(Tok::Or)) {
                    self.next();
                    parts.push(self.parse_xor()?);
                }
                Ok(serde_json::json!({"any": parts}))
            }
            Some(Tok::Nor) => {
                let mut parts = vec![first];
                while matches!(self.peek(), Some(Tok::Nor)) {
                    self.next();
                    parts.push(self.parse_xor()?);
                }
                Ok(serde_json::json!({"none": parts}))
            }
            _ => Ok(first),
        }
    }

    fn parse_xor(&mut self) -> Result<Value, String> {
        let first = self.parse_and()?;
        if !matches!(self.peek(), Some(Tok::Xor)) {
            return Ok(first);
        }
        let mut parts = vec![first];
        while matches!(self.peek(), Some(Tok::Xor)) {
            self.next();
            parts.push(self.parse_and()?);
        }
        Ok(serde_json::json!({"xor": parts}))
    }

    fn parse_and(&mut self) -> Result<Value, String> {
        let first = self.parse_unary()?;
        if !matches!(self.peek(), Some(Tok::And)) {
            return Ok(first);
        }
        let mut parts = vec![first];
        while matches!(self.peek(), Some(Tok::And)) {
            self.next();
            parts.push(self.parse_unary()?);
        }
        Ok(serde_json::json!({"all": parts}))
    }

    fn parse_unary(&mut self) -> Result<Value, String> {
        if matches!(self.peek(), Some(Tok::Not)) {
            self.next();
            let inner = self.parse_unary()?;
            return Ok(serde_json::json!({"not": inner}));
        }
        self.parse_primary()
    }

    fn parse_call_args(&mut self, fn_name: &str) -> Result<Vec<Value>, String> {
        self.next(); // consume LParen
        let mut args = Vec::new();
        if matches!(self.peek(), Some(Tok::RParen)) {
            return Err(format!("{fn_name}(...) requires at least one argument"));
        }
        loop {
            args.push(self.parse_or()?);
            match self.peek() {
                Some(Tok::Comma) => {
                    self.next();
                }
                Some(Tok::RParen) => {
                    self.next();
                    break;
                }
                _ => return Err(format!("expected ',' or ')' in {fn_name}(...)")),
            }
        }
        Ok(args)
    }

    fn parse_primary(&mut self) -> Result<Value, String> {
        match self.next() {
            Some(Tok::LParen) => {
                let inner = self.parse_or()?;
                if !matches!(self.next(), Some(Tok::RParen)) {
                    return Err("missing closing ')' in exit expression".into());
                }
                Ok(inner)
            }
            Some(Tok::Words(w)) => Ok(serde_json::json!({"words": w})),
            Some(Tok::Ident(name)) => {
                let low = name.to_ascii_lowercase();
                if matches!(self.peek(), Some(Tok::LParen))
                    && matches!(low.as_str(), "all" | "any" | "none" | "xor")
                {
                    let args = self.parse_call_args(&low)?;
                    if low == "xor" && args.len() < 2 {
                        return Err("xor(...) requires at least two arguments".into());
                    }
                    return Ok(serde_json::json!({ low: args }));
                }
                Ok(Value::String(name))
            }
            Some(Tok::Xor) if matches!(self.peek(), Some(Tok::LParen)) => {
                let args = self.parse_call_args("xor")?;
                if args.len() < 2 {
                    return Err("xor(...) requires at least two arguments".into());
                }
                Ok(serde_json::json!({"xor": args}))
            }
            Some(tok) => Err(format!("unexpected token {tok:?} where a signal, quoted words, or '(' was expected")),
            None => Err("unexpected end of exit expression".into()),
        }
    }
}

/// Parse a typed boolean exit expression into the canonical `when` JSON AST.
///
/// Examples:
/// - `not dirty and not (failed or "the user reports a bug")`
/// - `dirty && !unpushed`
/// - `none(dirty, failed)`
/// - `a xor b`
pub fn when_parse(expr: &str) -> Result<Value, String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err("empty exit expression".into());
    }
    let toks = tokenize_when(trimmed)?;
    if toks.is_empty() {
        return Err("empty exit expression".into());
    }
    let mut parser = WhenParser { toks, pos: 0 };
    let ast = parser.parse_or()?;
    if parser.pos < parser.toks.len() {
        return Err(format!(
            "unexpected trailing token {:?} in exit expression",
            parser.toks[parser.pos]
        ));
    }
    Ok(ast)
}

#[cfg(test)]
mod parse_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_owner_combined_expression_and_matches_all_8_truth_table_rows() {
        let ast = when_parse(r#"not dirty and not (failed or "the user reports a bug")"#).unwrap();
        assert_eq!(
            ast,
            json!({
                "all": [
                    {"not": "dirty"},
                    {"not": {"any": ["failed", {"words": "the user reports a bug"}]}}
                ]
            })
        );
        for d in [false, true] {
            for f in [false, true] {
                for b in [false, true] {
                    let said = if b { vec!["the user reports a bug".to_string()] } else { vec![] };
                    let got = when_eval(&ast, &|s| match s {
                        "dirty" => Some(d),
                        "failed" => Some(f),
                        _ => None,
                    }, &said);
                    assert_eq!(got, Some(!d && !(f || b)), "d={d} f={f} b={b}");
                }
            }
        }
        let known = |v: &Value| matches!(v.as_str(), Some("dirty" | "failed"));
        assert!(when_problems_with(&ast, &known, "").is_empty());
    }

    #[test]
    fn parses_precedence_flattening_symbols_and_prefix_groups() {
        assert_eq!(
            when_parse("a or b and c").unwrap(),
            json!({"any": ["a", {"all": ["b", "c"]}]})
        );
        assert_eq!(
            when_parse("a and b and c").unwrap(),
            json!({"all": ["a", "b", "c"]})
        );
        assert_eq!(
            when_parse("!dirty && (tag:rust || 'ready to close')").unwrap(),
            json!({"all": [{"not": "dirty"}, {"any": ["tag:rust", {"words": "ready to close"}]}]})
        );
        assert_eq!(
            when_parse("a xor b").unwrap(),
            json!({"xor": ["a", "b"]})
        );
        assert_eq!(
            when_parse("a nor b").unwrap(),
            json!({"none": ["a", "b"]})
        );
        assert_eq!(
            when_parse("none(dirty, failed)").unwrap(),
            json!({"none": ["dirty", "failed"]})
        );
        assert_eq!(
            when_parse("xor(a, b, c)").unwrap(),
            json!({"xor": ["a", "b", "c"]})
        );
    }

    #[test]
    fn rejects_malformed_expressions() {
        assert!(when_parse("").is_err());
        assert!(when_parse("(dirty").is_err());
        assert!(when_parse("\"unclosed").is_err());
        assert!(when_parse("\"\"").is_err());
        assert!(when_parse("dirty failed").is_err());
        assert!(when_parse("xor(a)").is_err());
    }
}
