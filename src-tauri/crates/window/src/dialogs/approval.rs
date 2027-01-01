//! A core's request to the person (core agents/operator.rs): a helper that
//! would run unrestricted, a permission of one that no session above it may
//! allow, or changes a chat wants made to Tonarius's settings, which give somebody
//! more. A guest's core asks about helpers like this PC's, and never about the
//! settings, which are This PC's; the answer goes back on the link the request
//! came on, and nowhere once that link is replaced.
//!
//! Whose it is comes first, the chat and its board (whose.rs), then the request
//! itself, then who asks and where. What an agent wrote is told from what Tonarius
//! says: all a yes covers stands in a box of its own,
//! whole, with breaks and hidden characters spelled out, and a name a session
//! can choose on one line, cut, on a ground of its own. Allow says how far a yes
//! reaches, and waits until the dialog has been up for `ARM` and the request
//! read to its end; the keyboard presses it by the same rules and a few more
//! (keys.rs). It comes up when the person takes the request up
//! (requests.rs), never by itself.
use super::{
    Dialog, DialogLayer, Layer,
    card::{Asks, Part, Request, blank, cut, start},
    cmd,
    keys::{Acted, Keys, Stop, mouse_over},
    requests::Waiting,
    whose::{Is, Whose},
};
use crate::{
    host::Attachment,
    identity::Target,
    kit::{self as ui, OnClick, Tone, text::show},
    models::Models,
    reading::{self, Clock},
    scale::u,
    selector::Selector,
    theme::Palette,
    waits::{self, Asked, Key, Open, Tier, Wait},
};
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, Div, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, Styled,
    WeakEntity, Window, div,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

/// The desktop notification of a request. The core shows it itself while no
/// window is up. No word of an agent's is in it.
pub fn approval_words(settings: bool) -> (&'static str, &'static str) {
    if settings {
        (
            "A chat wants to change Tonarius's settings",
            "Open Tonarius to allow or deny it. Without an answer within two minutes nothing is changed.",
        )
    } else {
        ("A helper needs your approval", "Open Tonarius to allow or deny it. Without an answer within two minutes it is denied.")
    }
}

/// How many requests of one target wait here at most: what its core has open.
pub(super) const PER_TARGET: usize = 16;

/// More text than a core sends: not a request.
const TEXT_MAX: usize = 256 * 1024;

/// How long a dialog is up before it takes a yes: a second click of the one
/// that answered the last request, or a click meant for what was there
/// before, allows nothing.
pub(super) const ARM: Duration = Duration::from_millis(500);

/// How long one is up that comes within `AFTER` of a list of changes that
/// went while it was being read: it looks the same, and a click may be on its
/// way to the one before.
pub(super) const ARM_AFTER: Duration = Duration::from_secs(5);

/// How long a dialog stays up for the answer to its yes. A core that waits for
/// another answers within 8 s.
pub(super) const ANSWERS: Duration = Duration::from_secs(10);
pub(super) const UNANSWERED: &str = "The core has not answered. It may have taken this all the same.";
const AFTER: Duration = Duration::from_secs(30);

/// The most of a name that is drawn, in characters.
const NAME: usize = 60;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Named {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Spawn,
    Answer,
    Settings,
}

/// How far a yes goes, as the core that asks says (agents/operator.rs).
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Reach {
    Once,
    Turn,
    PlanOver,
    Helper,
    Settings,
}

impl Reach {
    /// What Allow says.
    fn button(self) -> &'static str {
        match self {
            Reach::Once => "Allow once",
            Reach::Turn => "Allow for this turn",
            Reach::PlanOver => "Allow leaving plan mode",
            Reach::Helper => "Start it unrestricted",
            Reach::Settings => "Allow all changes",
        }
    }

    fn says(self) -> &'static str {
        match self {
            Reach::Once => "Allowing covers this one request.",
            Reach::Turn => {
                "Allowing covers the rest of the helper's turn, not one use: until the turn ends it may do all this permits, as often \
                 as it likes."
            }
            Reach::PlanOver => "Allowing ends plan mode for this helper: it goes on to carry out its plan, and stays out of plan mode.",
            Reach::Helper => {
                "It would run with nothing to hold it back, or with settings Tonarius cannot read. Allowing covers every turn it takes \
                 under the session that asks."
            }
            Reach::Settings => "Allowing makes all of these changes, and they stay until somebody sets them anew. Denying makes none.",
        }
    }
}

/// One thing a yes covers: an argument of the request, or a setting.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    name: String,
    value: String,
}

/// One change of the settings, in Tonarius's words but for the names in it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wanted {
    setting: String,
    item: Option<String>,
    gives: bool,
    was: Said,
    value: Said,
    adds: Vec<Entry>,
    drops: Vec<Entry>,
    lets: Option<String>,
    place: String,
}

/// One of a list: Tonarius's words, a name, or a name with her words before it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    #[serde(default)]
    words: String,
    #[serde(default)]
    name: Option<String>,
}

/// A setting's value: Tonarius's words, or a list with names in it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
enum Said {
    Words(String),
    Entries(Vec<Entry>),
}

