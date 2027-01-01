//! A file copy on a guest's link: the event a guest's core asks in, and the
//! window's words back to it, which are calls (`COMMAND`). The guest offers a file or
//! asks for one, and from then on only answers. Of a file for This PC a chunk is all
//! it can send, and only the window says when one is due. A file of This PC's comes in
//! the window's words, after a yes, and the guest says no more than that it has them.

use super::{About, MAX_PATH, MAX_TO_PC, MAX_WHY, Offer, PIECE, Refused};
use crate::guest_attachment::{valid_chat, valid_ticket};
use crate::reading::LONGEST;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub const COMMAND: &str = "guest_file_copy";
/// The longest name a file of Linux has, in bytes.
const MAX_NAME: usize = 255;
/// The longest sentence of the host's a chat is told, in characters.
const MAX_SAYS: usize = 400;
/// The guest's answer to a word for a request its chat has taken back.
pub const CANCELED: &str = "The chat took this request back.";
/// The same for a chunk, where the file is shorter than it was.
pub const CHANGED: &str = "The file changed.";
/// The guest's answers to a piece it cannot store, and to all other trouble there.
pub const NO_ROOM: &str = "The environment has no room for the file.";
pub const NOT_KEPT: &str = "The environment could not store the file.";
/// All that a chat hears of a file of This PC's it cannot have, unless the path as it
/// wrote it says more: which of these it is would tell what is on this PC.
pub const MISSED: &str = "Tonarius cannot copy this file: it is missing, cannot be read, is not one plain file of at most 32 MiB, or is one \
                          Tonarius keeps back.";

/// `event::FILE_COPY`'s payload: a file for This PC, one wanted of it, or with the id
/// alone, a request taken back.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Event {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer: Option<Offered>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wants: Option<Wanted>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Offered {
    pub chat: String,
    /// How long it is still open: a container's clock is not this PC's.
    pub left_ms: u64,
    pub why: String,
    pub name: String,
    pub size: u64,
    /// In lowercase hexadecimal digits.
    pub sha256: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Wanted {
    pub chat: String,
    /// As in `Offered`.
    pub left_ms: u64,
    pub why: String,
    /// As the chat wrote it.
    pub path: String,
}

impl Event {
    /// The id, and what it asks. None: no guest's core of Tonarius's sent it.
    pub fn read(self) -> Option<(String, Option<Offer>)> {
        if !valid_ticket(&self.id) {
            return None;
        }
        let (chat, left_ms, why, about) = match (self.offer, self.wants) {
            (None, None) => return Some((self.id, None)),
            (Some(o), None) => {
                let good = !o.name.is_empty() && o.name.len() <= MAX_NAME && !o.name.contains(['/', '\0']) && o.size <= MAX_TO_PC;
                let sha256 = digest(&o.sha256).filter(|_| good)?;
                (o.chat, o.left_ms, o.why, About::Has { name: o.name, size: o.size, sha256 })
            }
            (None, Some(w)) => {
                let good = !w.path.is_empty() && w.path.chars().nth(MAX_PATH).is_none();
                (w.chat, w.left_ms, w.why, good.then_some(About::Wants { path: w.path })?)
            }
            (Some(_), Some(_)) => return None,
        };
        let left = Duration::from_millis(left_ms);
        let good = valid_chat(&chat) && !left.is_zero() && left <= LONGEST && !why.trim().is_empty() && why.chars().nth(MAX_WHY).is_none();
        good.then(|| (self.id.clone(), Some(Offer { id: self.id, chat, left, why, about })))
    }
}

/// Whether a guest's core may have sent it.
pub fn valid_event(payload: &Value) -> bool {
    Event::deserialize(payload).is_ok_and(|event| event.read().is_some())
}

fn digest(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
        return None;
    }
    let mut out = [0; 32];
    for (at, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).ok()?;
    }
    Some(out)
}

/// What the window says of a request, by its id.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Word {
    /// It was not put to the person.
    Refused {
        id: String,
        why: NotAsked,
    },
    Denied {
        id: String,
    },
    Unanswered {
        id: String,
    },
    /// The person said yes, and nothing else has been done: the file goes from here
    /// on, on this link alone.
    Allowed {
        id: String,
    },
    /// The piece number `index`, from 0, each asked for once and in turn.
    Chunk {
        id: String,
        index: u64,
    },
    /// The file of This PC's that comes: its name there and its size.
    Sends {
        id: String,
        name: String,
        size: u64,
    },
    /// Its piece number `index`, from 0, each once and in turn (`encoded`). How long
    /// one is, is the window's to choose.
    Put {
        id: String,
        index: u64,
        data: String,
    },
    /// How the copy ended.
    Ended {
        id: String,
        how: Ended,
    },
}

