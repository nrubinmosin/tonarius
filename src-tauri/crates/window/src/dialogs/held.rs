//! Only the native link can supply a held request. Keep its binding even
//! when the user changes boards while the request is queued. A yes takes a
//! click or a key only once the request has been up for `ARM` and in view to
//! its end; the keyboard goes by the rule of every such question (keys.rs).
//!
//! The dialog stays up until it is known what became of a yes, and it says so
//! where a yes failed or the question ended before an answer. It was up
//! already, so none of this comes over what the person types elsewhere.
use super::{
    Dialog, DialogLayer, Layer,
    approval::{ANSWERS, ARM, UNANSWERED, time_line},
    card::{ASKS, Asks, Part, Request, cut, start},
    cmd,
    keys::{Acted, Keys, Stop, mouse_over},
    requests::Waiting,
};
use crate::{
    environments::EnvironmentGrantsChanged,
    host::Attachment,
    identity::{EnvironmentId, MAX_ENVIRONMENT_NAME, Target},
    kit::{self as ui, OnClick, Tipped, Tone},
    reading::{self, Clock, LONGEST},
    scale::u,
    selector::Selector,
    waits::{self, Asked, Key, Open, Tier, Wait},
};
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement, ParentElement, Render, ScrollHandle, Styled, Task,
    WeakEntity, Window, div,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

/// Said with every request, where Docker commands are allowed: a build raises
/// none of its own (threat model R22).
pub(super) const BUILDS: &str = "Docker builds are not asked about: they reach the network and can pass some container limits.";

/// How long the proxy holds one that nobody reads.
const HOLDS: Duration = Duration::from_secs(10 * 60);

const ENDED: &str = "This request ended before you answered. Nothing was allowed. Run the command again if you still need it.";
/// The link the yes went out on is gone, and its answer with it.
const LOST: &str = "Tonarius lost the link to its core before it heard what became of your yes. It may have been taken all the same.";

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub id: String,
    pub environment: EnvironmentId,
    #[serde(default)]
    age: u64,
    #[serde(default)]
    pub waiting: bool,
    fields: Vec<String>,
    target: String,
    image: String,
    entrypoint: Vec<String>,
    command: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remember_folders: Vec<String>,
    #[serde(default)]
    pub joins_network: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub networks: Vec<NetworkJoin>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NetworkJoin {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub members: Vec<(String, String)>,
    #[serde(default)]
    pub omitted: usize,
}

impl Question {
    pub fn valid(&self) -> bool {
        self.id.len() == 32
            && self.id.bytes().all(|c| c.is_ascii_hexdigit())
            && self.age < LONGEST.as_secs()
            && !self.fields.is_empty()
            // Its age may take three more digits on the way to the window.
            && serde_json::to_vec(self).is_ok_and(|v| v.len() + 3 <= 16384)
    }

    /// As the core passes it on, `since` after it asked the proxy for it: older by
    /// that, with the rest of the last second for the way to the window.
    pub fn pass_on(&mut self, since: Duration) {
        self.age = self.age.saturating_add(since.as_secs() + 1);
    }

    /// The time it has as its `age` is told `now`, never more than the proxy gives
    /// it: that says its age in whole seconds, and may be up to one more.
    pub fn clock(&self, now: Instant) -> Clock {
        let age = Duration::from_secs(self.age.saturating_add(1));
        Clock::new(now, HOLDS.saturating_sub(age)).by(now + LONGEST.saturating_sub(age))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    id: String,
    name: Option<String>,
    question: Option<Question>,
}

#[derive(Clone)]
pub(super) struct Pending {
    scope: Attachment,
    name: String,
    q: Question,
    clock: Clock,
    /// The person put it aside (requests.rs).
    pub(super) aside: bool,
}

impl Pending {
    fn waits(&self) -> Wait {
        Wait {
            key: Key::Held(self.q.id.clone()),
            tier: Tier::Deadline,
            rank: 0,
            tone: Tone::Attention,
            short: "Docker request".into(),
            name: format!("{} waits for Docker", waits::named(&self.name)),
            says: "Its request is denied after 10 minutes without your answer.".into(),
            place: "Environments",
            open: Open::Asked(self.waiting().asked),
            notice: None,
        }
    }

