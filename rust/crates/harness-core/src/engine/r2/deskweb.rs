// /llm_harness/rust/crates/harness-core/src/engine/r2/deskweb.rs
// The desk tab for the web page: --desk-web state <session> prints what the tab shows as JSON, --desk-web answer <session> <id> <key> and stop <session> <id> do what its keys do.

use super::desk::*;
use super::deskact::*;
use super::deskfeed::*;
use super::deskopen::*;
use super::deskproxy::*;
use super::deskreview::*;
use super::pyutil::*;
use crate::engine::common::*;
use crate::engine::r1::footer_git::tell_chat;
use crate::engine::r4::workspace::enter_workspace;
use regex::Regex;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::LazyLock;

const WEB_ENTRIES: usize = 14;
const WEB_ROWS: usize = 600;
const WEB_DONE_ROWS: usize = 12;
const WEB_OUT_ROWS: usize = 40;
/// How a run answered on the page is marked, so its record does not claim a key in the tab.
pub const WEB_ANSWER: &str = "on the web page";

static SGR_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").unwrap());
static CHOICE_ROW_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^    ([kcpd]|[rmx] \S+)\s+(.+?)(?:  \(asks for the number\))?(?:   <- recommended)?$").unwrap());

/// The choices a review's rows offer, as the page's buttons.
fn web_choices(rows: &[String]) -> Vec<Value> {
    let plain: Vec<String> = rows.iter().map(|r| SGR_RE.replace_all(r, "").into_owned()).collect();
    let Some(at) = plain.iter().position(|r| r.contains("ANSWER HERE WITH ONE KEY")) else { return vec![] };
    plain[at + 1..].iter().filter_map(|r| CHOICE_ROW_RE.captures(r).map(|m| json!({"key": &m[1][..1], "asks": m[1].len() > 1, "what": &m[2], "recommended": r.ends_with("<- recommended)") || r.ends_with("<- recommended")}))).collect()
}

fn head(rows: &[String], n: usize) -> Vec<String> {
    let mut out = rows[..rows.len().min(n)].to_vec();
    if rows.len() > n {
        out.push(paint(&format!("  ... {} more line(s)", rows.len() - n), "2"));
    }
    out
}

/// What the desk tab of a chat shows now: its newest entries oldest first, what waits or runs last, colours kept as terminal codes.
pub fn desk_web_state(session: &str, ws: &str) -> Value {
    let mut cache = DeskCache::default();
    let all = desk_entries(session, ws, &mut cache);
    let open = all.iter().filter(|e| e.waiting || e.running || e.queued).count();
    let places: std::collections::BTreeMap<String, Value> = if open > 0 { desk_channels(session, ws) } else { Default::default() };
    let entries: Vec<Value> = all[all.len().saturating_sub(WEB_ENTRIES.max(open))..].iter().map(|e| {
        let item = e.item.clone().unwrap_or(Value::Null);
        let live = e.waiting || e.running || e.queued;
        let review = (e.waiting || e.queued) && desk_is_review(&item);
        let mut v = json!({
            "key": e.key, "kind": e.kind, "cat": e.cat, "at": e.at, "title": e.title, "waiting": e.waiting, "running": e.running, "queued": e.queued,
            "id": vtext(vget(&item, "id")), "console": truthy(vget(&item, "console")), "review": review,
            "choices": if review { web_choices(&e.body) } else { vec![] },
            "body": head(&e.body, if live { WEB_ROWS } else { WEB_DONE_ROWS }),
            "out": e.out[e.out.len().saturating_sub(WEB_OUT_ROWS)..].to_vec(),
        });
        // Comment (decision): the engine decides each live entry's channel (row, step, behind, why, on); the page draws it and sorts nothing itself
        if let Some(p) = places.get(&vtext(vget(&item, "id"))).filter(|_| live) {
            for k in ["row", "step", "behind", "why", "on"] {
                v[k] = p[k].clone();
            }
        }
        v
    }).collect();
    json!({"session": session, "entries": entries})
}

use super::deskchannel::{desk_as_open, desk_behind, desk_blocker, desk_channels, desk_open_items};

fn web_item(session: &str, id: &str) -> Result<Value, String> {
    let mut item = desk_items(session).into_iter().find(|i| vtext(vget(i, "id")) == id).ok_or(format!("{id} is not in the desk of {session}; the chat may have taken it back"))?;
    let state = vtext(vget(vget(&item, "_result"), "state"));
    if let Some(m) = item.as_object_mut() {
        m.remove("_result");
    }
    if state.is_empty() { Ok(item) } else { Err(format!("{id} was already answered ({state})")) }
}

