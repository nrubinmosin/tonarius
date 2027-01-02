//! The sheet that answers a report's questions: what it shows, what it keeps,
//! the one message it sends, and what it does with each word about that send.
#![cfg(debug_assertions)]

use super::*;
use crate::dialogs::demo::{kept_answers, questions, report_questions};
use crate::dialogs::questions::View;
use crate::panels::cmd::{KEEP_QUESTION_ANSWERS, QUESTION_ANSWERS};
use std::sync::Mutex;

/// The window with the question marks, over a core that answers with `said`
/// and a host that keeps `kept`.
fn sheet<'a>(cx: &'a mut TestAppContext, report: Value, kept: Value, said: &Arc<Mutex<Value>>) -> D<'a> {
    let said = said.clone();
    let mut d = open_as(cx, |host| {
        host.answer(crate::cmd::SESSIONS_META, crate::demo::asking_looks());
        host.answer(crate::cmd::REPORT_QUESTIONS, report);
        host.answer(QUESTION_ANSWERS, all(kept));
        host.respond(crate::cmd::SUBMISSION, move |a| match said.lock().unwrap().clone() {
            // Asked to take back what it does not know, the core remembers it.
            unknown if a["op"] == "takeBack" && unknown["state"] == "unknown" => json!({ "state": "takenBack" }),
            said => said,
        });
    });
    d.cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(760.)));
    d.cx.update(|window, _| window.activate_window());
    d.settle();
    d
}

/// What the host says of its kept answers.
fn all(kept: Value) -> Value {
    json!({ "answers": kept, "unread": false })
}

/// As long as it takes for one that cannot be told to be put to the person.
fn looks(d: &mut D<'_>) {
    for _ in 0..12 {
        d.wait(5100);
    }
}

fn word(value: Value) -> Arc<Mutex<Value>> {
    Arc::new(Mutex::new(value))
}

fn waiting() -> Value {
    json!({ "state": "waiting", "why": "working" })
}

fn view(d: &mut D<'_>) -> Entity<View> {
    match d.dialog() {
        Some(Dialog::Questions(v)) => v,
        other => panic!("no question sheet is up: {:?}", other.map(|o| o.name())),
    }
}

/// The sheet on the first report of `report_questions`, answers 1 and 3 in it.
fn answered<'a>(cx: &'a mut TestAppContext, said: &Arc<Mutex<Value>>) -> D<'a> {
    let mut d = sheet(cx, report_questions(true), json!([]), said);
    answer(&mut d);
    d
}

fn answer(d: &mut D<'_>) {
    d.drive("dialog", "questions c-parser");
    d.drive("questions", "answer 3 Yes, delete them.");
    d.drive("questions", "answer 1 Line breaks too.");
}

/// What the core was asked, each with `op`.
fn asked(d: &D<'_>, op: &str) -> Vec<Value> {
    d.calls(crate::cmd::SUBMISSION).into_iter().filter(|a| a["op"] == op).collect()
}

fn kept(d: &D<'_>, op: &str) -> Vec<Value> {
    d.host.sends_of(KEEP_QUESTION_ANSWERS).into_iter().filter(|a| a["op"] == op).collect()
}

fn notices(d: &D<'_>) -> Vec<String> {
    d.host.desktop.notices.lock().unwrap().iter().filter(|n| n.title.starts_with("Answers to")).map(|n| n.body.clone()).collect()
}

const MESSAGE: &str = "1. Line breaks too.\n3. Yes, delete them.";

/// The mark at the chat opens it, in the list and at the pane, and so do both
/// menus.
#[gpui::test]
fn a_question_mark_opens_the_questions_it_stands_for(cx: &mut TestAppContext) {
    let mut d = sheet(cx, report_questions(true), json!([]), &word(waiting()));
    for mark in ["sidebar-question-c-parser", "pane-1-question"] {
        d.click(mark);
        assert_eq!(d.name(), Some("questions"), "{mark}");
        d.escape();
        assert_eq!(d.name(), None, "{mark}");
    }
    d.click("pane-1-menu");
    d.click("menu-answer");
    assert_eq!(d.name(), Some("questions"));
    d.escape();
    let row = d.cx.debug_bounds("row-c-parser").unwrap().center();
    d.cx.simulate_mouse_down(row, MouseButton::Right, Modifiers::none());
    d.cx.simulate_mouse_up(row, MouseButton::Right, Modifiers::none());
    d.settle();
    d.click("sidebar-menu-answer");
    assert_eq!(d.name(), Some("questions"));
    assert_eq!(d.calls(crate::cmd::REPORT_QUESTIONS), vec![json!({ "id": "c-parser", "key": "k0" }); 4]);
    for drawn in ["questions-to", "questions-answer-0", "questions-answer-1", "questions-answer-2", "questions-send"] {
        assert!(d.drawn(drawn), "{drawn}");
    }
}

