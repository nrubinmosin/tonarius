//! Where pages and answers are kept (store.rs).

use super::super::copy::Sent;
use super::super::store::{Opened, Problem, Receipt, Room, Row, Store, ANSWERS_MAX, ANSWERS_ROOM, KEPT_MS, UNSURE_KEPT, WORDS_MAX};
use super::super::{is_file, is_page, PAGES_DIR};
use super::*;
use crate::throttle::at_time_for_test;
use std::path::PathBuf;
use tonarius_window::question_pages::{Removed, Unsent};

const NOW: u64 = 1_790_000_000_000;

/// A data folder with one page in it, its answers at revision 2.
struct Kept {
    data: tempfile::TempDir,
    store: Store,
    id: String,
}

fn first() -> Vec<Answer> {
    vec![answer("bed", "north", "")]
}

fn second() -> Vec<Answer> {
    vec![answer("bed", "south", "If it rains."), answer("seeds", "", "Forty.")]
}

fn kept() -> Kept {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let id = store.keep(&local("chat-1"), &page("garden-1")).unwrap().id;
    assert_eq!(store.save(&id, 0, first()).unwrap(), 1);
    assert_eq!(store.save(&id, 1, second()).unwrap(), 2);
    Kept { data, store, id }
}

impl Kept {
    fn folder(&self) -> PathBuf {
        self.data.path().join(PAGES_DIR).join(&self.id)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.folder().join(name)
    }

    /// As the next start of the window finds it.
    fn open(&self) -> Result<Opened, Problem> {
        Store::new(self.data.path()).open(&self.id)
    }

    fn names(&self) -> Vec<String> {
        names(&self.folder())
    }
}

fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

fn rows(data: &Path) -> Vec<Row> {
    Store::new(data).list(None).unwrap()
}

/// Cuts the file at `path` to its first `len` bytes, as a drive that lost the rest.
fn cut(path: &Path, len: usize) {
    std::fs::OpenOptions::new().write(true).open(path).unwrap().set_len(len as u64).unwrap();
}

/// What `made` writes as one of Tonarius's: a copy made plainly may be open to others.
fn copied(from: &Path, to: &Path, len: usize) {
    let bytes = std::fs::read(from).unwrap();
    crate::secret::write_private(to, &bytes[..len]).unwrap();
}

#[test]
fn a_page_is_opened_as_it_was_kept() {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    assert_eq!(store.list(None).unwrap(), []);
    assert!(matches!(store.open(&"0".repeat(32)), Err(Problem::Gone)));
    assert_eq!(names(data.path()), [""; 0], "a look makes no folder");

    let (asker, page) = (of("environment-1", "chat-1"), page("garden-1"));
    let Receipt { id, new } = at_time_for_test(NOW, || store.keep(&asker, &page).unwrap());
    assert!(new && is_page(&id));
    let opened = Store::new(data.path()).open(&id).unwrap();
    assert_eq!((&opened.asker, &opened.page), (&asker, &page.page));
    assert_eq!(opened.pictures, page.pictures.into_iter().map(Some).collect::<Vec<_>>());
    assert_eq!((opened.revision, opened.answers, opened.recovered, opened.sent), (0, vec![], false, None));
    assert_eq!((opened.created, opened.opened, opened.pinned), (NOW, NOW, false));
    let folder = data.path().join(PAGES_DIR).join(&id);
    for name in names(&folder) {
        assert!(is_file(&name), "{name}");
        assert!(crate::secret::is_private_for_test(&folder.join(name)));
    }
    assert!(crate::secret::is_private_for_test(&data.path().join(PAGES_DIR)));
}

/// What `kept` has that was not sent.
const UNSENT: Option<Unsent> = Some(Unsent { revision: 2, sending: false });

/// Removes a page with all that is in it, as the person agreed to now.
fn taken_away(store: &Store, id: &str) {
    let agreed = store.list(None).unwrap().iter().find(|row| row.id == id).unwrap().loses();
    assert_eq!(store.remove(id, agreed, false).unwrap(), Removed::Removed);
}

/// Who removes it goes by a list, and by the time they agree there may be more.
#[test]
fn a_removal_takes_no_more_than_was_agreed_to() {
    let asks = |revision: u64, sending: bool| Removed::Asks { unsent: Unsent { revision, sending } };
    let kept = kept();
    let remove = |agreed: Option<(u64, bool)>| {
        let agreed = agreed.map(|(revision, sending)| Unsent { revision, sending });
        kept.store.remove(&kept.id, agreed, true).unwrap()
    };
    assert_eq!(remove(None), asks(2, false));
    assert_eq!(remove(Some((1, false))), asks(2, false), "saved while they were asked");
    kept.store.mark_sending(&kept.id, 2).unwrap();
    assert_eq!(remove(Some((2, false))), asks(2, true), "a send began, and nobody knows how it ends");
    // Agreed to or not, where it is not theirs to settle.
    let sending = Some(Unsent { revision: 2, sending: true });
    assert!(matches!(kept.store.remove(&kept.id, sending, false), Err(Problem::Unfit(why)) if why.contains("on their way")));
    assert_eq!(kept.open().unwrap().answers, second(), "nothing went");
    // One that does not read has answers all the same, and can go.
    cut(&kept.file("page.json"), 70);
    assert_eq!(remove(None), asks(2, true));
    assert_eq!(kept.store.remove(&kept.id, sending, false).unwrap(), Removed::Removed);
    assert_eq!(rows(kept.data.path()), []);
    // What the chat has is lost to nobody.
    let kept = keeping::kept();
    kept.store.mark_sent(&kept.id, 2).unwrap();
    assert_eq!(kept.store.remove(&kept.id, None, false).unwrap(), Removed::Removed);
}

/// A failure once the page is all but there: the next look may find it.
#[test]
fn a_page_that_may_be_there_is_not_said_to_be_lost() {
    let (mut lost, mut untold) = (0, 0);
    for steps in 0.. {
        let data = tempfile::tempdir().unwrap();
        let (said, left) = ending_after(steps, || Store::new(data.path()).keep(&local("chat-1"), &page("garden-1")));
        let there = !rows(data.path()).is_empty();
        match said {
            Ok(_) => assert!(there),
            Err(Problem::Storage(_)) => assert!(!there, "after {steps}"),
            Err(Problem::Untold(_)) => untold += usize::from(there),
            Err(other) => panic!("{other:?}"),
        }
        lost += usize::from(!there);
        if left {
            break;
        }
    }
    assert!(lost > 3 && untold >= 2, "{lost}, {untold}: before its name, and after");
    // What an earlier call kept is not known where nothing can be looked at.
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join(PAGES_DIR), "mine").unwrap();
    assert!(matches!(Store::new(data.path()).keep(&local("chat-1"), &page("garden-1")), Err(Problem::Untold(_))));
}