/// The most changes a chat may ask for at once (core mcp/settings/set.rs).
const CHANGES_MAX: usize = 20;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Question {
    kind: Kind,
    reach: Reach,
    session: Named,
    session_mode: String,
    #[serde(default)]
    helper: Option<Named>,
    provider: String,
    asks: String,
    details: Vec<Detail>,
    from: String,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    changes: Vec<Wanted>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Event {
    id: String,
    #[serde(default)]
    left_ms: Option<u64>,
    /// None: the request is over.
    #[serde(default)]
    question: Option<Question>,
}

impl Event {
    fn valid(&self) -> bool {
        self.id.len() == 32
            && self.id.bytes().all(|b| b.is_ascii_hexdigit())
            && self.question.is_some() == self.left_ms.is_some()
            && self.left_ms.is_none_or(|ms| Duration::from_millis(ms) <= reading::LONGEST)
            && self.question.as_ref().is_none_or(|q| {
                (q.kind == Kind::Answer) == q.helper.is_some()
                    && (q.kind == Kind::Spawn) == (q.reach == Reach::Helper)
                    && (q.kind == Kind::Settings) == (q.reach == Reach::Settings)
                    && (q.kind == Kind::Settings) != q.changes.is_empty()
                    && q.changes.len() <= CHANGES_MAX
                    && serde_json::to_vec(q).is_ok_and(|text| text.len() <= TEXT_MAX)
            })
    }
}

/// Whether a guest's core may have sent it.
pub(crate) fn valid_wire(payload: &Value) -> bool {
    Event::deserialize(payload).is_ok_and(|e| e.valid() && e.question.is_none_or(|q| q.kind != Kind::Settings))
}

#[derive(Clone)]
pub(super) struct Pending {
    scope: Attachment,
    id: String,
    q: Question,
    /// This window's own.
    clock: Clock,
    /// The person put it aside (requests.rs).
    pub(super) aside: bool,
}

impl Pending {
    fn left(&self) -> Duration {
        self.clock.left(reading::now())
    }

    #[cfg(test)]
    pub(super) fn until(&self) -> Instant {
        self.clock.until()
    }

    pub(super) fn current(&self) -> bool {
        !self.left().is_zero() && self.scope.ensure_current().is_ok()
    }

    fn is(&self, id: &str, scope: &Attachment) -> bool {
        self.id == id && self.scope.same(scope)
    }

    /// An example with an id that none of the `n` before it has.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn numbered(mut self, n: usize) -> Self {
        if n > 0 {
            self.id.replace_range(..2, &format!("{n:02x}"));
        }
        self
    }

    pub(super) fn waiting(&self) -> Waiting {
        let environment = match self.scope.target() {
            Target::ThisPc => None,
            Target::Docker(id) => Some(id.as_str().to_owned()),
        };
        Waiting { asked: Asked::Core { environment, id: self.id.clone() }, until: self.clock.until(), aside: self.aside }
    }

    /// The environment it comes from, by its name; None: This PC.
    fn environment(&self, cx: &App) -> Option<String> {
        let target = self.scope.target();
        (target != &Target::ThisPc).then(|| crate::target_name(target, cx).unwrap_or("a disconnected environment").to_owned())
    }

    /// Its chat, and the helper between them, as the window has them now.
    fn whose(&self, cx: &App) -> Whose {
        Whose::of(self.scope.target(), &self.q.session, cx)
    }

    /// In the status bar's list. Who asks is a name an agent may have chosen,
    /// so it is no part of Tonarius's words there.
    fn waits(&self, cx: &App) -> Wait {
        let (name, place) = match self.q.kind {
            Kind::Answer => ("A helper needs your approval", "Helpers"),
            Kind::Spawn => ("A chat wants to start an unrestricted helper", "Helpers"),
            Kind::Settings => ("A chat wants to change Tonarius's settings", "Settings"),
        };
        let from = self.environment(cx).map(|name| format!("In the environment {}. ", waits::named(&name)));
        let asked = self.waiting().asked;
        Wait {
            key: Key::Asks { asked: asked.clone(), who: start(self.q.helper.as_ref().unwrap_or(&self.q.session).shown()) },
            tier: Tier::Deadline,
            rank: 0,
            tone: Tone::Attention,
            short: self.short().into(),
            name: name.into(),
            says: format!("{}It is denied after two minutes without your answer.", from.unwrap_or_default()),
            place,
            open: Open::Asked(asked),
            notice: None,
        }
    }

    /// What is asked, in a sentence and in short.
    pub(super) fn words(&self) -> (&'static str, &'static str) {
        (approval_words(self.q.kind == Kind::Settings).0, self.short())
    }

    fn short(&self) -> &'static str {
        match self.q.kind {
            Kind::Answer => "Helper's request",
            Kind::Spawn => "Unrestricted helper",
            Kind::Settings => "Change of settings",
        }
    }

    /// On the card. It is drawn over and over, so no more of a text is read
    /// than has room there.
    pub(super) fn request(&self, cx: &App) -> Request {
        let q = &self.q;
        let tonarius = |words: &str| Part::Tonarius(words.to_owned());
        let theirs = |name: &str| Part::Theirs(start(name));
        let whose = self.whose(cx);
        let (title, says, asks) = match q.kind {
            Kind::Answer => {
                // Its folder and its reasons are on the dialog.
                let tells = |d: &&Detail| !matches!(d.name.as_str(), "cwd" | "reason") && !blank(&d.value);
                let asks = match q.details.iter().find(tells) {
                    Some(detail) => Asks::Theirs(cut(&detail.value)),
                    None => Asks::Tonarius("What for is on the request itself.".into()),
                };
                let helper = theirs(q.helper.as_ref().map_or("", Named::shown));
                ("Helper's request", vec![helper, tonarius("wants to use"), Part::Tool(start(&q.asks))], asks)
            }
            Kind::Spawn => {
                // One of the chat's helpers can ask for it, too.
                let by = whose.chat.is_some().then_some(whose.session.as_ref()).flatten().map(|(by, _)| theirs(by.shown()));
                let says = by.into_iter().chain([tonarius("wants to start a helper")]).collect();
                ("Unrestricted helper", says, Asks::Theirs(cut(&q.asks)))
            }
            Kind::Settings => {
                let (all, gives) = (q.changes.len(), q.changes.iter().filter(|c| c.gives).count());
                let wants = if all == 1 { "wants 1 change".to_owned() } else { format!("wants {all} changes") };
                let more = match gives {
                    0 => "They are on the request itself.".to_owned(),
                    1 if all == 1 => "It gives somebody more than before.".to_owned(),
                    1 => "1 of them gives somebody more than before.".to_owned(),
                    n => format!("{n} of them give somebody more than before."),
                };
                ("Change of Tonarius's settings", vec![Part::Tonarius(wants)], Asks::Tonarius(more))
            }
        };
        Request { title, whose: Some(whose), says: vec![says], asks, left: self.left() }
    }
}

