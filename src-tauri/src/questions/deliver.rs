//! The answers of a question page on their way into the chat that asked: one
//! message, through the way every other answer of the person's takes
//! (`cmd::SUBMISSION`, agents/submit.rs).
//!
//! **Nothing goes twice.** The send has its name on disk before the core hears
//! of it (`Store::mark_sending`), and is handed over once. From then on it is
//! only asked after, by that name, in another run of the window too. Where the
//! core cannot say what became of it, the person looks into the chat and says
//! so: nothing here types it again. Where they say that it did not arrive, the
//! core first gives it up for good, as one still on its way could go in beside
//! the next.
//!
//! **What is over stays over.** The core does not remember every end, so the
//! first it tells of is kept here until the store has it too. That a send
//! arrived is held above any other end that the store does not have yet.
//!
//! **One thread settles a send**, the one that follows it. The person's word is
//! noted for it and wakes it.

use super::pages::{shown, Listed, Pages, Place, Said};
use super::store::{Answer, Asker, Problem};
use serde_json::{json, Value};
use std::sync::{Arc, PoisonError};
use std::time::Duration;
use tonarius_window::question_pages::Changed;
use tonarius_window::submission::{self, Ask, PageAnswer, State};

/// How often a send is asked after: while it may move by itself, and once only
/// the chat or the person settles it, or nobody answers.
const SOON: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 1000 });
const LATER: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5000 });
/// How many looks one that cannot be told gets before the person is asked: the
/// chat's conversation has the message a moment after its CLI took it.
const LOOKS: u32 = 10;

/// A send that is not over.
pub(super) struct Sending {
    asker: Asker,
    revision: u64,
    /// How many items it answers, where that is known.
    count: usize,
    /// What the core knows it by.
    submission: String,
    /// The core's last word; None before the first.
    state: Option<State>,
    /// The core did not answer the last time.
    silent: bool,
    /// Nor will it: its environment was removed.
    gone: bool,
    /// The looks since it could not be told.
    looks: u32,
    /// How it ended, until the store has that.
    ended: Option<Said>,
    /// The core types it no more, whatever comes: with nothing typed, only then
    /// is there room for another send.
    void: bool,
    /// The store did not take that the last time.
    unkept: bool,
    /// The person was told of it with no page open.
    noticed: bool,
    /// To be asked after at once.
    woken: bool,
}

/// The person's word on a send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Word {
    TakeBack,
    /// They looked into the chat: it is there, or it is not.
    Arrived,
    NotArrived,
}

fn words(state: Option<State>) -> &'static str {
    match state {
        None => "Your answers are on their way.",
        Some(State::Waiting { why }) => submission::waits(why),
        Some(State::Standing) => submission::STANDING,
        Some(State::Unsure | State::Unknown) => submission::UNSURE,
        Some(_) => "Your answers are being typed in.",
    }
}

impl Sending {
    fn new(asker: &Asker, revision: u64, count: usize, submission: String) -> Sending {
        Sending {
            asker: asker.clone(),
            revision,
            count,
            submission,
            state: None,
            silent: false,
            gone: false,
            looks: 0,
            ended: None,
            void: false,
            unkept: false,
            noticed: false,
            woken: false,
        }
    }

    /// Whether the person's word settles it.
    pub(super) fn rests(&self) -> bool {
        self.ended.is_none()
            && (self.gone
                || match self.state {
                    Some(State::Standing | State::Unknown) => true,
                    Some(State::Unsure) => self.looks >= LOOKS,
                    _ => false,
                })
    }

    /// As the page is told of it.
    pub(super) fn told(&self) -> Value {
        let may = match self.state {
            _ if self.ended.is_some() => Value::Null,
            _ if self.gone => "settle".into(),
            _ if self.silent => Value::Null,
            Some(State::Waiting { .. }) => "takeBack".into(),
            _ if self.rests() => "settle".into(),
            _ => Value::Null,
        };
        let words = match &self.ended {
            Some(Said::Not(_)) if !self.void => {
                "Tonarius is still giving up this send, so that it cannot go in later. You can send again after that."
            }
            Some(Said::Sent) if self.unkept => "Your answers are in the chat. Tonarius cannot write that down now, and tries again.",
            Some(_) if self.unkept => "Your answers did not go in. Tonarius cannot write that down now, and tries again.",
            Some(Said::Sent) => "Your answers are in the chat.",
            Some(_) => "Your answers did not go in.",
            None if self.gone => "The chat's Docker environment was removed. Tonarius cannot tell whether your answers arrived before.",
            None if self.silent => "The chat's Tonarius does not answer now. Your answers are saved, and are asked after again.",
            None if self.state == Some(State::Unsure) && !self.rests() => "Tonarius is checking whether your answers arrived\u{2026}",
            None => words(self.state),
        };
        let ended = self.ended.as_ref().map(|said| if *said == Said::Sent { "sent" } else { "not" });
        json!({ "send": self.submission, "words": words, "rests": self.rests(), "may": may, "ended": ended })
    }
}