#[test]
fn a_request_key_is_one_page_of_one_conversation() {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let asker = of("environment-1", "chat-1");
    let first = store.keep(&asker, &page("garden-1")).unwrap();
    store.save(&first.id, 0, second()).unwrap();
    // Also once it has answers, and in another run.
    let again = Store::new(data.path()).keep(&asker, &page("garden-1")).unwrap();
    assert_eq!(again, Receipt { id: first.id.clone(), new: false });

    let mut other = args(&garden());
    other["title"] = "Another garden".into();
    assert!(matches!(store.keep(&asker, &submission(&other)), Err(Problem::Conflict)));
    assert_eq!(store.open(&first.id).unwrap().answers, second());

    let mut ids = vec![first.id.clone()];
    for (asker, key) in [
        (of("environment-1", "chat-1"), "garden-2"),
        (of("environment-1", "chat-2"), "garden-1"),
        (of("environment-2", "chat-1"), "garden-1"),
        (local("chat-1"), "garden-1"),
        // Where one part ends and the next begins is a part of it.
        (of("environment-1c", "hat-1"), "garden-1"),
        (of("environment-1", "chat-1g"), "arden-1"),
        // The chat begins anew: its answers go to who asks now.
        (Asker { conversation: "a0".repeat(32), ..asker.clone() }, "garden-1"),
    ] {
        let receipt = store.keep(&asker, &page(key)).unwrap();
        assert!(receipt.new);
        ids.push(receipt.id);
    }
    let all: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!((all.len(), store.list(None).unwrap().len()), (8, 8));
    let of_one = store.list(Some(&asker)).unwrap();
    assert_eq!(of_one.len(), 3);
    assert!(of_one.iter().any(|row| row.id == first.id));

    // Once it is removed, the key is free.
    taken_away(&store, &first.id);
    assert!(store.keep(&asker, &submission(&other)).unwrap().new);

    for asker in [
        local(""),
        local(&"c".repeat(257)),
        of("", "chat-1"),
        of(&"e".repeat(257), "chat-1"),
        Asker { conversation: String::new(), ..asker.clone() },
    ] {
        assert!(matches!(store.keep(&asker, &page("garden-1")), Err(Problem::Unfit(_))));
    }
}

#[test]
fn a_list_says_what_is_answered_and_not_sent() {
    let Kept { data, store, id } = kept();
    at_time_for_test(u64::MAX / 2, || store.keep(&local("chat-2"), &page("garden-2")).unwrap());
    let all = rows(data.path());
    assert_eq!(all.len(), 2, "the last opened first");
    assert_eq!((all[1].id.as_str(), all[1].revision, all[1].unsent, all[1].pinned), (id.as_str(), 2, true, false));
    let head = all[1].page.as_ref().unwrap();
    assert_eq!((&head.asker, head.title.as_str(), head.items, head.answered), (&local("chat-1"), "The garden", 3, 2));
    assert!(!all[0].unsent);

    store.mark_sent(&id, 2).unwrap();
    assert!(!rows(data.path())[1].unsent);
    let opened = store.open(&id).unwrap();
    assert_eq!(opened.sent, Some((2, Some(second()))));
    // What is saved after that is unsent, and what was sent is still there.
    for (base, words) in [(2, "a"), (3, "b"), (4, "c")] {
        store.save(&id, base, vec![answer("seeds", "", words)]).unwrap();
    }
    assert!(rows(data.path())[1].unsent);
    assert_eq!(store.open(&id).unwrap().sent, Some((2, Some(second()))));
    // Word of an older one that comes late takes nothing back.
    store.mark_sent(&id, 5).unwrap();
    store.mark_sent(&id, 2).unwrap();
    assert_eq!(store.open(&id).unwrap().sent, Some((5, Some(vec![answer("seeds", "", "c")]))));
    for never in [0, 1, 3, 6, u64::MAX] {
        assert!(matches!(store.mark_sent(&id, never), Err(Problem::Unfit(_))), "{never}");
    }
}

#[test]
fn answers_stay_as_they_are_while_they_are_sent() {
    let sending = |store: &Store, id: &str| store.open(id).unwrap().sending;
    let Kept { data, store, id } = kept();
    store.mark_sent(&id, 1).unwrap();
    store.mark_sending(&id, 2).unwrap();
    // The person goes on writing.
    let words = |words: &str| vec![answer("seeds", "", words)];
    for (base, now) in [(2, "a"), (3, "b"), (4, "c"), (5, "d")] {
        store.save(&id, base, words(now)).unwrap();
    }
    // Also in another run, which does not know how it went.
    let store = Store::new(data.path());
    assert_eq!(sending(&store, &id), Some((2, Some(second()))));
    assert_eq!(store.open(&id).unwrap().sent, Some((1, Some(first()))));
    assert!(matches!(store.mark_sending(&id, 6), Err(Problem::Unfit("other answers are still being sent"))));
    store.mark_sending(&id, 2).unwrap();
    // It came through: what was written since is for the next.
    store.mark_sent(&id, 2).unwrap();
    assert_eq!((sending(&store, &id), store.open(&id).unwrap().sent), (None, Some((2, Some(second())))));
    store.mark_sending(&id, 6).unwrap();
    // Word of another takes nothing off, its own does.
    store.mark_sent(&id, 2).unwrap();
    store.give_up_sending(&id, 2).unwrap();
    assert_eq!(sending(&store, &id), Some((6, Some(words("d")))));
    store.give_up_sending(&id, 6).unwrap();
    assert_eq!((sending(&store, &id), store.open(&id).unwrap().sent.unwrap().0), (None, 2));
    store.save(&id, 6, words("e")).unwrap();
    store.save(&id, 7, words("f")).unwrap();
    assert!(matches!(store.mark_sending(&id, 6), Err(Problem::Unfit(_))), "it is gone");
}

/// The chat's core types a message once for each name, so a second try after a
/// lost answer, or in another run, has to have the first one's.
#[test]
fn a_send_has_one_name_until_it_is_over() {
    let Kept { data, store, id } = kept();
    let name = |store: &Store| store.open(&id).unwrap().submission;
    assert_eq!(name(&store), None);
    let first = store.mark_sending(&id, 2).unwrap();
    assert!(crate::uninstall::hex(&first, 32));
    assert_eq!(Store::new(data.path()).mark_sending(&id, 2).unwrap(), first);
    store.mark_sent(&id, 1).unwrap();
    assert_eq!(name(&store), Some(first.clone()), "another's word");
    store.give_up_sending(&id, 2).unwrap();
    assert_eq!(name(&store), None);
    let second = store.mark_sending(&id, 2).unwrap();
    assert_ne!(second, first, "what was given up is not what is sent now");
    store.mark_sent(&id, 2).unwrap();
    assert_eq!(name(&store), None);
}

#[test]
fn a_page_with_answers_on_their_way_is_unsent_and_stays() {
    let Kept { data, store, id } = kept();
    store.mark_sent(&id, 2).unwrap();
    assert!(!rows(data.path())[0].unsent);
    store.mark_sending(&id, 2).unwrap();
    assert!(rows(data.path())[0].unsent);
    assert_eq!(at_time_for_test(u64::MAX, || store.tidy()).unwrap(), 0);
    store.give_up_sending(&id, 2).unwrap();
    assert!(!rows(data.path())[0].unsent);
    assert_eq!(at_time_for_test(u64::MAX, || store.tidy()).unwrap(), 1);
}

