//! Question pages (docs/adr/0055-question-pages.md): an agent hands over
//! sections, items, options, recommendations and pictures, and the person
//! answers them at their own time. Here are the checked form of a page
//! (`page.rs`, its pictures in `picture.rs`), where pages and answers are kept
//! (`store.rs`), and a page's life in a browser window of its own
//! (docs/adr/0057-question-page-window.md): the pages that are open
//! (`pages.rs`), the listener they speak with (`serve.rs`), the browser
//! (`browser.rs`) and the way of the answers into the chat (`deliver.rs`). A page
//! comes from the chat's core by `handover.rs`, and a copy of one to read is
//! `copy.rs`'s.
//!
//! The window's process owns the store, pages of an environment's chats
//! included: there is one window per data folder (desktop/single.rs), it keeps
//! the person's other private files, it is what shows a page, and the links to
//! environments end in it. A core may be replaced at any time, and an
//! environment's has no access to this PC's files.

mod browser;
mod copy;
mod deliver;
mod handover;
mod page;
mod pages;
mod picture;
mod serve;
mod store;
#[cfg(test)]
mod tests;

pub(crate) use browser::{is_profile, PROFILES_DIR};
pub(crate) use handover::pace;
pub(crate) use handover::{check as check_page, guest_word, hand_over, not_given, said, Kept, UnderWay, Unkept, UNDER_WAY};
pub(crate) use page::hex as page_hex;
pub(crate) use pages::{shown, Listed, Opening, Pages, Place, Way, World};
pub(crate) use store::{is_file, is_page, Asker, Problem, PAGES_DIR};

/// What `page::read` makes of a tool's arguments, for the fuzz target: the
/// page with its pictures as they would be kept, or the first row refused and why.
pub fn checked(args: &serde_json::Value) -> Result<(serde_json::Value, Vec<Vec<u8>>), (Option<usize>, &'static str)> {
    let read = page::read(args).map_err(|refused| (refused.faults[0].row, refused.faults[0].why))?;
    Ok((serde_json::to_value(&read.page).expect("a page is plain data"), read.pictures))
}

#[cfg(test)]
pub(crate) use tests::{fill_for_test, full_picture_page_for_test, with_environment_room};