impl Named {
    /// Its name, or its id where that says nothing.
    pub fn shown(&self) -> &str {
        if self.name.trim().is_empty() { &self.id } else { &self.name }
    }
}

pub(crate) struct View {
    models: Models,
    layer: WeakEntity<DialogLayer>,
    ask: Pending,
    scroll: ScrollHandle,
    /// Where the request ends, from the top of what scrolls, as last laid out.
    end: ui::End,
    /// It came up where another list of changes was being read.
    after: bool,
    /// It has been up for `ARM`, or `ARM_AFTER`.
    armed: bool,
    /// The request's end has been in view, so that all of it could be read.
    read: bool,
    sent: bool,
    /// The yes is on its way: nothing takes the dialog down before it is known
    /// whether that worked.
    allowing: bool,
    error: Option<String>,
    pub(super) keys: Entity<Keys>,
}

impl View {
    /// `home`: the layer's own focus.
    fn new(models: Models, layer: WeakEntity<DialogLayer>, home: FocusHandle, ask: Pending, after: bool, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(if after { ARM_AFTER } else { ARM }).await;
            let _ = this.update(cx, |v, cx| {
                v.armed = true;
                cx.notify();
            });
        })
        .detach();
        let scroll = ScrollHandle::new();
        let (keys, end) = (Keys::new(home, scroll.clone(), cx), ui::End::default());
        cx.subscribe(&keys, |v, _, _: &Acted, cx| v.is_read(cx)).detach();
        Self { models, layer, ask, scroll, end, after, armed: false, read: false, sent: false, allowing: false, error: None, keys }
    }

    #[cfg(all(test, debug_assertions))]
    pub(super) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub(super) fn allowing(&self) -> bool {
        self.allowing
    }

    /// Whether Allow takes a click.
    fn open(&self) -> bool {
        !self.sent && self.armed && self.read
    }

    /// The request, while it is neither answered nor over: what waits again
    /// when another dialog takes this one's place.
    pub(super) fn unanswered(&self) -> Option<Pending> {
        (!self.sent && self.ask.current()).then(|| self.ask.clone())
    }

    fn send(&mut self, allow: bool) -> Option<crate::host::Answer> {
        if self.sent || !self.ask.current() {
            return None;
        }
        self.sent = true;
        Some(self.ask.scope.call(cmd::HELPER_APPROVAL_ANSWER, json!({ "id": self.ask.id, "allow": allow })))
    }

    /// The person is at it: its core lets the time stand still, and the dialog
    /// says so once it has. One that does not know the word counts on.
    fn is_read(&mut self, cx: &mut Context<Self>) {
        if self.sent || !self.ask.current() {
            return;
        }
        let at = reading::now();
        let told = self.ask.scope.call(cmd::HELPER_APPROVAL_READING, json!({ "id": self.ask.id }));
        cx.spawn(async move |this, cx| {
            let Some(left) = told.await.ok().as_ref().and_then(reading::Left::read) else { return };
            let _ = this.update(cx, |v, cx| {
                v.ask.clock.told(at, left);
                cx.notify();
            });
        })
        .detach();
    }

    /// A no, however the dialog goes: the core counts none as one too.
    pub(super) fn deny(&mut self, cx: &mut Context<Self>) {
        if let Some(result) = self.send(false) {
            cx.spawn(async move |_, _| {
                let _ = result.await;
            })
            .detach();
        }
    }

    /// The dialog stays until the core has taken the yes, and says so if it
    /// did not.
    pub(super) fn allow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read |= ui::end_seen(&self.end, &self.scroll);
        if !(self.armed && self.read) {
            return;
        }
        let Some(result) = self.send(true) else { return };
        self.allowing = true;
        let layer = self.layer.clone();
        let id = cx.entity().entity_id();
        cx.notify();
        // Its core can hang, or go with its link and never answer.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ANSWERS).await;
            let _ = this.update(cx, |v, cx| {
                if std::mem::take(&mut v.allowing) {
                    v.error = Some(UNANSWERED.into());
                    cx.notify();
                }
            });
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| match result.await {
            Ok(_) => {
                let _ = this.update(cx, |v, _| v.allowing = false);
                let _ = cx.update(|window, cx| {
                    let _ = layer.update(cx, |l, cx| {
                        if matches!(&l.open, Some(Dialog::HelperApproval(v)) if v.entity_id() == id) {
                            l.close(window, cx);
                        }
                    });
                });
            }
            Err(why) => {
                let _ = this.update(cx, |v, cx| {
                    (v.allowing, v.error) = (false, Some(why));
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl DialogLayer {
    /// The dialog of the request `asked`, which waits no more.
    pub(super) fn approval_of(&mut self, asked: &Asked, cx: &mut Context<Self>) -> Option<Dialog> {
        let at = self.approvals.iter().position(|p| p.current() && p.waiting().asked == *asked)?;
        let models = crate::target_models(self.approvals[at].scope.target(), cx)?;
        let ask = self.approvals.remove(at)?;
        let layer = cx.weak_entity();
        let after = ask.q.kind == Kind::Settings && self.list_gone.is_some_and(|at| at.elapsed() < AFTER);
        let home = self.focus.clone();
        Some(Dialog::HelperApproval(cx.new(|cx| View::new(models, layer, home, ask, after, cx))))
    }

    /// Those that wait, This PC's first, and the one whose dialog is up.
    pub(super) fn approval_waits(&self, cx: &App) -> Vec<Wait> {
        let up = match &self.open {
            Some(Dialog::HelperApproval(v)) => v.read(cx).unanswered(),
            _ => None,
        };
        let mut all: Vec<_> = up.iter().chain(&self.approvals).filter(|p| p.current()).collect();
        all.sort_by_key(|p| (p.scope.target() != &Target::ThisPc, p.clock.until()));
        all.into_iter().map(|p| p.waits(cx)).collect()
    }

    /// The request up is over: its dialog goes, unless it says a yes failed or
    /// has yet to say how one went.
    fn approval_over(&mut self, over: impl Fn(&Pending) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::HelperApproval(v)) = &self.open else { return };
        if over(&v.read(cx).ask) && v.read(cx).error.is_none() && !v.read(cx).allowing {
            if v.read(cx).ask.q.kind == Kind::Settings && !v.read(cx).sent {
                self.list_gone = Some(Instant::now());
            }
            v.update(cx, |v, _| v.sent = true);
            self.close(window, cx);
        }
    }
}

pub(crate) fn event(payload: Value, scope: Attachment, cx: &mut App) {
    let Ok(event) = serde_json::from_value::<Event>(payload) else { return };
    if !event.valid() || scope.ensure_current().is_err() {
        return;
    }
    let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return };
    let handle = layer.read(cx).window;
    let Event { id, left_ms, question } = event;
    let settings = question.as_ref().is_some_and(|q| q.kind == Kind::Settings);
    if settings && scope.target() != &Target::ThisPc {
        return;
    }
    let taken = handle.update(cx, |_, window, cx| {
        layer.update(cx, |l, cx| {
            l.approvals.retain(Pending::current);
            let Some((q, left)) = question.zip(left_ms) else {
                l.approvals.retain(|p| !p.is(&id, &scope));
                cx.notify();
                l.approval_over(|p| p.is(&id, &scope), window, cx);
                l.tell_waits(cx);
                return false;
            };
            l.approval_over(|p| !p.current(), window, cx);
            // A core shows what is open to every window that connects.
            let up = matches!(&l.open, Some(Dialog::HelperApproval(v)) if v.read(cx).ask.is(&id, &scope));
            if up || l.approvals.iter().any(|p| p.is(&id, &scope)) {
                return false;
            }
            if l.approvals.iter().filter(|p| p.scope.target() == scope.target()).count() >= PER_TARGET {
                return false;
            }
            let mut left = Duration::from_millis(left);
            // What a guest says of its time is not taken for the person's reading.
            if scope.target() != &Target::ThisPc {
                left = left.min(reading::UNREAD);
            }
            let clock = Clock::new(reading::now(), left);
            l.approvals.push_back(Pending { scope: scope.clone(), id: id.clone(), q, clock, aside: false });
            // For its card, and for the line over what is up.
            cx.notify();
            l.tell_waits(cx);
            l.watch_approval(id, scope.clone(), cx);
            true
        })
    });
    if taken.unwrap_or(false)
        && let Some(models) = crate::target_models(scope.target(), cx)
    {
        models.workspace.update(cx, |w, cx| w.approval_notice(approval_words(settings), cx));
    }
}

impl DialogLayer {
    /// Counts the request's time down on its dialog, and takes it away at the
    /// end of it or of its link, when no event may come.
    fn watch_approval(&self, id: String, scope: Attachment, cx: &mut Context<Self>) {
        let handle = self.window;
        cx.spawn(async move |layer, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let watching = handle.update(cx, |_, window, cx| {
                    layer
                        .update(cx, |l, cx| {
                            l.approval_over(|p| p.is(&id, &scope) && !p.current(), window, cx);
                            if let Some(Dialog::HelperApproval(v)) = &l.open
                                && v.read(cx).ask.is(&id, &scope)
                            {
                                v.update(cx, |_, cx| cx.notify());
                                return true;
                            }
                            // Its card and the line over what is up count down.
                            cx.notify();
                            l.approvals.iter().any(|p| p.is(&id, &scope) && p.current())
                        })
                        .unwrap_or(false)
                });
                if !watching.unwrap_or(false) {
                    let _ = layer.update(cx, |l, cx| l.tell_waits(cx));
                    break;
                }
            }
        })
        .detach();
    }
}