impl Pages {
    /// Sends this revision of the answers. An error is why nothing was sent, in
    /// words for the person. Under `writing`.
    pub(super) fn set_off(self: &Arc<Self>, page: &str, revision: u64, asker: &Asker, place: &Place) -> Result<(), String> {
        match place.listed {
            Listed::Yes => {}
            Listed::No => return Err("This chat is not in the list any more.".into()),
            Listed::Unread => return Err("Tonarius cannot read its list of chats now. Try again in a moment.".into()),
        }
        if !place.up {
            return Err(format!("{} is offline. Try again when the chat is back.", shown(&place.name)));
        }
        if self.now().sends.contains_key(page) {
            return Err("Answers of yours are on their way already.".into());
        }
        let cannot = |why: Problem| format!("Nothing was sent: {why}.");
        let opened = self.store.open(page).map_err(cannot)?;
        let before = opened.sent.as_ref().map(|(revision, _)| *revision);
        if before == Some(revision) {
            return Err("These answers were sent already.".into());
        }
        if opened.answers.is_empty() && before.is_none() {
            return Err("Nothing is answered yet.".into());
        }
        let text = message(page, revision, before, &opened.answers, opened.page.items().map(|item| item.id.as_str()));
        if text.len() > submission::TEXT_MAX {
            return Err("This is too long for one message. Shorten it to send it.".into());
        }
        let submission = self.store.mark_sending(page, revision).map_err(cannot)?;
        let sending = Sending::new(asker, revision, opened.answers.len(), submission);
        self.follow(page, sending, Some(text)).map_err(|()| {
            let _ = self.store.give_up_sending(page, revision);
            "Nothing was sent: Tonarius is short of memory.".into()
        })
    }

    /// Takes up what an ended run left on its way.
    pub(super) fn resume(self: &Arc<Self>) {
        let _writing = self.writing();
        for row in self.store.list(None).unwrap_or_default().into_iter().filter(|row| row.sending) {
            self.take_up(&row.id);
        }
    }

    /// Follows the send that the drive tells of, where nothing here does yet. Not
    /// if the page cannot be read now, or there is no thread for it: the next
    /// who needs to know tries again. Under `writing`.
    pub(super) fn take_up(self: &Arc<Self>, page: &str) {
        if self.now().sends.contains_key(page) {
            return;
        }
        let Ok(opened) = self.store.open(page) else { return };
        let (Some((revision, answers)), Some(submission)) = (opened.sending, opened.submission) else { return };
        let sending = Sending::new(&opened.asker, revision, answers.map_or(0, |answers| answers.len()), submission);
        let _ = self.follow(page, sending, None);
    }

    fn follow(self: &Arc<Self>, page: &str, sending: Sending, text: Option<String>) -> Result<(), ()> {
        let name = sending.submission.clone();
        self.now().sends.insert(page.to_owned(), sending);
        self.world.changed(Changed::Page);
        let (pages, id) = (self.clone(), page.to_owned());
        let run = move || pages.see_through(&id, &name, text);
        let spawned = std::thread::Builder::new().name("tonarius-question-send".into()).spawn(run);
        spawned.map(drop).map_err(|_| {
            self.now().sends.remove(page);
        })
    }

    /// Hands the message over, if it is still to go, and asks after it until it
    /// is over.
    fn see_through(&self, page: &str, name: &str, mut text: Option<String>) {
        loop {
            let of = |it: &Sending| (it.asker.clone(), it.ended.is_some());
            let Some((asker, ended)) = self.now().sends.get(page).filter(|it| it.submission == name).map(of) else { return };
            let next = if ended {
                self.end(page, name)
            } else {
                let (chat, submission) = (asker.chat.clone(), name.to_owned());
                // Once alone, whether an answer comes to it or not.
                let ask = match text.take() {
                    Some(text) => Ask::Send { chat, submission, conversation: asker.conversation.clone(), text },
                    None => Ask::Look { chat, submission },
                };
                let word = self.world.ask(&asker, ask);
                let gone = word.is_none() && self.world.place(&asker).gone;
                self.heard(page, name, word, gone)
            };
            let Some(next) = next else { return };
            let now = self.now();
            let asleep = |now: &mut super::pages::Now| now.sends.get(page).is_some_and(|it| it.submission == name && !it.woken);
            let mut now = self.changed.wait_timeout_while(now, next, asleep).unwrap_or_else(PoisonError::into_inner).0;
            if let Some(sending) = now.sends.get_mut(page) {
                sending.woken = false;
            }
        }
    }