/// One message in the order of the questions, the unanswered one left out, and
/// to the letter the one that could be read before.
#[gpui::test]
fn the_message_sent_is_the_one_shown(cx: &mut TestAppContext) {
    let said = word(json!({ "state": "sent" }));
    let mut d = answered(cx, &said);
    d.click("questions-read");
    let v = view(&mut d);
    assert_eq!(v.read_with(d.cx, |v, cx| v.message_shown(cx)), MESSAGE);
    assert!(d.drawn("questions-message") && !d.drawn("questions-answer-0"));
    assert!(asked(&d, "send").is_empty(), "nothing goes before Send");
    d.click("questions-send");
    let sent = asked(&d, "send");
    let id = sent[0]["submission"].as_str().unwrap().to_owned();
    assert!(id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()));
    let conversation = report_questions(true)["source"]["conversation"].clone();
    assert_eq!(sent, [json!({ "op": "send", "chat": "c-parser", "submission": id, "conversation": conversation, "text": MESSAGE })]);
    assert_eq!(d.name(), None, "it arrived: the sheet is done");
    assert_eq!(kept(&d, "sent"), [json!({ "op": "sent", "chat": "c-parser", "submission": id })]);
    let puts = kept(&d, "put");
    assert_eq!(puts.last().unwrap()["answers"]["submission"], json!(id), "kept under its name before it goes");
}

/// With nothing written there is nothing to send.
#[gpui::test]
fn nothing_written_sends_nothing(cx: &mut TestAppContext) {
    let mut d = sheet(cx, report_questions(true), json!([]), &word(waiting()));
    d.drive("dialog", "questions c-parser");
    d.click("questions-send");
    d.drive("questions", "answer 2  \\n ");
    d.drive("questions", "send");
    assert!(d.calls(crate::cmd::SUBMISSION).is_empty());
}

/// A report that stays whole is one block with one field.
#[gpui::test]
fn a_report_that_stays_whole_takes_one_reply(cx: &mut TestAppContext) {
    let mut d = sheet(cx, report_questions(false), json!([]), &word(waiting()));
    d.drive("dialog", "questions c-parser");
    assert!(d.drawn("questions-whole") && d.drawn("questions-answer-0") && !d.drawn("questions-answer-1"));
    d.drive("questions", "answer 1 /clear");
    d.click("questions-send");
    assert_eq!(asked(&d, "send")[0]["text"], json!("Reply: /clear\n\nEnd of answer."));
}

/// It says at all times whose chat it is, a guest's place too.
#[gpui::test]
fn it_says_which_chat_on_which_account(cx: &mut TestAppContext) {
    let (mut d, guest) = files::window(cx);
    guest.answer(crate::cmd::REPORT_QUESTIONS, report_questions(true));
    guest.answer(QUESTION_ANSWERS, all(json!([])));
    d.host.answer(crate::cmd::REPORT_QUESTIONS, report_questions(true));
    d.host.answer(QUESTION_ANSWERS, all(json!([])));
    d.drive("dialog", "questions c-parser");
    let to = |d: &mut D<'_>| {
        let v = view(d);
        v.read_with(d.cx, |v, _| v.goes_to())
    };
    assert_eq!(to(&mut d), "Parser fix · This PC · Claude Code · work");
    let target = crate::Host::binding(&*guest).target;
    let models = d.cx.update(|_, cx| crate::target_models(&target, cx).unwrap());
    d.cx.update(|window, cx| crate::dialogs::questions::open(models, "c-parser", window, cx));
    d.settle();
    assert_eq!(to(&mut d), "Parser fix · work · Claude Code · work");
}