#[test]
fn answers_that_do_not_read_are_neither_sent_nor_marked_so() {
    let kept = kept();
    cut(&kept.file("answers-0000000002.json"), 80);
    for number in [0, 2, 3] {
        assert!(matches!(kept.store.mark_sending(&kept.id, number), Err(Problem::Unfit(_))), "{number}");
        assert!(matches!(kept.store.mark_sent(&kept.id, number), Err(Problem::Unfit(_))), "{number}");
    }
    let opened = kept.open().unwrap();
    assert_eq!((opened.sent, opened.sending), (None, None));
    assert!(rows(kept.data.path())[0].unsent);
    // The older ones that were given for it are sent once they are saved.
    let now = kept.store.save(&kept.id, opened.revision, opened.answers).unwrap();
    kept.store.mark_sending(&kept.id, now).unwrap();
    kept.store.mark_sent(&kept.id, now).unwrap();
    assert!(!rows(kept.data.path())[0].unsent);

    // Those that went while they read have arrived: no send stays open for ever.
    let kept = keeping::kept();
    kept.store.mark_sending(&kept.id, 2).unwrap();
    cut(&kept.file("answers-0000000002.json"), 80);
    kept.store.mark_sent(&kept.id, 2).unwrap();
    let opened = kept.open().unwrap();
    assert_eq!((opened.sent, opened.sending), (Some((2, None)), None));
}

#[test]
fn a_page_emptied_before_it_was_ever_sent_has_nothing_to_send() {
    let Kept { data, store, id } = kept();
    store.save(&id, 2, vec![]).unwrap();
    assert!(!rows(data.path())[0].unsent);
    let opened = store.open(&id).unwrap().opened;
    assert_eq!(at_time_for_test(opened + KEPT_MS - 1, || store.tidy()).unwrap(), 0);
    assert_eq!(at_time_for_test(opened + KEPT_MS, || store.tidy()).unwrap(), 1);

    // Emptied after that, it has that to say to the chat.
    let Kept { data, store, id } = kept();
    store.mark_sent(&id, 2).unwrap();
    store.save(&id, 2, vec![]).unwrap();
    assert!(rows(data.path())[0].unsent);
    assert_eq!(at_time_for_test(u64::MAX, || store.tidy()).unwrap(), 0);
    // Nor is it known to be empty where the newest do not read.
    let kept = kept();
    kept.store.save(&kept.id, 2, vec![]).unwrap();
    kept.store.save(&kept.id, 3, second()).unwrap();
    cut(&kept.file("answers-0000000004.json"), 80);
    assert!(rows(kept.data.path())[0].unsent);
    assert_eq!(at_time_for_test(u64::MAX, || kept.store.tidy()).unwrap(), 0);
}

#[test]
fn answers_have_to_fit_their_page() {
    let Kept { data: _data, store, id } = kept();
    for (answers, why) in [
        (vec![answer("shed", "", "No.")], "does not have"),
        (vec![answer("bed", "east", "")], "an option that the item does not have"),
        (vec![answer("seeds", "north", "")], "an option that the item does not have"),
        (vec![answer("bed", "", "a"), answer("bed", "north", "")], "two answers"),
        (vec![answer("seeds", "", &"a".repeat(WORDS_MAX + 1))], "too long"),
    ] {
        match store.save(&id, 2, answers) {
            Err(Problem::Unfit(said)) => assert!(said.contains(why), "{said}"),
            other => panic!("{why}: {other:?}"),
        }
    }
    assert_eq!(store.open(&id).unwrap().answers, second());
    // In the page's order, and one that says nothing is none.
    let given = vec![answer("spade", "yes", " "), answer("seeds", "", " \n"), answer("bed", "", &"a".repeat(WORDS_MAX))];
    assert_eq!(store.save(&id, 2, given.clone()).unwrap(), 3);
    assert_eq!(store.open(&id).unwrap().answers, [given[2].clone(), given[0].clone()]);
    // To have none is an edit too.
    assert_eq!(store.save(&id, 3, vec![]).unwrap(), 4);
    assert_eq!(store.open(&id).unwrap().answers, []);
}

#[test]
fn all_the_answers_together_have_their_bound() {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let mut rows = vec![json!(["section", "Beds"])];
    rows.extend((0..5).map(|n| json!(["item", format!("i{n}"), "Which?"])));
    let id = store.keep(&local("chat-1"), &submission(&args(&rows))).unwrap().id;
    let answers = |last: usize| {
        let words = [WORDS_MAX, WORDS_MAX, WORDS_MAX, last];
        words.iter().enumerate().map(|(n, len)| answer(&format!("i{n}"), "", &"a".repeat(*len))).collect::<Vec<_>>()
    };
    // What the file has beside the words, at the same number of digits.
    let revision = at_time_for_test(NOW, || store.save(&id, 0, answers(1)).unwrap());
    let file = |revision: u64| data.path().join(PAGES_DIR).join(&id).join(format!("answers-{revision:010}.json"));
    let spare = ANSWERS_MAX - std::fs::metadata(file(revision)).unwrap().len() as usize;
    let edge = at_time_for_test(NOW, || store.save(&id, revision, answers(1 + spare)).unwrap());
    assert_eq!(std::fs::metadata(file(edge)).unwrap().len() as usize, ANSWERS_MAX);
    assert_eq!(store.open(&id).unwrap().answers, answers(1 + spare));
    let past = at_time_for_test(NOW, || store.save(&id, edge, answers(2 + spare)));
    assert!(matches!(past, Err(Problem::Unfit("the answers are too long in all"))));
}

/// Two windows on one page, or one that lost the word that its edit was saved.
#[test]
fn an_edit_from_an_older_revision_is_refused_unwritten() {
    let Kept { data, store, id } = kept();
    for base in [0, 1, 3, u64::MAX] {
        let theirs = vec![answer("spade", "no", "")];
        assert!(matches!(store.save(&id, base, theirs), Err(Problem::Stale(2))), "{base}");
    }
    // Only the very same edit, from the same revision, is the one that is there.
    assert!(matches!(store.save(&id, 0, second()), Err(Problem::Stale(2))));
    assert_eq!(store.save(&id, 1, second()).unwrap(), 2);
    assert_eq!(store.save(&id, 2, second()).unwrap(), 2, "with nothing changed there is nothing to save");
    assert_eq!(store.open(&id).unwrap().answers, second());

    // At once: one is saved, and every other learns of it.
    let store = Store::new(data.path());
    let results: Vec<_> = std::thread::scope(|scope| {
        let editors: Vec<_> = (0..8)
            .map(|n| {
                let (store, id) = (&store, &id);
                scope.spawn(move || store.save(id, 2, vec![answer("seeds", "", &n.to_string())]))
            })
            .collect();
        editors.into_iter().map(|editor| editor.join().unwrap()).collect()
    });
    let saved: Vec<usize> = (0..8).filter(|n| matches!(results[*n], Ok(3))).collect();
    assert_eq!(saved.len(), 1, "{results:?}");
    assert_eq!(results.iter().filter(|result| matches!(result, Err(Problem::Stale(3)))).count(), 7, "{results:?}");
    assert_eq!(store.open(&id).unwrap().answers, [answer("seeds", "", &saved[0].to_string())]);
}

