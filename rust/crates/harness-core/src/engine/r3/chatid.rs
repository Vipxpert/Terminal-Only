// /llm_harness/rust/crates/harness-core/src/engine/r3/chatid.rs
//! A session's fixed ID, stored in its record, and the lookups that find the chat working as a record.
// Comment (decision): owner 2026-12-30: "Bruh https://gemini.google.com/app/27c50c25039b0857 poses itself as hooks-developer and persist. This say something about needing an ID instead of mutable session name."; a name, role and task hang on the ID and may change, the ID does not
// Comment (decision): owner 2026-12-30 (PM-806): "Meh ID is ID, should not have any business rule attached to it. Otherwise it'd be troublesome to maintain." So the ID is a plain generated token, given once and never read for meaning; the host session id, the page address and the name are fields that may change, used only to FIND a record

use super::peers::{_norm_ws, messages_path};
use crate::engine::common::*;
use crate::engine::r2::pyutil::*;
use crate::engine::r2::sessions::{sessions_path, valid_link};
use crate::engine::r2::state::state_lock;
use serde_json::Value;
use std::path::Path;

/// The record field that holds a session's ID.
pub const ID_FIELD: &str = "chat_id";

/// A new ID: 128 random bits as hex, from the OS's randomness (util::uuid4_hex); it carries no time, app, machine or name.
pub fn new_id() -> String {
    super::util::uuid4_hex()
}

/// Gives session record `rec` an ID when it has none; an ID once given is never changed. -> whether one was given now.
pub fn ensure_id(rec: &mut Value) -> bool {
    if !rec.is_object() || chat_id(rec).is_some() {
        return false;
    }
    rec[ID_FIELD] = serde_json::json!(new_id());
    true
}

/// The ID stored in session record `rec`; None before it got one.
// Comment (invariant): the ID is only read and compared, never parsed, and never made from the record's other fields
pub fn chat_id(rec: &Value) -> Option<String> {
    let id = vtext(vget(rec, ID_FIELD)).trim().to_string();
    (!id.is_empty()).then_some(id)
}

/// Gives the record of session `me` in this folder its ID the first time a run of it passes here; reads only, unless it has none.
pub fn give_own_id(me: &str) {
    let reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let rec = rec_of(&reg, me);
    if !rec.is_object() || chat_id(&rec).is_some() {
        return;
    }
    let Ok(_lock) = state_lock("give_own_id") else { return };
    let mut reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let Some(key) = reg.as_object().and_then(|o| o.keys().find(|k| k.eq_ignore_ascii_case(me)).cloned()) else { return };
    if ensure_id(&mut reg[&key]) {
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
}

/// What finds the chat working as a record: its host session id, else the address of its page; None when no chat holds it or neither is known. A lookup that may change, never the ID.
// Comment (invariant): the input is the record only, never a session name, so no chat is ever guessed from a name; with no key every caller keeps today's behaviour
fn chat_key(rec: &Value) -> Option<String> {
    if !rec.is_object() || truthy(vget(rec, "unclaimed")) {
        return None;
    }
    let host = vtext(vget(rec, "host_session_id")).trim().to_string();
    if !host.is_empty() {
        return Some(format!("host {host}"));
    }
    manual_link(rec).map(|l| format!("page {l}"))
}

/// The address a manual chat opens at: the record's valid link, when no host session id says an app runs it; None otherwise.
pub fn manual_link(rec: &Value) -> Option<String> {
    if !rec.is_object() || truthy(vget(rec, "unclaimed")) || !vtext(vget(rec, "host_session_id")).trim().is_empty() {
        return None;
    }
    let link = vtext(vget(rec, "link")).trim().to_string();
    valid_link(Some(&link)).then_some(link)
}

/// The address of the manual chat working as record `target` when it is another chat of the same user as `mine`; None otherwise.
pub fn other_manual_chat(mine: &Value, target: &Value) -> Option<String> {
    let owner = |r: &Value| vtext(vget(r, "owner")).trim().to_lowercase();
    if owner(mine).is_empty() || owner(mine) != owner(target) {
        return None;
    }
    let theirs = manual_link(target)?;
    (chat_key(mine) != chat_key(target)).then_some(theirs)
}

/// The IDs of every session of the chat working as `name` in folder `folder`: its own and those of its other sessions there (found by chat_key).
pub fn ids_of_chat(folder: &str, name: &str) -> Vec<String> {
    let state = crate::storage::own_state_dir(Path::new(folder)).to_string_lossy().into_owned();
    let reg = load_json(Path::new(&join(&[&state, "sessions.json"])), serde_json::json!({}));
    let mut names = vec![name.to_string()];
    names.extend(same_chat_names(&reg, name));
    names.iter().filter_map(|n| chat_id(&rec_of(&reg, n))).collect()
}

/// The record of session `name` in the registry of the project folder `folder`.
pub fn record_at(folder: &str, name: &str) -> Value {
    let state = crate::storage::own_state_dir(Path::new(folder)).to_string_lossy().into_owned();
    rec_of(&load_json(Path::new(&join(&[&state, "sessions.json"])), serde_json::json!({})), name)
}

/// Every name the chat working as session `name` of this folder answers as: the name, and each session with exactly the same chat ID.
// Comment (decision): owner's leader 2026-12-30 (PM-752): a reply from the chat that also works as qa settles a wait on qa
pub fn chat_names(name: &str) -> Vec<String> {
    let mut v = vec![name.to_string()];
    v.extend(same_chat_names(&load_json(Path::new(&sessions_path()), serde_json::json!({})), name));
    v
}

/// The record of session `name` in a registry, whatever the case of its name.
pub fn rec_of(reg: &Value, name: &str) -> Value {
    reg.as_object().and_then(|o| o.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, r)| r.clone())).unwrap_or(Value::Null)
}