    /// An example with an id that none of the `n` before it has.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn numbered(mut self, n: usize) -> Self {
        if n > 0 {
            self.q.id.replace_range(..2, &format!("{n:02x}"));
        }
        self
    }

    pub(super) fn waiting(&self) -> Waiting {
        Waiting { asked: Asked::Docker(self.q.id.clone()), until: self.clock.until(), aside: self.aside }
    }

    /// On the card.
    pub(super) fn request(&self) -> Request {
        let says = vec![Part::Theirs(self.name.clone()), Part::Tonarius("waits for Docker".into())];
        // No more of them is read than has room there.
        let mut asks = String::new();
        for field in &self.q.fields {
            if !asks.is_empty() {
                asks.push_str(", ");
            }
            asks.push_str(&show(&start(field)));
            if asks.len() > ASKS * 4 {
                break;
            }
        }
        let left = self.clock.left(reading::now());
        // Which chat ran the command, nobody here knows.
        Request { title: "Docker request", whose: None, says: vec![says], asks: Asks::Theirs(cut(&asks)), left }
    }

    pub(super) fn current(&self) -> bool {
        !self.clock.over(reading::now()) && self.scope.ensure_current().is_ok()
    }

    /// For how long it still waits.
    #[cfg(all(test, debug_assertions))]
    pub(super) fn left(&self) -> Duration {
        self.clock.left(reading::now())
    }

    fn update(&mut self, scope: &Attachment, q: &Question) {
        if self.scope.same(scope) && self.q.id == q.id && self.q.environment == q.environment {
            self.q.waiting = q.waiting;
        }
    }
}

/// A yes, by what is kept of it.
#[derive(Clone, Copy, PartialEq)]
enum Yes {
    Once,
    /// The networks, the folders or both.
    Kept,
}

impl Yes {
    /// True of every failure: some leave open whether the yes took effect.
    fn failed(self) -> &'static str {
        match self {
            Yes::Once => "Could not confirm the Docker approval",
            Yes::Kept => "Could not confirm the saved Docker access",
        }
    }

    /// Where the person finds out what the core did not tell.
    fn look(self) -> &'static str {
        match self {
            Yes::Once => "Look at what the command says.",
            Yes::Kept => "Check in Environments.",
        }
    }
}

/// What the dialog has to say in place of the request, which is over.
struct Said {
    title: &'static str,
    text: String,
}

pub(crate) struct View {
    models: crate::models::Models,
    layer: WeakEntity<DialogLayer>,
    ask: Pending,
    scroll: ScrollHandle,
    /// Where the request ends.
    end: ui::End,
    /// The request, or what is said in its place, has been up for `ARM`: no
    /// click meant for what was there before.
    armed: bool,
    arming: Task<()>,
    /// The request's end has been in view, so that all of it could be read.
    read: bool,
    /// It takes no answer any more: it has one, or it ended without.
    sent: bool,
    /// A yes that is on its way.
    sending: Option<Yes>,
    said: Option<Said>,
    pub(super) keys: Entity<Keys>,
}

impl View {
    /// `home`: the layer's own focus.
    fn new(models: crate::models::Models, layer: WeakEntity<DialogLayer>, home: FocusHandle, ask: Pending, cx: &mut Context<Self>) -> Self {
        let scroll = ScrollHandle::new();
        let (keys, end) = (Keys::new(home, scroll.clone(), cx), ui::End::default());
        let arming = Self::arms(cx);
        cx.subscribe(&keys, |v, _, _: &Acted, cx| v.is_read(cx)).detach();
        Self { models, layer, ask, scroll, end, armed: false, arming, read: false, sent: false, sending: None, said: None, keys }
    }

