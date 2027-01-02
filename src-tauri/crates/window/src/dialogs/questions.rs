//! The sheet a chat's question mark opens: the questions of its last report as
//! they were written, a field under each, and Send, which puts the answers into
//! that chat as one message of the person's (submission.rs).
//!
//! What is written belongs to its report. The host keeps it as it is typed
//! (`KEEP_QUESTION_ANSWERS`) and lets go of it once the message has arrived, so
//! nothing is lost to a closed sheet, a newer report, a restart or a send that
//! failed. Answers to an earlier report stay in reach here, beside the last
//! one's.
//!
//! Which chat and which account a message goes to stands over what scrolls, and
//! the message itself can be read before it goes: it is the very text the core
//! gets. A send is asked after until it has ended, by a closed sheet too, which
//! then tells the person in a notification where it did not arrive. So it does
//! after a restart, for every send the window before left (`go_on`).

use super::{Dialog, DialogLayer, Layer};
use crate::cmd as host_cmd;
use crate::dto::{LinkState, ReportQuestionKind, ReportQuestionSource, ReportQuestions};
use crate::host::Attachment;
use crate::identity::Target;
use crate::kit::{self as ui, OnClick, Tipped, Tone};
use crate::models::Models;
use crate::panels::{ask, cmd};
use crate::scale::u;
use crate::selector::Selector;
use crate::submission::{self, Answer, Ask, Keep, KeptAnswers, KeptRead, Questions, Refusal, State, Waits};
use crate::theme::Palette;
use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div,
};
use gpui_component::input::{InputEvent, TextareaState};
use serde_json::json;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// How often a send is asked after: while it may move by itself, and once it
/// has come to rest in a way that the chat itself may still settle.
const LOOK: Duration = Duration::from_secs(1);
const LOOK_AGAIN: Duration = Duration::from_secs(5);
/// How many looks one that cannot be told gets before the person is asked: the
/// chat's conversation has the message a moment after its CLI took it.
const LOOKS: u32 = 10;
/// How often a report that was busy is asked for again by itself.
const TRIES: usize = 4;

/// The menu item that opens it, in the list and the pane.
pub(crate) const ANSWER: &str = "Answer questions…";
/// What a press on a chat's question mark does, for its tip.
pub(crate) const ANSWER_BY_CLICK: &str = "Click to answer";
pub(crate) const ANSWER_TIP: &str = "Those of its last report, in one message";

/// How far the chat's last report has been read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Report {
    /// The chat has no question mark.
    None,
    Asking,
    Busy,
    Unavailable,
    /// The core gave no answer.
    Failed,
    Here,
}

/// What is known of the send a page's answers went with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sending {
    /// Asked, and no word yet.
    Asked,
    /// The core does not answer now.
    NoWord,
    /// It may have been typed, and its chat's conversation does not have it yet.
    Looking,
    Told(State),
}

/// The questions of one report and what is written under them.
struct Page {
    source: ReportQuestionSource,
    questions: Questions,
    fields: Vec<Entity<TextareaState>>,
    _typed: Vec<Subscription>,
    at: i64,
    submission: Option<String>,
    sending: Option<Sending>,
    /// The looks since it could not be told.
    looks: u32,
    /// The person was told this of the send before and wants a new one. The core is
    /// asked to give up that send, and only its answer starts another (`given_up`).
    again: Option<State>,
    /// Longer than the host keeps.
    unkept: bool,
    /// Of the chat's last report.
    last: bool,
}

impl Page {
    fn answers(&self, cx: &App) -> Vec<String> {
        self.fields.iter().map(|f| f.read(cx).value().to_string()).collect()
    }

    /// The message they make, as the core is given it.
    fn message(&self, cx: &App) -> Option<String> {
        let answers = self.answers(cx);
        if self.questions.kind != ReportQuestionKind::List {
            return submission::reply(answers.first()?);
        }
        let list: Vec<_> =
            self.questions.items.iter().zip(&answers).map(|(item, text)| Answer { marker: item.marker.as_deref(), text }).collect();
        submission::answers(&list)
    }

    /// The fields are as they were sent until the send has ended.
    fn open(&self) -> bool {
        self.submission.is_none()
    }

    fn answered(&self, cx: &App) -> usize {
        self.fields.iter().filter(|f| !f.read(cx).value().trim().is_empty()).count()
    }
}

/// Where a message goes, as last known: the chat may be gone by then.
#[derive(Clone, Default)]
struct To {
    name: String,
    account: String,
    listed: bool,
}

pub(crate) struct View {
    models: Models,
    scope: Attachment,
    layer: WeakEntity<DialogLayer>,
    chat: String,
    to: To,
    /// The badge the last report was asked for by.
    key: Option<String>,
    report: Report,
    /// The last report's first, then those of earlier ones, the latest before.
    pages: Vec<Page>,
    at: usize,
    /// What was kept could not be read, or not all of it.
    unread: bool,
    /// Nothing can be kept (`KeptRead::blocked`).
    blocked: bool,
    /// How the last send ended, where nothing was typed.
    ended: Option<Ended>,
    /// The message is shown in place of the questions.
    reading: bool,
    message: Entity<TextareaState>,
    scroll: ScrollHandle,
    /// What stands over the first card in what scrolls.
    over: Cell<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    TakenBack,
    Refused(Refusal),
}