/// Time left, in minutes and seconds.
pub(super) fn clock(left: Duration) -> String {
    format!("{}:{:02}", left.as_secs() / 60, left.as_secs() % 60)
}

/// What a dialog says of the time its request has. Closing it is a no either
/// way.
pub(super) fn time_line(time: &Clock) -> Div {
    let now = reading::now();
    let line = div().font_weight(gpui::FontWeight::BOLD);
    if time.stands(now) {
        return line.selector(|| "request-stands".into()).child("Waits while you read. Closing this dialog denies it.");
    }
    line.child(format!("Denied in {} without an answer. Closing this dialog denies it.", clock(time.left(now))))
}

/// `show` for a text of several lines: each break is spelled out and then
/// taken, and what follows it stands behind a bar, so that no line of it can
/// pass for one of the dialog's.
pub(super) fn show_lines(s: &str) -> String {
    s.split_inclusive('\n').map(show).collect::<Vec<_>>().join("\n| ")
}

/// A name a session chose: one line, no run of blanks, cut where it is long.
pub(super) fn name(s: &str) -> String {
    let mut line = String::new();
    // No more of it is read than is shown.
    for word in s.split_whitespace() {
        if !line.is_empty() {
            line.push(' ');
        }
        line.extend(word.chars().take(NAME + 1));
        if line.chars().count() > NAME {
            break;
        }
    }
    let line = show(&line);
    match line.char_indices().nth(NAME) {
        Some((end, _)) => format!("{}\u{2026}", &line[..end]),
        None => line,
    }
}