impl Word {
    pub fn id(&self) -> &str {
        match self {
            Self::Refused { id, .. }
            | Self::Denied { id }
            | Self::Unanswered { id }
            | Self::Allowed { id }
            | Self::Chunk { id, .. }
            | Self::Sends { id, .. }
            | Self::Put { id, .. }
            | Self::Ended { id, .. } => id,
        }
    }
}

/// Why there is no answer of the person's.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotAsked {
    Invalid,
    UnknownChat,
    OneOpen,
    TooMany,
    /// They said no to this environment a moment ago: so many seconds it waits.
    AfterNo(u64),
    /// This PC cannot take the file, in a sentence of the host's.
    Unfit(String),
    /// Tonarius on This PC restarted. They may have had it before them.
    Restarted,
    /// It wants a file of This PC's that it cannot have (`MISSED`).
    Missed,
    /// Too many of those: so many seconds it waits with the next.
    Rests(u64),
}

impl NotAsked {
    /// None: the link is gone, and with it whom to tell.
    pub(crate) fn of(refused: &Refused) -> Option<Self> {
        Some(match refused {
            Refused::NoLink => return None,
            Refused::Invalid => Self::Invalid,
            Refused::UnknownChat => Self::UnknownChat,
            Refused::OneOpen => Self::OneOpen,
            Refused::TooMany | Refused::TooSoon(_) => Self::TooMany,
            Refused::AfterNo(left) => Self::AfterNo(left.as_secs() + 1),
            Refused::Rests(left) => Self::Rests(left.as_secs() + 1),
        })
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ended {
    /// It is in Downloads under this name.
    Saved(String),
    /// Every piece was put, and the file of This PC's was the same to its end: the
    /// guest gives it its place, and its answer says whether it did.
    Sent,
    /// Nothing was copied, and this is why, in a sentence of the host's.
    Failed(String),
    Unsure,
}

/// A sentence of the host's, for a chat.
pub fn sentence(says: &str) -> String {
    says.chars().take(MAX_SAYS).map(|c| if c.is_control() { ' ' } else { c }).collect()
}

/// A piece of a file, for a word.
pub fn encoded(bytes: &[u8]) -> String {
    STANDARD.encode(bytes)
}

/// Its bytes, `PIECE` at most.
pub fn decoded(data: &str) -> Option<Vec<u8>> {
    if data.len() > PIECE.div_ceil(3) * 4 {
        return None;
    }
    STANDARD.decode(data).ok().filter(|bytes| !bytes.is_empty() && bytes.len() <= PIECE)
}

/// A chunk, as the guest answers with it. Every other word is answered with null.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Piece {
    data: String,
}

impl Piece {
    pub fn of(bytes: &[u8]) -> Self {
        Self { data: encoded(bytes) }
    }

