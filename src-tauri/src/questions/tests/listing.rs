//! What the window lists of the pages and does with one there (pages.rs), the
//! copy a person reads (copy.rs), and a page as it comes from a chat
//! (handover.rs `take_in`).

use super::super::pages::{Listed, Place};
use super::super::store::{Room, Store};
use super::opening::{north, planted, south, until};
use super::*;
use crate::questions::PAGES_DIR;
use tonarius_window::question_pages::wire::Word;
use tonarius_window::question_pages::{Away, Changed, Removed, Row, Stands, Unsent};
use tonarius_window::submission::{Ask, State, Waits};

fn only(rows: Vec<Row>) -> Row {
    let [row] = <[Row; 1]>::try_from(rows).unwrap();
    row
}

#[test]
fn a_list_says_how_far_each_page_is() {
    let garden = planted(&[Some(State::Waiting { why: Waits::Working })]);
    let row = || only(garden.pages.list().unwrap());
    let stands = || (row().stands, row().unsent.is_some(), row().page.unwrap().answered);
    let first = row();
    assert_eq!((first.id.as_str(), first.pinned, first.stands), (garden.id.as_str(), false, Stands::Unanswered));
    let page = first.page.unwrap();
    assert_eq!((page.title.as_str(), page.chat.as_str(), page.environment, page.items), ("The garden", "chat-1", None, 3));
    assert_eq!((page.place.name.as_str(), page.place.account.as_str(), page.place.away), ("Green house", "Claude Code · garden", None));
    assert!(page.new, "nobody opened it yet");

    let here = garden.open();
    assert!(!row().page.unwrap().new);
    here.save(1, &north());
    assert_eq!(stands(), (Stands::InProgress, true, 1));
    here.save(2, &[]);
    assert_eq!(stands(), (Stands::Unanswered, false, 0), "taken back before anything was sent");
    here.send(3, &south());
    assert_eq!(stands(), (Stands::Waiting, true, 2));
    garden.chat.now_says(&[Some(State::Sent)]);
    here.told("it arrived", |now| now["said"]["how"] == "sent");
    assert_eq!(stands(), (Stands::Sent, false, 2));
    here.save(4, &[]);
    assert_eq!(stands(), (Stands::InProgress, true, 0), "the chat has answers that are not there any more");
    garden.chat.now_says(&[Some(State::Unsure)]);
    here.send(5, &north());
    here.told("it is asked", |now| now["sending"]["may"] == "settle");
    assert_eq!(stands().0, Stands::Unsure);
}

/// A page outlives its chat and its environment, and says why nothing goes.
#[test]
fn a_page_whose_chat_is_gone_is_listed_all_the_same() {
    let garden = planted(&[]);
    for (place, away) in [
        (Place::default(), Some(Away::NoChat)),
        (Place { listed: Listed::Yes, gone: true, environment: Some("shed".into()), ..Place::default() }, Some(Away::NoEnvironment)),
        (Place { listed: Listed::Unread, ..Place::default() }, None),
        // Its core does not answer now, and will.
        (Place { listed: Listed::Yes, up: false, ..Place::default() }, None),
    ] {
        *garden.chat.place.lock().unwrap() = place.clone();
        let page = only(garden.pages.list().unwrap()).page.unwrap();
        assert_eq!((page.place.away, page.place.environment), (away, place.environment));
    }
    // One that does not read has its row, by which it can be removed.
    std::fs::write(garden.folder().join("page.json"), "x").unwrap();
    garden.store().save(&garden.id, 0, north()).unwrap_err();
    let row = only(garden.pages.list().unwrap());
    assert_eq!((row.page, row.stands, row.unsent, row.copies), (None, Stands::Unread, None, false), "and nothing is lost with it");
    // Of one with answers a copy can be had, and they are still to be lost.
    let garden = planted(&[]);
    garden.store().save(&garden.id, 0, north()).unwrap();
    std::fs::write(garden.folder().join("page.json"), "x").unwrap();
    let row = only(garden.pages.list().unwrap());
    assert_eq!((row.stands, row.copies), (Stands::Unread, true));
    assert_eq!(row.unsent, Some(Unsent { revision: 1, sending: false }));
    assert!(garden.pages.copied(&garden.id).unwrap().html().contains("by the ids of their items"));
}

