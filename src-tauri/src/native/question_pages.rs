//! Question pages for the window's commands, and those its core hands over: which
//! chat a page is of, the way to its core, where a copy goes, and when what an
//! ended run left is seen to. The pages themselves are questions/'s.

use super::{environments, state_file};
#[cfg(windows)]
use crate::environments::host_file::{Downloads, NotSaved, CHUNK};
use crate::questions::{shown, Asker, Listed, Opening, Pages, Place, Problem, UnderWay, Way, World, UNDER_WAY};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tonarius_window::dto::ThemePref;
use tonarius_window::identity::Target;
use tonarius_window::question_pages::Listed as Chat;
use tonarius_window::question_pages::{wire, Changed, One, OpenPage, Opening as Answer, Pin, Remove};
use tonarius_window::submission::{Ask, State, WAIT};

mod guest;
pub(super) use guest::guest_offer;

/// How long this PC's core has to take the word on a page: it only notes it.
const SAID: Duration = Duration::from_secs(20);

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

static PAGES: OnceLock<Arc<Pages>> = OnceLock::new();

/// The one store and its open pages, of this data folder.
fn pages() -> &'static Arc<Pages> {
    PAGES.get_or_init(|| Pages::new(&crate::paths::data_dir(), Box::new(Desktop)))
}

fn read<T: DeserializeOwned>(args: Value) -> Result<T, String> {
    serde_json::from_value(args).map_err(|e| format!("bad arguments: {e}"))
}

/// Why something was not done, as a sentence for the person.
fn sentence(why: &Problem) -> String {
    let why = why.to_string();
    let mut letters = why.chars();
    letters.next().map(|first| format!("{}{}.", first.to_uppercase(), letters.as_str())).unwrap_or_default()
}

/// A page this PC's core hands over for a chat of its own (`wire::EVENT`). On a
/// thread of its own, one of a few (`UNDER_WAY`): the page is checked and written
/// to the drive, and the core is told what became of it. Who asks is the core's
/// word, which comes over this user's own link to it. This is the link's reader,
/// which is not to wait.
pub(super) fn came(payload: Value) {
    let wire::Page { id, chat, conversation, page } = match serde_json::from_value(payload) {
        Ok(page) => page,
        Err(_) => return crate::log::warn("questions", "the core handed over a question page in a form this window does not know"),
    };
    let at_once = |word: wire::Word| {
        if let Err(e) = crate::corelink::hand_on(wire::COMMAND, json!(wire::Said { id: id.clone(), word })) {
            crate::log::warn("questions", &format!("the core was not told that a question page was not taken: {e}"));
        }
    };
    let place = match UNDER_WAY.begin() {
        Ok(place) => place,
        Err(word) => return at_once(word),
    };
    let asker = Asker { environment: None, chat, conversation };
    let run = {
        let id = id.clone();
        move || {
            // To the very end: the core may have given this page up long ago.
            let _place = place;
            let said = wire::Said { id, word: pages().take_in(&asker, &page) };
            if let Err(e) = crate::corelink::request_within(wire::COMMAND.to_owned(), json!(said), Some(SAID), None) {
                crate::log::warn("questions", &format!("the core was not told what became of a question page: {e}"));
            }
        }
    };
    if let Err(e) = std::thread::Builder::new().name("tonarius-question-keep".into()).spawn(run) {
        crate::log::warn("questions", &format!("no thread to keep a question page: {e}"));
        at_once(UnderWay::none_left());
    }
}

pub(super) fn list(_: Value) -> Result<Value, String> {
    Ok(json!(pages().list().map_err(|why| sentence(&why))?))
}

pub(super) fn pin(args: Value) -> Result<Value, String> {
    let Pin { id, pinned } = read(args)?;
    pages().pin(&id, pinned).map(|()| Value::Null).map_err(|why| sentence(&why))
}

pub(super) fn remove(args: Value) -> Result<Value, String> {
    let Remove { id, agreed } = read(args)?;
    Ok(json!(pages().remove(&id, agreed).map_err(|why| sentence(&why))?))
}

/// A copy in Downloads: the name it has there.
pub(super) fn copy(args: Value) -> Result<Value, String> {
    let One { id } = read(args)?;
    let copied = pages().copied(&id).map_err(|why| sentence(&why))?;
    save(&copied.name(), copied.html().as_bytes()).map(Value::from)
}

#[cfg(windows)]
fn save(name: &str, bytes: &[u8]) -> Result<String, String> {
    let to = Downloads::current(super::file_copy::judged).map_err(|why| why.to_string())?;
    save_in(&to, name, bytes).map_err(|why| why.to_string())
}

#[cfg(not(windows))]
fn save(_: &str, _: &[u8]) -> Result<String, String> {
    Err("Tonarius saves copies of question pages on Windows alone.".into())
}

/// As a file an environment gives: whole or not at all, never over one that is
/// there, and marked as come from outside, as what it says is an agent's.
#[cfg(windows)]
fn save_in(to: &Downloads, name: &str, bytes: &[u8]) -> Result<String, NotSaved> {
    use sha2::{Digest, Sha256};
    let look = to.look(name, bytes.len() as u64)?;
    let saving = to.save(&look, Sha256::digest(bytes).into())?;
    let saving = bytes.chunks(CHUNK).try_fold(saving, |saving, bytes| saving.chunk(bytes))?;
    Ok(saving.finish()?.name)
}