    fn arms(cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ARM).await;
            let _ = this.update(cx, |v, cx| {
                v.armed = true;
                cx.notify();
            });
        })
    }

    #[cfg(all(test, debug_assertions))]
    pub(super) fn said(&self) -> Option<(&str, &str)> {
        self.said.as_ref().map(|said| (said.title, said.text.as_str()))
    }

    /// A yes is on its way: nothing takes the dialog down before it is known
    /// whether that worked.
    pub(super) fn sending(&self) -> bool {
        self.sending.is_some()
    }

    /// The request is over, and the dialog has said why.
    pub(super) fn told(&self) -> bool {
        self.said.is_some()
    }

    /// A click on its Dismiss or close box counts, or Esc: not one that was
    /// meant for the request.
    pub(super) fn may_dismiss(&self) -> bool {
        self.said.is_none() || self.armed
    }

    fn say(&mut self, title: &'static str, text: String, cx: &mut Context<Self>) {
        self.said = Some(Said { title, text });
        (self.armed, self.arming) = (false, Self::arms(cx));
        cx.notify();
    }

    /// The question is over without an answer.
    pub(super) fn ended(&mut self, cx: &mut Context<Self>) {
        if !std::mem::replace(&mut self.sent, true) {
            self.say("This Docker request has ended", ENDED.into(), cx);
        }
    }

    /// The request, while it still waits for an answer.
    pub(super) fn unanswered(&self) -> Option<Pending> {
        (!self.sent && self.ask.current()).then(|| self.ask.clone())
    }

    /// Whether a yes takes a click.
    fn open(&self) -> bool {
        !self.sent && self.armed && self.read
    }

    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn arm(&mut self) {
        (self.armed, self.read) = (true, true);
    }

    fn send(&mut self, allow: bool, remember: bool) -> Option<crate::host::Answer> {
        if self.sent || !self.ask.current() {
            return None;
        }
        self.sent = true;
        let q = &self.ask.q;
        let mut args = json!({"environment":q.environment,"id":q.id,"allow":allow});
        if remember {
            args["remember"] = json!(true);
        }
        Some(self.ask.scope.call(cmd::HELD_ANSWER, args))
    }

    /// The person is at it: the proxy lets its time stand still, and the dialog
    /// says so once it has. One from before the word counts on.
    fn is_read(&mut self, cx: &mut Context<Self>) {
        if self.sent || !self.ask.current() {
            return;
        }
        let at = reading::now();
        let told = self.ask.scope.call(cmd::HELD_READING, json!({"environment":self.ask.q.environment,"id":self.ask.q.id}));
        cx.spawn(async move |this, cx| {
            let Some(left) = told.await.ok().as_ref().and_then(reading::Left::read) else { return };
            let _ = this.update(cx, |v, cx| {
                v.ask.clock.told(at, left);
                cx.notify();
            });
        })
        .detach();
    }

    /// A no, however the dialog goes. It needs no word back.
    pub(super) fn deny(&mut self, cx: &mut Context<Self>) {
        if let Some(result) = self.send(false, false) {
            cx.spawn(async move |_, _| {
                let _ = result.await;
            })
            .detach();
        }
    }

    /// A yes, `folders`: with the folders remembered. A network is kept either
    /// way.
    pub(super) fn allow(&mut self, folders: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.read |= ui::end_seen(&self.end, &self.scroll);
        if !self.open() || folders && self.ask.q.remember_folders.is_empty() {
            return;
        }
        // Its time or its link ran out, and the look at that comes each second.
        let Some(result) = self.send(true, folders) else { return self.ended(cx) };
        let yes = if folders || self.ask.q.joins_network { Yes::Kept } else { Yes::Once };
        self.sending = Some(yes);
        // Its core can hang, and the wait here has no other end.
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ANSWERS).await;
            let _ = this.update(cx, |v, cx| {
                if let Some(yes) = v.sending.take() {
                    v.say(yes.failed(), format!("{UNANSWERED} {}", yes.look()), cx);
                }
            });
        })
        .detach();
        let layer = self.layer.clone();
        let core = self.models.core.clone();
        let id = cx.entity().entity_id();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| match result.await {
            Ok(_) => {
                let _ = this.update(cx, |v, _| v.sending = None);
                if yes == Yes::Kept {
                    core.update(cx, |_, cx| cx.emit(EnvironmentGrantsChanged));
                }
                let _ = cx.update(|window, cx| {
                    let _ = layer.update(cx, |l, cx| {
                        if matches!(&l.open, Some(Dialog::Held(v)) if v.entity_id() == id) {
                            l.close(window, cx);
                        }
                    });
                });
            }
            Err(why) => {
                let _ = this.update(cx, |v, cx| {
                    v.sending = None;
                    let text = match v.ask.scope.ensure_current() {
                        Ok(()) => crate::kit::text::show(&why),
                        Err(_) => format!("{LOST} {}", yes.look()),
                    };
                    v.say(yes.failed(), text, cx);
                });
            }
        })
        .detach();
    }
}