#[test]
fn the_window_hears_of_what_its_list_shows() {
    let garden = planted(&[Some(State::Sent)]);
    let heard = || std::mem::take(&mut *garden.chat.changed.lock().unwrap());
    let here = garden.open();
    assert_eq!(heard(), [Changed::List], "it is new no more");
    here.save(1, &north());
    garden.pages.pin(&garden.id, true).unwrap();
    assert_eq!(heard(), [Changed::Page, Changed::Page]);
    here.send(2, &north());
    here.told("it arrived", |now| now["said"]["how"] == "sent");
    until("its end is heard", || garden.chat.changed.lock().unwrap().len() >= 3);
    assert!(heard().iter().all(|what| *what == Changed::Page));
    drop(garden.open());
    assert_eq!(heard(), [Changed::Page]);
    garden.pages.tidy();
    assert_eq!(heard(), [], "nothing went");
    garden.pages.remove(&garden.id, None).unwrap();
    assert_eq!(heard(), [Changed::List]);
}

#[test]
fn a_page_is_removed_with_its_answers_and_its_window_says_so() {
    let garden = planted(&[Some(State::Waiting { why: Waits::Working })]);
    let here = garden.open();
    here.send(1, &north());
    // It would go in with nobody left who knows of it.
    let sending = || only(garden.pages.list().unwrap()).unsent;
    let why = garden.pages.remove(&garden.id, sending()).unwrap_err().to_string();
    assert!(why.contains("on their way into the chat"), "{why}");
    assert!(garden.folder().exists());
    let now = here.told("it waits", |now| now["sending"]["may"] == "takeBack");
    *garden.chat.gives_up.lock().unwrap() = Some(State::TakenBack);
    here.word("/take-back", &now);
    here.told("taken back", |now| now["said"]["how"] == "takenBack");

    garden.pages.pin(&garden.id, true).unwrap();
    // By a list from before the answers, it stays, and so does who has it open.
    let unsent = Unsent { revision: 1, sending: false };
    assert_eq!(garden.pages.remove(&garden.id, None).unwrap(), Removed::Asks { unsent });
    assert!(garden.folder().exists());
    assert_eq!(here.save(2, &south()).0, 200);
    let unsent = Unsent { revision: 2, ..unsent };
    assert_eq!(garden.pages.remove(&garden.id, Some(Unsent { revision: 1, ..unsent })).unwrap(), Removed::Asks { unsent });
    assert_eq!(garden.pages.remove(&garden.id, Some(unsent)).unwrap(), Removed::Removed);
    assert!(!garden.folder().exists());
    assert_eq!(garden.pages.list().unwrap(), []);
    here.told("it is gone", |now| now["over"] == "gone");
    assert_eq!(here.save(3, &north()).0, 410);
    assert_eq!(garden.pages.remove(&garden.id, None).unwrap(), Removed::Removed, "it is gone as was asked");

    // What only the person can settle does not keep a page they remove, once
    // they were asked about that.
    let garden = planted(&[Some(State::Unsure)]);
    let here = garden.open();
    here.send(1, &north());
    here.told("it is asked", |now| now["sending"]["may"] == "settle");
    let unsure = Unsent { revision: 1, sending: true };
    let agreed = Unsent { sending: false, ..unsure };
    assert_eq!(garden.pages.remove(&garden.id, Some(agreed)).unwrap(), Removed::Asks { unsent: unsure });
    assert_eq!(garden.pages.remove(&garden.id, Some(unsure)).unwrap(), Removed::Removed);
    assert!(!garden.folder().exists());
}

/// The core may still have it, and would put it in with nobody left who knows.
#[test]
fn a_send_that_only_the_drive_tells_of_keeps_its_page() {
    let garden = planted(&[]);
    garden.store().save(&garden.id, 0, north()).unwrap();
    let name = garden.store().mark_sending(&garden.id, 1).unwrap();
    // A run that could not take it up as it started, and a drive that does not
    // give a picture now.
    let chat = opening::Chat::new(&[Some(State::Waiting { why: Waits::Working })]);
    let pages = super::super::Pages::new(garden.data.path(), chat.world());
    let agreed = Some(Unsent { revision: 1, sending: true });
    let refused = || {
        let why = pages.remove(&garden.id, agreed).unwrap_err().to_string();
        assert!(why.contains("on their way into the chat") && garden.folder().exists(), "{why}");
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(garden.folder().join("picture-1.png")).unwrap();
        refused();
        assert!(chat.asked.lock().unwrap().is_empty(), "it cannot be taken up");
        drop(held);
    }
    // Taken up by the removal: it is asked after, and not typed again.
    refused();
    until("it is asked after", || !chat.asked.lock().unwrap().is_empty());
    assert!(chat.asked.lock().unwrap().iter().all(|ask| matches!(ask, Ask::Look { submission, .. } if *submission == name)));
    refused();
    // Once it is over, the page goes as any other.
    chat.now_says(&[Some(State::Sent)]);
    until("it arrived", || pages.list().unwrap()[0].unsent.is_none());
    assert_eq!(pages.remove(&garden.id, None).unwrap(), Removed::Removed);
    assert!(!garden.folder().exists());
}

