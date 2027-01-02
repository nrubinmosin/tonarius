//! Question pages, as the window asks its host to open one (questions/ in
//! tonarius_lib), and the chats as the window lists them, which an open page
//! shows its answers' way by: what is on disk is behind that.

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