impl DialogLayer {
    /// The requests that wait for an answer, those queued and the one up, for
    /// the status bar's list.
    pub(super) fn held_waits(&self, cx: &App) -> Vec<Wait> {
        let up = match self.under.iter().map(|(under, _)| under).chain(&self.open).find(|d| matches!(d, Dialog::Held(_))) {
            Some(Dialog::Held(v)) => Some(v.read(cx)),
            _ => None,
        };
        up.filter(|v| !v.sent).map(|v| &v.ask).into_iter().chain(&self.held).filter(|p| p.current()).map(Pending::waits).collect()
    }

    /// Whether the person took notice of that request (`requests::held_seen`).
    pub(super) fn held_seen(&self, id: &str, cx: &App) -> bool {
        matches!(&self.open, Some(Dialog::Held(v)) if v.read(cx).ask.q.id == id) || self.held.iter().any(|p| p.aside && p.q.id == id)
    }

    pub(super) fn decide_held(&mut self, allow: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Held(v)) = &self.open else { return };
        if allow {
            v.update(cx, |v, cx| v.allow(false, window, cx));
            // Answered, it waits for nobody.
            self.tell_waits(cx);
        } else if !self.settling(cx) && v.read(cx).may_dismiss() {
            // The no goes out as it closes.
            self.close(window, cx);
        }
    }

    /// The dialog of the request `asked`, which waits no more.
    pub(super) fn held_of(&mut self, asked: &Asked, cx: &mut Context<Self>) -> Option<Dialog> {
        let at = self.held.iter().position(|p| p.current() && p.waiting().asked == *asked)?;
        let ask = self.held.remove(at)?;
        let (layer, models, home) = (cx.weak_entity(), self.models.clone(), self.focus.clone());
        Some(Dialog::Held(cx.new(|cx| View::new(models, layer, home, ask, cx))))
    }
}