/// `s` as a name in a box, which none of Tonarius's words here have.
pub(crate) fn chip(p: &Palette, s: &str) -> Div {
    ui::quoted(p, div().min_w_0().truncate().child(name(s))).flex_shrink(1.).min_w_0()
}

/// A session by its name, and the id that name may not be trusted without.
pub(super) fn named(p: &Palette, n: &Named) -> Div {
    let line = div().flex().min_w_0().gap(u(6.));
    match n.name.trim().is_empty() {
        true => line.child(chip(p, &n.id)),
        false => line.child(chip(p, &n.name)).child(div().flex_none().text_color(p.text_dim).child(name(&n.id))),
    }
}

/// A line of the dialog's: what it says in a column of its own, that no text
/// beside it can reach.
pub(super) fn line(p: &Palette, label: impl IntoElement, value: impl IntoElement) -> Div {
    div()
        .flex()
        .min_w_0()
        .gap(u(8.))
        .child(div().flex_none().w(u(LABEL_W)).text_color(p.text_dim).child(label))
        .child(div().flex_1().min_w_0().child(value))
}

const LABEL_W: f32 = 130.;

/// `s` in a box as `chip` has it, but whole, over as many lines as it takes: a
/// yes covers the skill or the account it names.
pub(super) fn whole(p: &Palette, s: &str) -> Div {
    ui::quoted(p, div().min_w_0().child(show(s))).flex_shrink(1.).min_w_0().max_w_full().h_auto().min_h(u(18.)).whitespace_normal()
}