/// What is typed is kept as it is typed, comes back with the sheet, and is
/// let go of where it is cleared.
#[gpui::test]
fn what_is_written_outlives_the_sheet(cx: &mut TestAppContext) {
    let said = word(waiting());
    let mut d = answered(cx, &said);
    d.escape();
    let last = kept(&d, "put").last().unwrap()["answers"].clone();
    assert_eq!((&last["answers"], &last["submission"]), (&json!(["Line breaks too.", "", "Yes, delete them."]), &Value::Null));
    // The badge has another number in a core started anew.
    let mut renumbered = last.clone();
    renumbered["source"]["key"] = json!("77");
    d.host.answer(QUESTION_ANSWERS, all(json!([renumbered])));
    d.drive("dialog", "questions c-parser");
    let v = view(&mut d);
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["Line breaks too.", "", "Yes, delete them."]);
    assert!(!d.drawn("questions-earlier"), "the same report, and not one before it");
    d.drive("questions", "answer 1");
    d.drive("questions", "answer 3");
    assert_eq!(kept(&d, "put").last().unwrap()["answers"]["answers"], json!(["", "", ""]), "the host lets go of these");
    assert!(d.calls(crate::cmd::SUBMISSION).is_empty());
}

/// A newer report takes none of the answers to the one before, which stay in
/// reach and go to their own conversation.
#[gpui::test]
fn answers_belong_to_their_report(cx: &mut TestAppContext) {
    let earlier = kept_answers("e", ["Commas alone.", "", ""], None);
    let mut d = sheet(cx, report_questions(true), json!([earlier]), &word(waiting()));
    d.drive("dialog", "questions c-parser");
    let v = view(&mut d);
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["", "", ""]);
    d.click("questions-earlier");
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["Commas alone.", "", ""]);
    d.click("questions-send");
    assert_eq!(asked(&d, "send")[0]["text"], json!("1. Commas alone."));
    assert_eq!(kept(&d, "put").last().unwrap()["answers"]["source"]["digest"], json!("e".repeat(64)));
}

/// The chat went on while the sheet was up: it says so and shows the newer
/// questions only when asked to.
#[gpui::test]
fn a_report_that_comes_meanwhile_is_offered(cx: &mut TestAppContext) {
    let mut d = answered(cx, &word(waiting()));
    let mut looks = crate::demo::asking_looks();
    looks[0]["meta"]["question"]["key"] = json!("k9");
    d.host.answer(crate::cmd::SESSIONS_META, looks);
    d.wait(crate::workspace::EVERY.as_millis() as u64);
    let v = view(&mut d);
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["Line breaks too.", "", "Yes, delete them."]);
    let mut newer = report_questions(true);
    newer["source"]["digest"] = json!("f".repeat(64));
    d.host.answer(crate::cmd::REPORT_QUESTIONS, newer);
    d.click("questions-newer");
    assert_eq!(d.calls(crate::cmd::REPORT_QUESTIONS).last(), Some(&json!({ "id": "c-parser", "key": "k9" })));
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["", "", ""]);
    assert!(d.drawn("questions-earlier"), "what was written is still in reach");
}

/// A send that waits is asked after, closes nothing, and can be taken back,
/// its answers then there to change.
#[gpui::test]
fn a_waiting_send_can_be_taken_back(cx: &mut TestAppContext) {
    let said = word(waiting());
    let mut d = answered(cx, &said);
    d.click("questions-send");
    d.wait(1100);
    assert_eq!((asked(&d, "send").len(), asked(&d, "look").len()), (1, 1));
    assert!(d.drawn("questions-stands") && !d.drawn("questions-send"));
    *said.lock().unwrap() = json!({ "state": "takenBack" });
    d.click("questions-take-back");
    assert_eq!(asked(&d, "takeBack")[0]["submission"], asked(&d, "send")[0]["submission"]);
    let v = view(&mut d);
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["Line breaks too.", "", "Yes, delete them."]);
    assert_eq!(kept(&d, "put").last().unwrap()["answers"]["submission"], Value::Null);
    *said.lock().unwrap() = waiting();
    d.click("questions-send");
    let ids: Vec<_> = asked(&d, "send").iter().map(|a| a["submission"].clone()).collect();
    assert!(ids.len() == 2 && ids[0] != ids[1], "a new press of Send is a new send");
}

