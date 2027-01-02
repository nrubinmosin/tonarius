//! What the person wrote under the questions of a chat's reports and has not
//! sent: kept by the window as it is typed, so that it outlives the sheet, the
//! window and a send that failed. Each answer belongs to one report. Private,
//! as the editor's drafts are (panels.rs).
//!
//! A file that does not read, or not all of it, is never written over: the sheet
//! says so, and the file is moved aside before the first write.

use super::{answer, args, Kept, Writer};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;
use tonarius_window::submission::{Keep, KeptAnswers, KeptRead, KEPT_MAX};

/// The data dir's own name for them (paths.rs `OWN_NAMES`).
pub(super) const FILE: &str = "question-answers.json";

/// The most kept, in reports and in bytes of text (`KEPT_MAX`, which one alone
/// may not pass either): past that, those written longest ago go.
const MOST: usize = 200;
/// That much text as JSON escapes it at worst, and what goes with it.
const FILE_MAX: u64 = 6 * KEPT_MAX as u64 + 1024 * 1024;

type All = Vec<KeptAnswers>;

pub(super) struct QuestionDrafts {
    kept: Kept<All>,
    writer: Arc<Writer<All>>,
    /// The file did not all read, since this window began.
    unread: Arc<AtomicBool>,
    path: PathBuf,
}

impl QuestionDrafts {
    pub(super) fn new(path: PathBuf) -> Self {
        let (from, place, unread) = (path.clone(), path.clone(), Arc::new(AtomicBool::new(false)));
        // Still at its place, for the first write to move aside.
        let in_the_way = Arc::new(AtomicBool::new(false));
        let (said, left) = (Arc::clone(&unread), Arc::clone(&in_the_way));
        let kept = Kept::new(move || {
            let (all, whole) = read(&from);
            said.store(!whole, SeqCst);
            left.store(!whole, SeqCst);
            all
        });
        let writer = Writer::new("answers", move |all| {
            if in_the_way.load(SeqCst) {
                put_aside(&path)?;
                in_the_way.store(false, SeqCst);
            }
            write(&path, all)
        });
        Self { kept, writer, unread, path: place }
    }

    /// `{ chat }`: what is kept for it, the last written first. `{}`: what is on
    /// its way into any chat.
    pub(super) fn get(&self, a: Value) -> Result<Value, String> {
        #[derive(serde::Deserialize)]
        struct A {
            chat: Option<String>,
        }
        let A { chat } = args(a)?;
        let asked = |k: &&KeptAnswers| chat.as_ref().map_or(k.submission.is_some(), |chat| k.chat == *chat);
        let mut answers: All = self.kept.with(|all| all.iter().filter(asked).cloned().collect());
        answers.sort_by_key(|k| std::cmp::Reverse(k.at));
        // Neither read nor moved (`secret::move_aside`), so nothing is written.
        let blocked = std::fs::symlink_metadata(&self.path).is_ok_and(|m| m.is_dir());
        answer(KeptRead { answers, unread: self.unread.load(SeqCst), blocked })
    }

    /// A `Keep`, sent on the window's thread: waits for no file (kept.rs).
    pub(super) fn set(&self, a: Value) -> Result<Value, String> {
        let keep: Keep = args(a)?;
        // The sheet says so, and sends none (`KEPT_MAX`).
        if matches!(&keep, Keep::Put { answers } if answers.len() > KEPT_MAX) {
            return Err("these answers are too long to be kept; those kept before stay".into());
        }
        let writer = Arc::clone(&self.writer);
        self.kept.change(move |all| {
            if changed(all, keep) {
                writer.put(all.clone());
            }
        });
        Ok(Value::Null)
    }

    pub(super) fn flush(&self, timeout: Duration) -> Result<(), String> {
        if !self.kept.settled(timeout) {
            return Err("the answers to questions are still being read".into());
        }
        self.writer.flush(timeout)
    }

    pub(super) fn retire(&self) {
        self.writer.retire();
    }
}