/// A change in words of Tonarius's, its names beside them in boxes of their own.
fn change(p: &Palette, c: &Wanted) -> Div {
    let entry = |last: bool, e: &Entry| {
        // A box ends where it ends; words need the comma.
        let comma = if last || e.name.is_some() { "" } else { "," };
        div()
            .flex()
            .min_w_0()
            .max_w_full()
            .gap(u(4.))
            .children((!e.words.is_empty()).then(|| div().min_w_0().child(format!("{}{comma}", show(&e.words)))))
            .children(e.name.as_ref().map(|name| whole(p, name)))
    };
    let entries = |all: &[Entry]| {
        let drawn = all.iter().enumerate().map(|(i, e)| entry(i + 1 == all.len(), e));
        div().flex().flex_wrap().min_w_0().gap_x(u(6.)).gap_y(u(4.)).children(drawn)
    };
    let said = |said: &Said| match said {
        Said::Words(words) => div().child(show(words)),
        Said::Entries(all) => entries(all),
    };
    let head = div()
        .flex()
        .flex_wrap()
        .min_w_0()
        .items_center()
        .gap(u(6.))
        .child(div().font_weight(gpui::FontWeight::BOLD).child(show(&c.setting)))
        .children(c.item.as_ref().map(|item| whole(p, item).selector(|| "approval-item".into())));
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(u(3.))
        .child(if c.gives { ui::marked(p, Tone::Attention, head.child("gives more")) } else { head })
        .child(line(p, "Now", said(&c.was)))
        .child(line(p, "Would be", said(&c.value)))
        .children((!c.adds.is_empty()).then(|| line(p, "Given to", entries(&c.adds))))
        .children((!c.drops.is_empty()).then(|| line(p, "Taken from", entries(&c.drops))))
        .child(line(p, "Holds in", show(&c.place)))
        .children(c.lets.as_ref().map(|lets| div().min_w_0().child(show(lets))))
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read |= ui::end_seen(&self.end, &self.scroll);
        let open = self.open();
        let stops = Stop::with([Stop::Allow].into_iter().filter(|_| open)).into_iter().filter(|_| !self.allowing);
        self.keys.update(cx, |k, cx| k.drawn(stops, window, cx));
        let p = self.models.shell.read(cx).palette();
        let layer = self.layer.clone();
        let deny: OnClick = Rc::new(move |window, cx| {
            let _ = layer.update(cx, |l, cx| l.dismiss(window, cx));
        });
        let view = cx.weak_entity();
        let allow: OnClick = Rc::new(move |window, cx| {
            let _ = view.update(cx, |v, cx| v.allow(window, cx));
        });
        let q = &self.ask.q;
        let cli = match q.provider.as_str() {
            "codex" => "Codex",
            _ => "Claude Code",
        };
        let whose = self.ask.whose(cx);
        // What the session is to the request, where that is a helper.
        let above = if q.kind == Kind::Answer { "Helper above it" } else { "Asked by" };
        let bold = |text: String| div().min_w_0().font_weight(gpui::FontWeight::BOLD).child(text);
        let several = |n: usize| if n == 1 { "1 setting".to_owned() } else { format!("{n} settings") };
        let (title, wants, why, from) = match q.kind {
            Kind::Settings => (
                "Change Tonarius's settings?",
                "",
                "A change that gives anybody more is yours to allow, whoever asks and in whatever mode it runs.",
                div(),
            ),
            Kind::Spawn => (
                "Start an unrestricted helper?",
                "It would run in",
                "The session that asks does not run unrestricted itself, so this is yours to allow.",
                line(&p, "Set by", show(&q.from)),
            ),
            Kind::Answer => (
                "Allow this for a helper?",
                "It wants to use",
                "No session above the helper that runs unrestricted has answered, so this is yours to allow.",
                line(&p, "Asked by", div().flex().child(chip(&p, &q.from))),
            ),
        };

        // What a yes covers. The folder is the request's own where it names
        // one, else the helper's.
        let own_folder = q.details.iter().any(|d| d.name == "cwd");
        let mut folder = q.folder.as_ref().map(|f| show(f));
        let mut request = div().flex().flex_col().gap(u(4.));
        request = match q.kind {
            Kind::Settings => request.child(format!("The chat wants to change {}.", several(q.changes.len()))),
            _ => request.child(line(&p, wants, bold(show(&q.asks)))),
        };
        if !own_folder && let Some(folder) = folder.take() {
            request = request.child(line(&p, "In the folder", folder));
        }
        // Whole, and read like the rest before Allow opens: a yes holds there.
        request = request.children(whose.environment_line(&p));
        let details = div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap(u(3.))
            .rounded(u(ui::R_WELL))
            .bg(p.well)
            .shadow(ui::sunk(&p))
            .px(u(8.))
            .py(u(6.))
            .children(q.details.iter().map(|Detail { name, value }| line(&p, show(name), show_lines(value))))
            .children(q.changes.iter().enumerate().map(|(i, c)| change(&p, c).when(i > 0, |d| d.pt(u(8.)))));
        let ends = ui::end_mark(&self.end, &self.scroll);

        let mut about = div().flex().flex_col().gap(u(4.)).pt(u(10.)).child(why).child(from);
        if let Some(helper) = &q.helper {
            about = about.child(line(&p, "Helper", named(&p, helper)));
        }
        about = about.child(line(&p, "Its CLI", cli));
        // The helper between the chat, which is named above, and this one.
        let between = whose.session.as_ref().filter(|_| whose.chat.is_some());
        let runs = match &whose.session {
            None => "The chat runs in",
            Some(_) if between.is_some() => "Which runs in",
            Some((_, Is::Helper)) => "That helper runs in",
            Some((_, Is::Unknown)) => "The session runs in",
        };
        about = about
            .children(between.map(|(session, _)| line(&p, above, named(&p, session)).selector(move || format!("approval-{above}"))))
            .child(line(&p, runs, show(&q.session_mode)))
            // An environment is named in the request.
            .children(whose.environment.is_none().then(|| line(&p, "Target", "This PC")))
            .children(q.account.as_ref().map(|account| line(&p, "Account", show(account))))
            .children(folder.map(|folder| line(&p, "Helper's folder", folder)));
        let body = div()
            .flex()
            .flex_col()
            .px(u(14.))
            // Close together down to the end of the request, which is to show
            // whole on the smallest screen where it is short.
            .pt(u(6.))
            .pb(u(10.))
            .children(self.after.then(|| {
                let says = "The list you were reading is gone. This is another one: read it before you allow it. \
                            Its Allow stays closed for the first seconds.";
                div().pb(u(8.)).child(ui::alert(&p, Tone::Attention, says).selector(|| "approval-after".into()))
            }))
            .child(whose.on_dialog(&p, above))
            .child(div().selector(|| "approval-asks".into()).pb(u(4.)).child(q.reach.says()))
            .child(request)
            .child(div().pt(u(4.)).child(details))
            .child(ends)
            .child(about);

        let more = self.armed && !self.read && !self.sent;
        let status = match (&self.error, self.sent) {
            (Some(why), _) => ui::alert(&p, Tone::Trouble, format!("Tonarius could not pass this on: {}", show(why))),
            (None, true) => div().child("Allowing..."),
            (None, false) => time_line(&self.ask.clock).min_w_0(),
        };
        let keys = self.keys.read(cx);
        let buttons = div()
            .flex()
            .flex_none()
            .justify_end()
            .gap(u(8.))
            .p(u(10.))
            .child(
                ui::button("approval-deny", &p, if self.error.is_some() { "Close" } else { "Deny" }, !self.allowing, deny.clone())
                    .track_focus(&keys.deny),
            )
            // The keyboard is on it only while it takes a click.
            .child(ui::primary("approval-allow", &p, q.reach.button(), open, allow).when(open, |b| b.track_focus(&keys.allow)));
        let scroll = ui::scroll("approval-scroll", &p, div().flex_1().min_h_0().child(body)).tracked(&self.scroll);
        ui::frame_with_close_focus(
            &p,
            "helper-approval",
            title,
            u(620.),
            deny,
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(scroll)
                .child(ui::fade(&p))
                .child(div().flex_none().px(u(14.)).pt(u(8.)).child(status))
                .children(more.then(|| {
                    div()
                        .selector(|| "approval-more".into())
                        .flex_none()
                        .px(u(14.))
                        .pt(u(4.))
                        .child("There is more of the request below. Scroll to its end to be able to allow it.")
                }))
                .child(buttons),
            &keys.close,
        )
        .child(mouse_over(&self.keys))
    }
}