/// A refused send leaves every answer where it was.
#[gpui::test]
fn a_refused_send_keeps_the_answers(cx: &mut TestAppContext) {
    let mut d = answered(cx, &word(json!({ "state": "refused", "why": "otherConversation" })));
    d.click("questions-send");
    d.wait(6000);
    assert_eq!(d.calls(crate::cmd::SUBMISSION).len(), 1, "it has ended: nothing more is asked or sent");
    assert!(d.drawn("questions-stands") && d.drawn("questions-send"));
    let put = kept(&d, "put").last().unwrap()["answers"].clone();
    assert_eq!((&put["answers"][0], &put["submission"]), (&json!("Line breaks too."), &Value::Null));
}

/// Whether it arrived is the person's to say: nothing is sent again by itself.
#[gpui::test]
fn an_unsure_send_is_never_made_again_by_itself(cx: &mut TestAppContext) {
    let said = word(Value::Null);
    let mut d = sheet(cx, report_questions(true), json!([]), &said);
    for state in ["unsure", "standing", "unknown"] {
        *said.lock().unwrap() = json!({ "state": state });
        let before = asked(&d, "send").len();
        let ids = |d: &D<'_>| asked(d, "send")[before..].iter().map(|a| a["submission"].clone()).collect::<Vec<_>>();
        answer(&mut d);
        d.click("questions-send");
        // The sheet looks into the chat by itself first.
        assert_eq!(d.drawn("questions-send-again"), state != "unsure", "{state}");
        looks(&mut d);
        assert_eq!(ids(&d).len(), 1, "{state}");
        assert!(!d.drawn("questions-send") && !d.drawn("questions-take-back"), "{state}");
        d.click("questions-send-again");
        let ids = ids(&d);
        assert!(ids.len() == 2 && ids[0] != ids[1], "{state}");
        let calls = d.calls(crate::cmd::SUBMISSION);
        let at = |op: &str, id: &Value| calls.iter().position(|a| a["op"] == op && a["submission"] == *id);
        assert!(at("takeBack", &ids[0]).is_some_and(|given_up| Some(given_up) < at("send", &ids[1])), "{state}: the old one first");
        looks(&mut d);
        d.click("questions-arrived");
        assert_eq!(d.name(), None, "{state}");
        assert_eq!(kept(&d, "sent").last().unwrap()["submission"], ids[1], "{state}");
    }
}

/// Two sends of the same answers could both go in: with no word that the first
/// is given up there is no second, and none where it has arrived after all.
#[gpui::test]
fn nothing_is_sent_again_before_the_first_is_given_up(cx: &mut TestAppContext) {
    let said = word(json!({ "state": "unknown" }));
    let mut d = answered(cx, &said);
    d.click("questions-send");
    d.host.fail(crate::cmd::SUBMISSION, Some("no answer"));
    d.click("questions-send-again");
    looks(&mut d);
    assert_eq!((asked(&d, "takeBack").len(), asked(&d, "send").len()), (1, 1));
    d.host.fail(crate::cmd::SUBMISSION, None);
    looks(&mut d);
    assert_eq!(asked(&d, "send").len(), 1, "nor later by itself");
    // Not on disk yet that it is given up.
    *said.lock().unwrap() = json!({ "state": "waiting", "why": "unsaved" });
    d.click("questions-send-again");
    assert_eq!(asked(&d, "send").len(), 1);
    *said.lock().unwrap() = json!({ "state": "sent" });
    looks(&mut d);
    assert_eq!((asked(&d, "send").len(), d.name()), (1, None));
}

/// A look from before the press says nothing of whether the send is given up.
#[gpui::test]
fn only_the_word_on_giving_up_starts_a_new_send(cx: &mut TestAppContext) {
    let mut d = answered(cx, &word(json!({ "state": "unknown" })));
    d.click("questions-send");
    d.host.defer(crate::cmd::SUBMISSION);
    d.wait(5100);
    d.click("questions-send-again");
    assert_eq!(d.calls(crate::cmd::SUBMISSION).last().unwrap()["op"], json!("takeBack"));
    assert!(d.host.resolve(crate::cmd::SUBMISSION, Ok(json!({ "state": "unsure" }))), "the look");
    d.settle();
    assert_eq!(asked(&d, "send").len(), 1);
    assert!(d.host.resolve(crate::cmd::SUBMISSION, Ok(json!({ "state": "sent" }))), "the take-back");
    d.settle();
    assert_eq!((asked(&d, "send").len(), d.name()), (1, None), "it had arrived");
}