pub(crate) fn event(payload: Value, scope: Attachment, cx: &mut App) {
    if scope.target() != &Target::ThisPc || scope.ensure_current().is_err() {
        return;
    }
    let Ok(Event { id, name, question }) = serde_json::from_value(payload) else { return };
    let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return };
    let handle = layer.read(cx).window;
    let _ = handle.update(cx, |_, _, cx| {
        layer.update(cx, |l, cx| {
            l.held.retain(|p| p.current());
            let Some(q) = question else {
                l.held.retain(|p| p.q.id != id || !p.scope.same(&scope));
                cx.notify();
                if let Some(Dialog::Held(v)) = &l.open {
                    let view = v.read(cx);
                    if view.ask.q.id == id && view.ask.scope.same(&scope) {
                        v.update(cx, |v, cx| v.ended(cx));
                    }
                }
                return;
            };
            if !q.valid() || id != q.id {
                return;
            }
            if name.is_none() {
                for pending in &mut l.held {
                    pending.update(&scope, &q)
                }
                if let Some(Dialog::Held(v)) = &l.open {
                    v.update(cx, |v, cx| {
                        v.ask.update(&scope, &q);
                        cx.notify();
                    });
                }
                return;
            }
            let Some(name) = name.filter(|n| !n.is_empty() && n.len() <= MAX_ENVIRONMENT_NAME) else { return };
            // Only one question per environment can be current. A new
            // attachment can arrive before the disconnect timer fires.
            l.held.retain(|p| p.q.environment != q.environment);
            if let Some(Dialog::Held(v)) = &l.open
                && v.read(cx).ask.q.environment == q.environment
            {
                v.update(cx, |v, cx| v.ended(cx));
            }
            if l.held.len() >= 16 {
                return;
            }
            let clock = q.clock(reading::now());
            l.held.push_back(Pending { scope, name, q, clock, aside: false });
            // For its card, and for the line over what is up.
            cx.notify();
            // The proxy normally sends a cancellation first. Also over on a
            // native disconnect, when that final event cannot be delivered.
            cx.spawn(async move |layer, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let watching = handle
                        .update(cx, |_, _, cx| {
                            layer
                                .update(cx, |l, cx| {
                                    if let Some(Dialog::Held(v)) = &l.open
                                        && v.read(cx).ask.q.id == id
                                        && !v.read(cx).sent
                                    {
                                        if v.read(cx).ask.current() {
                                            v.update(cx, |_, cx| cx.notify());
                                            return true;
                                        }
                                        v.update(cx, |v, cx| v.ended(cx));
                                    }
                                    // Its card and the line over what is up count down.
                                    cx.notify();
                                    l.held.iter().any(|p| p.q.id == id && p.current())
                                })
                                .unwrap_or(false)
                        })
                        .unwrap_or(false);
                    if !watching {
                        let _ = layer.update(cx, |l, cx| l.tell_waits(cx));
                        break;
                    }
                }
            })
            .detach();
        });
        layer.update(cx, |l, cx| l.tell_waits(cx));
    });
}

fn show(s: &str) -> String {
    if s.starts_with("Windows path ") {
        return crate::kit::text::show(s);
    }
    s.chars().flat_map(|c| if c.is_ascii_graphic() && c != '\\' || c == ' ' { vec![c] } else { c.escape_default().collect() }).collect()
}

/// Whatever fraction of a second the proxy leaves out, and as long as the question
/// is less than a second on its way.
#[cfg(test)]
#[test]
fn neither_the_core_nor_the_window_gives_more_time_than_the_proxy() {
    let put = Instant::now();
    let ms = Duration::from_millis;
    for (listed, way) in [(0, 1), (999, 3), (1000, 0), (400_999, 900), (598_500, 1)].map(|(listed, way)| (ms(listed), ms(way))) {
        let mut q: Question = serde_json::from_value(sample()["question"].take()).unwrap();
        q.age = listed.as_secs();
        // The core asked before the proxy looked.
        let core = q.clock(put + listed);
        q.pass_on(way);
        let window = q.clock(put + listed + way);
        assert!(window.until() <= core.until() && core.until() < put + HOLDS, "{listed:?}");
        assert!(window.until() + ms(3000) > put + HOLDS, "{listed:?}: little is lost");
        assert!(window.end() <= core.end() && core.end() < put + LONGEST, "{listed:?}");
    }
}