/// Runs `act` on a new `Kept` each time, ending one step later than the time
/// before until it comes through, and has `check` look at what is there then:
/// with whether `act` said that it was done.
fn ending_everywhere(act: impl Fn(&Kept) -> bool, check: impl Fn(&Kept, bool)) -> usize {
    for steps in 0..200 {
        let kept = kept();
        let (done, left) = ending_after(steps, || act(&kept));
        check(&kept, done);
        if left {
            assert!(done);
            return steps;
        }
    }
    panic!("it never comes through")
}

#[test]
fn a_run_that_ends_in_a_save_leaves_the_old_answers_or_the_new() {
    let third = || vec![answer("bed", "north", "Not before May.")];
    let steps = ending_everywhere(
        |kept| kept.store.save(&kept.id, 2, third()).is_ok(),
        |kept, done| {
            let opened = kept.open().unwrap();
            assert!(!opened.recovered);
            match opened.revision {
                2 => assert!(!done && opened.answers == second()),
                3 => assert_eq!(opened.answers, third()),
                other => panic!("revision {other}"),
            }
            assert!(!kept.names().iter().any(|name| name.ends_with(".tmp")), "{:?}", kept.names());
            // The window sends it again, not knowing.
            assert_eq!(Store::new(kept.data.path()).save(&kept.id, 2, third()).unwrap(), 3);
            assert_eq!(kept.open().unwrap().answers, third());
        },
    );
    assert!(steps > 5, "each write is a step: {steps}");
}

#[test]
fn a_run_that_ends_in_keeping_a_page_leaves_all_of_it_or_none() {
    let steps = ending_everywhere(
        |kept| kept.store.keep(&local("chat-2"), &page("garden-2")).is_ok(),
        |kept, done| {
            let rows = rows(kept.data.path());
            assert!(rows.len() == 2 || (rows.len() == 1 && !done), "{rows:?}");
            for row in rows {
                let opened = Store::new(kept.data.path()).open(&row.id).unwrap();
                assert_eq!(opened.page, page("garden-2").page);
                assert!(opened.pictures.iter().all(Option::is_some) && !opened.pinned);
            }
            let folders = names(&kept.data.path().join(PAGES_DIR));
            let again = Store::new(kept.data.path()).keep(&local("chat-2"), &page("garden-2")).unwrap();
            assert_eq!(again.new, folders.len() == 1);
            assert_eq!(kept.open().unwrap().answers, second());
        },
    );
    assert!(steps > 15, "each write is a step: {steps}");
}

#[test]
fn a_run_that_ends_in_a_change_of_state_leaves_the_old_or_the_new() {
    ending_everywhere(
        |kept| kept.store.pin(&kept.id, true).is_ok(),
        |kept, done| {
            let opened = kept.open().unwrap();
            assert!(opened.pinned || !done);
            assert!(opened.opened > 0, "the state reads");
            assert_eq!((opened.revision, opened.answers), (2, second()));
        },
    );
    ending_everywhere(
        |kept| kept.store.mark_sent(&kept.id, 2).is_ok(),
        |kept, done| {
            let sent = kept.open().unwrap().sent;
            assert!(sent == Some((2, Some(second()))) || (sent.is_none() && !done));
        },
    );
}

type Change = fn(&Kept) -> Result<(), Problem>;

/// On Windows a rename may not be on disk when the power goes: what was there
/// before it is, and the whole new file is beside it.
#[test]
fn a_change_of_state_is_not_undone_with_its_rename() {
    let later = crate::throttle::now_ms() + 3_600_000;
    let changes: [(Change, fn(&Opened) -> bool); 4] = [
        (|kept| kept.store.pin(&kept.id, true), |opened| opened.pinned),
        (|kept| kept.store.mark_sent(&kept.id, 2), |opened| opened.sent == Some((2, Some(second())))),
        (|kept| kept.store.mark_sending(&kept.id, 2).map(drop), |opened| opened.sending == Some((2, Some(second())))),
        (|kept| kept.store.mark_opened(&kept.id).map(drop), |opened| opened.opened > opened.created + 60_000),
    ];
    for (at, (change, shows)) in changes.into_iter().enumerate() {
        let kept = kept();
        let (state, beside) = (kept.file("state.json"), kept.file("state.json.0123456789abcdef.tmp"));
        let before = std::fs::read(&state).unwrap();
        at_time_for_test(later, || change(&kept)).unwrap();
        let after = std::fs::read(&state).unwrap();
        assert!(shows(&kept.open().unwrap()), "{at}");

        std::fs::rename(&state, &beside).unwrap();
        crate::secret::write_private(&state, &before).unwrap();
        assert!(shows(&kept.open().unwrap()), "{at}");
        assert_eq!((std::fs::read(&state).unwrap() == after, beside.exists()), (true, false));
        // The older beside the newer goes, and so do one that is cut and the same.
        for bytes in [&before[..], &after[..70], &after] {
            crate::secret::write_private(&beside, bytes).unwrap();
            assert!(shows(&kept.open().unwrap()), "{at}");
            assert_eq!((std::fs::read(&state).unwrap() == after, beside.exists()), (true, false));
        }
        // In place of one that does not read, a whole one is the one to have.
        crate::secret::write_private(&beside, &after).unwrap();
        cut(&state, 70);
        assert!(shows(&kept.open().unwrap()), "{at}");
        assert_eq!(std::fs::read(&state).unwrap(), after);
    }
}

/// A run may end before its flush, and the next has the file from the system's
/// memory: whole as it reads, and nothing of it on disk when the power goes.
#[test]
fn what_is_finished_is_on_disk_before_it_has_its_name() {
    for name in ["answers-0000000002.json", "page.json", "state.json", "picture-1.png"] {
        for steps in 0..20 {
            let kept = kept();
            let (file, beside) = (kept.file(name), kept.file(&format!("{name}.0123456789abcdef.tmp")));
            std::fs::rename(&file, &beside).unwrap();
            FLUSHED.take();
            let (opened, left) = ending_after(steps, || kept.store.open(&kept.id).is_ok());
            let flushed = FLUSHED.take();
            assert!(!file.exists() || flushed == [name], "{name} after {steps}: {flushed:?}");
            if left {
                assert!(opened && file.exists() && !beside.exists());
                assert!(steps > 1, "each write is a step");
                break;
            }
        }
    }
}