/// Caught while it is typed, it may arrive: where that cannot be told it is
/// looked for, and the person is asked anew.
#[gpui::test]
fn a_send_caught_while_it_is_typed_is_not_made_twice(cx: &mut TestAppContext) {
    let said = word(json!({ "state": "unsure" }));
    let mut d = answered(cx, &said);
    d.click("questions-send");
    looks(&mut d);
    *said.lock().unwrap() = json!({ "state": "goingIn" });
    d.click("questions-send-again");
    *said.lock().unwrap() = json!({ "state": "unsure" });
    d.wait(5100);
    assert!(!d.drawn("questions-send-again"), "looked for again first");
    looks(&mut d);
    assert!(d.drawn("questions-send-again"));
    assert_eq!((asked(&d, "takeBack").len(), asked(&d, "send").len()), (1, 1));
}

/// Held up on its way at the press, it was typed before the core was asked to
/// give it up: the person has not looked for that one.
#[gpui::test]
fn a_send_typed_since_the_person_looked_is_not_made_twice(cx: &mut TestAppContext) {
    let said = word(json!({ "state": "unknown" }));
    let mut d = answered(cx, &said);
    d.click("questions-send");
    *said.lock().unwrap() = json!({ "state": "unsure" });
    d.click("questions-send-again");
    looks(&mut d);
    assert_eq!((asked(&d, "takeBack").len(), asked(&d, "send").len()), (1, 1));
    d.click("questions-send-again");
    assert_eq!(asked(&d, "send").len(), 2, "looked for, and pressed again");
}

/// The chat's conversation has it a moment after the CLI took it: nobody is
/// asked about one that is found there.
#[gpui::test]
fn a_send_found_in_the_chat_is_no_question(cx: &mut TestAppContext) {
    let said = word(json!({ "state": "unsure" }));
    let mut d = answered(cx, &said);
    d.click("questions-send");
    d.wait(1100);
    assert!(d.drawn("questions-stands") && !d.drawn("questions-arrived"));
    *said.lock().unwrap() = json!({ "state": "sent" });
    d.wait(1100);
    assert_eq!(d.name(), None);
}

/// An answer that is lost is asked after under the same name.
#[gpui::test]
fn a_lost_answer_is_asked_after_and_not_sent_twice(cx: &mut TestAppContext) {
    let said = word(json!({ "state": "sent" }));
    let mut d = answered(cx, &said);
    d.host.fail(crate::cmd::SUBMISSION, Some("no answer"));
    d.click("questions-send");
    assert!(d.drawn("questions-stands"));
    d.host.fail(crate::cmd::SUBMISSION, None);
    d.wait(5100);
    assert_eq!(asked(&d, "send").len(), 1);
    assert_eq!(asked(&d, "look")[0]["submission"], asked(&d, "send")[0]["submission"]);
    assert_eq!(d.name(), None);
}

/// A sheet closed after Send goes after it, and tells the person only where
/// the answers did not arrive.
#[gpui::test]
fn a_closed_sheet_tells_of_a_send_that_failed(cx: &mut TestAppContext) {
    let said = word(Value::Null);
    let mut d = sheet(cx, report_questions(true), json!([]), &said);
    for (ends, told) in [
        (json!({ "state": "sent" }), 0),
        (json!({ "state": "takenBack" }), 0),
        (json!({ "state": "refused", "why": "notRunning" }), 1),
        (json!({ "state": "unsure" }), 1),
        (json!({ "state": "standing" }), 1),
    ] {
        *said.lock().unwrap() = waiting();
        let (notes, gone, ended) = (notices(&d).len(), kept(&d, "sent").len(), kept(&d, "ended").len());
        answer(&mut d);
        d.click("questions-send");
        d.click("questions-close-it");
        assert_eq!(d.name(), None);
        d.wait(5100);
        *said.lock().unwrap() = ends.clone();
        looks(&mut d);
        let asks = asked(&d, "look").len();
        assert_eq!(notices(&d).len() - notes, told, "{ends}: {:?}", notices(&d));
        looks(&mut d);
        assert_eq!((asked(&d, "look").len(), notices(&d).len() - notes), (asks, told), "{ends}: it has ended");
        assert_eq!(kept(&d, "sent").len() - gone, usize::from(ends["state"] == "sent"), "{ends}");
        // What it had of them may be old by now: it hands over none.
        let over = ["takenBack", "refused"].iter().any(|state| ends["state"] == *state);
        assert_eq!(kept(&d, "ended").len() - ended, usize::from(over), "{ends}");
        assert!(!kept(&d, "put").last().unwrap()["answers"]["submission"].is_null(), "{ends}");
    }
}