/// The sheet of `chat`'s questions, in place of a dialog that is up.
pub(crate) fn open(models: Models, chat: &str, window: &mut Window, cx: &mut App) {
    let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return };
    layer.update(cx, |l, cx| {
        let layer = cx.weak_entity();
        let view = cx.new(|cx| View::new(models, layer, chat.to_owned(), window, cx));
        view.update(cx, |v, cx| v.load(window, cx));
        l.show(Dialog::Questions(view), window, cx);
    });
}

/// Goes after what the window before this one sent into the chats of `models`, as
/// its closed sheets would: where the answers did not go in, the person hears it
/// with no sheet opened.
pub(crate) fn go_on(models: &Models, cx: &mut App) {
    let (models, scope) = (models.clone(), Attachment::for_target(&models.host));
    let on_their_way = ask::<KeptRead>(&scope.present(), cmd::QUESTION_ANSWERS, json!({}));
    cx.spawn(async move |cx| {
        let mut kept = on_their_way.await.map(|kept| kept.answers).unwrap_or_default();
        while let Some(chat) = kept.first().map(|one| one.chat.clone()) {
            let its: Vec<_> = kept.extract_if(.., |one| one.chat == chat && one.submission.is_some()).collect();
            kept.retain(|one| one.chat != chat);
            cx.update(|cx| {
                let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return };
                if layer.read(cx).answers_of(scope.target(), &chat).is_some() {
                    return;
                }
                let (own, weak) = (layer.read(cx).window, layer.downgrade());
                let _ = own.update(cx, |_, window, cx| {
                    let view = cx.new(|cx| View::new(models.clone(), weak, chat, window, cx));
                    view.update(cx, |v, cx| v.take(its, window, cx));
                });
            });
        }
    })
    .detach();
}

impl DialogLayer {
    /// The sheet that goes after what is on its way into `chat`.
    fn answers_of(&self, target: &Target, chat: &str) -> Option<gpui::EntityId> {
        let of = self.answers.iter().find(|(on, its, _)| on == target && its == chat)?;
        of.2.upgrade().map(|view| view.entity_id())
    }

    fn goes_after(&mut self, target: &Target, chat: &str, view: WeakEntity<View>) {
        self.answers.retain(|(on, its, view)| view.upgrade().is_some() && !(on == target && its == chat));
        self.answers.push((target.clone(), chat.to_owned(), view));
    }
}

impl View {
    fn new(models: Models, layer: WeakEntity<DialogLayer>, chat: String, window: &mut Window, cx: &mut Context<Self>) -> View {
        for changed in [cx.observe(&models.workspace, |_, _, cx| cx.notify()), cx.observe(&models.core, |_, _, cx| cx.notify())] {
            changed.detach();
        }
        let message = cx.new(|cx| TextareaState::new(window, cx).soft_wrap(true).auto_grow(1, 2000));
        let scope = Attachment::for_target(&models.host);
        View {
            models,
            scope,
            layer,
            chat,
            to: To::default(),
            key: None,
            report: Report::None,
            pages: Vec::new(),
            at: 0,
            unread: false,
            blocked: false,
            ended: None,
            reading: false,
            message,
            scroll: ScrollHandle::new(),
            over: Cell::new(0),
        }
    }