#[test]
fn a_run_that_ends_in_a_removal_leaves_the_page_or_nothing() {
    ending_everywhere(
        |kept| kept.store.remove(&kept.id, UNSENT, false).is_ok(),
        |kept, done| match kept.open() {
            Ok(opened) => assert!(!done && opened.answers == second() && opened.pictures.iter().all(Option::is_some)),
            Err(Problem::Gone) => {
                assert_eq!(rows(kept.data.path()), []);
                assert_eq!(names(&kept.data.path().join(PAGES_DIR)), [""; 0], "the look took the rest away");
            }
            Err(other) => panic!("{other:?}"),
        },
    );
    // And by itself, when its time is over.
    ending_everywhere(
        |kept| {
            kept.store.mark_sent(&kept.id, 2).is_ok()
                && at_time_for_test(crate::throttle::now_ms() + KEPT_MS, || kept.store.tidy().is_ok_and(|gone| gone == 1))
        },
        |kept, done| match kept.open() {
            Ok(opened) => assert!(!done && opened.answers == second()),
            Err(Problem::Gone) => assert_eq!(rows(kept.data.path()), []),
            Err(other) => panic!("{other:?}"),
        },
    );
}

#[test]
fn what_was_written_beside_its_name_is_finished_if_it_is_whole() {
    let kept = kept();
    let (newest, beside) = (kept.file("answers-0000000002.json"), kept.file("answers-0000000002.json.0123456789abcdef.tmp"));
    let whole = std::fs::read(&newest).unwrap().len();
    for len in [0, 1, 63, 64, 65, whole / 2, whole - 1] {
        copied(&newest, &beside, len);
        std::fs::rename(&newest, kept.data.path().join("away")).unwrap();
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.answers), (1, first()), "{len}");
        assert!(!beside.exists());
        std::fs::rename(kept.data.path().join("away"), &newest).unwrap();
    }
    // A power cut undid the rename alone.
    std::fs::rename(&newest, &beside).unwrap();
    let opened = kept.open().unwrap();
    assert_eq!((opened.revision, opened.answers, opened.recovered), (2, second(), false));
    assert!(newest.exists() && !beside.exists());
    // Where the name is there, what is beside it is the older.
    copied(&kept.file("answers-0000000001.json"), &beside, std::fs::read(kept.file("answers-0000000001.json")).unwrap().len());
    assert_eq!(kept.open().unwrap().answers, second());
    assert!(!beside.exists());
    // The same of a page and its state, and a removal that was begun goes on.
    for name in ["page.json", "state.json", "picture-1.png"] {
        std::fs::rename(kept.file(name), kept.file(&format!("{name}.0123456789abcdef.tmp"))).unwrap();
    }
    let opened = kept.open().unwrap();
    assert!(opened.pictures[0].is_some() && !opened.pinned);
    crate::secret::write_private(&kept.file("removed.0123456789abcdef.tmp"), b"").unwrap();
    assert!(matches!(kept.open(), Err(Problem::Gone)));
    assert!(!kept.folder().exists());
}

#[test]
fn answers_that_were_cut_give_way_to_the_ones_before_and_it_is_said() {
    let words = |words: &str| vec![answer("seeds", "", words)];
    let whole = std::fs::read(kept().file("answers-0000000002.json")).unwrap().len();
    for len in (0..whole).step_by(7).chain([63, 64, 65, whole - 1]) {
        let kept = kept();
        cut(&kept.file("answers-0000000002.json"), len);
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.answers, opened.recovered), (2, first(), true), "{len}");
        assert!(rows(kept.data.path())[0].unsent);
        // Who never saw the one that is broken is told that there is one, even
        // with the answers that are given for it.
        for (base, theirs) in [(0, first()), (1, first()), (1, words("a")), (3, words("a"))] {
            assert!(matches!(kept.store.save(&kept.id, base, theirs), Err(Problem::Stale(2))), "{base}");
        }
        // Who saw that goes on. The next goes past it, and not over it.
        assert_eq!(kept.store.save(&kept.id, 2, words("b")).unwrap(), 3);
        assert_eq!(kept.store.save(&kept.id, 2, words("b")).unwrap(), 3, "the same edit, sent again");
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.answers, opened.recovered), (3, words("b"), false));
        assert_eq!(std::fs::read(kept.file("answers-0000000002.json")).unwrap().len(), len);
    }
    // Content with the older ones, the person saves them as they are.
    let kept = kept();
    cut(&kept.file("answers-0000000002.json"), 80);
    assert_eq!(kept.store.save(&kept.id, 2, first()).unwrap(), 3);
    let opened = kept.open().unwrap();
    assert_eq!((opened.revision, opened.answers, opened.recovered), (3, first(), false));
    // One of another number under the name, and one that was changed.
    let kept = keeping::kept();
    let newest = kept.file("answers-0000000002.json");
    let first_file = std::fs::read(kept.file("answers-0000000001.json")).unwrap();
    let mut changed = std::fs::read(&newest).unwrap();
    let forty = changed.windows(5).position(|five| five == b"Forty").unwrap();
    changed[forty] = b'S';
    for bytes in [first_file, changed, vec![b'a'; ANSWERS_MAX + 1]] {
        crate::secret::write_private(&newest, &bytes).unwrap();
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.answers, opened.recovered), (2, first(), true));
    }
}

/// Else an edit would count as sent that never was.
#[test]
fn a_revision_that_was_sent_and_is_lost_is_not_numbered_again() {
    let later = || vec![answer("seeds", "", "Fifty.")];
    for sent in [true, false] {
        let kept = kept();
        if sent {
            kept.store.mark_sent(&kept.id, 2).unwrap();
        } else {
            kept.store.mark_sending(&kept.id, 2).unwrap();
        }
        std::fs::remove_file(kept.file("answers-0000000002.json")).unwrap();
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.answers, opened.recovered), (2, first(), true), "{sent}");
        assert_eq!(if sent { opened.sent } else { opened.sending }, Some((2, None)));
        // Who saw the older ones alone learns of it, with the lost answers too.
        for theirs in [later(), first(), second()] {
            assert!(matches!(kept.store.save(&kept.id, 1, theirs), Err(Problem::Stale(2))), "{sent}");
        }
        assert_eq!(kept.store.save(&kept.id, 2, later()).unwrap(), 3);
        assert_eq!(kept.store.save(&kept.id, 2, later()).unwrap(), 3, "the same edit, sent again");
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.answers, opened.recovered), (3, later(), false));
        assert!(rows(kept.data.path())[0].unsent);
        assert_eq!(at_time_for_test(u64::MAX, || kept.store.tidy()).unwrap(), 0);
    }
}

#[test]
fn a_link_or_a_folder_in_the_place_of_answers_says_that_they_are_lost() {
    for link in [true, false] {
        let kept = kept();
        kept.store.mark_sent(&kept.id, 1).unwrap();
        let (newest, real) = (kept.file("answers-0000000002.json"), kept.data.path().join("real"));
        std::fs::remove_file(&newest).unwrap();
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("notes.txt"), "mine").unwrap();
        if link {
            crate::checkout::link_dir(&newest, &real);
        } else {
            std::fs::rename(&real, &newest).unwrap();
        }
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.answers, opened.recovered), (2, first(), true), "{link}");
        assert!(rows(kept.data.path())[0].unsent);
        assert_eq!(at_time_for_test(u64::MAX, || kept.store.tidy()).unwrap(), 0);
        assert!(matches!(kept.store.save(&kept.id, 1, second()), Err(Problem::Stale(2))));
        // It is no answers of Tonarius's, and stays when older ones go.
        for base in 2..6 {
            assert_eq!(kept.store.save(&kept.id, base, vec![answer("seeds", "", &base.to_string())]).unwrap(), base + 1);
        }
        assert_eq!(std::fs::read_to_string(newest.join("notes.txt")).unwrap(), "mine");
        let left = [1, 2, 5, 6].map(|number| format!("answers-{number:010}.json"));
        assert_eq!(kept.names()[..4], left);
    }
}