/// A restart takes the sheet that went after a send. The window that starts goes
/// after it, and after nothing that was not sent.
#[gpui::test]
fn a_send_left_by_the_window_before_is_told_of(cx: &mut TestAppContext) {
    let id = "a".repeat(32);
    let (mine, written) = (kept_answers("d", ["Both.", "", ""], Some(&id)), kept_answers("e", ["Later.", "", ""], None));
    let said = word(json!({ "state": "waiting", "why": "away" }));
    let mut d = sheet(cx, report_questions(true), json!([mine, written]), &said);
    d.wait(5100);
    assert!(notices(&d).is_empty() && asked(&d, "look").len() > 1);
    *said.lock().unwrap() = json!({ "state": "refused", "why": "notRunning" });
    looks(&mut d);
    assert_eq!(notices(&d), ["Nothing was sent: the chat is not running. Open it and send again."]);
    assert_eq!(kept(&d, "ended"), [json!({ "op": "ended", "chat": "c-parser", "submission": id })]);
    assert!(d.calls(crate::cmd::SUBMISSION).iter().all(|a| *a == json!({ "op": "look", "chat": "c-parser", "submission": id })));
    assert!(d.calls(crate::cmd::REPORT_QUESTIONS).is_empty() && d.name().is_none(), "no sheet comes up for it");
}

/// The window that opens next goes on after a send the last one made.
#[gpui::test]
fn a_kept_send_is_asked_after_again(cx: &mut TestAppContext) {
    let id = "a".repeat(32);
    let mine = kept_answers("d", ["Line breaks too.", "", ""], Some(&id));
    let mut d = sheet(cx, report_questions(true), json!([mine]), &word(json!({ "state": "unsure" })));
    d.drive("dialog", "questions c-parser");
    d.wait(5100);
    let before = asked(&d, "look").len();
    d.wait(1100);
    assert_eq!(asked(&d, "look").len(), before + 1, "the sheet alone asks by now");
    looks(&mut d);
    assert!(d.calls(crate::cmd::SUBMISSION).iter().all(|a| *a == json!({ "op": "look", "chat": "c-parser", "submission": id })));
    assert!(d.drawn("questions-arrived") && d.drawn("questions-send-again") && !d.drawn("questions-send"));
    assert!(notices(&d).is_empty(), "it is there to be read");
}

/// What the host could not read is said beside what it could, and so is what is
/// too long to be kept, before the sheet is closed over it.
#[gpui::test]
fn answers_that_are_not_kept_are_said(cx: &mut TestAppContext) {
    let mut d = sheet(cx, report_questions(true), json!([]), &word(waiting()));
    let earlier = kept_answers("e", ["Commas alone.", "", ""], None);
    d.host.answer(QUESTION_ANSWERS, json!({ "answers": [earlier], "unread": true }));
    d.drive("dialog", "questions c-parser");
    assert!(d.drawn("questions-unread") && d.drawn("questions-earlier") && !d.drawn("questions-blocked"));
    d.drive("questions", "answer 1 Yes.");
    let puts = kept(&d, "put").len();
    let long = format!("answer 1 {}", "A line of some words.\\n".repeat(crate::submission::KEPT_MAX / 20));
    d.drive("questions", Box::leak(long.into_boxed_str()));
    assert!(d.drawn("questions-unkept"));
    assert_eq!(kept(&d, "put").len(), puts, "the host could not read it again");
    d.drive("questions", "answer 1 No.");
    assert!(!d.drawn("questions-unkept"));
    assert_eq!(kept(&d, "put").last().unwrap()["answers"]["answers"][0], json!("No."));
    d.escape();
    d.host.answer(QUESTION_ANSWERS, json!({ "answers": [], "unread": true, "blocked": true }));
    d.drive("dialog", "questions c-parser");
    assert!(d.drawn("questions-blocked") && !d.drawn("questions-unread"), "no file of theirs is there to be kept");
}