/// Does `keep` to `all`, and says whether anything changed.
fn changed(all: &mut All, keep: Keep) -> bool {
    let before = all.len();
    match keep {
        Keep::Put { answers } => {
            let at = all.iter().position(|k| k.same_report(&answers));
            if at.is_some_and(|at| all[at] == answers) {
                return false;
            }
            if let Some(at) = at {
                all.remove(at);
            }
            if answers.is_empty() {
                return at.is_some();
            }
            all.push(answers);
            bound(all);
            true
        }
        Keep::Sent { chat, submission } => {
            all.retain(|k| k.chat != chat || k.submission.as_ref() != Some(&submission));
            all.len() != before
        }
        Keep::Ended { chat, submission } => {
            let Some(at) = all.iter().position(|k| k.chat == chat && k.submission.as_ref() == Some(&submission)) else { return false };
            all[at].submission = None;
            if all[at].is_empty() {
                all.remove(at);
            }
            true
        }
        Keep::Deleted { chat } => {
            all.retain(|k| k.chat != chat);
            all.len() != before
        }
    }
}

/// Lets go of the first, those written longest ago. The last alone is within
/// the bound (`set`).
fn bound(all: &mut All) {
    let mut text: usize = all.iter().map(KeptAnswers::len).sum();
    let mut go = 0;
    while all.len() - go > 1 && (all.len() - go > MOST || text > KEPT_MAX) {
        text -= all[go].len();
        go += 1;
    }
    all.drain(..go);
}

/// Every entry that reads, and whether that is all the file holds.
fn read(path: &Path) -> (All, bool) {
    let not_read = |what: String| crate::log::warn("window", &format!("{what} of the kept answers to questions did not read"));
    let entries: Vec<Value> = match crate::secret::read_private(path, FILE_MAX).map(|bytes| bytes.map(|b| serde_json::from_slice(&b))) {
        Ok(Some(Ok(entries))) => entries,
        Ok(None) => return (All::new(), true),
        Ok(Some(Err(e))) => {
            not_read(format!("the file ({e})"));
            return (All::new(), false);
        }
        Err(e) => {
            not_read(format!("the file ({e})"));
            return (All::new(), false);
        }
    };
    let held = entries.len();
    let all: All = entries.into_iter().filter_map(|entry| serde_json::from_value(entry).ok()).collect();
    if all.len() < held {
        not_read(format!("{} of {held}", held - all.len()));
    }
    let whole = all.len() == held;
    (all, whole)
}