#[test]
fn one_file_that_cannot_go_keeps_no_others() {
    let kept = kept();
    let answers = || kept.names().into_iter().filter(|name| name.starts_with("answers-")).collect::<Vec<_>>();
    let save = |base: u64| kept.store.save(&kept.id, base, vec![answer("seeds", "", &base.to_string())]).unwrap();
    let named = |numbers: &[u64]| numbers.iter().map(|number| format!("answers-{number:010}.json")).collect::<Vec<_>>();
    // With a second name it is left alone, on each system.
    let (oldest, second_name) = (kept.file("answers-0000000001.json"), kept.data.path().join("another-name"));
    std::fs::hard_link(&oldest, &second_name).unwrap();
    for base in 2..8 {
        save(base);
    }
    assert_eq!(answers(), named(&[1, 7, 8]));
    std::fs::remove_file(&second_name).unwrap();
    // Held open by a program that lets nobody delete it.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE.
        let held = std::fs::OpenOptions::new().read(true).share_mode(3).open(&oldest).unwrap();
        save(8);
        save(9);
        assert_eq!(answers(), named(&[1, 9, 10]));
        drop(held);
        save(10);
        assert_eq!(answers(), named(&[10, 11]));
    }
    #[cfg(not(windows))]
    {
        save(8);
        assert_eq!(answers(), named(&[8, 9]));
    }
}

/// The JSON of `sealed`, a file of Tonarius's, with `old` changed to `new`, as a
/// whole file of `len` bytes.
fn padded(sealed: &[u8], old: &str, new: &str, len: usize) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let json = std::str::from_utf8(&sealed[65..]).unwrap();
    assert!(json.contains(old), "{json}");
    let mut json = json.replacen(old, new, 1);
    json.push_str(&" ".repeat(len - 65 - json.len()));
    [page::hex(&Sha256::digest(&json)).as_bytes(), b"\n", json.as_bytes()].concat()
}

/// One that is larger would not read under its name.
#[test]
fn what_is_beside_a_name_is_held_to_the_size_of_that_name() {
    let beside = |kept: &Kept, name: &str, bytes: &[u8]| {
        crate::secret::write_private(&kept.file(&format!("{name}.0123456789abcdef.tmp")), bytes).unwrap();
    };
    for past in [0, 1] {
        // A state with a higher count, over a good one.
        let kept = kept();
        kept.store.mark_sent(&kept.id, 1).unwrap();
        let state = std::fs::read(kept.file("state.json")).unwrap();
        beside(&kept, "state.json", &padded(&state, "\"count\":2", "\"count\":3", 4096 + past));
        let opened = kept.open().unwrap();
        assert_eq!((opened.pinned, opened.sent.map(|(number, _)| number)), (false, Some(1)), "{past}");
        assert_eq!(std::fs::read(kept.file("state.json")).unwrap() == state, past == 1);

        let newest = std::fs::read(kept.file("answers-0000000002.json")).unwrap();
        let third = padded(&newest, "\"revision\":2", "\"revision\":3", ANSWERS_MAX + past);
        beside(&kept, "answers-0000000003.json", &third);
        let opened = kept.open().unwrap();
        assert_eq!((opened.revision, opened.recovered, opened.answers), (3 - past as u64, false, second()), "{past}");

        std::fs::remove_file(kept.file("picture-1.png")).unwrap();
        beside(&kept, "picture-1.png", &vec![0; (1 << 20) + past]);
        kept.open().unwrap();
        assert_eq!(kept.file("picture-1.png").exists(), past == 0);

        // Written with blanks, a page may be as large as its bound.
        let page = std::fs::read(kept.file("page.json")).unwrap();
        std::fs::remove_file(kept.file("page.json")).unwrap();
        beside(&kept, "page.json", &padded(&page, "{", "{", (2 << 20) + past));
        assert_eq!(kept.open().is_ok(), past == 0);
        assert!(!kept.names().iter().any(|name| name.ends_with(".tmp")));
    }
}

#[test]
fn a_page_that_does_not_read_keeps_its_answers_until_it_is_removed() {
    for broken in [Some(0), Some(100), None] {
        let kept = kept();
        kept.store.mark_sent(&kept.id, 2).unwrap();
        match broken {
            Some(len) => cut(&kept.file("page.json"), len),
            None => std::fs::remove_file(kept.file("page.json")).unwrap(),
        }
        let listed = rows(kept.data.path());
        assert!(listed.len() == 1 && listed[0].page.is_none(), "{listed:?}");
        assert_eq!(kept.store.list(Some(&local("chat-1"))).unwrap(), []);
        assert!(matches!(kept.open(), Err(Problem::Broken)));
        // Its answers can still be had, by what they are to.
        let copy = kept.store.copied(&kept.id).unwrap();
        assert!(copy.page.is_none() && copy.pictures.is_empty() && !copy.recovered);
        assert_eq!((&copy.answers, &copy.sent), (&second(), &Sent::These));
        let html = copy.html();
        for part in ["<h3>bed</h3>", "Option: south", "If it rains.", "<h3>seeds</h3>", "Forty.", "by the ids of their items"] {
            assert!(html.contains(part), "{part}: {html}");
        }
        assert_eq!(copy.name(), "Question page.html");
        assert!(matches!(kept.store.save(&kept.id, 2, vec![]), Err(Problem::Broken)));
        assert!(matches!(kept.store.keep(&local("chat-1"), &page("garden-1")), Err(Problem::Broken)));
        assert_eq!(at_time_for_test(u64::MAX, || kept.store.tidy()).unwrap(), 0);
        assert!(kept.file("answers-0000000002.json").exists());
        taken_away(&kept.store, &kept.id);
        assert!(!kept.folder().exists());
    }
}

#[test]
fn a_lost_state_keeps_the_page_and_a_lost_picture_is_told() {
    for len in [None, Some(0), Some(70)] {
        let kept = kept();
        match len {
            Some(len) => cut(&kept.file("state.json"), len),
            None => std::fs::remove_file(kept.file("state.json")).unwrap(),
        }
        let opened = kept.open().unwrap();
        assert_eq!((opened.pinned, opened.sent, opened.answers), (true, None, second()));
        // Which answers were sent is not known: as many of the newest stay as
        // may be, and no more.
        let edit = |base: u64| {
            kept.store.save(&kept.id, base, vec![answer("seeds", "", &base.to_string())]).unwrap();
            kept.names().iter().filter(|name| name.starts_with("answers-")).cloned().collect::<Vec<_>>()
        };
        assert_eq!(edit(2).len(), 3);
        let mut many = Vec::new();
        for base in 3..20 {
            many = edit(base);
        }
        assert_eq!((many.len(), many[0].as_str()), (UNSURE_KEPT, "answers-0000000013.json"));
        assert_eq!(at_time_for_test(u64::MAX, || kept.store.tidy()).unwrap(), 0);
        // Unpinned it has its time from now.
        at_time_for_test(NOW, || kept.store.pin(&kept.id, false)).unwrap();
        kept.store.mark_sent(&kept.id, 20).unwrap();
        assert_eq!(at_time_for_test(NOW + KEPT_MS - 1, || kept.store.tidy()).unwrap(), 0);
        assert_eq!(at_time_for_test(NOW + KEPT_MS, || kept.store.tidy()).unwrap(), 1);
    }
    let kept = kept();
    crate::secret::write_private(&kept.file("picture-1.png"), &png(4, 3)[..40]).unwrap();
    assert_eq!(kept.open().unwrap().pictures, [None]);
    // Whole, and another.
    crate::secret::write_private(&kept.file("picture-1.png"), &png(3, 4)).unwrap();
    assert_eq!(kept.open().unwrap().pictures, [None]);
}

