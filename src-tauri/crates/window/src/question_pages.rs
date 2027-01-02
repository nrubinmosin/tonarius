//! Question pages, as the window asks its host for them (questions/ in
//! tonarius_lib): what it lists, opens, pins, copies and removes. The chats as the
//! window lists them, which an open page shows its answers' way by: what is on
//! disk is behind that. And the words a page comes by, from the core of the chat
//! that asks to the store of this PC (`wire`).

use crate::identity::Target;
use crate::state::WindowState;
use crate::term::paste::Provider;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// `OpenPage`, answered with an `Opening` once the page is there or did not
/// come, two minutes at most. By the person's click alone.
pub const OPEN: &str = "open_question_page";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OpenPage {
    pub id: String,
    /// In the browser the person has set for web pages, a tab among theirs.
    /// Asked only once they were told (`NO_BROWSER`) and agreed.
    #[serde(default)]
    pub default_browser: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Opening {
    Opened,
    /// Nothing was opened: the person is to be told `NO_BROWSER` first.
    NoBrowser,
    Failed {
        why: String,
    },
}

/// `{}`, answered with every `Row`, the last opened first.
pub const LIST: &str = "list_question_pages";
/// `Pin`.
pub const PIN: &str = "pin_question_page";
/// `Remove`, answered with `Removed`: takes the page and its answers away for
/// good, by the person's word.
pub const REMOVE: &str = "remove_question_page";
/// `One`: puts a copy a person can read into Downloads, answered with the
/// file's name there.
pub const COPY: &str = "copy_question_page";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct One {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pin {
    pub id: String,
    pub pinned: bool,
}

/// What goes with a page that did not reach its chat, as far as is known. A list
/// may be older than what is kept, so a removal names what the person was told.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Unsent {
    /// The answers as they were saved last; each edit is one more.
    pub revision: u64,
    /// Some are on their way, or nobody can tell whether they arrived.
    pub sending: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Remove {
    pub id: String,
    /// What the person agreed to lose; None where they were asked nothing.
    pub agreed: Option<Unsent>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Removed {
    Removed,
    /// The page is there as it was: this would go with it, and the person has
    /// not agreed to that.
    Asks {
        unsent: Unsent,
    },
}

/// A page in the list.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Row {
    pub id: String,
    /// None where the page does not read now: what it was is not known then, and
    /// it can still be removed.
    pub page: Option<About>,
    /// In milliseconds since 1970: when the person last opened it, or when it
    /// came where they did not.
    pub opened: u64,
    pub pinned: bool,
    pub stands: Stands,
    /// The answers, or changes to them, that are not known to be in the chat.
    pub unsent: Option<Unsent>,
    /// A copy of it can be had: it reads, or answers of it do.
    pub copies: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct About {
    pub title: String,
    /// The id of the Docker environment its chat is in, None for This PC.
    pub environment: Option<String>,
    /// The id of the chat that asked.
    pub chat: String,
    pub place: Place,
    /// The person has not opened it yet.
    pub new: bool,
    pub items: usize,
    pub answered: usize,
}

/// The chat that asked, in words the person knows it by.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Place {
    /// Empty where the chat is not in the list.
    pub name: String,
    /// Its CLI, and the account after a ` · `.
    pub account: String,
    /// The environment's name.
    pub environment: Option<String>,
    /// Why answers cannot be sent now, where that is so.
    pub away: Option<Away>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Away {
    /// The chat is not in the list any more.
    NoChat,
    /// The environment was removed.
    NoEnvironment,
}

impl Away {
    pub fn words(self) -> &'static str {
        match self {
            Away::NoChat => "Its chat is not in the list any more: answers can be saved and copied, not sent.",
            Away::NoEnvironment => "Its Docker environment was removed: answers can be saved and copied, not sent.",
        }
    }
}

/// How far the answers of a page are.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Stands {
    Unanswered,
    InProgress,
    /// All that was saved is in the chat.
    Sent,
    /// On their way, and the chat has yet to take them.
    Waiting,
    /// Nobody can tell whether they arrived but the person, who says so on the
    /// page.
    Unsure,
    /// The page does not read now, and nobody can tell.
    Unread,
}

impl Stands {
    pub fn words(self) -> &'static str {
        match self {
            Stands::Unanswered => "Unanswered",
            Stands::InProgress => "In progress",
            Stands::Sent => "Sent",
            Stands::Waiting => "Waiting to go in",
            Stands::Unsure => "Did they arrive?",
            Stands::Unread => "Cannot be read",
        }
    }
}

/// `event::QUESTION_PAGES`: something of the list is another than it was.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(tag = "what", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Changed {
    /// A page came.
    New { id: String, environment: Option<String>, chat: String, title: String },
    /// Which pages there are, or which of them are new.
    List,
    /// How far one is, its pin, or a send of its answers: nothing that shows
    /// outside the list.
    Page,
}

/// How a page comes from the core its chat runs in to the window, whose process
/// keeps it: `EVENT` has it, and `COMMAND` says what became of it.
pub mod wire {
    pub mod guest;

    use super::{Deserialize, Serialize};
    use serde_json::Value;

    /// To one window alone, a `Page`.
    pub const EVENT: &str = "question-page://keep";
    /// A `Said`, from the window the page was given to.
    pub const COMMAND: &str = "question_page_kept";

    /// A page as a chat handed it over. Nothing of it is checked yet: that is the
    /// window's process's, which keeps it.
    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct Page {
        /// The core's name for this call.
        pub id: String,
        /// The chat that asks, from the core's record of the session.
        pub chat: String,
        /// The one it is in, as `submission::Ask::Send` names it.
        pub conversation: String,
        /// The tool's arguments as they came.
        pub page: Value,
    }

    #[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
    #[serde(deny_unknown_fields)]
    pub struct Said {
        pub id: String,
        pub word: Word,
    }

    #[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
    #[serde(tag = "how", rename_all = "camelCase", rename_all_fields = "camelCase", deny_unknown_fields)]
    pub enum Word {
        /// It is on this PC's drive, and was not before where `new`.
        Kept { page: String, items: usize, new: bool },
        /// Nothing was kept, for what the chat handed over: why, in words for it.
        Refused { why: String },
        /// It was not kept, or nobody can tell, whatever it had handed over.
        Failed { why: String },
    }
}

/// What the person is told before a page opens in their own browser.
pub const NO_BROWSER: &str = "Tonarius found neither Microsoft Edge nor Google Chrome to open this page in a window of its own. \
    It can open in your default browser, as a tab beside your others. Extensions there can read the page and your answers.";

/// A chat of the window's list, in what a page says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub provider: Provider,
    pub account: String,
}

static CHATS: Mutex<Option<HashMap<Target, HashMap<String, Listed>>>> = Mutex::new(None);

/// The list of `target` changed.
pub(crate) fn list(target: Target, state: &WindowState) {
    let listed = |c: &crate::state::Chat| Listed { name: c.name.clone(), provider: c.provider, account: c.account.clone() };
    let chats = state.chats().map(|c| (c.id.clone(), listed(c))).collect();
    CHATS.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_default().insert(target, chats);
}

/// The chat as the window has it now, `Some(None)` where it is not in the list.
/// None where the list of `target` has not come in this run.
pub fn listed(target: &Target, chat: &str) -> Option<Option<Listed>> {
    let all = CHATS.lock().unwrap_or_else(PoisonError::into_inner);
    Some(all.as_ref()?.get(target)?.get(chat).cloned())
}