    /// What was kept for the chat, then the questions of its last report.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.key = self.asks(cx);
        self.report = if self.key.is_some() { Report::Asking } else { Report::None };
        let host = self.scope.present();
        let kept = ask::<KeptRead>(&host, cmd::QUESTION_ANSWERS, json!({ "chat": self.chat }));
        let (chat, key) = (self.chat.clone(), self.key.clone());
        cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            let _ = this.update_in(cx, |v, window, cx| {
                let kept = kept.unwrap_or_else(|_| KeptRead { unread: true, ..Default::default() });
                (v.unread, v.blocked) = (kept.unread, kept.blocked);
                v.take(kept.answers, window, cx);
            });
            let Some(key) = key else { return };
            for n in 0..TRIES {
                let said = ask::<ReportQuestions>(&host, host_cmd::REPORT_QUESTIONS, json!({ "id": chat, "key": key })).await;
                let busy = matches!(said, Ok(ReportQuestions::Busy)) && n + 1 < TRIES;
                if !busy {
                    let _ = this.update_in(cx, |v, window, cx| v.read_report(&key, said, window, cx));
                    return;
                }
                cx.background_executor().timer(LOOK).await;
            }
        })
        .detach();
    }

    /// The key of the chat's question mark.
    fn asks(&self, cx: &App) -> Option<String> {
        self.models.workspace.read(cx).live(&self.chat).question.map(|q| q.key)
    }

    fn take(&mut self, kept: Vec<KeptAnswers>, window: &mut Window, cx: &mut Context<Self>) {
        for one in kept {
            // There already, where it is read a second time.
            if self.pages.iter().any(|p| submission::same_report(&p.source, &one.source)) {
                continue;
            }
            let page = self.page(one, window, cx);
            if let Some(submission) = page.submission.clone() {
                self.go_after(submission, None, window, cx);
            }
            self.pages.push(page);
        }
        cx.notify();
    }

    fn page(&mut self, kept: KeptAnswers, window: &mut Window, cx: &mut Context<Self>) -> Page {
        let KeptAnswers { source, questions, mut answers, at, submission, .. } = kept;
        answers.resize(questions.items.len(), String::new());
        let hint = if questions.kind == ReportQuestionKind::List { "Write an answer" } else { "Write a reply" };
        let fields: Vec<_> = answers
            .into_iter()
            .map(|text| cx.new(|cx| TextareaState::new(window, cx).soft_wrap(true).auto_grow(2, 8).placeholder(hint).default_value(text)))
            .collect();
        let _typed = fields.iter().map(|field| cx.subscribe_in(field, window, Self::field_changed)).collect();
        let sending = submission.as_ref().map(|_| Sending::Asked);
        Page { source, questions, fields, _typed, at, submission, sending, looks: 0, again: None, unkept: false, last: false }
    }

    fn read_report(&mut self, key: &str, said: Result<ReportQuestions, String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.key.as_deref() != Some(key) {
            return;
        }
        cx.notify();
        let (source, questions) = match said {
            Err(_) => return self.report = Report::Failed,
            Ok(ReportQuestions::Busy) => return self.report = Report::Busy,
            Ok(ReportQuestions::Unavailable) => return self.report = Report::Unavailable,
            Ok(ReportQuestions::Available { source, truncated, kind, items, before_items, after_items, .. }) => {
                (source, Questions { kind, truncated, items, before: before_items, after: after_items })
            }
        };
        self.report = Report::Here;
        self.pages.iter_mut().for_each(|p| p.last = false);
        self.pages.retain(|p| !p.open() || p.answered(cx) > 0);
        let known = self.pages.iter().position(|p| submission::same_report(&p.source, &source));
        let mut page = match known {
            // Split as it was when it was written under, whatever heading is
            // looked for by now.
            Some(known) => self.pages.remove(known),
            None => {
                let kept = KeptAnswers { chat: self.chat.clone(), source, questions, answers: vec![], at: 0, submission: None };
                self.page(kept, window, cx)
            }
        };
        page.last = true;
        if let Some(first) = page.fields.first().filter(|_| page.open()) {
            first.update(cx, |field, cx| field.focus(window, cx));
        }
        self.pages.insert(0, page);
        self.at = 0;
    }

    fn field_changed(&mut self, field: &Entity<TextareaState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            self.typed(field, cx);
        }
    }

    fn typed(&mut self, field: &Entity<TextareaState>, cx: &mut Context<Self>) {
        let Some(at) = self.pages.iter().position(|p| p.fields.contains(field)) else { return };
        self.ended = None;
        self.keep(at, cx);
        cx.notify();
    }

    /// Hands what page `at` holds to the host, in place of what it had of it.
    fn keep(&mut self, at: usize, cx: &App) {
        let now = crate::panels::now_ms();
        let Some(page) = self.pages.get_mut(at) else { return };
        page.at = now;
        let answers = KeptAnswers {
            chat: self.chat.clone(),
            source: page.source.clone(),
            questions: page.questions.clone(),
            answers: page.answers(cx),
            at: now,
            submission: page.submission.clone(),
        };
        page.unkept = answers.len() > submission::KEPT_MAX;
        if !page.unkept {
            self.tell(Keep::Put { answers });
        }
    }

    fn tell(&self, keep: Keep) {
        if let Err(e) = self.scope.present().send(cmd::KEEP_QUESTION_ANSWERS, json!(keep)) {
            log::warn!("{}: {e}", cmd::KEEP_QUESTION_ANSWERS);
        }
    }

    fn connected(&self, cx: &App) -> bool {
        self.models.host.attachment_current() && self.models.core.read(cx).link().state == LinkState::Up
    }

    /// The page in view: none until it is known whether the last report's is
    /// the first.
    fn shown(&self) -> Option<&Page> {
        self.pages.get(self.at).filter(|_| self.report != Report::Asking)
    }

    fn may_send(&self, page: &Page, cx: &App) -> bool {
        let fits = |text: String| text.len() <= submission::TEXT_MAX;
        self.to.listed && self.connected(cx) && page.open() && page.message(cx).is_some_and(fits)
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown().is_some() {
            self.send_page(self.at, window, cx);
        }
    }

    fn send_page(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pages.get(at).is_some_and(|page| self.may_send(page, cx)) {
            return;
        }
        let Some(submission) = new_id() else { return log::warn!("the system gave no random number to send answers under") };
        let page = &mut self.pages[at];
        let Some(text) = page.message(cx) else { return };
        (page.submission, page.sending, page.looks) = (Some(submission.clone()), Some(Sending::Asked), 0);
        let conversation = page.source.conversation.clone();
        self.ended = None;
        // Kept under the send's name before it goes, for the sheet that opens next.
        self.keep(at, cx);
        let send = Ask::Send { chat: self.chat.clone(), submission: submission.clone(), conversation, text };
        self.go_after(submission, Some(send), window, cx);
        cx.notify();
    }

    /// Asks the core, `first` or what has become of it, until it has ended.
    /// Goes on for a sheet that has been closed.
    fn go_after(&mut self, submission: String, first: Option<Ask>, window: &mut Window, cx: &mut Context<Self>) {
        let (target, chat, me) = (self.scope.target().clone(), self.chat.clone(), cx.weak_entity());
        let _ = self.layer.update(cx, |l, _| l.goes_after(&target, &chat, me));
        let (host, held) = (self.scope.clone(), cx.entity());
        cx.spawn_in(window, async move |this, cx| {
            let look = || Ask::Look { chat: chat.clone(), submission: submission.clone() };
            let mut next = first.unwrap_or_else(look);
            loop {
                let said = ask::<State>(&host.present(), host_cmd::SUBMISSION, json!(next)).await;
                let Ok(Some(wait)) = this.update_in(cx, |v, window, cx| v.heard(&submission, said, window, cx)) else { break };
                cx.background_executor().timer(wait).await;
                next = look();
            }
            drop(held);
        })
        .detach();
    }

    /// What the core says of a send, and when to ask again.
    fn heard(&mut self, submission: &str, said: Result<State, String>, window: &mut Window, cx: &mut Context<Self>) -> Option<Duration> {
        let at = self.pages.iter().position(|p| p.submission.as_deref() == Some(submission))?;
        let (id, up) = (cx.entity_id(), self.follows(cx)?);
        cx.notify();
        let page = &mut self.pages[at];
        // A look may have been under way before the core was asked to give it up.
        if page.again.is_some() && said != Ok(State::Sent) {
            return Some(LOOK);
        }
        let Ok(state) = said else {
            page.sending = Some(Sending::NoWord);
            // A closed sheet goes on as long as the chat is there to look into.
            return (up || self.still_there(cx)).then_some(LOOK_AGAIN);
        };
        if state == State::Unsure && page.looks < LOOKS {
            page.looks += 1;
            page.sending = Some(Sending::Looking);
            return Some(LOOK);
        }
        page.sending = Some(Sending::Told(state));
        match state {
            State::Waiting { .. } | State::GoingIn => Some(if up { LOOK } else { LOOK_AGAIN }),
            State::Sent => {
                let in_view = at == self.at;
                self.let_go(at, submission.to_owned());
                if up && in_view {
                    let _ = self.layer.update(cx, |l, cx| l.close_done(id, window, cx));
                }
                None
            }
            State::TakenBack => self.over(at, up, Ended::TakenBack, cx),
            State::Refused { why } => {
                self.over(at, up, Ended::Refused(why), cx);
                self.notify_closed(up, refused(why), cx)
            }
            // The chat itself may show what became of it yet.
            State::Standing | State::Unsure | State::Unknown if up => Some(LOOK_AGAIN),
            State::Standing => self.notify_closed(up, STANDING, cx),
            State::Unsure | State::Unknown => self.notify_closed(up, UNSURE, cx),
        }
    }

    /// Whether this sheet is up. None where it is closed and another sheet of
    /// this chat goes after its sends by now.
    fn follows(&self, cx: &Context<Self>) -> Option<bool> {
        let Some(layer) = self.layer.upgrade() else { return Some(false) };
        let (layer, id) = (layer.read(cx), cx.entity_id());
        let up = layer.keeps(id);
        (up || layer.answers_of(self.scope.target(), &self.chat) == Some(id)).then_some(up)
    }

    /// The core's answer to giving up `submission` for a new send of its page.
    fn given_up(&mut self, submission: &str, said: Result<State, String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.pages.iter().position(|p| p.submission.as_deref() == Some(submission)) else { return };
        if self.follows(cx).is_none() {
            return;
        }
        let page = &mut self.pages[at];
        // None of these is typed any more, whatever comes. But one that the core
        // did not know at the press was typed since, and the person looked before.
        let unseen = page.again.take() == Some(State::Unknown);
        let over = match said {
            Ok(State::TakenBack | State::Refused { .. }) => true,
            Ok(State::Standing | State::Unsure) => !unseen,
            _ => false,
        };
        if over {
            (page.submission, page.sending) = (None, None);
            self.keep(at, cx);
            self.send_page(at, window, cx);
            return cx.notify();
        }
        // It may be on its way in after all, and is looked for from the start.
        page.looks = 0;
        self.heard(submission, said, window, cx);
    }

    fn still_there(&self, cx: &App) -> bool {
        crate::target_models(self.scope.target(), cx).is_some_and(|m| m.workspace.read(cx).state.find(&self.chat).is_some())
    }

    /// The send of page `at` has ended with nothing typed: its answers are to be
    /// changed and sent again.
    fn over(&mut self, at: usize, up: bool, how: Ended, cx: &mut Context<Self>) -> Option<Duration> {
        let page = &mut self.pages[at];
        let submission = page.submission.take();
        (page.sending, page.again) = (None, None);
        if at == self.at {
            self.ended = Some(how);
        }
        if up {
            self.keep(at, cx);
        } else if let Some(submission) = submission {
            // Not what this closed sheet has of them: more may be written by now.
            self.tell(Keep::Ended { chat: self.chat.clone(), submission });
        }
        None
    }

    fn notify_closed(&self, up: bool, why: &str, cx: &mut Context<Self>) -> Option<Duration> {
        if !up {
            let (chat, why) = (self.chat.clone(), why.to_owned());
            self.models.workspace.update(cx, |w, cx| w.tell_unsent(&chat, &why, cx));
        }
        None
    }

    /// The answers of page `at` have arrived.
    fn let_go(&mut self, at: usize, submission: String) {
        self.pages.remove(at);
        // The page in view stays the one in view.
        self.at = self.at.saturating_sub(usize::from(at < self.at)).min(self.pages.len().saturating_sub(1));
        self.tell(Keep::Sent { chat: self.chat.clone(), submission });
    }

    fn take_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.give_up(false, window, cx);
    }

    /// Has the core give up the send of the page in view: it is not typed from
    /// then on, one still on its way there included. `again`: for a new send.
    fn give_up(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(submission) = self.pages.get(self.at).and_then(|p| p.submission.clone()) else { return };
        let asked = Ask::TakeBack { chat: self.chat.clone(), submission: submission.clone() };
        let (said, held) = (ask::<State>(&self.scope.present(), host_cmd::SUBMISSION, json!(asked)), cx.entity());
        cx.spawn_in(window, async move |this, cx| {
            let said = said.await;
            let _ = this.update_in(cx, |v, window, cx| {
                if again {
                    v.given_up(&submission, said, window, cx);
                } else {
                    v.heard(&submission, said, window, cx);
                }
            });
            drop(held);
        })
        .detach();
    }

    /// The person has looked into the chat: it arrived.
    fn arrived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(submission) = self.pages.get(self.at).and_then(|p| p.submission.clone()) {
            self.let_go(self.at, submission);
            self.close(window, cx);
        }
    }

    /// The person has looked into the chat: it did not arrive. The new send goes
    /// once the core has given up this one, or both could go in.
    fn send_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.to.listed
            && self.connected(cx)
            && let Some(page) = self.pages.get_mut(self.at)
            && let Some(Sending::Told(told)) = page.sending
        {
            (page.sending, page.again) = (Some(Sending::Asked), Some(told));
            self.give_up(true, window, cx);
            cx.notify();
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.layer.update(cx, |l, cx| l.close(window, cx));
    }

    fn turn_to(&mut self, at: usize, cx: &mut Context<Self>) {
        (self.at, self.reading, self.ended) = (at, false, None);
        self.scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        cx.notify();
    }

    /// The message as it would go, or back to the questions.
    fn read_message(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reading = !self.reading;
        self.scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        if let Some(text) = self.pages.get(self.at).and_then(|p| p.message(cx)).filter(|_| self.reading) {
            self.message.update(cx, |field, cx| field.set_value(text, window, cx));
        }
        cx.notify();
    }

    /// Tab brought the keyboard to a field, whose card comes into view.
    pub(super) fn reveal(&self, window: &Window, cx: &App) {
        use gpui::Focusable;
        let fields = self.pages.get(self.at).filter(|_| !self.reading).map(|p| &p.fields);
        if let Some(at) = fields.and_then(|f| f.iter().position(|f| f.read(cx).focus_handle(cx).is_focused(window))) {
            self.scroll.scroll_to_item(self.over.get() + at);
        }
    }

    fn act(&self, cx: &Context<Self>, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> OnClick {
        let this = cx.weak_entity();
        Rc::new(move |window, cx| {
            let _ = this.update(cx, |v, cx| f(v, window, cx));
        })
    }

    #[cfg(test)]
    pub(super) fn written_now(&self, cx: &App) -> Vec<String> {
        self.pages[self.at].answers(cx)
    }

    #[cfg(test)]
    pub(super) fn message_shown(&self, cx: &App) -> String {
        self.message.read(cx).value().to_string()
    }

    #[cfg(test)]
    pub(super) fn goes_to(&self) -> String {
        format!("{} · {}", self.to.name, self.to.account)
    }

    /// The driver's lines and the scenes': each does what its click does.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn drive(&mut self, what: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "answer" => {
                let (n, text) = arg.split_once(' ').unwrap_or((arg, ""));
                let field = n.parse::<usize>().ok().and_then(|n| self.pages.get(self.at)?.fields.get(n.wrapping_sub(1)).cloned());
                if let Some(field) = field {
                    field.update(cx, |f, cx| f.set_value(text.replace("\\n", "\n"), window, cx));
                    self.typed(&field, cx);
                }
            }
            "send" => self.send(window, cx),
            "message" => self.read_message(window, cx),
            "take-back" => self.take_back(window, cx),
            "earlier" if self.at + 1 < self.pages.len() => self.turn_to(self.at + 1, cx),
            "end" => {
                self.scroll.scroll_to_bottom();
                cx.notify();
            }
            _ => log::warn!("drive: questions {what}: not understood"),
        }
    }
}