/// Those of a page whose state does not read are more than the room held for
/// each: they are counted as they are.
#[test]
fn answers_that_pile_up_take_room() {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let id = store.keep(&local("chat-1"), &page("garden-1")).unwrap().id;
    std::fs::remove_file(data.path().join(PAGES_DIR).join(&id).join("state.json")).unwrap();
    let most = |fill: &str| ["bed", "seeds", "spade"].map(|item| answer(item, "", &fill.repeat(WORDS_MAX))).to_vec();
    let (mut base, mut weighed) = (0, 0);
    for _ in 0..3 * UNSURE_KEPT {
        base = store.save(&id, base, most(if base % 2 == 0 { "a" } else { "b" })).unwrap();
        weighed = tree(&data.path().join(PAGES_DIR)).iter().map(|(_, bytes)| bytes.len() as u64).sum();
        assert!(weighed < (UNSURE_KEPT as u64 + 1) * ANSWERS_MAX as u64, "{weighed} at {base}");
    }
    assert!(weighed > ANSWERS_ROOM);
    let other = |all: u64| {
        let store = Store::with_room(data.path(), Room { all, environment: all });
        store.keep(&local("chat-2"), &page("garden-2"))
    };
    // A page takes its room for answers and not 8 KiB more.
    assert!(matches!(other(weighed + ANSWERS_ROOM), Err(Problem::Full)));
    assert!(other(weighed + ANSWERS_ROOM + (8 << 10)).unwrap().new);
}

/// What is under `folder`, with what is in each file.
fn tree(folder: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(tree(&path));
        }
        found.push((path.clone(), std::fs::read(&path).unwrap_or_default()));
    }
    found.sort();
    found
}

/// Every call fails, and `kept`'s real files, which `at` leads to, stay as they are.
fn refuses_all(data: &Path, id: &str, real: &Path) {
    let before = tree(real);
    let store = Store::new(data);
    assert!(store.keep(&local("chat-1"), &page("garden-1")).is_err());
    assert!(store.open(id).is_err());
    assert!(store.save(id, 2, vec![]).is_err());
    assert!(store.pin(id, true).is_err());
    assert!(store.mark_opened(id).is_err());
    assert!(store.mark_sending(id, 2).is_err());
    assert!(store.mark_sent(id, 2).is_err());
    assert!(store.give_up_sending(id, 2).is_err());
    assert!(store.copied(id).is_err());
    assert!(store.remove(id, UNSENT, false).is_err());
    let _ = at_time_for_test(u64::MAX, || store.tidy());
    assert_eq!(tree(real), before);
}

#[test]
fn a_link_in_a_folders_place_is_not_followed() {
    // In the store's.
    let kept = kept();
    let elsewhere = tempfile::tempdir().unwrap();
    let real = elsewhere.path().join("real");
    std::fs::rename(kept.data.path().join(PAGES_DIR), &real).unwrap();
    crate::checkout::link_dir(&kept.data.path().join(PAGES_DIR), &real);
    refuses_all(kept.data.path(), &kept.id, &real);
    assert!(kept.store.list(None).is_err(), "no list is not an empty one");

    // In a page's.
    let other = keeping::kept();
    let real = elsewhere.path().join("page");
    std::fs::rename(other.folder(), &real).unwrap();
    crate::checkout::link_dir(&other.folder(), &real);
    refuses_all(other.data.path(), &other.id, &real);
    assert_eq!(rows(other.data.path()), []);
}

#[test]
fn a_file_with_another_name_elsewhere_is_not_read() {
    let kept = kept();
    let newest = kept.file("answers-0000000002.json");
    std::fs::hard_link(&newest, kept.data.path().join("another-name")).unwrap();
    let opened = kept.open().unwrap();
    assert_eq!((opened.answers, opened.recovered), (first(), true));
    #[cfg(unix)]
    {
        let away = kept.data.path().join("away");
        std::fs::rename(kept.file("page.json"), &away).unwrap();
        std::os::unix::fs::symlink(&away, kept.file("page.json")).unwrap();
        assert!(matches!(kept.open(), Err(Problem::Broken)));
        // Nor one that others may open.
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(kept.file("answers-0000000001.json"), std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(kept.open(), Err(Problem::Broken)));
        assert!(matches!(kept.store.copied(&kept.id), Err(Problem::Broken)), "nothing of it reads");
    }
}

#[test]
fn what_is_somebody_elses_stays_where_it_is() {
    // A file in the folder's place.
    let data = tempfile::tempdir().unwrap();
    std::fs::write(data.path().join(PAGES_DIR), "mine").unwrap();
    assert!(Store::new(data.path()).keep(&local("chat-1"), &page("garden-1")).is_err());
    assert!(Store::new(data.path()).list(None).is_err());
    assert_eq!(std::fs::read_to_string(data.path().join(PAGES_DIR)).unwrap(), "mine");

    // A folder that others can write to.
    let open = crate::secret::open_dir_for_test("questions");
    std::fs::create_dir(open.join(PAGES_DIR)).unwrap();
    let refused = Store::new(&open).keep(&local("chat-1"), &page("garden-1")).unwrap_err();
    // What the system says, the access list with it, is for the log.
    let Problem::Untold(why) = &refused else { panic!("{refused:?}") };
    assert!(why.to_string().contains("not this user's alone"), "{why}");
    assert!(!refused.to_string().contains(&why.to_string()) && !refused.to_string().contains("alone"), "{refused}");
    assert_eq!(names(&open.join(PAGES_DIR)), [""; 0]);
    std::fs::remove_dir_all(&open).unwrap();

    // Files and folders among Tonarius's.
    let kept = kept();
    let pages = kept.data.path().join(PAGES_DIR);
    for path in [pages.join("notes.txt"), kept.file("notes.txt"), kept.file("answers-2.json"), kept.file("state.json.tmp")] {
        std::fs::write(path, "mine").unwrap();
    }
    std::fs::create_dir(pages.join("garden")).unwrap();
    std::fs::write(pages.join("ab".repeat(16)), "mine").unwrap();
    assert_eq!(rows(kept.data.path()).len(), 1);
    assert_eq!(kept.open().unwrap().answers, second());
    taken_away(&kept.store, &kept.id);
    assert!(matches!(kept.open(), Err(Problem::Gone)));
    assert_eq!(rows(kept.data.path()), []);
    assert_eq!(kept.names(), ["answers-2.json", "notes.txt", "state.json.tmp"]);
    assert_eq!(names(&pages).len(), 4);
    // The page may come again beside them.
    assert!(kept.store.keep(&local("chat-1"), &page("garden-1")).unwrap().new);
    assert_eq!(kept.open().unwrap().revision, 0);
}

