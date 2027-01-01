//! The requests of sessions that the person decide an edit, while they wait
//! (host.rs `request`, agents/late.rs). They are in the core's memory alone, as
//! the session is: a mark in the inbox (`Prompt`) that has none here is of one
//! that is over, or went with a core, and `Queue::expire` lets go of it.
//!
//! The lock here is taken under the Library's and never around it, and nothing
//! is called with it held.
use super::Queue;
use crate::agents::operator::wait_now;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tonarius_window::reading::Clock;

/// How often a wait looks whether its request still stands.
const LOOK: Duration = Duration::from_millis(500);

/// How a request ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    /// The person accepted the edit, or rejected it.
    Decided(bool),
    /// The edit left Review undecided: replaced or taken back.
    Gone,
    NoAnswer,
    /// The session no longer asks.
    Withdrawn,
}

struct Ask {
    /// Its own: the next request about the same edit can be up before this one is
    /// dropped.
    serial: u64,
    /// The edit's.
    id: String,
    clock: Clock,
    end: Option<End>,
    /// The inbox the edit is in: each test has one of its own.
    #[cfg(test)]
    of: Option<std::path::PathBuf>,
}

static ASKS: (Mutex<Vec<Ask>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

fn asks() -> MutexGuard<'static, Vec<Ask>> {
    ASKS.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// A request that is up, until dropped, by its serial.
pub(super) struct Up(u64);

impl Drop for Up {
    fn drop(&mut self) {
        asks().retain(|a| a.serial != self.0);
    }
}

/// Puts up a request about edit `id`, on which there is one mark at a time
/// (`Queue::ask`). Under the Library lock.
pub(super) fn put(id: &str) -> Up {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let serial = NEXT.fetch_add(1, Ordering::Relaxed);
    let ask = Ask {
        serial,
        id: id.into(),
        clock: Clock::new(Instant::now(), wait_now()),
        end: None,
        #[cfg(test)]
        of: crate::library::test_data_dir(),
    };
    asks().push(ask);
    Up(serial)
}

/// Whether a request about edit `id` is up.
pub(super) fn open(id: &str) -> bool {
    asks().iter().any(|a| a.id == id && a.end.is_none())
}

/// Ends the requests whose edits `queue`, as it is saved, has no more. Under the
/// Library lock.
pub(super) fn settle(queue: &Queue) {
    for ask in asks().iter_mut().filter(|a| a.end.is_none()) {
        #[cfg(test)]
        if ask.of != crate::library::test_data_dir() {
            continue;
        }
        if let Some((_, accept)) = queue.decided.iter().find(|(id, _)| *id == ask.id) {
            ask.end = Some(End::Decided(*accept));
        } else if !queue.pending.contains_key(&ask.id) {
            ask.end = Some(End::Gone);
        }
    }
    ASKS.1.notify_all();
}

/// The window's word that the person reads edit `id`: how long the request about
/// it is up if they do nothing more. The last one put up has the mark.
pub(super) fn read(id: &str) -> Result<Duration, String> {
    let now = Instant::now();
    let mut asks = asks();
    let open = asks.iter_mut().rfind(|a| a.id == id && a.end.is_none() && !a.clock.over(now));
    let ask = open.ok_or("This request is no longer open.")?;
    ask.clock.act(now);
    Ok(ask.clock.left(now))
}

impl Up {
    /// Until the request ends. `stands`: whether the session still asks, asked
    /// every `LOOK` with no lock held. One that ends by neither the person nor the
    /// inbox is up until its mark is off (`ended`).
    pub(super) fn wait(&self, stands: &dyn Fn() -> bool) -> End {
        loop {
            if !stands() {
                return End::Withdrawn;
            }
            let asks = asks();
            let Some(ask) = asks.iter().find(|a| a.serial == self.0) else { return End::Withdrawn };
            if let Some(end) = ask.end {
                return end;
            }
            let left = ask.clock.left(Instant::now());
            if left.is_zero() {
                return End::NoAnswer;
            }
            drop(ASKS.1.wait_timeout(asks, left.min(LOOK)));
        }
    }

    /// How it ended, if the person or the inbox ended it.
    pub(super) fn ended(&self) -> Option<End> {
        asks().iter().find(|a| a.serial == self.0).and_then(|a| a.end)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{incoming, propose, reading, request, tools, update, Proposal};
    use super::*;
    use crate::agents::late::{forget_news_for_test, LIBRARY, QUICK_FOR_TEST};
    use crate::agents::operator::WAIT_FOR_TEST;
    use crate::agents::test_support::until;
    use crate::agents::{calling, forget, handed_for_test, news_for, register};
    use crate::library::testkit::Fixture;
    use crate::library::{TestData, TestPlace};
    use crate::mcp::Call;
    use serde_json::{json, Value};

    const SOON: Duration = Duration::from_millis(30);

    /// A data folder of this test's own, and a chat that asks from it.
    fn place(tag: &str, chat: &str) -> (Fixture, TestData) {
        let f = Fixture::new(tag);
        std::fs::create_dir_all(&f.dirs.data).unwrap();
        let data = TestData::at(&f.dirs.data);
        register(chat, crate::provider::Provider::Claude, "C:/p", "C:/acc/one", None, true, json!({}));
        (f, data)
    }

    /// A new skill, proposed: the edit's id.
    fn proposed(name: &str, body: &str) -> String {
        let text = format!("---\nname: {name}\ndescription: Does {name}.\n---\n{body}\n");
        let change = json!({ "key": format!("skills/{name}"), "action": "write", "files": [{ "path": "SKILL.md", "text": text }] });
        let author = Proposal { session: "lq-author".into(), label: "Author".into(), why: String::new() };
        propose(tools::Change::parse(&change).unwrap(), author).unwrap().unwrap()
    }

    fn row(edit: &str) -> Option<Value> {
        incoming(true).unwrap().as_array().unwrap().iter().find(|row| row["id"] == edit).cloned()
    }

    /// The person's click, on what Review shows.
    fn click(edit: &str, accept: bool) {
        let view = row(edit).unwrap()["view"].as_str().unwrap().to_owned();
        update(|dirs, vault, q| q.decide(dirs, vault, edit, &view, accept)).unwrap();
    }

    fn up(edit: &str) {
        until("the request is up", || open(edit).then_some(()));
    }

    fn told(chat: &str) -> String {
        let line = until("told", || news_for(chat).pop());
        assert_eq!(news_for(chat).len(), 1);
        forget_news_for_test(chat);
        line
    }

    #[test]
    fn the_session_hears_what_became_of_the_edit_it_asked_about() {
        let chat = "lq-told";
        let _place = place("asks-told", chat);
        let _calling = calling(chat);
        QUICK_FOR_TEST.set(SOON);
        type Does = fn(&str);
        let accepts: Does = |edit| click(edit, true);
        let rejects: Does = |edit| click(edit, false);
        let replaces: Does = |_| drop(proposed("replaced", "newer"));
        let cases = [
            ("taken", true, accepts, ["the user allowed it, and Tonarius has done it", r#""decision":"accepted""#]),
            ("left", false, rejects, ["the user allowed it, and Tonarius has done it", r#""decision":"rejected""#]),
            ("other", true, rejects, ["The user rejected the edit instead", "Do not ask again"]),
            ("against", false, accepts, ["The user accepted the edit instead", "Do not ask again"]),
            ("replaced", true, replaces, ["nothing was done", "no longer in Review"]),
        ];
        for (name, accept, does, says) in cases {
            let edit = proposed(name, "first");
            assert_eq!(request(chat, &edit, accept, &Call::new()).unwrap()["status"], "asked");
            up(&edit);
            assert!(row(&edit).unwrap()["request"].as_str().unwrap().contains(chat));
            does(&edit);
            let line = told(chat);
            let asked =
                format!(r#"Your {LIBRARY} to {} "skills/{name}" (edit {}): "#, if accept { "accept" } else { "reject" }, &edit[..8]);
            assert!(line.starts_with(&asked) && says.iter().all(|part| line.contains(part)), "{line}");
            assert!(row(&edit).is_none() && !open(&edit));
        }
        forget(chat);
    }

    /// The person decides while the call still waits: it has the answer, and no
    /// notice comes beside it.
    #[test]
    fn a_decision_in_time_is_the_calls_result() {
        let chat = "lq-call";
        let _place = place("asks-call", chat);
        let _calling = calling(chat);
        let edit = proposed("quick", "first");
        let (theirs, here) = (edit.clone(), TestPlace::here());
        let person = std::thread::spawn(move || {
            here.take();
            up(&theirs);
            click(&theirs, true);
        });
        assert_eq!(request(chat, &edit, true, &Call::new()), Ok(json!({ "id": edit, "decision": "accepted" })));
        person.join().unwrap();
        assert!(news_for(chat).is_empty());
        for gone in [edit.as_str(), "no such edit"] {
            assert!(request(chat, gone, true, &Call::new()).unwrap_err().contains("Library changed"));
            assert!(reading(gone).unwrap_err().contains("no longer open"));
        }
        forget(chat);
    }

    /// No decision in time, or a session that may ask no more: the mark goes, and
    /// the edit waits on with nothing done.
    #[test]
    fn a_request_that_ends_leaves_the_edit_as_it_was() {
        let chat = "lq-ends";
        let _place = place("asks-ends", chat);
        let _calling = calling(chat);
        QUICK_FOR_TEST.set(SOON);
        let edit = proposed("waits", "first");
        WAIT_FOR_TEST.set(Duration::from_millis(300));
        request(chat, &edit, true, &Call::new()).unwrap();
        let line = told(chat);
        assert!(line.contains("did not decide in time. The edit still waits in Library Review"), "{line}");
        assert_eq!(row(&edit).unwrap()["request"], Value::Null);

        WAIT_FOR_TEST.set(crate::agents::operator::OPERATOR_WAIT);
        request(chat, &edit, false, &Call::new()).unwrap();
        up(&edit);
        // As the call still waits, or after it.
        let another = request(chat, &edit, true, &Call::new()).map_or_else(|why| why, |_| told(chat));
        assert!(another.contains("A review is already open for this edit."), "{another}");
        handed_for_test(chat);
        let line = told(chat);
        assert!(line.contains("nothing was done") && line.contains("changed hands"), "{line}");
        assert!(!open(&edit) && row(&edit).unwrap()["request"].is_null());
        click(&edit, true);
        assert!(news_for(chat).is_empty());
        forget(chat);
    }

    /// One that is over and not dropped yet, as its thread is still on its way, takes
    /// nothing of the next about the same edit.
    #[test]
    fn a_request_that_is_over_leaves_the_next_about_its_edit_up() {
        let _place = place("asks-next", "lq-next");
        let edit = "lq-next-edit";
        let (old, next) = (put(edit), put(edit));
        let until = |up: &Up| asks().iter().find(|a| a.serial == up.0).unwrap().clock.until();
        let had = (until(&old), until(&next));
        std::thread::sleep(Duration::from_millis(5));
        read(edit).unwrap();
        assert!(until(&old) == had.0 && until(&next) > had.1, "the time of the one that is up");
        asks().iter_mut().find(|a| a.serial == old.0).unwrap().end = Some(End::Gone);
        assert_eq!((old.ended(), next.ended()), (Some(End::Gone), None));
        drop(old);
        assert!(open(edit) && read(edit).is_ok());
        assert_eq!(next.wait(&|| false), End::Withdrawn);
        drop(next);
        assert!(!open(edit) && read(edit).is_err());
        forget("lq-next");
    }

    #[test]
    fn a_request_outlasts_its_time_while_its_edit_is_read() {
        let chat = "lq-read";
        let _place = place("asks-read", chat);
        let _calling = calling(chat);
        QUICK_FOR_TEST.set(SOON);
        WAIT_FOR_TEST.set(Duration::from_millis(1500));
        let edit = proposed("read", "first");
        request(chat, &edit, true, &Call::new()).unwrap();
        up(&edit);
        let left = reading(&edit).unwrap()["leftMs"].as_u64().unwrap();
        assert!(left > tonarius_window::reading::IDLE.as_millis() as u64, "{left}");
        std::thread::sleep(Duration::from_secs(2));
        assert!(open(&edit) && news_for(chat).is_empty(), "past the time it had");
        click(&edit, false);
        assert!(told(chat).contains("The user rejected the edit instead"));
        assert!(reading(&edit).is_err());
        forget(chat);
    }
}