/// Each way a report can be out of reach has words of its own, and a way on.
#[gpui::test]
fn a_report_out_of_reach_is_said(cx: &mut TestAppContext) {
    let mut d = sheet(cx, json!({ "status": "busy" }), json!([]), &word(waiting()));
    d.drive("dialog", "questions c-parser");
    assert!(!d.drawn("questions-busy"), "it is asked for again first");
    d.wait(1000);
    d.wait(1000);
    d.wait(1000);
    assert_eq!(d.calls(crate::cmd::REPORT_QUESTIONS).len(), 4);
    assert!(d.drawn("questions-busy") && d.drawn("questions-close-it"));
    d.host.answer(crate::cmd::REPORT_QUESTIONS, json!({ "status": "unavailable" }));
    d.click("questions-again");
    assert!(d.drawn("questions-unavailable") && !d.drawn("questions-busy") && !d.drawn("questions-again"));
    d.escape();
    d.host.fail(crate::cmd::REPORT_QUESTIONS, Some("no answer"));
    d.drive("dialog", "questions c-parser");
    assert!(d.drawn("questions-failed"));
    d.host.fail(crate::cmd::REPORT_QUESTIONS, None);
    d.host.answer(crate::cmd::REPORT_QUESTIONS, report_questions(true));
    d.click("questions-again");
    assert!(d.drawn("questions-answer-0"));
    d.escape();
    let asks = d.calls(crate::cmd::REPORT_QUESTIONS).len();
    d.drive("dialog", "questions c-site");
    assert!(d.drawn("questions-close-it") && !d.drawn("questions-send"));
    assert_eq!(d.calls(crate::cmd::REPORT_QUESTIONS).len(), asks, "a chat with no mark has no report to ask for");
}

/// A chat that goes while its sheet is up takes nothing any more; its answers
/// stay there to copy.
#[gpui::test]
fn a_deleted_chat_gets_nothing(cx: &mut TestAppContext) {
    let mut d = answered(cx, &word(waiting()));
    d.models.workspace.update(d.cx, |w, cx| {
        w.state.delete_chat("c-parser");
        cx.notify();
    });
    d.settle();
    d.drive("questions", "send");
    d.click("questions-send");
    assert!(d.calls(crate::cmd::SUBMISSION).is_empty());
    assert!(d.drawn("questions-stands") && d.drawn("questions-answer-0"));
}

/// The keyboard starts in the first field and goes round with Tab; Enter writes
/// a new line and sends nothing.
#[gpui::test]
fn the_keyboard_writes_and_goes_round(cx: &mut TestAppContext) {
    let mut d = sheet(cx, report_questions(true), json!([]), &word(waiting()));
    d.drive("dialog", "questions c-parser");
    d.cx.simulate_input("Both");
    d.press("enter");
    d.cx.simulate_input("of them");
    d.press("tab");
    d.cx.simulate_input("No.");
    d.settle();
    let v = view(&mut d);
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["Both\nof them", "No.", ""]);
    assert!(d.calls(crate::cmd::SUBMISSION).is_empty());
    for _ in 0..12 {
        d.press("tab");
    }
    assert_eq!(d.name(), Some("questions"));
    d.cx.simulate_keystrokes("shift-tab");
    d.settle();
    assert_eq!(v.read_with(d.cx, |v, cx| v.written_now(cx)), ["Both\nof them", "No.", ""], "Tab writes nothing");
}

/// On a small screen the field the keyboard goes to comes into view, and the
/// foot with Send stays where it is.
#[gpui::test]
fn the_field_with_the_keyboard_is_in_view(cx: &mut TestAppContext) {
    let many = questions("dialog-questions-many").into_iter().find(|(c, _)| *c == crate::cmd::REPORT_QUESTIONS);
    let mut d = sheet(cx, many.unwrap().1, json!([]), &word(waiting()));
    d.cx.simulate_resize(gpui::size(gpui::px(683.), gpui::px(400.)));
    d.drive("dialog", "questions c-parser");
    let send = d.cx.debug_bounds("questions-send").unwrap();
    for n in 1..12 {
        d.press("tab");
        let field = d.cx.debug_bounds(Box::leak(format!("questions-answer-{n}").into_boxed_str())).unwrap();
        assert!(field.bottom() <= send.top() && field.top() >= d.cx.debug_bounds("questions-to").unwrap().bottom(), "{n}: {field:?}");
    }
    assert_eq!(d.cx.debug_bounds("questions-send"), Some(send));
    d.press("shift-tab");
    d.drive("questions", "end");
    assert!(d.cx.debug_bounds("questions-answer-11").unwrap().bottom() <= send.top());
}