/// One receipt `r` for session `to`: the address of the manual chat to point to while the message is unread there.
fn unread_elsewhere(r: &Value, mine: &Value, reg: &Value, to: &str) -> Option<String> {
    if r["state"] != "queued" || truthy(vget(r, "moved_to")) {
        return None;
    }
    other_manual_chat(mine, &rec_of(reg, to))
}

/// One folder's mailbox, read only: (key, session, address) per message that waits in another manual chat of this user.
fn look_local(me: &str, mine: &Value, own: bool, folder: &str, reg: &Value, msgs_path: &str) -> Vec<(String, String, String)> {
    let store = load_json(Path::new(msgs_path), serde_json::json!({"seq": 0, "msgs": []}));
    let mut found = vec![];
    for m in vget(&store, "msgs").as_array().into_iter().flatten() {
        if own && vtext(vget(m, "from")).eq_ignore_ascii_case(me) {
            continue;
        }
        for (to, r) in vget(m, "receipts").as_object().into_iter().flatten() {
            if own && to.eq_ignore_ascii_case(me) {
                continue;
            }
            if let Some(link) = unread_elsewhere(r, mine, reg, to) {
                found.push((format!("{}|{}|{to}", _norm_ws(folder), vtext(vget(m, "id"))), to.clone(), link));
            }
        }
    }
    found
}

/// The cross-project bus, read only: (key, session, address, its folder) per message that waits in another manual chat of this user.
fn look_peer(me: &str, mine: &Value, here: &str) -> Vec<(String, String, String, String)> {
    let store = load_json(Path::new(&super::peers::peer_messages_path()), serde_json::json!({"seq": 0, "msgs": []}));
    let mut found = vec![];
    for m in vget(&store, "msgs").as_array().into_iter().flatten() {
        let (to_ws, to) = (vtext(vget(m, "to_ws")), vtext(vget(m, "to_session")));
        let own = |ws: &str, s: &str| _norm_ws(ws) == _norm_ws(here) && s.eq_ignore_ascii_case(me);
        if own(&vtext(vget(m, "from_ws")), &vtext(vget(m, "from_session"))) || own(&to_ws, &to) || !m["receipt"].is_object() {
            continue;
        }
        // Comment (constraint): leader PM-752: the owner fights slow runs and some peers sit on network or missing drives, so the target's link and owner come from the bus message, stamped at send; a message without them gives no hint
        if vtext(vget(m, "to_link")).is_empty() {
            continue;
        }
        let reg = serde_json::json!({to.clone(): {"link": vget(m, "to_link"), "owner": vget(m, "to_owner")}});
        if let Some(link) = unread_elsewhere(&m["receipt"], mine, &reg, &to) {
            found.push((vtext(vget(m, "id")), to, link, to_ws));
        }
    }
    found
}