/// 32 hex digits, for one press of Send.
fn new_id() -> Option<String> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).ok()?;
    Some(random.iter().map(|b| format!("{b:02x}")).collect())
}

const STANDING: &str = "Your answers stand in the chat's prompt, not sent yet. Press Enter there, or delete them there. Otherwise the next \
                        message Tonarius puts into the chat sends them along.";
const UNSURE: &str = "Tonarius cannot tell whether your answers arrived. Look into the chat before you send them again.";

fn waits(why: Waits) -> &'static str {
    match why {
        Waits::Turn => "Your answers go in next.",
        Waits::Working => "The chat is at work. Your answers go in once its turn is over.",
        Waits::Dialog => "The chat's CLI shows a dialog. Your answers go in once you have dealt with it.",
        Waits::Draft => "There is unsent text in the chat's prompt. Your answers go in once it is sent or deleted.",
        Waits::Typing => "You typed in the chat just now. Your answers go in a moment after that.",
        Waits::Starting => "The chat is starting. Your answers go in once its prompt is there.",
        Waits::Away => "The chat is not running. Your answers go in if it is back within a minute, else they stay here unsent.",
        Waits::OutOfView => "The chat's prompt is not in view. Close what covers it, and your answers go in.",
        Waits::Conversation => "Tonarius cannot tell yet which conversation the chat is in. Your answers wait until it can.",
        Waits::Stopping => "Tonarius is stopping, or cannot read its settings. Your answers wait until that is over.",
        Waits::Unsaved => "Tonarius cannot save its files now, and types nothing it could not remember. Your answers wait.",
    }
}

