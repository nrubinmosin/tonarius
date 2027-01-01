//! This PC's two ends of a file copied between an environment and this PC:
//! the writer of a new file into Downloads (`downloads.rs`, on the rules for
//! names and types in `names.rs`), and the reader of one file the person
//! allowed (`reader.rs`, on the rules for places in `places.rs`). Both take
//! plain arguments and know nothing of a chat, a card or a link, and neither
//! asks anybody: whoever calls them has the person's yes in between.
//!
//! What a guest says (a name, a path, a size) is not trusted here, and what it
//! may hear back is a type of its own (`places::Answer`).

mod downloads;
mod names;
#[cfg(test)]
pub(super) mod online;
mod places;
mod reader;

pub(crate) use downloads::{judge as judge_downloads, Downloads, Look, NotSaved, Saved};
pub(crate) use names::Kind;
#[cfg(test)]
pub(crate) use places::tests::Pc;
pub(crate) use places::{judge as judge_file, Answer, Judged, Offer, Refused};
pub(crate) use reader::Reading;

/// What one piece of a file is on its way, in both directions.
pub(crate) const CHUNK: usize = tonarius_window::file_copy::PIECE;