/// Out of the way of a new file, as it may hold what the person wrote.
fn put_aside(path: &Path) -> Result<(), String> {
    match crate::secret::move_aside(path) {
        Ok(aside) => crate::log::warn("window", &format!("the kept answers to questions that did not read are in {}", aside.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("cannot move the unread answers to questions aside: {e}")),
    }
    Ok(())
}

fn write(path: &Path, all: &All) -> Result<(), String> {
    if all.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("cannot forget the answers to questions: {e}")),
            _ => Ok(()),
        };
    }
    let json = serde_json::to_vec(all).map_err(|e| e.to_string())?;
    crate::secret::write_private_synced(path, &json).map_err(|e| format!("cannot keep the answers to questions: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kept(chat: &str, cursor: u64, text: &str) -> KeptAnswers {
        serde_json::from_value(json!({
            "chat": chat,
            "source": { "key": "1", "conversation": "a".repeat(64), "cursor": cursor, "digest": "b".repeat(64) },
            "questions": { "kind": "list", "truncated": false, "before": "", "after": "",
                           "items": [{ "marker": "1.", "text": "1. Ship it?" }] },
            "answers": [text], "at": cursor, "submission": null,
        }))
        .unwrap()
    }

    fn asked(drafts: &QuestionDrafts, a: Value) -> KeptRead {
        serde_json::from_value(drafts.get(a).unwrap()).unwrap()
    }

    fn texts(drafts: &QuestionDrafts, chat: &str) -> Vec<String> {
        asked(drafts, json!({ "chat": chat })).answers.into_iter().map(|k| k.answers[0].clone()).collect()
    }

    fn put(drafts: &QuestionDrafts, answers: &KeptAnswers) {
        drafts.set(json!({ "op": "put", "answers": answers })).unwrap();
    }

    /// Each report's answers stand alone, and the next window finds them.
    #[test]
    fn answers_are_kept_by_their_report_through_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let drafts = QuestionDrafts::new(path.clone());
        for one in [kept("a", 1, "first"), kept("a", 2, "second"), kept("b", 3, "other chat"), kept("a", 1, "first, more")] {
            put(&drafts, &one);
        }
        drafts.flush(Duration::from_secs(10)).unwrap();
        drafts.retire();
        let next = QuestionDrafts::new(path.clone());
        assert_eq!(texts(&next, "a"), ["second", "first, more"]);
        assert_eq!(texts(&next, "b"), ["other chat"]);
        // A cleared field keeps nothing of its report.
        put(&next, &kept("a", 2, " \n"));
        assert_eq!(texts(&next, "a"), ["first, more"]);
        next.set(json!({ "op": "deleted", "chat": "a" })).unwrap();
        next.set(json!({ "op": "deleted", "chat": "b" })).unwrap();
        next.flush(Duration::from_secs(10)).unwrap();
        assert!(!path.exists(), "nothing kept leaves no file");
        next.retire();
    }

    /// Only the answers that went in with that send are let go of: what was
    /// written under the same report since, or sent again, stays.
    #[test]
    fn a_send_lets_go_of_its_own_answers_alone() {
        let sent = |id: &str| Keep::Sent { chat: "a".into(), submission: id.into() };
        let under = |id: &str| KeptAnswers { submission: Some(id.into()), ..kept("a", 1, "yes") };
        let mut all = vec![under("s2"), kept("a", 2, "later")];
        assert!(!changed(&mut all, sent("s1")));
        assert!(!changed(&mut all, Keep::Sent { chat: "b".into(), submission: "s2".into() }));
        assert_eq!(all.len(), 2);
        assert!(changed(&mut all, sent("s2")));
        assert_eq!(all, [kept("a", 2, "later")]);
        // On its way, it is kept with its fields cleared too.
        let on_its_way = KeptAnswers { answers: vec![String::new()], ..under("s3") };
        assert!(changed(&mut all, Keep::Put { answers: on_its_way }));
        assert_eq!(all.len(), 2);
        // A send that ended with nothing typed leaves what is written there by now.
        let ended = |id: &str| Keep::Ended { chat: "a".into(), submission: id.into() };
        assert!(changed(&mut all, ended("s3")));
        assert_eq!(all, [kept("a", 2, "later")]);
        all.push(under("s4"));
        assert!(!changed(&mut all, ended("s2")) && changed(&mut all, ended("s4")));
        assert_eq!(all, [kept("a", 2, "later"), kept("a", 1, "yes")]);
    }

    /// The window that starts goes on after every one of them.
    #[test]
    fn what_is_on_its_way_is_found_over_all_chats() {
        let dir = tempfile::tempdir().unwrap();
        let drafts = QuestionDrafts::new(dir.path().join(FILE));
        put(&drafts, &kept("a", 1, "written"));
        for (chat, at) in [("a", 2), ("b", 3)] {
            put(&drafts, &KeptAnswers { submission: Some("s".into()), ..kept(chat, at, "sent") });
        }
        let chats: Vec<_> = asked(&drafts, json!({})).answers.into_iter().map(|k| (k.chat, k.at)).collect();
        assert_eq!(chats, [("b".to_owned(), 3), ("a".to_owned(), 2)]);
        drafts.retire();
    }

    #[test]
    fn the_oldest_go_once_there_are_too_many_or_too_much() {
        let mut all = All::new();
        for n in 0..MOST as u64 + 5 {
            changed(&mut all, Keep::Put { answers: kept("a", n, "x") });
        }
        assert_eq!((all.len(), all[0].source.cursor), (MOST, 5));
        let big = "x".repeat(KEPT_MAX / 2);
        changed(&mut all, Keep::Put { answers: kept("a", 900, &big) });
        changed(&mut all, Keep::Put { answers: kept("a", 901, &big) });
        assert_eq!(all.iter().map(|k| k.source.cursor).collect::<Vec<_>>(), [901]);
    }

    /// A list no other window could read again is not written in the first place.
    #[test]
    fn answers_too_long_to_be_read_again_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let drafts = QuestionDrafts::new(path.clone());
        put(&drafts, &kept("a", 1, "before"));
        let long = json!({ "op": "put", "answers": kept("a", 1, &"x".repeat(KEPT_MAX)) });
        assert!(drafts.set(long).is_err());
        assert_eq!(texts(&drafts, "a"), ["before"]);
        // The longest taken, as JSON at its worst.
        let room = KEPT_MAX - kept("a", 1, "").len();
        put(&drafts, &kept("a", 1, &"\u{1}".repeat(room)));
        drafts.flush(Duration::from_secs(30)).unwrap();
        drafts.retire();
        assert!(read(&path).1);
    }

    /// What does not read is said, is never written over, and takes nothing else
    /// with it.
    #[test]
    fn a_file_that_does_not_all_read_is_set_aside_before_the_first_write() {
        let good = serde_json::to_value(kept("a", 1, "good")).unwrap();
        let broken = json!([good, { "chat": "a" }]).to_string();
        for (holds, offered) in [("{\"not\": \"a list\"}", vec![]), ("[{", vec![]), (broken.as_str(), vec!["good"])] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(FILE);
            crate::secret::write_private_synced(&path, holds.as_bytes()).unwrap();
            let drafts = QuestionDrafts::new(path.clone());
            assert!(asked(&drafts, json!({ "chat": "a" })).unread, "{holds}");
            assert_eq!(texts(&drafts, "a"), offered, "{holds}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), holds, "looking moves nothing");
            put(&drafts, &kept("a", 2, "new"));
            put(&drafts, &kept("b", 3, "newer"));
            drafts.flush(Duration::from_secs(10)).unwrap();
            assert!(asked(&drafts, json!({ "chat": "a" })).unread, "the sheet that opens next says it too");
            drafts.retire();
            let others = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.path()).filter(|p| *p != path);
            let aside: Vec<_> = others.collect();
            assert_eq!(aside.len(), 1, "{aside:?}");
            assert!(crate::paths::tonarius_own(aside[0].file_name().unwrap().to_str().unwrap(), "tonarius.exe"), "{aside:?}");
            assert_eq!(std::fs::read_to_string(&aside[0]).unwrap(), holds);
            let (all, whole) = read(&path);
            assert!(whole && all.len() == offered.len() + 2, "{holds}");
        }
    }

    /// As the editor's draft: a file that is not Tonarius's alone is not read.
    #[test]
    fn what_is_no_file_of_tonarius_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        assert_eq!(read(&path), (All::new(), true), "none yet is no error");
        std::fs::create_dir(&path).unwrap();
        assert_eq!(read(&path), (All::new(), false));
    }

    /// What a folder holds is not Tonarius's to move. The answers stay with this
    /// window, and are written once the folder is gone.
    #[test]
    fn a_folder_at_their_place_stays_and_is_said() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("letter.txt"), "mine").unwrap();
        let drafts = QuestionDrafts::new(path.clone());
        put(&drafts, &kept("a", 1, "new"));
        assert!(drafts.flush(Duration::from_secs(10)).is_err());
        assert_eq!(std::fs::read_to_string(path.join("letter.txt")).unwrap(), "mine");
        assert!(asked(&drafts, json!({ "chat": "a" })).blocked);
        assert_eq!(texts(&drafts, "a"), ["new"]);
        std::fs::remove_dir_all(&path).unwrap();
        drafts.flush(Duration::from_secs(30)).unwrap();
        assert!(!asked(&drafts, json!({ "chat": "a" })).blocked);
        drafts.retire();
        assert_eq!(read(&path), (vec![kept("a", 1, "new")], true));
    }
}