/// Answer a waiting request as the tab's keys do: y runs a script, n cancels it, and a review takes k, c, p, d or r, m, x with a number. The run is a process of its own, whose output the page follows.
pub fn desk_web_answer(session: &str, id: &str, key: &str) -> Result<Value, String> {
    let mut item = web_item(session, id)?;
    if desk_claim_live(&item, None) {
        return Err(format!("{id} is already running"));
    }
    if key == "n" {
        // Comment (constraint): desk_act prints for the tab, and this program's output is the page's JSON
        push_capture();
        let did = desk_act(&item, "n", false, None, None);
        let _ = pop_capture();
        return if did == "cancelled" { Ok(json!({"state": "cancelled"})) } else { Err(format!("{id} is no longer waiting")) };
    }
    if let Some(b) = desk_blocker(&desk_as_open(&item, false, "."), &desk_open_items(session, ".")) {
        return Err(format!("this one is queued behind {}", desk_behind(b)));
    }
    let words: Vec<&str> = key.split_whitespace().collect();
    let first = words.first().copied().unwrap_or("");
    let choice = if desk_is_review(&item) {
        if !DESK_REVIEW_KEYS.contains(&first) {
            return Err("a review takes k (keep), c (continue), p (keep and push) or d (discard)".into());
        }
        let asks = ["r", "m", "x"].contains(&first);
        // Comment (invariant): the number becomes part of the review's own answer, so nothing but a commit or branch number passes
        if words.len() != if asks { 2 } else { 1 } || (asks && !words[1].trim_start_matches('b').chars().all(|c| c.is_ascii_digit())) {
            return Err(format!("{first} {}", if asks { "needs a number from the list" } else { "takes nothing after it" }));
        }
        if let Some(h) = review_held(&vtext(vget(&item, "ws")), now()).filter(|_| ["k", "c", "p"].contains(&first)) {
            return Err(format!("this review waits for {h}: it can be kept once the chat has committed them"));
        }
        Some(words.join(" "))
    } else if key != "y" {
        return Err("this request takes y or n".into());
    } else {
        None
    };
    if truthy(vget(&item, "console")) {
        return Err("this one asks questions of its own at a keyboard: answer it in the chat's desk tab".into());
    }
    item["answered"] = json!(WEB_ANSWER);
    let _ = save_json(Path::new(&desk_item_path(&item)), &item);
    if desk_spawn_run(&item, choice.as_deref()) { Ok(json!({"state": "started"})) } else { Err("the run could not start".into()) }
}

/// --desk-web state <session>... | answer <session> <id> <key> | stop <session> <id> | tell <session> <text> | team | team-done <leader> <id>: one JSON object for the web page's server.
pub fn desk_web_cli(ws: &str, args: &[String]) -> i32 {
    let arg = |i: usize| args.get(i).map(|s| s.as_str()).unwrap_or("");
    let err = enter_workspace(Some(ws));
    let res = if !err.is_empty() {
        Err(err)
    } else {
        match (arg(0), arg(1)) {
            ("team", _) => Ok(json!({"proposals": super::team::open_proposals()})),
            ("team-done", s) => Ok(json!({"dropped": super::team::drop_desk_approvals(s, arg(2))})),
            (_, "") => Err("no session named".into()),
            ("state", _) => Ok(json!({"desks": args[1..].iter().map(|s| desk_web_state(s, ws)).collect::<Vec<_>>()})),
            ("tell", s) => if tell_chat(s, arg(2)) { Ok(json!({"state": "told"})) } else { Err("nothing to tell".into()) },
            ("answer", s) => desk_web_answer(s, arg(2), arg(3).trim()),
            ("stop", s) => web_item(s, arg(2)).map(|i| json!({"said": desk_stop_run(&i)})),
            (other, _) => Err(format!("unknown --desk-web step '{other}'")),
        }
    };
    match res {
        Ok(v) => {
            println!("{v}");
            0
        }
        Err(e) => {
            println!("{}", json!({"error": e}));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reviews_rows_become_buttons() {
        let rows: Vec<String> = [
            paint("  ANSWER HERE WITH ONE KEY (no y first):", "1;33"),
            paint(&format!("    {:<6} {}{}{}", "k", "keep it", "", ""), "1;36"),
            paint(&format!("    {:<6} {}{}{}", "p", "keep and push", "", "   <- recommended"), "1;33"),
            paint(&format!("    {:<6} {}{}{}", "r <n>", "roll back", "  (asks for the number)", ""), "1;36"),
            paint("    y      the whole review at this console, as before; n drops it", "2"),
        ].to_vec();
        let got = web_choices(&rows);
        assert_eq!(got.len(), 3);
        assert_eq!((got[1]["key"].as_str(), got[1]["what"].as_str(), got[1]["recommended"].as_bool()), (Some("p"), Some("keep and push"), Some(true)));
        assert_eq!((got[2]["key"].as_str(), got[2]["asks"].as_bool(), got[2]["what"].as_str()), (Some("r"), Some(true), Some("roll back")));
        assert!(web_choices(&["nothing".into()]).is_empty());
    }
}