fn refused(why: Refusal) -> &'static str {
    match why {
        Refusal::NotRunning => "Nothing was sent: the chat is not running. Open it and send again.",
        Refusal::OtherConversation => "Nothing was sent: the chat is in another conversation now than the one that asked.",
        Refusal::NoFile => "Nothing was sent: a message this long goes in as a file, which Tonarius could not write.",
        Refusal::Unsaved => "Nothing was sent: Tonarius could not save the message first.",
        Refusal::Full => "Nothing was sent: too many answers wait for this chat already.",
        Refusal::NotPlain => "Nothing was sent: the message has something in it that Tonarius does not type into a chat.",
        Refusal::Changed => "Nothing was sent: the answers changed on their way. Send again.",
        Refusal::Late => "Nothing was sent: Tonarius could not read its saved messages in time. Send again.",
    }
}

/// A report's own words, as they stand: no character in them draws nothing or
/// turns the text round it.
fn written(text: &str) -> SharedString {
    let turns = |c: char| matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let text = text.replace('\t', "    ");
    text.trim().chars().filter(|c| *c == '\n' || !c.is_control() && !turns(*c)).collect::<String>().into()
}

fn when(at: i64) -> Option<String> {
    crate::panels::wall(crate::panels::instant(at)?, crate::panels::zone_at, ["today at %H:%M", "on %-d %B at %H:%M"])
}