#[cfg(test)]
#[test]
fn host_read_remembered_paths_spell_out_what_would_not_show() {
    let path = "E:\\Fólder\\file\n\u{202e}\u{3164}";
    let description = format!("Windows path {path} mounted at /fixture (read-only)");
    assert!(show(&description).contains(r"E:\Fólder\file\u{a}\u{202e}\u{3164} mounted"));
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read |= ui::end_seen(&self.end, &self.scroll);
        let (open, folders) = (self.open(), !self.ask.q.remember_folders.is_empty());
        let yes = [(Stop::Allow, open), (Stop::Remember, open && folders)].into_iter().filter(|(_, open)| *open).map(|(stop, _)| stop);
        let stops = Stop::with(yes).into_iter().filter(|_| !self.sending() && self.may_dismiss());
        self.keys.update(cx, |k, cx| k.drawn(stops, window, cx));
        let p = self.models.shell.read(cx).palette();
        let action = |allow| {
            let layer = self.layer.clone();
            let id = cx.entity().entity_id();
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = layer.update(cx, |l, cx| {
                    if matches!(&l.open,Some(Dialog::Held(v)) if v.entity_id()==id) {
                        l.decide_held(allow, window, cx)
                    }
                });
            }) as OnClick
        };
        let q = &self.ask.q;
        let keys = self.keys.read(cx);
        let name = show(&self.ask.name);
        let environment = div()
            .id("held-environment")
            .flex_none()
            .min_w_0()
            .truncate()
            .font_weight(gpui::FontWeight::BOLD)
            .child(format!("Environment   {name}"))
            .tip(ui::tips_on(window), &p, vec![name.into()]);
        if let Some(said) = &self.said {
            let dismiss = ui::button("held-deny", &p, "Dismiss", self.armed, action(false)).track_focus(&keys.deny);
            // An error can be long, and the window small.
            let text = div().selector(|| "held-said".into()).px(u(14.)).pb(u(4.)).child(said.text.clone());
            return ui::frame_with_close_focus(
                &p,
                "docker-held",
                said.title,
                u(600.),
                action(false),
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(environment.px(u(14.)).pt(u(14.)).pb(u(8.)))
                    .child(ui::scroll("held-said-scroll", &p, div().flex_1().min_h_0().child(text)))
                    .child(div().flex().flex_none().justify_end().p(u(10.)).child(dismiss)),
                &keys.close,
            );
        }
        let mut body = div().flex().flex_col().gap(u(8.)).p(u(14.)).child(environment).child(format!("ID   {}", q.environment.as_str()));
        for field in &q.fields {
            body = body.child(div().font_weight(gpui::FontWeight::BOLD).child(show(field)));
        }
        if q.joins_network {
            body = body
                .child("The joined container and every container on these networks can reach each other's services, including unpublished services.")
                .child("Allow and save network access approves any other held risks in this request once.")
                .child("You can take the network back in Environments.");
            for network in &q.networks {
                body = body
                    .child(div().font_weight(gpui::FontWeight::BOLD).child(show(&network.name)))
                    .children(network.members.iter().map(|(name, image)| format!("{} · {}", show(name), show(image))));
                body = match network.omitted {
                    0 if network.members.is_empty() => body.child("No containers reported."),
                    0 => body,
                    1 => body.child("1 container omitted from this preview."),
                    count => body.child(format!("{count} containers omitted from this preview.")),
                };
            }
        }
        for (label, value) in [("Image", &q.image), ("Target", &q.target)] {
            if !value.is_empty() {
                body = body.child(format!("{label}   {}", show(value)));
            }
        }
        for (label, values) in [("Entrypoint", &q.entrypoint), ("Command", &q.command)] {
            if !values.is_empty() {
                body = body.child(format!("{label}   {}", show(&json!(values).to_string())));
            }
        }
        let body = body.child(if q.waiting {
            "The command is waiting. Allow sends this request once. If the command disconnects first, approval covers one identical retry within 10 minutes."
        } else {
            "The command is no longer waiting. Allow covers one identical retry by the same user in this environment within 10 minutes."
        });
        let body = body.when(!q.remember_folders.is_empty(), |body| {
            body.child("Remembering allows this request once and grants future read-only access to these folders for this environment.")
                .children(q.remember_folders.iter().map(|folder| crate::kit::text::show(folder)))
        });
        let body = body.child(ui::end_mark(&self.end, &self.scroll));
        let remember: OnClick = Rc::new({
            let view = cx.weak_entity();
            move |window, cx| {
                let _ = view.update(cx, |v, cx| v.allow(true, window, cx));
            }
        });
        let buttons = div()
            .flex()
            .flex_none()
            .justify_end()
            .gap(u(8.))
            .p(u(10.))
            .child(ui::button("held-deny", &p, "Deny", !self.sent, action(false)).track_focus(&keys.deny))
            // The keyboard is on a yes only while it takes a click.
            .child(
                ui::primary(
                    "held-allow",
                    &p,
                    match self.sending {
                        Some(Yes::Once) => "Allowing...",
                        Some(Yes::Kept) if q.joins_network => "Saving...",
                        _ if q.joins_network => "Allow and save network access",
                        _ => "Allow once",
                    },
                    open,
                    action(true),
                )
                .when(open, |b| b.track_focus(&keys.allow)),
            )
            .when(folders, |buttons| {
                buttons.child(
                    ui::button(
                        "held-remember",
                        &p,
                        if self.sending == Some(Yes::Kept) {
                            "Saving..."
                        } else if q.joins_network {
                            "Also remember folders"
                        } else {
                            "Remember for this environment"
                        },
                        open,
                        remember,
                    )
                    .when(open, |b| b.track_focus(&keys.remember)),
                )
            });
        let more = (self.armed && !self.read && !self.sent).then(|| {
            let says = "There is more of the request below. Scroll to its end to be able to allow it.";
            div().selector(|| "held-more".into()).flex_none().px(u(14.)).pt(u(4.)).child(says)
        });
        let status = match self.sending() {
            true => div().child("Your yes is on its way. If it fails, this dialog says so."),
            false => time_line(&self.ask.clock).min_w_0(),
        };
        let scroll = ui::scroll("held-scroll", &p, div().flex_1().min_h_0().child(body)).tracked(&self.scroll);
        ui::frame_with_close_focus(
            &p,
            "docker-held",
            "Review held Docker request",
            u(600.),
            action(false),
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(scroll)
                .child(ui::fade(&p))
                .child(div().flex_none().px(u(14.)).pt(u(8.)).child(div().selector(|| "held-builds".into()).child(BUILDS)))
                .child(div().flex_none().px(u(14.)).pt(u(8.)).child(status))
                .children(more)
                .child(buttons),
            &keys.close,
        )
        .child(mouse_over(&self.keys))
    }
}