#[test]
fn a_page_there_is_no_room_for_is_refused_and_none_goes_for_it() {
    let data = tempfile::tempdir().unwrap();
    let one = {
        let store = Store::new(data.path());
        let id = store.keep(&local("chat-0"), &page("garden-0")).unwrap().id;
        let folder = data.path().join(PAGES_DIR).join(&id);
        let files = std::fs::read_dir(folder).unwrap();
        files.map(|file| file.unwrap().metadata().unwrap().len()).sum::<u64>() + ANSWERS_ROOM
    };
    std::fs::remove_dir_all(data.path().join(PAGES_DIR)).unwrap();
    // Room for three in all and two of an environment: the names are all as long.
    let store = Store::with_room(data.path(), Room { all: 3 * one + 200, environment: 2 * one + 200 });
    let keep = |asker: Asker, key: &str| at_time_for_test(NOW, || store.keep(&asker, &page(key)));
    keep(of("e-1", "chat-1"), "garden-1").unwrap();
    let second_page = keep(of("e-1", "chat-2"), "garden-2").unwrap().id;
    assert!(matches!(keep(of("e-1", "chat-3"), "garden-3"), Err(Problem::Full)));
    let last = keep(of("e-2", "chat-1"), "garden-1").unwrap().id;
    for asker in [of("e-2", "chat-2"), local("chat-1")] {
        assert!(matches!(keep(asker, "garden-4"), Err(Problem::Full)));
    }
    assert_eq!(names(&data.path().join(PAGES_DIR)).len(), 3, "nothing was begun");
    // The same page again takes no room, and every page can be answered.
    assert!(!keep(of("e-1", "chat-1"), "garden-1").unwrap().new);
    let mut base = 0;
    for words in ["a", "b", "c", "d"] {
        base = store.save(&last, base, vec![answer("seeds", "", &words.repeat(WORDS_MAX))]).unwrap();
    }
    assert_eq!(store.list(None).unwrap().len(), 3);
    // One that the person removes makes room, and so does one whose time is over.
    taken_away(&store, &second_page);
    keep(of("e-1", "chat-3"), "garden-3").unwrap();
    assert!(matches!(keep(local("chat-1"), "garden-4"), Err(Problem::Full)));
    at_time_for_test(NOW + KEPT_MS, || store.keep(&local("chat-1"), &page("garden-4"))).unwrap();
    let left = store.list(None).unwrap();
    assert_eq!(left.len(), 2, "its own, and the one with answers that were not sent");
    assert!(left.iter().any(|row| row.id == last));
}

#[test]
fn a_page_goes_90_days_after_it_was_last_opened() {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let [plain, opened, pinned, unsent, sent] = at_time_for_test(NOW, || {
        ["plain", "opened", "pinned", "unsent", "sent"].map(|key| store.keep(&local("chat-1"), &page(key)).unwrap().id)
    });
    at_time_for_test(NOW + 1000, || store.mark_opened(&opened)).unwrap();
    store.pin(&pinned, true).unwrap();
    for id in [&unsent, &sent] {
        store.save(id, 0, first()).unwrap();
        store.mark_sent(id, 1).unwrap();
    }
    store.save(&unsent, 1, second()).unwrap();

    let left = |now: u64| {
        at_time_for_test(now, || store.tidy()).unwrap();
        let mut left: Vec<String> = store.list(None).unwrap().into_iter().map(|row| row.id).collect();
        left.sort();
        left
    };
    let sorted = |ids: &[&String]| {
        let mut ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
        ids.sort();
        ids
    };
    assert_eq!(left(NOW + KEPT_MS - 1).len(), 5);
    assert_eq!(left(NOW + KEPT_MS), sorted(&[&opened, &pinned, &unsent]));
    assert!(matches!(store.open(&plain), Err(Problem::Gone)));
    assert_eq!(left(NOW + KEPT_MS + 1000), sorted(&[&pinned, &unsent]));
    assert_eq!(left(u64::MAX), sorted(&[&pinned, &unsent]));
    // Until the one is unpinned, and the other's answers reach the chat.
    store.pin(&pinned, false).unwrap();
    store.mark_sent(&unsent, 2).unwrap();
    assert_eq!(left(NOW + KEPT_MS), [""; 0]);
}

#[test]
fn a_clock_that_goes_back_ages_no_page() {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let id = at_time_for_test(NOW, || store.keep(&local("chat-1"), &page("garden-1")).unwrap().id);
    for now in [0, 1, NOW - KEPT_MS, NOW - 1] {
        assert_eq!(at_time_for_test(now, || store.tidy()).unwrap(), 0);
        at_time_for_test(now, || store.mark_opened(&id)).unwrap();
        assert_eq!(store.open(&id).unwrap().opened, NOW, "nor does a look take time off");
    }
    assert_eq!(at_time_for_test(NOW + KEPT_MS - 1, || store.tidy()).unwrap(), 0);
}

#[test]
fn a_page_is_new_until_it_is_opened_once() {
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let id = store.keep(&local("chat-1"), &page("garden-1")).unwrap().id;
    store.save(&id, 0, first()).unwrap();
    store.pin(&id, true).unwrap();
    assert!(!rows(data.path())[0].seen);
    assert!(store.mark_opened(&id).unwrap(), "the first time");
    assert!(rows(data.path())[0].seen);
    assert!(!store.mark_opened(&id).unwrap());
    // Where nobody can tell any more, nobody is called to it again.
    cut(&data.path().join(PAGES_DIR).join(&id).join("state.json"), 70);
    assert!(rows(data.path())[0].seen);
}

#[test]
fn only_a_page_id_names_a_page() {
    let kept = kept();
    for id in ["", ".", "..", "garden", &kept.id[..31], &format!("{}0", kept.id), &format!("{}/", &kept.id[..31]), &"A".repeat(32)] {
        assert!(matches!(kept.store.open(id), Err(Problem::Gone)), "{id:?}");
        assert!(matches!(kept.store.remove(id, UNSENT, false), Err(Problem::Gone)), "{id:?}");
    }
    for name in
        ["page.json", "state.json", "removed", "picture-1.png", "picture-8.png", "answers-0000000001.json", "answers-12345678901.json"]
    {
        assert!(is_file(name), "{name}");
    }
    for name in [
        "",
        "Page.json",
        "page.json.bak",
        "picture-0.png",
        "picture-9.png",
        "picture-10.png",
        "answers-1.json",
        "answers-.json",
        "answers-+000000001.json",
    ] {
        assert!(!is_file(name), "{name}");
    }
}
