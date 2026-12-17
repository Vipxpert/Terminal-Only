// /llm_harness/rust/crates/harness-git/src/messages.rs
//! Cross-session message queue (`.git/llm_harness/messages.json`) for `@MESSAGE` / `@ACK`.

use harness_core::hunk::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    pub from: String,
    pub to: String,
    pub body: String,
    pub acked: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageQueue {
    pub next_id: u32,
    pub messages: Vec<Message>,
}

impl MessageQueue {
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("serialize messages failed: {e}"))?;
        write_atomic(path, json.as_bytes())
    }

    pub fn send(&mut self, from: &str, to: &str, body: &str) -> Message {
        self.next_id += 1;
        let msg = Message {
            id: format!("M-{:03}", self.next_id),
            from: from.to_string(),
            to: to.to_string(),
            body: body.trim().to_string(),
            acked: false,
        };
        self.messages.push(msg.clone());
        msg
    }

    pub fn unread_for(&self, session: &str) -> Vec<&Message> {
        self.messages
            .iter()
            .filter(|m| !m.acked && m.to == session)
            .collect()
    }

    pub fn ack(&mut self, id: &str) -> bool {
        if let Some(m) = self
            .messages
            .iter_mut()
            .find(|m| m.id.eq_ignore_ascii_case(id.trim()))
        {
            m.acked = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sends_lists_unread_and_acks_messages() {
        let mut q = MessageQueue::default();
        let m = q.send("w1", "advisor", "Please review M3a");
        assert_eq!(m.id, "M-001");
        assert_eq!(q.unread_for("advisor").len(), 1);
        assert!(q.ack("M-001"));
        assert!(q.unread_for("advisor").is_empty());
    }
}