#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn sample() -> Value {
    let id = "c".repeat(32);
    json!({"id":id,"name":"integration","question":{"environment":"a".repeat(32),"id":id,
        "image":"postgres:17","target":"test-db","command":["postgres","-c","log_statement=all"],"entrypoint":[],
        "fields":[r"Windows path E:\Codebase\Work\fixtures mounted at /data (read-only)"], "remember_folders":[r"E:\Codebase\Work\fixtures"]}})
}

#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn example(which: &str, scope: Attachment) -> Pending {
    let event: Event = serde_json::from_value(sample()).unwrap();
    let (now, q) = (reading::now(), event.question.unwrap());
    let mut clock = q.clock(now);
    if which == "reading" {
        clock.act(now);
    }
    Pending { scope, name: event.name.unwrap(), q, clock, aside: false }
}

#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn network_example(which: &str, scope: Attachment) -> Pending {
    let mut ask = example(which, scope);
    ask.q.fields = vec!["Join a This PC network".into()];
    ask.q.remember_folders.clear();
    ask.q.joins_network = true;
    ask.q.networks = vec![NetworkJoin {
        id: "d".repeat(64),
        name: "dev-dependencies".into(),
        omitted: 1,
        members: vec![("dev-db-1".into(), "postgres:17".into()), ("dev-cache-1".into(), "redis:7".into())],
    }];
    ask
}