// ---- A copy.

#[test]
fn a_copy_has_the_questions_with_their_answers_and_says_what_is_open() {
    let garden = planted(&[]);
    garden.store().save(&garden.id, 0, south()).unwrap();
    let copied = garden.pages.copied(&garden.id).unwrap();
    assert_eq!(copied.name(), "The garden.html");
    let html = copied.html();
    for part in [
        "<title>The garden</title>",
        "<h2 lang=\"en\" dir=\"auto\">Tools</h2>",
        "Which bed comes first?\nBoth need work.",
        "<li><span dir=\"auto\">The north bed</span></li>",
        "<li class=\"chosen\"><span dir=\"auto\">The south bed</span> <b lang=\"en\">(chosen)</b></li>",
        "<b>Recommended:</b> <bdi lang=\"en\">The south bed</bdi>. <bdi lang=\"en\">It has the sun.</bdi>",
        "<b>Comment:</b> <bdi>If it rains.</bdi>",
        "<b>Answer:</b> <bdi>Forty.</bdi>",
        "2 of 3 answered. These answers were not sent to the chat.",
        "<figcaption dir=\"auto\">Both beds</figcaption>",
    ] {
        assert!(html.contains(part), "{part}: {html}");
    }
    assert!(html.contains(&format!("data:image/png;base64,{}\"", STANDARD.encode(png(4, 3)))));
    assert_eq!(html.matches("Not answered").count(), 1);

    let state = || garden.pages.copied(&garden.id).unwrap().html();
    garden.store().mark_sent(&garden.id, 1).unwrap();
    assert!(state().contains("These answers were sent to the chat."));
    garden.store().save(&garden.id, 1, north()).unwrap();
    assert!(state().contains("changed after they were sent"));
    garden.store().mark_sending(&garden.id, 2).unwrap();
    let html = state();
    assert!(html.contains("not known yet whether they arrived") && !html.contains("were sent to the chat"), "{html}");
    std::fs::write(garden.folder().join("picture-1.png"), "x").unwrap();
    assert!(state().contains("This picture could not be read."));
}

/// It goes to others, and a browser opens it: no text in it is more than text,
/// and nothing says where it is from.
#[test]
fn a_copy_is_inert_and_says_nothing_of_where_it_is_from() {
    let hostile = "</h3><script>marigold()</script><img src=x onerror='a'>\" & \u{202e}";
    let rows = [
        json!(["section", hostile]),
        json!(["item", "bed", hostile]),
        json!(["option", "north", hostile]),
        json!(["recommend", "north", hostile]),
        json!(["picture", hostile, STANDARD.encode(png(1, 1))]),
    ];
    let mut args = args(&rows);
    args["title"] = format!("..\\..\\a/b: {hostile}").into();
    args["requestKey"] = "the-secret-key".into();
    let data = tempfile::tempdir().unwrap();
    let store = Store::new(data.path());
    let id = store.keep(&of("the-environment", "the-chat"), &submission(&args)).unwrap().id;
    store.save(&id, 0, vec![answer("bed", "north", hostile)]).unwrap();
    let copied = store.copied(&id).unwrap();
    let html = copied.html();
    assert!(!html.contains("<script") && !html.contains("<img src=x") && !html.contains('\u{202e}'), "{html}");
    assert!(html.contains("&lt;script&gt;marigold()&lt;/script&gt;") && html.contains("default-src 'none'"));
    for name in ["the-environment", "the-chat", "the-secret-key", &id, PAGES_DIR, &"0f".repeat(32)] {
        assert!(!html.contains(name), "{name}");
    }
    let name = copied.name();
    assert!(!name.contains(['/', '\\']) && name.ends_with(".html"), "{name}");
}

// ---- A page from a chat.

fn handed(key: &str) -> Value {
    let mut args = args(&garden());
    args["requestKey"] = key.into();
    args
}