#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn sample(spawn: bool) -> Value {
    let session = json!({ "id": "c-parser", "name": "Parser rewrite" });
    let mode = "permissionMode auto (Tonarius's default when it started)";
    let question = if spawn {
        json!({
            "kind": "spawn", "reach": "helper", "session": session, "sessionMode": mode, "provider": "claude",
            "asks": "permissionMode bypassPermissions", "from": r"C:\accounts\anthropic\work\settings.json",
            "account": "work", "folder": r"C:\work\parser",
            "details": [
                { "name": "model", "value": "opus, effort the CLI's default" },
                { "name": "tools", "value": "no" },
                { "name": "connectors", "value": "yes: its account's own MCP servers and connectors" },
                { "name": "prompt", "value": "Run the whole test suite and fix what fails." },
            ],
        })
    } else {
        json!({
            "kind": "answer", "reach": "once", "session": session, "sessionMode": mode, "provider": "codex",
            "helper": { "id": "h-review", "name": "Review the lexer" },
            "asks": "shell", "from": "the helper itself", "folder": r"C:\work\parser",
            "details": [
                { "name": "command", "value": "cargo publish --dry-run" },
                { "name": "cwd", "value": r"C:\work\parser\lexer" },
                { "name": "reason", "value": "It needs the network." },
            ],
        })
    };
    json!({ "id": "e".repeat(32), "leftMs": 103_000, "question": question })
}

/// A chat's list of changes: one gives, one gives and takes, one only takes.
#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn settings_sample() -> Value {
    let brings = "Its sessions then get the skill, which can bring permissions and commands of its own. Read it in Library first.";
    let question = json!({
        "kind": "settings", "reach": "settings", "session": { "id": "c-parser", "name": "Parser rewrite" },
        "sessionMode": "permissionMode auto (Tonarius's default when it started)", "provider": "claude",
        "asks": "", "from": "", "details": [],
        "changes": [
            { "setting": "Accounts that get a skill", "item": "release", "gives": true, "was": [{ "name": "claude/work" }, { "name": "codex/main" }],
              "value": [{ "words": "every Claude Code account" }, { "words": "not", "name": "claude/old" }],
              "adds": [{ "name": "claude/home" }, { "words": "any other Claude Code account, there now or added later" }],
              "drops": [{ "name": "codex/main" }],
              "lets": brings, "place": "This PC and environments" },
            { "setting": "Helpers at work in one chat", "item": null, "gives": true, "was": "12", "value": "20", "adds": [], "drops": [],
              "lets": "One chat may then have up to 20 helpers at work, each on its account's usage.", "place": "This PC and environments" },
            { "setting": "Stay awake while sessions work", "item": null, "gives": false, "was": "on", "value": "off", "adds": [],
              "drops": [], "lets": null, "place": "This PC" },
        ],
    });
    json!({ "id": "e".repeat(32), "leftMs": 103_000, "question": question })
}

/// The name of a chat of the demo's that fits no line of a card.
#[cfg(any(test, feature = "shots", tonarius_test))]
pub(crate) const LONG_CHAT: &str = "Move the billing export to the new schema and keep the old";

