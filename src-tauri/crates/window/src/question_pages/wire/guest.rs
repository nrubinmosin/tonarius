//! A question page offered over an environment's link. Only the window asks
//! for bytes, and the offer supplies neither a page ID nor a destination.

use super::Word;
use crate::file_copy::PIECE;
use crate::guest_attachment::{valid_chat, valid_ticket};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub const EVENT: &str = "question-page://offer";
pub const COMMAND: &str = "guest_question_page";
// The hub accepts a 4 MiB MCP body. A page's own 3 MiB limit counts strings
// before JSON encoding, so its wire bound must leave room for that encoding.
pub const MAX_BYTES: usize = 4 << 20;
pub const WITHIN: Duration = Duration::from_secs(60);
pub const PIECE_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Offer {
    pub id: String,
    pub chat: String,
    pub conversation: String,
    pub size: usize,
    pub sha256: String,
    pub left_ms: u64,
}

impl Offer {
    pub fn valid(&self) -> bool {
        valid_ticket(&self.id)
            && valid_chat(&self.chat)
            && crate::submission::valid_conversation(&self.conversation)
            && (1..=MAX_BYTES).contains(&self.size)
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
            && self.left_ms > 0
            && Duration::from_millis(self.left_ms) <= WITHIN
    }

    pub fn pieces(&self) -> usize {
        self.size.div_ceil(PIECE)
    }
}

pub fn valid_event(value: &Value) -> bool {
    Offer::deserialize(value).is_ok_and(|offer| offer.valid())
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ask {
    Chunk {
        id: String,
        index: usize,
    },
    /// The host has checked the whole page and asks whether the call still stands.
    Ready {
        id: String,
    },
    Said {
        id: String,
        word: Word,
    },
}

impl Ask {
    pub fn id(&self) -> &str {
        match self {
            Self::Chunk { id, .. } | Self::Ready { id } | Self::Said { id, .. } => id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file_copy::wire;
    use serde_json::json;

    #[test]
    fn question_guest_offer_carries_only_bounded_metadata() {
        let offer = json!({
            "id": "a".repeat(32), "chat": "chat-roof", "conversation": "b".repeat(64),
            "size": MAX_BYTES, "sha256": "c".repeat(64), "leftMs": WITHIN.as_millis() as u64,
        });
        let valid = |v: &Value| crate::guest_wire::valid_event(EVENT, v, 64);
        assert!(valid(&offer));
        for (field, value) in [
            ("size", json!(0)),
            ("size", json!(MAX_BYTES + 1)),
            ("sha256", json!("c".repeat(63))),
            ("leftMs", json!(0)),
            ("leftMs", json!(WITHIN.as_millis() as u64 + 1)),
            ("chat", json!("another/chat")),
            ("conversation", json!("")),
            ("conversation", json!("b".repeat(32))),
            ("conversation", json!("B".repeat(64))),
            ("conversation", json!("g".repeat(64))),
            ("environment", json!("a".repeat(32))),
            ("environment", json!("f".repeat(32))),
            ("environmentId", json!("a".repeat(32))),
            ("target", json!("This PC")),
            ("page", json!({})),
        ] {
            let mut bad = offer.clone();
            bad[field] = value;
            assert!(!valid(&bad), "{field}");
        }
        assert!(!crate::guest_wire::valid_event(super::super::EVENT, &offer, 64));
    }

    #[test]
    fn question_guest_reply_is_one_bounded_piece_or_an_acknowledgment() {
        let valid = |v: &Value| crate::guest_wire::valid_reply(COMMAND, v);
        assert!(valid(&Value::Null));
        assert!(valid(&json!(wire::Piece::of(&vec![1; PIECE]))));
        assert!(!valid(&json!(wire::Piece::of(&vec![1; PIECE + 1]))));
        assert!(!valid(&json!({"data": "AQ==", "index": 0})));
    }
}