#[test]
fn a_page_from_a_chat_is_on_the_drive_before_its_chat_hears_so() {
    let garden = planted(&[]);
    let asker = local("chat-2");
    let Word::Kept { page, items, new } = garden.pages.take_in(&asker, &handed("k")) else { panic!() };
    assert_eq!((items, new), (3, true));
    assert_eq!(Store::new(garden.data.path()).open(&page).unwrap().asker, asker);
    let heard = || std::mem::take(&mut *garden.chat.changed.lock().unwrap());
    assert_eq!(heard(), [Changed::New { id: page.clone(), environment: None, chat: "chat-2".into(), title: "The garden".into() }]);
    // Again, in the next run too, it is the same page, and nobody is told of it twice.
    let again = super::super::Pages::new(garden.data.path(), garden.chat.world());
    for pages in [&garden.pages, &again] {
        assert_eq!(pages.take_in(&asker, &handed("k")), Word::Kept { page: page.clone(), items: 3, new: false });
    }
    assert_eq!(heard(), []);
    // Two calls at once make one page.
    let words = std::thread::scope(|scope| {
        let call = || garden.pages.take_in(&asker, &handed("both"));
        let calls = [scope.spawn(call), scope.spawn(call)];
        calls.map(|call| call.join().unwrap())
    });
    let made = words.iter().filter(|word| matches!(word, Word::Kept { new: true, .. })).count();
    assert_eq!((made, heard().len(), garden.pages.list().unwrap().len()), (1, 1, 3));
}

#[test]
fn a_page_that_is_not_kept_is_told_why_and_what_to_do() {
    let garden = planted(&[]);
    let asker = local("chat-2");
    let refused = |args: &Value| match garden.pages.take_in(&asker, args) {
        Word::Refused { why } => why,
        word => panic!("{word:?}"),
    };
    let mut bad = handed("k");
    bad["rows"][2] = json!("[\"option\", \"a b\", \"marigold\"]");
    bad["rows"][6] = json!("marigold");
    let why = refused(&bad);
    assert!(why.starts_with("Nothing was kept. row 3: an id has to be") && why.contains("; row 7: "), "{why}");
    assert!(why.contains("same requestKey") && !why.contains("marigold"), "{why}");
    assert!(why.contains("There may be more"), "what comes after row 7 may have been of an item there: {why}");
    bad["rows"][6] = handed("k")["rows"][6].clone();
    let why = refused(&bad);
    assert!(why.contains("row 3: ") && !why.contains("may be more"), "{why}");
    bad["rows"] = vec!["marigold"; 20].into();
    assert!(refused(&bad).contains("There may be more"));
    assert_eq!(garden.pages.list().unwrap().len(), 1, "no half page");

    garden.pages.take_in(&asker, &handed("k"));
    let mut other = handed("k");
    other["title"] = "Another garden".into();
    assert!(refused(&other).contains("use a new requestKey"));

    let failed = |pages: &super::super::Pages, key: &str| match pages.take_in(&asker, &handed(key)) {
        Word::Failed { why } => why,
        word => panic!("{word:?}"),
    };
    let chat = opening::Chat::new(&[]);
    let full =
        super::super::Pages::with_store_for_test(Store::with_room(garden.data.path(), Room { all: 1, environment: 1 }), chat.world());
    let why = failed(&full, "another");
    assert!(why.contains("no room for another question page") && why.contains("in the chat instead"), "{why}");
    assert!(matches!(full.take_in(&asker, &handed("k")), Word::Kept { new: false, .. }), "what is there is there");
    assert!(chat.changed.lock().unwrap().is_empty());

    // A drive that takes nothing now: what Windows said of it is for the log.
    let (word, _) = ending_after(0, || garden.pages.take_in(&asker, &handed("one more")));
    let Word::Failed { why } = &word else { panic!("{word:?}") };
    assert!(why.starts_with("Nothing was kept") && why.contains("cannot be kept or read now"), "{why}");
    assert!(!why.contains("the run ended here"), "{why}");
    // One that failed with the page all but there: nobody can tell.
    let kept = |steps: usize| {
        let garden = planted(&[]);
        let (word, _) = ending_after(steps, || garden.pages.take_in(&asker, &handed("late")));
        (word, garden.pages.list().unwrap().len() == 2)
    };
    let last = (0..).take_while(|steps| matches!(kept(*steps).0, Word::Failed { .. })).last().unwrap();
    let (Word::Failed { why }, true) = kept(last) else { panic!("the page is there") };
    assert!(why.starts_with("Tonarius cannot tell whether the page was kept") && why.contains("same requestKey"), "{why}");
}