/// Which of this run's keys this chat has not been pointed to yet, and the marks to keep: only the keys still waiting, so the list stays small.
fn split_marks(old: &Value, keys: &[String]) -> (Vec<bool>, Value) {
    let had: Vec<String> = old.as_array().into_iter().flatten().map(vtext).collect();
    (keys.iter().map(|k| !had.contains(k)).collect(), serde_json::json!(keys))
}

/// At the start of a run of `me`: one line per message that waits unread in ANOTHER manual chat of the same user, in this project or another, with that chat's session and address; each chat is told once per message, and the text is never shown.
// Comment (decision): owner 2026-12-30: the owner looked for PM-739 in the wrong Gemini chat and nothing on the screen named the right one; only a manual chat needs this, since an auto-shell chat is woken where it runs
// Comment (invariant): the marks live on the running chat's own record, so a busy chat that runs first never uses up another chat's line, and no other folder's mailbox is ever written here
pub fn waiting_elsewhere(me: &str) -> Vec<String> {
    let own_reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let mine = rec_of(&own_reg, me);
    // Comment (constraint): the hint is for a person who opened the wrong browser chat, so an auto-shell run reads nothing extra
    if me.is_empty() || manual_link(&mine).is_none() || vtext(vget(&mine, "owner")).trim().is_empty() {
        return vec![];
    }
    let here = abspath(&std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let mut found: Vec<(String, String, String, String)> = look_local(me, &mine, true, &here, &own_reg, &messages_path()).into_iter().map(|(k, s, l)| (k, s, l, here.clone())).collect();
    let mut seen = vec![_norm_ws(&here)];
    // Comment (decision): other projects are reached through the bus only (look_peer), so no other project's folder is opened on a run
    for (folder, state) in super::messages::sibling_checkouts() {
        if seen.contains(&_norm_ws(&folder)) {
            continue;
        }
        seen.push(_norm_ws(&folder));
        let reg = load_json(Path::new(&join(&[&state, "sessions.json"])), serde_json::json!({}));
        found.extend(look_local(me, &mine, false, &folder, &reg, &join(&[&state, "messages.json"])).into_iter().map(|(k, s, l)| (k, s, l, folder.clone())));
    }
    found.extend(look_peer(me, &mine, &here));
    let Ok(_lock) = state_lock("waiting_elsewhere") else { return vec![] };
    let mut reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let Some(name) = reg.as_object().and_then(|o| o.keys().find(|n| n.eq_ignore_ascii_case(me)).cloned()) else { return vec![] };
    let keys: Vec<String> = found.iter().map(|f| f.0.clone()).collect();
    let (fresh, keep) = split_marks(vget(&reg[&name], "pointed"), &keys);
    if reg[&name].get("pointed").is_some() || !keys.is_empty() {
        reg[&name]["pointed"] = keep;
        let _ = save_json(Path::new(&sessions_path()), &reg);
    }
    found.into_iter().zip(fresh).filter(|(_, f)| *f).map(|((_, s, link, folder), _)| format!("  [MESSAGE IN ANOTHER CHAT] a message waits for {s} in your manual chat {link} (project folder {folder}), not in this one: open that chat to read it")).collect()
}

/// The other sessions of registry `reg` that the very chat working as `me` also works as: the same host session id, or the same page address; none when neither is known.
// Comment (invariant): two auto-shell chats never share a host session id, so they are never merged; a name alone never makes two records one chat; each session keeps its own ID
pub fn same_chat_names(reg: &Value, me: &str) -> Vec<String> {
    let Some(key) = chat_key(&rec_of(reg, me)) else { return vec![] };
    reg.as_object().into_iter().flatten().filter(|(n, r)| !n.eq_ignore_ascii_case(me) && chat_key(r).as_ref() == Some(&key)).map(|(n, _)| n.clone()).collect()
}

/// Unread bus messages to one of the older names `olds` of `me` in folder `here` are addressed to `me`. -> their ids.
fn follow_on_bus(store: &mut Value, here: &str, olds: &[String], me: &str) -> Vec<String> {
    let mut ids = vec![];
    for m in store.get_mut("msgs").and_then(|m| m.as_array_mut()).into_iter().flatten() {
        let to = vtext(vget(m, "to_session"));
        if vget(vget(m, "receipt"), "state") == "queued" && _norm_ws(&vtext(vget(m, "to_ws"))) == _norm_ws(here) && olds.iter().any(|o| o.eq_ignore_ascii_case(&to)) {
            m["to_session"] = serde_json::json!(me);
            ids.push(vtext(vget(m, "id")));
        }
    }
    ids
}

/// The unread messages for session `name` of this folder, local and from the bus, as (id, line); read only.
// Comment (invariant): leader PM-793, tests/msg_redirect_test.py: a receipt stays `name`'s own, since `name` may yet run in another worktree, where the redirect moves what still waits for it; marking it delivered here left the redirect nothing to move
fn show_for(name: &str, here: &str) -> Vec<(String, String)> {
    let store = load_json(Path::new(&messages_path()), serde_json::json!({"seq": 0, "msgs": []}));
    let local: Vec<&Value> = vget(&store, "msgs").as_array().into_iter().flatten().filter(|m| { let r = vget(vget(m, "receipts"), name); r["state"] == "queued" && !truthy(vget(r, "moved_to")) }).collect();
    let bus = load_json(Path::new(&super::peers::peer_messages_path()), serde_json::json!({"seq": 0, "msgs": []}));
    let peer: Vec<&Value> = vget(&bus, "msgs").as_array().into_iter().flatten().filter(|m| vget(vget(m, "receipt"), "state") == "queued" && _norm_ws(&vtext(vget(m, "to_ws"))) == _norm_ws(here) && vtext(vget(m, "to_session")).eq_ignore_ascii_case(name)).collect();
    let mut lines: Vec<(String, String)> = local.iter().map(|m| (vtext(vget(m, "id")), format!("  [{}] from {}: {}", vtext(vget(m, "id")), vtext(vget(m, "from")), vtext(vget(m, "text"))))).collect();
    lines.extend(peer.iter().map(|m| (vtext(vget(m, "id")), format!("  [{}] from {}:{}: {}", vtext(vget(m, "id")), vtext(vget(m, "from_alias")), vtext(vget(m, "from_session")), vtext(vget(m, "text"))))));
    lines
}

/// At the start of a run of `me`: messages follow the chat's ID. What waits under an older name of `me` comes to `me`, and the messages of every other session this same chat works as are shown here, each under its own name.
// Comment (decision): owner 2026-12-30: one Gemini chat stood as two sessions (hooks-developer and mcpsafety-qa), and a rename must lose no message; with no ID nothing changes
pub fn chat_mail(me: &str) -> Vec<String> {
    let reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let rec = rec_of(&reg, me);
    if me.is_empty() || chat_key(&rec).is_none() {
        return vec![];
    }
    let here = abspath(&std::env::current_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
    let olds: Vec<String> = crate::engine::r2::names::answers_to(&rec, me).into_iter().skip(1).filter(|o| rec_of(&reg, o).is_null()).collect();
    let mut moved = vec![];
    if !olds.is_empty() {
        if let Ok(_lock) = state_lock("chat_mail") {
            let mut store = load_json(Path::new(&messages_path()), serde_json::json!({"seq": 0, "msgs": []}));
            let n: usize = olds.iter().map(|o| crate::engine::r2::names::carry_messages(&mut store, o, me)).sum();
            if n > 0 && save_json(Path::new(&messages_path()), &store).is_ok() {
                moved.push(format!("{n} local"));
            }
        }
        if let Ok(_lock) = super::peers::peer_bus_lock() {
            let mut bus = load_json(Path::new(&super::peers::peer_messages_path()), serde_json::json!({"seq": 0, "msgs": []}));
            let ids = follow_on_bus(&mut bus, &here, &olds, me);
            if !ids.is_empty() && save_json(Path::new(&super::peers::peer_messages_path()), &bus).is_ok() {
                moved.push(ids.join(", "));
            }
        }
    }
    let mut out = vec![];
    if !moved.is_empty() {
        out.push(format!("  [MAIL FOLLOWS THE CHAT] message(s) sent to {}, an older name of this chat, come to {me}: {}", olds.join(", "), moved.join("; ")));
    }
    let mut items: Vec<(String, String, String)> = vec![];
    for name in same_chat_names(&reg, me) {
        items.extend(show_for(&name, &here).into_iter().map(|(id, line)| (name.clone(), format!("{name}|{id}"), line)));
    }
    let had = vget(&rec, "shown_for").as_array().map_or(false, |a| !a.is_empty());
    if items.is_empty() && !had {
        return out;
    }
    // Comment (decision): this chat sees each of those messages once, kept as marks on its own record like `pointed`, while the receipt stays queued for the name it was sent to
    let keys: Vec<String> = items.iter().map(|(_, k, _)| k.clone()).collect();
    let Ok(_lock) = state_lock("chat_mail") else { return out };
    let mut reg = load_json(Path::new(&sessions_path()), serde_json::json!({}));
    let Some(key) = reg.as_object().and_then(|o| o.keys().find(|k| k.eq_ignore_ascii_case(me)).cloned()) else { return out };
    let (fresh, marks) = split_marks(vget(&reg[&key], "shown_for"), &keys);
    reg[&key]["shown_for"] = marks;
    let _ = save_json(Path::new(&sessions_path()), &reg);
    let mut last = String::new();
    for ((name, _, line), new) in items.into_iter().zip(fresh) {
        if !new {
            continue;
        }
        if name != last {
            out.push(format!("  [FOR {name}, ALSO THIS CHAT] this same chat works as {name} too; its message(s), shown here once and still waiting for {name} where it runs:"));
            last = name;
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_id_is_given_once_and_never_changed() {
        let mut rec = json!({"host_session_id": "h1"});
        assert!(ensure_id(&mut rec));
        let id = chat_id(&rec).unwrap();
        assert_eq!(id.len(), 32);
        assert!(!ensure_id(&mut rec), "given once");
        rec["host_session_id"] = json!("h2");
        rec["link"] = json!("https://chat.example.test/app/other");
        assert!(!ensure_id(&mut rec));
        assert_eq!(chat_id(&rec).as_deref(), Some(id.as_str()), "the fields that find it change, the ID does not");
        let mut other = json!({"host_session_id": "h1"});
        ensure_id(&mut other);
        assert_ne!(chat_id(&other), Some(id), "each record its own");
        assert!(!ensure_id(&mut json!(null)));
    }

    #[test]
    fn the_id_is_only_the_stored_field() {
        assert_eq!(chat_id(&json!({"host_session_id": "h", "link": "https://chat.example.test/x"})), None, "never made from the lookups");
        assert_eq!(chat_id(&json!({"chat_id": " abc "})).as_deref(), Some("abc"));
        assert_eq!(chat_id(&json!(null)), None);
    }

    #[test]
    fn a_manual_chat_is_found_by_its_page_address_and_no_host_id() {
        assert_eq!(manual_link(&json!({"link": "https://chat.example.test/app/one"})).as_deref(), Some("https://chat.example.test/app/one"));
        assert_eq!(manual_link(&json!({"host_session_id": "h", "link": "https://chat.example.test/x"})), None, "an app runs it");
        assert_eq!(manual_link(&json!({"link": "not a link"})), None);
        assert_eq!(manual_link(&json!({"unclaimed": true, "link": "https://chat.example.test/x"})), None);
    }

    #[test]
    fn only_another_manual_chat_of_the_same_user_is_pointed_to() {
        let mine = json!({"owner": "Ann@example.test", "host_session_id": "h1"});
        let pla = json!({"owner": "ann@example.test", "link": "https://chat.example.test/app/pla"});
        assert_eq!(other_manual_chat(&mine, &pla).as_deref(), Some("https://chat.example.test/app/pla"));
        assert_eq!(other_manual_chat(&mine, &json!({"owner": "bob@example.test", "link": "https://chat.example.test/app/pla"})), None, "another user");
        assert_eq!(other_manual_chat(&mine, &json!({"owner": "ann@example.test", "host_session_id": "h2"})), None, "an auto-shell chat");
        assert_eq!(other_manual_chat(&json!({"owner": "ann@example.test", "link": "https://chat.example.test/app/pla"}), &pla), None, "the same chat");
        assert_eq!(other_manual_chat(&json!({"host_session_id": "h1"}), &pla), None, "no owner on file");
    }

    #[test]
    fn a_receipt_is_pointed_to_only_while_unread_and_each_chat_once() {
        let mine = json!({"owner": "ann", "host_session_id": "h1"});
        let reg = json!({"Pla": {"owner": "ann", "link": "https://chat.example.test/app/pla"}});
        assert!(unread_elsewhere(&json!({"state": "queued"}), &mine, &reg, "pla").is_some());
        assert!(unread_elsewhere(&json!({"state": "delivered"}), &mine, &reg, "pla").is_none(), "read");
        assert!(unread_elsewhere(&json!({"state": "queued", "moved_to": "PM-9"}), &mine, &reg, "pla").is_none(), "moved");
        let keys = vec!["PM-1".to_string(), "PM-2".to_string()];
        let (fresh, keep) = split_marks(&json!(["PM-1", "PM-0"]), &keys);
        assert_eq!(fresh, vec![false, true], "told once");
        assert_eq!(keep, json!(["PM-1", "PM-2"]), "a mark of a message no longer waiting is dropped");
    }

    #[test]
    fn a_reply_from_the_same_chat_counts_by_its_stamped_id() {
        let here = "/w/beta";
        let store = json!({"msgs": [
            {"id": "PM-1", "from_ws": here, "from_session": "blead", "to_ws": "/w/alpha", "to_session": "qa", "to_chats": ["id-qa", "id-hooks"]},
            {"id": "PM-2", "from_ws": "/w/alpha", "from_session": "hooks", "to_ws": here, "to_session": "blead", "from_chat": "id-hooks"}
        ]});
        let chats = super::super::peermsg::awaited_chats(&store, "blead", here, &["qa".to_string()]);
        assert!(chats.contains("id-hooks") && chats.contains("id-qa"));
        assert!(!super::super::peermsg::awaited_chats(&store, "blead", here, &["other".to_string()]).contains("id-hooks"));
    }

    #[test]
    fn one_chat_under_several_names_but_never_two_auto_shell_chats() {
        let reg = json!({
            "hooks-dev": {"link": "https://chat.example.test/app/g1"},
            "safety-qa": {"link": "https://chat.example.test/app/g1"},
            "other": {"link": "https://chat.example.test/app/g2"},
            "a1": {"host_session_id": "h1"},
            "a2": {"host_session_id": "h2"},
            "a3": {"host_session_id": "h1", "unclaimed": true},
            "plain": {}
        });
        assert_eq!(same_chat_names(&reg, "hooks-dev"), vec!["safety-qa".to_string()]);
        assert!(same_chat_names(&reg, "a1").is_empty(), "another host id, or an unclaimed record, is another chat");
        assert!(same_chat_names(&reg, "plain").is_empty(), "no ID: as today");
    }

    #[test]
    fn bus_mail_to_an_older_name_follows_only_while_unread_and_here() {
        let mut bus = json!({"msgs": [
            {"id": "PM-1", "to_ws": "/w/alpha", "to_session": "old-name", "receipt": {"state": "queued"}},
            {"id": "PM-2", "to_ws": "/w/alpha", "to_session": "old-name", "receipt": {"state": "delivered"}},
            {"id": "PM-3", "to_ws": "/w/beta", "to_session": "old-name", "receipt": {"state": "queued"}}
        ]});
        assert_eq!(follow_on_bus(&mut bus, "/w/alpha", &["old-name".to_string()], "new-name"), vec!["PM-1".to_string()]);
        assert_eq!(bus["msgs"][0]["to_session"], "new-name");
        assert_eq!(bus["msgs"][2]["to_session"], "old-name");
    }
}