impl View {
    /// The chat as the list has it now; as it was last, where it has it no more.
    fn look_up(&mut self, cx: &App) {
        let target = self.scope.target().clone();
        let chat = self.models.workspace.read(cx).state.find(&self.chat);
        self.to.listed = chat.is_some();
        if let Some(chat) = chat {
            let cli = crate::workspace::provider_label(chat.provider);
            let account = if chat.account.is_empty() { cli.to_owned() } else { format!("{cli} · {}", ui::text::visible(&chat.account)) };
            self.to.name = ui::text::visible(&chat.name);
            self.to.account = crate::target_text(&target, account, cx);
        }
    }

    fn heading(&self, p: &Palette, tips: bool, cx: &App) -> Div {
        let whole = format!("{} · {}", self.to.name, self.to.account);
        let count = self.shown().filter(|p| p.questions.kind == ReportQuestionKind::List);
        let count = count.map(|page| format!("{} of {} answered", page.answered(cx), page.fields.len()));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(6.))
            .px(u(12.))
            .pt(u(8.))
            .pb(u(4.))
            .child(
                div()
                    .id("questions-to")
                    .selector(|| "questions-to".into())
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(u(6.))
                    .tip(tips, p, vec![whole.into()])
                    .child(div().flex_none().text_color(p.text_dim).child("To"))
                    .child(div().min_w_0().truncate().text_size(u(16.)).font_weight(FontWeight::BOLD).child(self.to.name.clone()))
                    .child(div().flex_none().max_w(gpui::relative(0.6)).truncate().text_color(p.text_dim).child(self.to.account.clone())),
            )
            .children(count.map(|count| div().flex_none().text_color(p.text_dim).child(count)))
    }

    /// What the chat or the sheet has beside the page shown.
    fn notices(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let mut all = Vec::new();
        let mut say = |tone, id: &'static str, text: &str| {
            all.push(ui::alert(p, tone, text.to_owned()).flex_none().selector(move || id.into()).into_any_element());
        };
        if self.blocked {
            say(
                Tone::Trouble,
                "questions-blocked",
                "Tonarius cannot keep your answers: a folder is where their file goes. Until it is gone, they are lost when Tonarius closes.",
            );
        } else if self.unread {
            say(
                Tone::Attention,
                "questions-unread",
                "Tonarius could not read all the answers it kept from before. It keeps the file they are in.",
            );
        }
        if self.shown().is_some_and(|page| page.unkept) {
            let text = "This is too long for Tonarius to keep: what you wrote last is lost when you close the sheet.";
            say(Tone::Trouble, "questions-unkept", text);
        }
        match self.report {
            Report::Busy => {
                say(Tone::Attention, "questions-busy", "The chat's report is being read elsewhere just now. Try again in a moment.")
            }
            Report::Failed => say(Tone::Trouble, "questions-failed", "Tonarius's core did not answer, so the last report is not here."),
            Report::Unavailable => say(
                Tone::Attention,
                "questions-unavailable",
                "Tonarius cannot find the report behind this question mark. Read it in the chat, and answer there.",
            ),
            _ => {}
        }
        let page = self.shown();
        if let Some(page) = page.filter(|page| page.questions.kind != ReportQuestionKind::List) {
            let text = if page.questions.truncated {
                "Only the end of this long report is here, and it could not be split into questions. Read the rest in the chat."
            } else {
                "This report could not be split into questions. Read it and write one reply below."
            };
            say(Tone::Working, "questions-whole", text);
        }
        if let Some(line) = page.and_then(|page| self.pager(p, page, cx)) {
            all.push(line);
        }
        all
    }

    /// Which report the page is of where it is not the last, and the way to the
    /// others.
    fn pager(&self, p: &Palette, page: &Page, cx: &Context<Self>) -> Option<AnyElement> {
        let asked = self.asks(cx);
        let newer = page.last && page.open() && asked.is_some() && asked != self.key;
        let answered = page.last && page.open() && asked.is_none();
        let says = match when(page.at).filter(|_| !page.last) {
            _ if newer => "The chat has a newer report by now.".into(),
            _ if answered => "The question mark is out by now: the chat had a message since, or it was cleared.".into(),
            Some(when) => format!("An earlier report. You last wrote here {when}."),
            None if !page.last => "An earlier report.".into(),
            None => String::new(),
        };
        let at = self.at;
        let to = |id: &'static str, label: String, act: OnClick| ui::link(id, p, label, true, act).focusable().tab_stop(true);
        let links = [
            newer.then(|| {
                let again = self.act(cx, |v, window, cx| {
                    v.pages.iter_mut().for_each(|p| p.last = false);
                    v.load(window, cx);
                });
                to("questions-newer", "Show its questions".into(), again)
            }),
            (at > 0).then(|| to("questions-later", "Later report".into(), self.act(cx, move |v, _, cx| v.turn_to(at - 1, cx)))),
            (at + 1 < self.pages.len()).then(|| {
                let label = format!("Unsent answers to earlier reports ({})", self.pages.len() - at - 1);
                to("questions-earlier", label, self.act(cx, move |v, _, cx| v.turn_to(at + 1, cx)))
            }),
        ];
        if says.is_empty() && links.iter().all(Option::is_none) {
            return None;
        }
        let words = (!says.is_empty()).then(|| div().min_w_0().text_color(p.text_dim).child(says));
        Some(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(u(10.))
                .children(words)
                .children(links.into_iter().flatten())
                .into_any_element(),
        )
    }

    fn cards(&self, p: &Palette, page: &Page) -> Vec<AnyElement> {
        let list = page.questions.kind == ReportQuestionKind::List;
        // The question stands out from its options and what is said about it.
        let words = |text: SharedString| {
            let (first, rest) = text.split_once('\n').map_or((text.as_ref(), None), |(first, rest)| (first, Some(rest)));
            let bold = if list { FontWeight::BOLD } else { FontWeight::NORMAL };
            let line = |text: &str| div().min_w_0().whitespace_normal().child(text.to_owned());
            div().flex().flex_col().min_w_0().child(line(first).font_weight(bold)).children(rest.map(line))
        };
        let cards = page.questions.items.iter().zip(&page.fields).enumerate();
        cards
            .map(|(i, (item, field))| {
                let label = div().text_color(p.text_dim).child(if list { "Answer" } else { "Reply" });
                let answer = ui::area(p, field, page.open()).selector(move || format!("questions-answer-{i}"));
                ui::card(p).gap(u(6.)).child(words(written(&item.text))).child(label).child(answer).into_any_element()
            })
            .collect()
    }

    fn body(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let area = div().flex().flex_col().flex_1().min_h_0().gap(u(8.)).px(u(12.)).py(u(6.));
        let Some(page) = self.shown() else {
            let area = area.children(self.notices(p, cx));
            return match self.report {
                Report::Asking | Report::Here => area.child(div().text_color(p.text_dim).child("Reading the report…")),
                Report::None => area
                    .child(div().font_weight(FontWeight::BOLD).child("No open questions"))
                    .child(ui::note(p, "The last report has no questions waiting for an answer.")),
                _ => area,
            };
        };
        if self.reading {
            let message = ui::area(p, &self.message, false).flex_none().selector(|| "questions-message".into());
            return area.child(ui::note(p, "This is the whole message, as it goes into the chat.").flex_none()).child(message);
        }
        let around = |text: &str| {
            let text = written(text);
            (!text.is_empty())
                .then(|| div().flex_none().min_w_0().whitespace_normal().text_color(p.text_dim).child(text).into_any_element())
        };
        let mut over = self.notices(p, cx);
        over.extend(around(&page.questions.before));
        self.over.set(over.len());
        area.children(over).children(self.cards(p, page)).children(around(&page.questions.after))
    }

    /// How the page's send stands, in the words of whoever has to act on it.
    fn stands(&self, page: &Page, cx: &App) -> Option<(Tone, &'static str)> {
        if let Some(sending) = page.sending {
            return Some(match sending {
                Sending::Asked => (Tone::Working, "On their way to the chat…"),
                Sending::NoWord => {
                    (Tone::Attention, "Tonarius's core does not answer now. Your answers are still here, and it is asked again.")
                }
                Sending::Looking => (Tone::Working, "Tonarius is checking whether your answers arrived…"),
                Sending::Told(State::Waiting { why }) => (Tone::Working, waits(why)),
                Sending::Told(State::Standing) => (Tone::Attention, STANDING),
                Sending::Told(State::Unsure | State::Unknown) => (Tone::Attention, UNSURE),
                Sending::Told(_) => (Tone::Working, "Your answers are being typed in."),
            });
        }
        if !self.to.listed {
            return Some((Tone::Trouble, "This chat is not in the list any more. Your answers are still here to copy."));
        }
        if !self.connected(cx) {
            return Some((Tone::Trouble, "The chat is offline. Your answers are still here."));
        }
        match self.ended {
            Some(Ended::TakenBack) => return Some((Tone::Done, "Taken back. Nothing was sent.")),
            Some(Ended::Refused(why)) => return Some((Tone::Trouble, refused(why))),
            None => {}
        }
        let long = page.message(cx).is_some_and(|text| text.len() > submission::TEXT_MAX);
        long.then_some((Tone::Trouble, "This is too long for one message. Shorten it to send it."))
    }

    fn foot(&self, p: &Palette, close: OnClick, cx: &Context<Self>) -> Div {
        let page = self.shown();
        let stands = page.and_then(|page| self.stands(page, cx));
        let stop = |button: ui::Button, act: OnClick| button.on_click_rc(act).render(p).focusable().tab_stop(true).into_any_element();
        let plain = |id: &'static str, label: &'static str, act: OnClick| stop(ui::Button::new(id, label), act);
        let gel = |id: &'static str, label: &'static str, act: OnClick| stop(ui::Button::new(id, label).gel(), act);
        let mut buttons = Vec::new();
        if matches!(self.report, Report::Busy | Report::Failed) {
            buttons.push(plain("questions-again", "Try again", self.act(cx, |v, window, cx| v.load(window, cx))));
        }
        match page.map(|page| page.sending) {
            None => buttons.push(gel("questions-close-it", "Close", close)),
            Some(None) => {
                buttons.push(plain("questions-cancel", "Cancel", close));
                let may = page.is_some_and(|page| self.may_send(page, cx));
                let send = ui::Button::new("questions-send", "Send").gel().enabled(may);
                buttons.push(
                    send.on_click_rc(self.act(cx, |v, window, cx| v.send(window, cx)))
                        .render(p)
                        .focusable()
                        .tab_stop(may)
                        .into_any_element(),
                );
            }
            Some(Some(sending)) => {
                match sending {
                    Sending::Told(State::Waiting { .. }) => {
                        buttons.push(plain("questions-take-back", "Take back", self.act(cx, |v, window, cx| v.take_back(window, cx))));
                    }
                    Sending::Told(State::Standing | State::Unsure | State::Unknown) => {
                        buttons.push(plain("questions-arrived", "They arrived", self.act(cx, |v, window, cx| v.arrived(window, cx))));
                        buttons.push(plain("questions-send-again", "Send again", self.act(cx, |v, window, cx| v.send_again(window, cx))));
                    }
                    _ => {}
                }
                buttons.push(gel("questions-close-it", "Close", close));
            }
        }
        let told = page.filter(|page| page.sending.is_none()).map(|page| match page.questions.kind {
            ReportQuestionKind::List => "Unanswered questions stay out of the message. Sending it puts the question mark out.",
            _ => "Sends one message to the chat. Sending it puts the question mark out.",
        });
        let message = page.filter(|page| self.reading || page.message(cx).is_some()).map(|_| {
            let label = if self.reading { "Back to the questions" } else { "Read the message" };
            let act = self.act(cx, |v, window, cx| v.read_message(window, cx));
            ui::link("questions-read", p, label, true, act).focusable().tab_stop(true)
        });
        div()
            .flex()
            .flex_none()
            .flex_col()
            .gap(u(6.))
            .px(u(12.))
            .py(u(8.))
            .children(stands.map(|(tone, text)| ui::alert(p, tone, text).selector(|| "questions-stands".into())))
            .children(told.map(|text| ui::note(p, text)))
            .child(div().flex().items_center().gap(u(8.)).child(div().flex().flex_1().min_w_0().children(message)).children(buttons))
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.look_up(cx);
        let p = self.models.shell.read(cx).palette();
        let close = self.act(cx, |v, window, cx| v.close(window, cx));
        let title = match self.shown() {
            Some(page) if !page.last => "Questions from an earlier report",
            _ => "Questions from the last report",
        };
        let body = ui::scroll("questions-scroll", &p, self.body(&p, cx)).tracked(&self.scroll);
        let foot = self.foot(&p, close.clone(), cx);
        let whole = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(self.heading(&p, ui::tips_on(window), cx))
            .child(body)
            .child(ui::fade(&p))
            .child(foot);
        ui::frame(&p, "questions", title, u(640.), close, whole)
    }
}
