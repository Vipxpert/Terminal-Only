// /llm_harness/rust/crates/harness-core/src/engine/r3/chatid.rs
//! A chat's fixed ID: what names one chat whatever its session is called now.
// Comment (decision): owner 2026-12-30: "Bruh https://gemini.google.com/app/27c50c25039b0857 poses itself as hooks-developer and persist. This say something about needing an ID instead of mutable session name."; a name, role and task hang on the ID and may change, the ID does not

use crate::engine::r2::pyutil::*;
use crate::engine::r2::sessions::valid_link;
use serde_json::Value;

/// One chat, by what its host or its user gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatId {
    /// An auto-shell chat: the session id its host app gives it.
    Host(String),
    /// A manual chat: the web address of its page.
    Address(String),
}

impl ChatId {
    /// Whether the user opens this chat as a web page (a manual chat).
    pub fn is_manual(&self) -> bool {
        matches!(self, ChatId::Address(_))
    }

    /// The ID as text: the host session id or the address.
    pub fn text(&self) -> &str {
        match self {
            ChatId::Host(s) | ChatId::Address(s) => s,
        }
    }
}

/// The ID of the chat that works as this session record: its host session id, else the address of its page; None when no chat holds it or neither is known.
// Comment (invariant): the input is the record only, never a session name, so no ID is ever guessed from a name; with no ID every caller keeps today's behaviour
pub fn chat_id(rec: &Value) -> Option<ChatId> {
    if !rec.is_object() || truthy(vget(rec, "unclaimed")) {
        return None;
    }
    let host = vtext(vget(rec, "host_session_id")).trim().to_string();
    if !host.is_empty() {
        return Some(ChatId::Host(host));
    }
    let link = vtext(vget(rec, "link")).trim().to_string();
    valid_link(Some(&link)).then_some(ChatId::Address(link))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn host_id_names_an_auto_shell_chat() {
        assert_eq!(chat_id(&json!({"host": "claude-code", "host_session_id": " abc-1 "})), Some(ChatId::Host("abc-1".into())));
    }

    #[test]
    fn address_names_a_manual_chat() {
        let id = chat_id(&json!({"link": "https://chat.example.test/app/one"})).unwrap();
        assert!(id.is_manual());
        assert_eq!(id.text(), "https://chat.example.test/app/one");
    }

    #[test]
    fn host_id_wins_over_an_address() {
        assert_eq!(chat_id(&json!({"host_session_id": "h", "link": "https://chat.example.test/x"})), Some(ChatId::Host("h".into())));
    }

    #[test]
    fn no_id_without_a_chat_or_a_valid_address() {
        assert_eq!(chat_id(&json!({"link": "not a link"})), None);
        assert_eq!(chat_id(&json!({})), None);
        assert_eq!(chat_id(&json!(null)), None);
        assert_eq!(chat_id(&json!({"unclaimed": true, "link": "https://chat.example.test/x"})), None);
    }
}