    /// Takes the core's word on a send; when to ask again, or None once it is
    /// over.
    pub(super) fn heard(&self, page: &str, name: &str, word: Option<State>, gone: bool) -> Option<Duration> {
        {
            let mut now = self.now();
            let sending = now.sends.get_mut(page).filter(|it| it.submission == name)?;
            let rested = sending.rests();
            (sending.silent, sending.gone) = (word.is_none(), gone);
            // What it was before is what is known.
            sending.state = word.or(sending.state);
            sending.ended = match (word, sending.ended.take()) {
                (Some(State::Sent), _) => Some(Said::Sent),
                (_, Some(ended)) => Some(ended),
                (Some(State::TakenBack), None) => Some(Said::TakenBack),
                (Some(State::Refused { why }), None) => Some(Said::Not(submission::refused(why).into())),
                _ => None,
            };
            sending.looks = if word == Some(State::Unsure) { sending.looks + 1 } else { 0 };
            if sending.ended.is_none() {
                let rests = word.is_some() && sending.rests();
                let tell = rests && !std::mem::replace(&mut sending.noticed, rests);
                let (state, asker) = (sending.state, sending.asker.clone());
                let moved = sending.rests() != rested;
                let read = now.is_read(page);
                drop(now);
                self.changed.notify_all();
                if moved {
                    self.world.changed(Changed::Page);
                }
                if tell && !read {
                    self.world.tell(&asker, words(state));
                }
                let moves = word.is_some_and(State::under_way) || (word == Some(State::Unsure) && !rests);
                return Some(if moves { SOON } else { LATER });
            }
        }
        self.end(page, name)
    }

    /// Sees to it that a send which ended with nothing typed cannot be typed
    /// any more, then writes its end down. When to go on with either, or None
    /// once it is done.
    fn end(&self, page: &str, name: &str) -> Option<Duration> {
        let of = |it: &Sending| (it.asker.clone(), !it.void && matches!(it.ended, Some(Said::Not(_))));
        let (asker, open) = self.now().sends.get(page).filter(|it| it.submission == name).map(of)?;
        if open {
            let given_up = match self.world.ask(&asker, Ask::TakeBack { chat: asker.chat.clone(), submission: name.to_owned() }) {
                // It had arrived after all.
                Some(State::Sent) => Some(Some(Said::Sent)),
                Some(State::TakenBack | State::Refused { .. } | State::Standing | State::Unsure) => Some(None),
                None if self.world.place(&asker).gone => Some(None),
                // Not on the core's disk yet, or no word of it.
                _ => None,
            };
            let mut now = self.now();
            let sending = now.sends.get_mut(page).filter(|it| it.submission == name)?;
            let Some(arrived) = given_up else {
                drop(now);
                self.changed.notify_all();
                return Some(LATER);
            };
            sending.void = true;
            sending.ended = arrived.or(sending.ended.take());
        }
        self.finish(page, name)
    }

    /// Writes down how the send ended, and then says it: when to try that again,
    /// or None once it is done.
    fn finish(&self, page: &str, name: &str) -> Option<Duration> {
        let _writing = self.writing();
        let (revision, count, asker, said) = {
            let now = self.now();
            let it = now.sends.get(page).filter(|it| it.submission == name)?;
            (it.revision, it.count, it.asker.clone(), it.ended.clone()?)
        };
        let arrived = said == Said::Sent;
        let marked = if arrived { self.store.mark_sent(page, revision) } else { self.store.give_up_sending(page, revision) };
        let mut now = self.now();
        if let Err(Problem::Storage(_)) = marked {
            if let Some(it) = now.sends.get_mut(page).filter(|it| it.submission == name) {
                it.unkept = true;
            }
            drop(now);
            self.changed.notify_all();
            return Some(LATER);
        }
        now.sends.remove(page);
        let read = now.said(page, &said, arrived.then_some((revision, count)));
        drop(now);
        self.changed.notify_all();
        self.world.changed(Changed::Page);
        if let (false, Said::Not(why)) = (read, &said) {
            self.world.tell(&asker, why);
        }
        None
    }

    /// The person's word on the send `name` of `page`, which is the one they
    /// were shown. One that came too late, or is of another, changes nothing.
    pub(super) fn word(&self, page: &str, name: &str, word: Word) {
        if word == Word::TakeBack {
            let of = |it: &Sending| it.asker.clone();
            let Some(asker) = self.now().sends.get(page).filter(|it| it.submission == name).map(of) else { return };
            let _ = self.world.ask(&asker, Ask::TakeBack { chat: asker.chat.clone(), submission: name.to_owned() });
        }
        let mut now = self.now();
        let Some(it) = now.sends.get_mut(page).filter(|it| it.submission == name) else { return };
        match word {
            // What came of it the next look says, which is at once.
            Word::TakeBack => {}
            _ if !it.rests() => return,
            Word::Arrived => it.ended = Some(Said::Sent),
            Word::NotArrived => {
                it.ended = Some(Said::Not("These answers did not arrive. Send them again when you are ready.".into()));
            }
        }
        it.woken = true;
        drop(now);
        self.changed.notify_all();
    }
}

fn message<'a>(page: &str, revision: u64, before: Option<u64>, answers: &[Answer], items: impl Iterator<Item = &'a str>) -> String {
    let given: Vec<_> = answers.iter().map(|it| PageAnswer { item: &it.item, option: it.option.as_deref(), words: &it.words }).collect();
    let open: Vec<_> = items.filter(|item| !answers.iter().any(|it| it.item == *item)).collect();
    submission::page_answers(page, revision, before, &given, &open)
}
