//! Question pages in a browser window, for the window's commands: which chat a
//! page's answers go to, the way to its core, and when what an ended run left is
//! seen to. The pages themselves are questions/'s.

use super::{environments, state_file};
use crate::questions::{shown, Asker, Listed, Opening, Pages, Place, Way, World};
use serde_json::Value;
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tonarius_window::dto::ThemePref;
use tonarius_window::identity::Target;
use tonarius_window::question_pages::Listed as Chat;
use tonarius_window::question_pages::{OpenPage, Opening as Answer};
use tonarius_window::submission::{Ask, State, WAIT};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

static PAGES: OnceLock<Arc<Pages>> = OnceLock::new();

/// The one store and its open pages, of this data folder.
fn pages() -> &'static Arc<Pages> {
    PAGES.get_or_init(|| Pages::new(&crate::paths::data_dir(), Box::new(Desktop)))
}

/// `OpenPage`. Blocks until the page is there or did not come.
pub(super) fn open(args: Value) -> Result<Value, String> {
    let OpenPage { id, default_browser } = serde_json::from_value(args).map_err(|e| format!("bad arguments: {e}"))?;
    if crate::elevation::refusal().is_some() {
        return Err("Tonarius runs as administrator, and so would the browser.".into());
    }
    let way = if default_browser { Way::Default(crate::desktop::web::open_page) } else { Way::Own { headless: crate::background() } };
    let answer = match pages().open(&id, &way).map_err(|why| why.to_string())? {
        Opening::Opened => Answer::Opened,
        Opening::NoBrowser => Answer::NoBrowser,
        Opening::Failed(why) => Answer::Failed { why },
    };
    serde_json::to_value(answer).map_err(|e| e.to_string())
}

/// As the window starts, and once a day.
pub(super) fn start() {
    let run = || {
        pages().begin();
        loop {
            std::thread::sleep(DAY);
            pages().tidy();
        }
    };
    if let Err(e) = std::thread::Builder::new().name("tonarius-question-pages".into()).spawn(run) {
        crate::log::warn("questions", &format!("nothing looks after the question pages: {e}"));
    }
}

/// As the window goes: an open page says so.
pub(super) fn stop() {
    if let Some(pages) = PAGES.get() {
        pages.close();
    }
}

/// The chat by the window's own list. Before that has come in this run, by the
/// one on disk, where an error is a list that does not say: it cannot be read,
/// or the chat may be in the part of it that was lost.
fn find(window: Option<Option<Chat>>, data: &Path, chat: &str) -> Result<Option<Chat>, String> {
    if let Some(chat) = window {
        return Ok(chat);
    }
    let of = |it: &tonarius_window::state::Chat| Chat { name: it.name.clone(), provider: it.provider, account: it.account.clone() };
    match state_file::saved_launches(data)?.find(chat) {
        Some(chat) => Ok(Some(of(chat))),
        None => state_file::all_launches(data).map(|_| None),
    }
}

struct Desktop;

impl World for Desktop {
    fn place(&self, asker: &Asker) -> Place {
        let (target, seen, data) = match &asker.environment {
            None => {
                let up = crate::corelink::core_state().state == "up";
                (Some(Target::ThisPc), environments::Seen { up, ..Default::default() }, crate::paths::data_dir())
            }
            Some(id) => (id.clone().try_into().ok().map(Target::Docker), environments::seen(id), environments::workspace_data(id)),
        };
        let environment = asker.environment.as_ref().map(|_| shown(&seen.name));
        let place = Place { environment, up: seen.up, gone: seen.gone, ..Place::default() };
        if seen.gone {
            return place;
        }
        let window = target.and_then(|target| tonarius_window::question_pages::listed(&target, &asker.chat));
        match find(window, &data, &asker.chat) {
            Ok(Some(chat)) => {
                // In the words of the sheet for a report's questions.
                let cli = tonarius_window::workspace::provider_label(chat.provider);
                let account = if chat.account.is_empty() { cli.to_owned() } else { format!("{cli} · {}", shown(&chat.account)) };
                Place { name: shown(&chat.name), account, listed: Listed::Yes, ..place }
            }
            Ok(None) => place,
            Err(_) => Place { listed: Listed::Unread, ..place },
        }
    }

    fn ask(&self, asker: &Asker, ask: Ask) -> Option<State> {
        let (cmd, args) = (tonarius_window::cmd::SUBMISSION.to_owned(), serde_json::to_value(ask).ok()?);
        let answer = match &asker.environment {
            None => crate::corelink::request_within(cmd, args, Some(WAIT), None),
            Some(id) => environments::request(id, cmd, args, WAIT),
        };
        serde_json::from_value(answer.ok()?).ok()
    }

    fn theme(&self) -> ThemePref {
        super::theme()
    }

    fn tell(&self, asker: &Asker, why: &str) {
        let place = self.place(asker);
        if place.listed == Listed::No {
            return;
        }
        // As the window tells of the answers to a report.
        let name: String = place.name.chars().take(80).collect();
        let origin = match &asker.environment {
            None => crate::corelink::native_binding(),
            Some(id) => match environments::binding(id) {
                Some(binding) => binding,
                None => return,
            },
        };
        let click = tonarius_window::desktop::ToastClick { origin, chat_id: Some(asker.chat.clone()), open: None };
        let notice = crate::desktop::notify::Notice {
            title: if name.is_empty() { "Answers to a question page".into() } else { format!("Answers to \u{201c}{name}\u{201d}") },
            body: why.to_owned(),
            click,
            sound: super::read_settings().prefs.sound,
        };
        if let Err(e) = crate::desktop::notify::show(notice) {
            crate::log::warn("questions", &format!("no notification of answers that did not arrive: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonarius_window::Provider;

    #[test]
    fn a_list_that_does_not_read_is_not_a_chat_that_is_gone() {
        let data = tempfile::tempdir().unwrap();
        let chat = |name: &str| Chat { name: name.into(), provider: Provider::Claude, account: "work".into() };
        let write = |chats: &str| {
            let text = format!(r#"{{ "version": 1, "folders": [{{ "id": "f1", "path": "/repo", "open": true, "chats": [{chats}] }}] }}"#);
            state_file::write(data.path(), &text).unwrap();
        };
        assert_eq!(find(None, data.path(), "c1"), Ok(None), "no list, no chat");
        write(r#"{ "id": "c1", "name": "Old shed", "provider": "claude", "account": "work", "effort": "" }"#);
        assert_eq!(find(None, data.path(), "c1"), Ok(Some(chat("Old shed"))));
        assert_eq!(find(None, data.path(), "c2"), Ok(None));
        // The window's own is newer than what is on disk.
        assert_eq!(find(Some(Some(chat("New shed"))), data.path(), "c1"), Ok(Some(chat("New shed"))));
        assert_eq!(find(Some(None), data.path(), "c1"), Ok(None));
        // One chat of it did not read: it may be this one.
        write(r#"{ "id": "c1", "name": "Old shed", "provider": "none", "account": "work", "effort": "" }"#);
        assert!(find(None, data.path(), "c1").is_err());
        state_file::write(data.path(), "{").unwrap();
        assert!(find(None, data.path(), "c1").is_err());
    }
}