/// `OpenPage`. Blocks until the page is there or did not come.
pub(super) fn open(args: Value) -> Result<Value, String> {
    let OpenPage { id, default_browser } = read(args)?;
    if crate::elevation::refusal().is_some() {
        return Err("Tonarius runs as administrator, and so would the browser.".into());
    }
    let way = if default_browser { Way::Default(crate::desktop::web::open_page) } else { Way::Own { headless: crate::background() } };
    let answer = match pages().open(&id, &way).map_err(|why| sentence(&why))? {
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

/// The chat by the window's own list. This PC alone can use its list on disk
/// before the window's comes. An environment's saved list may contain a chat
/// from an incomplete list the window refused.
fn find(window: Option<Option<Chat>>, data: &Path, chat: &str, is_guest: bool) -> Result<Option<Chat>, String> {
    if let Some(chat) = window {
        return Ok(chat);
    }
    if is_guest {
        return Err("the window has not published this environment's chat list".into());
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
        match find(window, &data, &asker.chat, asker.environment.is_some()) {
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

    fn changed(&self, what: Changed) {
        // `event::QUESTION_PAGES`.
        crate::emit::to_ui("question-pages://changed", what);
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
    fn what_was_not_done_is_said_in_a_sentence() {
        assert_eq!(sentence(&Problem::Gone), "The question page is not there any more.");
        for call in [pin, remove, copy, open] {
            assert!(call(json!({ "page": "1" })).unwrap_err().starts_with("bad arguments"));
        }
    }

    /// On the link's own reader: a wait for the core's answer would never end.
    #[test]
    fn a_page_too_many_is_answered_at_once_and_without_a_thread() {
        let link = crate::corelink::test_link::TestLink::new();
        link.connect(Some(crate::corelink::test_link::core_id(1)));
        let places: Vec<_> = std::iter::from_fn(|| UNDER_WAY.begin().ok()).collect();
        assert!(!places.is_empty());
        came(json!(wire::Page { id: "1".into(), chat: "chat-1".into(), conversation: "0f".repeat(32), page: json!({}) }));
        assert_eq!(link.waiting(), 1, "its word is on its way as this returns");
    }

    #[cfg(windows)]
    #[test]
    fn a_copy_is_written_over_no_file() {
        let folder = tempfile::tempdir().unwrap();
        let to = Downloads::open(folder.path(), |_| Ok(true)).unwrap();
        std::fs::write(folder.path().join("The garden.html"), "mine").unwrap();
        let bytes = vec![b'a'; CHUNK + 1];
        assert_eq!(save_in(&to, "The garden.html", &bytes).unwrap(), "The garden (2).html");
        assert_eq!(save_in(&to, "The garden.html", b"<p>").unwrap(), "The garden (3).html");
        let read = |name: &str| std::fs::read(folder.path().join(name)).unwrap();
        assert_eq!((read("The garden.html"), read("The garden (2).html")), (b"mine".to_vec(), bytes));
    }

    #[test]
    fn a_list_that_does_not_read_is_not_a_chat_that_is_gone() {
        let data = tempfile::tempdir().unwrap();
        let chat = |name: &str| Chat { name: name.into(), provider: Provider::Claude, account: "work".into() };
        let write = |chats: &str| {
            let text = format!(r#"{{ "version": 1, "folders": [{{ "id": "f1", "path": "/repo", "open": true, "chats": [{chats}] }}] }}"#);
            state_file::write(data.path(), &text).unwrap();
        };
        assert_eq!(find(None, data.path(), "c1", false), Ok(None), "no list, no chat");
        write(r#"{ "id": "c1", "name": "Old shed", "provider": "claude", "account": "work", "effort": "" }"#);
        assert_eq!(find(None, data.path(), "c1", false), Ok(Some(chat("Old shed"))));
        assert_eq!(find(None, data.path(), "c2", false), Ok(None));
        // The window's own is newer than what is on disk.
        assert_eq!(find(Some(Some(chat("New shed"))), data.path(), "c1", false), Ok(Some(chat("New shed"))));
        assert_eq!(find(Some(None), data.path(), "c1", false), Ok(None));
        // One chat of it did not read: it may be this one.
        write(r#"{ "id": "c1", "name": "Old shed", "provider": "none", "account": "work", "effort": "" }"#);
        assert!(find(None, data.path(), "c1", false).is_err());
        state_file::write(data.path(), "{").unwrap();
        assert!(find(None, data.path(), "c1", false).is_err());
    }

    #[test]
    fn question_guest_offer_cannot_use_an_unpublished_chat_list() {
        let data = tempfile::tempdir().unwrap();
        let kept = r#"{ "version": 1, "folders": [{ "id": "f1", "path": "/repo", "open": true,
            "chats": [{ "id": "c1", "name": "Old shed", "provider": "claude", "account": "work", "effort": "" }] }] }"#;
        state_file::write(data.path(), kept).unwrap();
        assert!(find(None, data.path(), "c1", true).is_err(), "wait for the window's list even where disk has the chat");
        assert_eq!(find(Some(None), data.path(), "c1", true), Ok(None));
    }
}