    pub fn bytes(&self) -> Option<Vec<u8>> {
        decoded(&self.data)
    }
}

pub fn valid_reply(value: &Value) -> bool {
    value.is_null() || Piece::deserialize(value).is_ok_and(|piece| piece.bytes().is_some())
}

/// How many pieces a file of `size` bytes comes in.
pub fn pieces(size: u64) -> u64 {
    size.div_ceil(PIECE as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn offer() -> Value {
        json!({ "id": "1a".repeat(16), "offer": {
            "chat": "c-report", "leftMs": 1_500_000, "why": "It is done.", "name": "summary.pdf", "size": 24, "sha256": "0f".repeat(32)
        } })
    }

    #[test]
    fn only_a_whole_offer_of_a_bounded_length_is_one() {
        assert!(valid_event(&offer()));
        let (id, read) = Event::deserialize(offer()).unwrap().read().unwrap();
        let read = read.unwrap();
        assert_eq!((id.as_str(), read.left), (read.id.as_str(), LONGEST));
        assert!(matches!(&read.about, About::Has { sha256, .. } if *sha256 == [15; 32]) && read.to_pc());
        assert!(valid_event(&json!({ "id": "1a".repeat(16) })), "taken back");
        for id in [json!("../1"), json!("1A".repeat(16)), json!(7), json!("")] {
            assert!(!valid_event(&json!({ "id": id })));
        }
        for (key, value) in [
            ("chat", json!("c report")),
            ("leftMs", json!(0)),
            ("leftMs", json!(1_500_001)),
            ("leftMs", json!(-1)),
            ("why", json!(" \n")),
            ("why", json!("\u{43f}".repeat(MAX_WHY + 1))),
            ("name", json!("")),
            ("name", json!("a/b")),
            ("name", json!("x".repeat(MAX_NAME + 1))),
            ("size", json!(MAX_TO_PC + 1)),
            ("size", json!(-1)),
            ("sha256", json!("0f".repeat(31))),
            ("sha256", json!("0F".repeat(32))),
            ("sha256", json!("\u{e9}".repeat(32))),
            ("sha256", Value::Null),
            ("folder", json!("C:\\Windows")),
            ("environment", json!("work")),
        ] {
            let mut event = offer();
            event["offer"][key] = value.clone();
            assert!(!valid_event(&event), "{key}: {value}");
        }
    }

    #[test]
    fn a_wish_names_one_path_and_nothing_else() {
        let wants = || {
            json!({ "id": "1a".repeat(16), "wants": {
                "chat": "c-report", "leftMs": 1_500_000, "why": "For the totals.", "path": "Downloads/invoices.xlsx"
            } })
        };
        let (_, read) = Event::deserialize(wants()).unwrap().read().unwrap();
        let read = read.unwrap();
        assert!(!read.to_pc() && read.about == About::Wants { path: "Downloads/invoices.xlsx".into() });
        let mut longest = wants();
        longest["wants"]["path"] = json!("\u{43f}".repeat(MAX_PATH));
        assert!(valid_event(&longest));
        for (key, value) in [
            ("chat", json!("c report")),
            ("leftMs", json!(1_500_001)),
            ("why", json!(" ")),
            ("path", json!("")),
            ("path", json!("\u{43f}".repeat(MAX_PATH + 1))),
            ("path", json!(["C:\\a", "C:\\b"])),
            ("size", json!(1)),
        ] {
            let mut event = wants();
            event["wants"][key] = value.clone();
            assert!(!valid_event(&event), "{key}: {value}");
        }
        let mut both = wants();
        both["offer"] = offer()["offer"].clone();
        assert!(!valid_event(&both));
    }

    #[test]
    fn a_reply_is_one_piece_or_nothing() {
        assert!(valid_reply(&Value::Null));
        for (bytes, good) in [(1, true), (PIECE, true), (0, false), (PIECE + 1, false)] {
            let reply = json!(Piece::of(&vec![7; bytes]));
            assert_eq!(valid_reply(&reply), good, "{bytes}");
            assert_eq!(crate::guest_wire::valid_reply(COMMAND, &reply), good, "{bytes}, as the link has it");
        }
        for bad in [json!({ "data": "*" }), json!({ "data": "QQ==", "index": 4 }), json!({}), json!("QQ=="), json!([]), json!(true)] {
            assert!(!valid_reply(&bad), "{bad}");
        }
        let piece = PIECE as u64;
        assert_eq!([0, 1, piece, piece + 1, MAX_TO_PC].map(pieces), [0, 1, 1, 2, 200]);
    }

    #[test]
    fn a_word_reads_as_it_was_written() {
        let id = "1a".repeat(16);
        for word in [
            Word::Refused { id: id.clone(), why: NotAsked::AfterNo(30) },
            Word::Refused { id: id.clone(), why: NotAsked::OneOpen },
            Word::Chunk { id: id.clone(), index: 3 },
            Word::Ended { id: id.clone(), how: Ended::Saved("a.pdf".into()) },
            Word::Ended { id: id.clone(), how: Ended::Unsure },
            Word::Refused { id: id.clone(), why: NotAsked::Missed },
            Word::Sends { id: id.clone(), name: "a.pdf".into(), size: 3 },
            Word::Put { id: id.clone(), index: 0, data: encoded(b"abc") },
            Word::Ended { id: id.clone(), how: Ended::Sent },
        ] {
            assert_eq!(Word::deserialize(json!(word)).unwrap(), word);
            assert_eq!(word.id(), id);
        }
        assert!(Word::deserialize(json!({ "op": "chunk", "id": id, "index": 0, "path": "/etc" })).is_err());
        assert_eq!(sentence(&"a\n".repeat(MAX_SAYS)).chars().count(), MAX_SAYS);
    }
}