#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn example(which: &str, scope: Attachment) -> Pending {
    let mut sample = if which.starts_with("settings") { settings_sample() } else { sample(which == "spawn") };
    let q = &mut sample["question"];
    match which {
        "environment-soon" => sample["leftMs"] = json!(58_000),
        "turn" => {
            q["reach"] = json!("turn");
            q["asks"] = json!("permissions");
            q["details"] = json!([
                { "name": "cwd", "value": r"C:\work\parser\lexer" },
                { "name": "reason", "value": "It has to fetch the crates." },
                { "name": "permissions", "value": r#"{"network":{"enabled":true}}"# },
            ]);
        }
        // Under a helper of the demo's list (demo.rs `helpers`), itself a chat's.
        "lead" => {
            q["session"] = json!({ "id": "h-review", "name": "review-plan" });
            q["helper"] = json!({ "id": "h-sub", "name": "grep-callers" });
        }
        "long" | "environment-long" => {
            q["session"] = json!({ "id": "c-long", "name": LONG_CHAT });
            let names = "Review the lexer            Target   This PC            Allowed by   the operator, for every session of today";
            q["helper"]["name"] = json!(names);
            q["details"][0]["value"] = json!("cargo test --workspace -- --test-threads 1\n".repeat(20));
        }
        "settings-long" => {
            let change = &mut q["changes"][0];
            change["item"] = json!("release-notes-".repeat(18));
            change["value"] = json!([
                { "name": format!("claude/{}", "work, every Codex account, ".repeat(9)) },
                { "words": "not", "name": "claude/home" },
            ]);
        }
        _ => {}
    }
    let event: Event = serde_json::from_value(sample).unwrap();
    let now = reading::now();
    let mut clock = Clock::new(now, Duration::from_millis(event.left_ms.unwrap() + 500));
    if which == "reading" {
        clock.act(now);
    }
    Pending { scope, id: event.id, q: event.question.unwrap(), clock, aside: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_shows_what_hides_and_keeps_other_scripts() {
        assert_eq!(show("rm -rf a\u{202e}b\u{200b}\n\u{43f}\u{440}\t"), "rm -rf a\\u{202e}b\\u{200b}\\u{a}\u{43f}\u{440}\\u{9}");
    }

    /// A name says no more than a name: what would make a line of its own, or
    /// push the next out of sight, is gone from it.
    #[test]
    fn a_name_stays_on_its_line_and_is_cut() {
        assert_eq!(name("Lexer\n\n  Target \u{a0}  This PC\t"), "Lexer Target This PC");
        assert_eq!(name("a\u{202e}b"), "a\\u{202e}b");
        let long = name(&"x".repeat(NAME * 3));
        assert_eq!((long.chars().count(), long.ends_with('\u{2026}')), (NAME + 1, true));
        assert_eq!(name(&"\u{43f}".repeat(NAME)), "\u{43f}".repeat(NAME));
    }

    /// Only a permission of one use is called one.
    #[test]
    fn allow_says_how_far_a_yes_reaches() {
        let once = |r: Reach| r.button().contains("once") || r.says().contains("one request");
        assert!(once(Reach::Once));
        for r in [Reach::Turn, Reach::PlanOver, Reach::Helper] {
            assert!(!once(r), "{r:?}");
        }
        assert!(Reach::Turn.button().contains("turn") && Reach::Turn.says().contains("rest of the helper's turn"));
    }

    /// Neither a break nor padding puts words of a command where a line of the
    /// dialog's would be.
    #[test]
    fn a_command_cannot_write_a_line_of_the_dialogs() {
        assert_eq!(show_lines("ls\nFolder   /safe\r\n"), "ls\\u{a}\n| Folder   /safe\\u{d}\\u{a}");
        assert_eq!(show_lines("fn a() {\n    b\n}"), "fn a() {\\u{a}\n|     b\\u{a}\n| }", "indents stay");
        let padded = format!("ls{}Folder   /safe", " ".repeat(300));
        assert_eq!(show_lines(&padded), "ls[300 spaces]Folder   /safe");
        assert_eq!(show("a\u{a0}b"), "a\\u{a0}b");
    }

    #[test]
    fn only_a_whole_request_is_taken_off_a_wire() {
        assert!(valid_wire(&sample(true)) && valid_wire(&sample(false)));
        assert!(valid_wire(&json!({ "id": "e".repeat(32) })), "taken back");
        let bad = |change: fn(&mut Value)| {
            let mut v = sample(false);
            change(&mut v);
            !valid_wire(&v)
        };
        assert!(bad(|v| v["id"] = json!("../1")));
        assert!(bad(|v| v["leftMs"] = json!(reading::LONGEST.as_millis() as u64 + 1)));
        assert!(bad(|v| v["leftMs"] = Value::Null));
        assert!(bad(|v| v["question"]["asks"] = json!("x".repeat(TEXT_MAX))));
        assert!(bad(|v| v["question"]["extra"] = json!(1)));
        assert!(bad(|v| v["question"]["details"] = Value::Null));
        assert!(bad(|v| v["question"]["kind"] = json!("spawn")), "a helper that is there is not one to start");
        assert!(bad(|v| v["question"]["reach"] = Value::Null), "how far a yes goes is not left out");
        assert!(bad(|v| v["question"]["reach"] = json!("session")), "nor one this window has no words for");
        assert!(bad(|v| v["question"]["reach"] = json!("helper")));
        assert!(bad(|v| v["question"]["changes"] = settings_sample()["question"]["changes"].clone()), "changes are no helper's");
        // The settings are This PC's: no environment asks about them.
        assert!(!valid_wire(&settings_sample()));
        let own = |change: fn(&mut Value)| {
            let mut v = settings_sample();
            change(&mut v);
            Event::deserialize(&v).is_ok_and(|e| e.valid())
        };
        assert!(own(|_| {}));
        assert!(!own(|v| v["question"]["changes"] = json!([])), "nor asked with nothing to show");
        assert!(!own(|v| v["question"]["changes"][0]["extra"] = json!(1)));
        assert!(!own(|v| {
            let one = v["question"]["changes"][0].clone();
            v["question"]["changes"] = json!(vec![one; CHANGES_MAX + 1]);
        }));
    }
}
