//! A chat in an environment has a file for This PC, or wants a copy of one of
//! This PC's (file_copy.rs). The person says yes to each: it waits on the card
//! and in the list as every request does (requests.rs), and its dialog alone has
//! the yes, by the rules of a helper's request (approval.rs) and of its keyboard
//! (keys.rs).
//!
//! What the yes covers is the host's word: the real path, the type, the place.
//! The chat's reason stands last, in a box, as its words. The chat's name and its
//! board, which come first, are the window's own, by the id the guest gave. Whether
//! that chat asked, nobody here can tell: any process in a guest can say it is any
//! chat there.
//!
//! After a yes the dialog says how the copy ended, as it says that a request
//! ended before an answer. It holds nobody till then: a copy takes as long as the
//! environment makes it, so the dialog can be closed and another request taken
//! up, and a notification says the end. The copy itself is `Host::answer_file`.
use super::{
    Dialog, DialogLayer, Layer,
    approval::{ARM, Named, line, show_lines, time_line, whole},
    card::{Asks, Part, Request as Card, cut, start},
    keys::{Acted, Keys, Stop, mouse_over},
    requests::Waiting,
    whose::Whose,
};
use crate::{
    file_copy::{
        Class, Failure, File, FromPc, HOLDS, LEAST_LEFT, OFFERS, Offer, Outcome, PER_ENVIRONMENT, Refused, Request, ToPc, Verdict,
        wire::{self, NotAsked},
    },
    host::{Attachment, Copying, Host},
    identity::{Binding, EnvironmentId, Target},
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
    App, AppContext, Context, Div, Entity, EntityId, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollHandle, Styled, Task, WeakEntity, Window, div,
};
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// How long an environment waits after a no, twice as long after each next one,
/// to `NO_MOST`. A yes ends it, and so does as long a time with no other no.
pub(super) const NO_FIRST: Duration = Duration::from_secs(30);
pub(super) const NO_MOST: Duration = Duration::from_secs(5 * 60);

/// The least time between two requests of an environment. A guest can take each
/// back and ask anew, which would bring a card back after every Later and turn
/// the log over.
pub(super) const GAP: Duration = Duration::from_secs(10);

/// How many requests of an environment for a file of This PC's may come to nothing
/// within `MISSED_IN` without a no: with more it could look for what is there.
pub(super) const MISSES: usize = 5;
pub(super) const MISSED_IN: Duration = Duration::from_secs(10 * 60);

/// How long an offer waits for the list of its environment's chats.
const LISTED: Duration = Duration::from_secs(10);

/// A request on its way to the person, or its refusal on its way back.
pub(super) struct Offered {
    scope: Attachment,
    environment: EnvironmentId,
    id: String,
    step: Step,
    /// The way itself, which ends with this. None before it has begun.
    _way: Option<Task<()>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// For its environment's turn.
    Waits,
    /// The host looks at it or tells the chat why not: a thread that goes on
    /// whoever has lost interest, so the request keeps its place as long.
    AtHost,
    /// The same, and its chat has taken it back: nobody is asked.
    Dropped,
}

/// The last no to an environment.
pub(super) struct No {
    until: Instant,
    long: Duration,
}

/// A file of a type, in a sentence.
fn what(class: Class) -> &'static str {
    match class {
        Class::Program => "a program",
        Class::Installer => "an installer",
        Class::Script => "a script",
        Class::DiskImage => "a disk image",
        Class::WebPage => "a web page",
        Class::Plain | Class::Macros | Class::Dangerous | Class::Unknown => "a file",
    }
}

/// What opening a file of a type can do, where that is more than show it.
fn warns(class: Class) -> Option<&'static str> {
    Some(match class {
        Class::Plain => return None,
        Class::Program => "This is a program. If you open it, it runs on this PC, outside the environment, with all you may do yourself.",
        Class::Installer => {
            "This is an installer. If you open it, it can put a program on this PC, outside the environment, and change the PC with all you \
             may do yourself."
        }
        Class::Script => {
            "This is a script. If you run it, or something here opens it by running it, it runs on this PC, outside the environment, with \
             all you may do yourself."
        }
        Class::Macros => {
            "This document can hold macros, which are small programs. If you let them run when you open it, they run on this PC, outside \
             the environment, with all you may do yourself."
        }
        Class::WebPage => {
            "This is a web page, and it can hold scripts. If you open it, your browser runs them, and the page can load things from the \
             internet and send what you type into it."
        }
        Class::DiskImage => {
            "This is a disk image. If you open it, Windows shows what is in it as a drive, and may not warn you of the programs there. One \
             you start runs on this PC, outside the environment, with all you may do yourself."
        }
        Class::Dangerous => {
            "Windows counts this type of file among the dangerous ones. Opening it can run something or change this PC, outside the \
             environment, with all you may do yourself."
        }
        Class::Unknown => {
            "Tonarius does not know this type of file. If it holds a program, opening it runs that on this PC, outside the environment, with \
             all you may do yourself."
        }
    })
}

/// The time of a request put to the person now, which its chat holds open for `left`:
/// `HOLDS` if nobody reads it, and no longer than its chat however long they do.
fn waits_for(left: Duration) -> Clock {
    let now = reading::now();
    Clock::new(now, left.min(HOLDS)).by(now + left)
}

/// A size as Windows' own lists have it: a MB there is 1,024 KB, and a whole number
/// has no decimal.
pub(crate) fn size(bytes: u64) -> String {
    crate::viewer::size_text(bytes).replace("iB", "B").replace(".0 ", " ")
}

/// The title and the text of the desktop notification. No word of a chat's is in
/// it, and no file's name.
fn words(to_pc: bool) -> (&'static str, &'static str) {
    const BODY: &str = "Open Tonarius to allow or deny it. It is denied after ten minutes if nobody reads it.";
    if to_pc { ("A chat wants to save a file on this PC", BODY) } else { ("A chat wants a copy of a file of this PC", BODY) }
}

#[derive(Clone)]
pub(super) struct Pending {
    scope: Attachment,
    environment: EnvironmentId,
    chat: Named,
    request: Request,
    /// The one there is: the host and the chat wait for this window's word.
    clock: Clock,
    /// The person put it aside (requests.rs).
    pub(super) aside: bool,
}

impl Pending {
    fn left(&self) -> Duration {
        self.clock.left(reading::now())
    }

    pub(super) fn current(&self) -> bool {
        !self.left().is_zero() && self.scope.ensure_current().is_ok()
    }

    fn is(&self, id: &str, scope: &Attachment) -> bool {
        self.request.id == id && self.scope.same(scope)
    }

    fn told_apart(&self) -> (&EnvironmentId, &str) {
        (&self.environment, &self.request.id)
    }

    /// An example with an id that none of the `n` before it has.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn numbered(mut self, n: usize) -> Self {
        if n > 0 {
            self.request.id.replace_range(..2, &format!("{n:02x}"));
        }
        self
    }

    pub(super) fn waiting(&self) -> Waiting {
        let asked = Asked::File { environment: self.environment.as_str().to_owned(), id: self.request.id.clone() };
        Waiting { asked, until: self.clock.until(), aside: self.aside }
    }

    /// Its chat as the window has it now, else as it was when the request came.
    fn whose(&self, cx: &App) -> Whose {
        Whose::of(self.scope.target(), &self.chat, cx)
    }

    fn environment_name(&self, cx: &App) -> String {
        crate::target_name(self.scope.target(), cx).unwrap_or("a disconnected environment").to_owned()
    }

    /// In the status bar's list, by the rules of a helper's request.
    fn waits(&self, cx: &App) -> Wait {
        let asked = self.waiting().asked;
        let (name, short) = self.words();
        Wait {
            key: Key::Asks { asked: asked.clone(), who: start(self.chat.shown()) },
            tier: Tier::Deadline,
            rank: 0,
            tone: Tone::Attention,
            short: short.into(),
            name: name.into(),
            says: format!(
                "In the environment {}. It is denied after ten minutes if nobody reads it.",
                waits::named(&self.environment_name(cx))
            ),
            place: "Chats",
            open: Open::Asked(asked),
            notice: None,
        }
    }

    /// What is asked, in a sentence and in short.
    pub(super) fn words(&self) -> (&'static str, &'static str) {
        let to_pc = self.request.file.to_pc();
        (words(to_pc).0, if to_pc { "File for this PC" } else { "File from this PC" })
    }

    /// On the card.
    pub(super) fn request(&self, cx: &App) -> Card {
        let file = &self.request.file;
        let size = size(file.size());
        let (title, wants) = match file {
            File::ToPc(ToPc { class, .. }) => ("Save a file on this PC", format!("wants to save {} to Downloads, {size}", what(*class))),
            File::FromPc(_) => ("Copy a file from this PC", format!("wants a copy of a file of yours, {size}")),
        };
        let (whose, asks) = (Some(self.whose(cx)), Asks::Theirs(cut(file.name())));
        Card { title, whose, says: vec![vec![Part::Tonarius(wants)]], asks, left: self.left() }
    }

    /// In the log. The chat's reason is not: it is what a chat says to a person.
    fn log(&self, what: &str) {
        log::info!("{}", self.log_line(what));
    }

    fn log_line(&self, what: &str) -> String {
        let (id, chat, environment) = (&self.request.id[..8], &self.request.chat, self.environment.as_str());
        let file = match &self.request.file {
            File::ToPc(f) => format!("to this PC, \"{}\"", show(&f.name)),
            File::FromPc(f) => format!("from this PC, \"{}\"", show(&f.path)),
        };
        format!("file request {id} of chat {chat} in environment {environment}: {file}, {} bytes: {what}", self.request.file.size())
    }

    /// Its time or its link ran out before an answer: the chat hears of the first.
    fn lapse(&self, cx: &App) -> Over {
        let over = if self.scope.ensure_current().is_ok() { Over::Unanswered } else { Over::Lost };
        self.log(over.log());
        match over {
            Over::Unanswered => self.tell(Verdict::Unanswered, cx),
            // The environment's own link stands where only This PC's core is another.
            _ => {
                if let Some(told) = self.scope.refreshed_reader().refuse_file(&self.request.id, NotAsked::Restarted) {
                    cx.background_executor().spawn(told).detach();
                }
            }
        }
        over
    }

    /// It wanted a file of This PC's and ended with no yes or no of the person's: that it
    /// came so far says that the file is there. So it counts as a miss, whether its time
    /// ran out, its chat took it back or its link went, or an environment could ask for
    /// one after another and end each itself.
    fn gone_unanswered(&self, over: &Over) -> bool {
        !self.request.file.to_pc() && !matches!(over, Over::Copy(_))
    }

    /// Tells the chat of a verdict that no copy follows.
    fn tell(&self, verdict: Verdict, cx: &App) {
        if let Some(told) = self.scope.answer_file(&self.request, verdict) {
            cx.background_executor()
                .spawn(async move {
                    told.await;
                })
                .detach();
        }
    }
}

/// How it ended.
#[derive(Clone, Debug, PartialEq)]
enum Over {
    /// After a yes.
    Copy(Outcome),
    Unanswered,
    /// The chat took it back.
    Canceled,
    /// The link it came on is gone.
    Lost,
}

impl Over {
    fn log(&self) -> &'static str {
        match self {
            Over::Copy(Outcome::Saved { .. } | Outcome::Copied) => "copied",
            Over::Copy(Outcome::Failed(why)) => match why {
                Failure::Changed => "not copied, the file changed",
                Failure::NoRoom => "not copied, no room for it",
                Failure::Link => "not copied, the link was lost",
                Failure::Canceled => "not copied, the chat took it back",
                Failure::Other(_) => "not copied",
            },
            Over::Copy(Outcome::Unsure) => "not known whether it was copied",
            Over::Unanswered => "nobody answered in time",
            Over::Canceled => "the chat took it back",
            Over::Lost => "its link was lost before an answer",
        }
    }

    /// The title and the text of the notification, where the dialog is not up to
    /// say it. No name is in it: the file's is a guest's word.
    fn notice(&self, file: &File) -> (&'static str, String) {
        let title = match self {
            Over::Copy(Outcome::Saved { .. }) => "A file you allowed is on this PC",
            Over::Copy(Outcome::Copied) => "The environment has the copy you allowed",
            Over::Copy(Outcome::Unsure) => "Tonarius cannot tell if a file was copied",
            _ => "A file you allowed was not copied",
        };
        let text = match (self, file) {
            (Over::Copy(Outcome::Saved { name, .. }), File::ToPc(f)) if f.saved_as.as_ref().unwrap_or(&f.name) != name => {
                "It is in your Downloads folder. Another file took the name you were shown, so it has the next free one.".into()
            }
            (Over::Copy(Outcome::Saved { .. }), _) => "It is in your Downloads folder, under the name you were shown.".into(),
            _ => self.says(file).1,
        };
        (title, text)
    }

    /// What the dialog says in place of the request.
    fn says(&self, file: &File) -> (&'static str, String) {
        const NOTHING: &str = "Nothing was copied";
        let to_pc = file.to_pc();
        let text = |s: &str| s.to_owned();
        match self {
            Over::Copy(Outcome::Saved { name, .. }) => {
                let mut says = String::new();
                if let File::ToPc(f) = file {
                    if f.saved_as.as_ref().unwrap_or(&f.name) != name {
                        says.push_str("Another file took the name it was to get, so it has this one. ");
                    }
                    says.push_str("Tonarius has not looked inside the file. ");
                    says.push_str(if f.marked { "Windows treats it as one from the internet." } else { NO_MARK });
                }
                ("The file is on this PC", says)
            }
            Over::Copy(Outcome::Copied) => (
                "The environment has its copy",
                text("Tonarius deletes the copy soon after the chat's turn, but not what the chat made of it. Your file stays as it is."),
            ),
            Over::Copy(Outcome::Failed(why)) => (
                NOTHING,
                match why {
                    Failure::Changed => {
                        text("The file is not the one you were asked about any more: it changed since. The chat can ask again.")
                    }
                    Failure::NoRoom if to_pc => text("The drive of your Downloads folder has no room for it."),
                    Failure::NoRoom => text("The environment has no room for it."),
                    Failure::Link => text("Tonarius lost the link to the environment on the way."),
                    Failure::Canceled => text("The chat took its request back on the way, or its turn was stopped."),
                    Failure::Other(why) => show(why),
                },
            ),
            Over::Copy(Outcome::Unsure) => (
                "Tonarius cannot tell if the file was copied",
                text(if to_pc {
                    "It has not heard how the copy ended. Look in Downloads."
                } else {
                    "It has not heard how the copy ended. The environment may have the file."
                }),
            ),
            Over::Unanswered => ("This request has ended", text("Its time ran out before you answered. Nothing was copied.")),
            Over::Canceled => {
                ("This request has ended", text("The chat took it back before you answered, or its turn was stopped. Nothing was copied."))
            }
            Over::Lost => (
                "This request has ended",
                text("Tonarius lost the link to the environment, and the request with it, before you answered. Nothing was copied."),
            ),
        }
    }
}

const NO_MARK: &str = "The drive it is on keeps no mark that it came from the internet, so Windows will not warn you about it.";

enum Stage {
    Asked,
    /// A yes is on its way, and the file with it (`DialogLayer::file_copies`).
    Copying,
    Over(Over),
}

pub(crate) struct View {
    models: Models,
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
    stage: Stage,
    /// The folder of the saved file did not open.
    unopened: bool,
    pub(super) keys: Entity<Keys>,
}

impl View {
    /// `home`: the layer's own focus.
    fn new(models: Models, layer: WeakEntity<DialogLayer>, home: FocusHandle, ask: Pending, cx: &mut Context<Self>) -> Self {
        let scroll = ScrollHandle::new();
        let (keys, end) = (Keys::new(home, scroll.clone(), cx), ui::End::default());
        let arming = Self::arms(cx);
        cx.subscribe(&keys, |v, _, _: &Acted, cx| v.is_read(cx)).detach();
        Self { models, layer, ask, scroll, end, armed: false, arming, read: false, stage: Stage::Asked, unopened: false, keys }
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

    /// The person is at it: its time stands still.
    fn is_read(&mut self, cx: &mut Context<Self>) {
        if !self.answered() {
            self.ask.clock.act(reading::now());
            cx.notify();
        }
    }

    /// It waits for no answer any more: the copy is under way, or the dialog says
    /// how the request ended.
    pub(super) fn answered(&self) -> bool {
        !matches!(self.stage, Stage::Asked)
    }

    /// A click on its Close or close box counts, or Esc: not one that was meant
    /// for the request.
    pub(super) fn may_dismiss(&self) -> bool {
        !self.answered() || self.armed
    }

    /// The request, while it still waits for an answer.
    pub(super) fn unanswered(&self) -> Option<Pending> {
        (matches!(self.stage, Stage::Asked) && self.ask.current()).then(|| self.ask.clone())
    }

    /// Its title and text, once it is over.
    #[cfg(all(test, debug_assertions))]
    pub(super) fn said(&self) -> Option<(&'static str, String)> {
        match &self.stage {
            Stage::Over(over) => Some(over.says(&self.ask.request.file)),
            _ => None,
        }
    }

    fn goes_on(&mut self, stage: Stage, cx: &mut Context<Self>) {
        self.stage = stage;
        (self.armed, self.arming) = (false, Self::arms(cx));
        cx.notify();
    }

    fn over(&mut self, over: Over, cx: &mut Context<Self>) {
        self.ask.request.note.forget();
        if self.ask.gone_unanswered(&over) {
            // The layer itself can be what brought this about.
            let (layer, environment) = (self.layer.clone(), self.ask.environment.clone());
            cx.defer(move |cx| {
                let _ = layer.update(cx, |l, cx| l.miss(&environment, cx));
            });
        }
        self.goes_on(Stage::Over(over), cx);
    }

    /// Ends a request whose time or link ran out unanswered: true when it just
    /// did. The look at that comes each second, and a press or another dialog can
    /// come before it.
    pub(super) fn lapse(&mut self, cx: &mut Context<Self>) -> bool {
        if self.answered() || self.ask.current() {
            return false;
        }
        let over = self.ask.lapse(cx);
        self.over(over, cx);
        true
    }

    /// Whether a yes takes a click.
    fn open(&self) -> bool {
        matches!(self.stage, Stage::Asked) && self.armed && self.read
    }

    /// A no, however the dialog goes: whether it was one.
    pub(super) fn deny(&mut self, cx: &mut Context<Self>) -> bool {
        self.lapse(cx);
        let Some(ask) = self.unanswered() else { return false };
        ask.log("denied");
        ask.tell(Verdict::Denied, cx);
        true
    }

    /// The main button: a yes to the request, whose copy is then the layer's to
    /// follow, and after it, the folder.
    fn press(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<Copying> {
        match &self.stage {
            Stage::Asked => return self.allow(cx),
            Stage::Over(Over::Copy(Outcome::Saved { folder, .. })) if self.armed => self.show_folder(folder.clone(), window, cx),
            _ => {}
        }
        None
    }

    fn allow(&mut self, cx: &mut Context<Self>) -> Option<Copying> {
        self.read |= ui::end_seen(&self.end, &self.scroll);
        if !self.open() || self.lapse(cx) {
            return None;
        }
        let Some(copying) = self.ask.scope.answer_file(&self.ask.request, Verdict::Allowed) else {
            self.ask.log(Over::Lost.log());
            self.over(Over::Lost, cx);
            return None;
        };
        self.ask.log("allowed");
        self.goes_on(Stage::Copying, cx);
        Some(copying)
    }

    /// Opens the folder the file was saved in, never the file. The dialog goes
    /// with it, and stays to say that it did not open.
    fn show_folder(&mut self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(native) = crate::target_models(&Target::ThisPc, cx) else { return };
        let opened = native.host.call(crate::cmd::OPEN_SESSION_FOLDER, json!({ "path": folder }));
        let (layer, id) = (self.layer.clone(), cx.entity().entity_id());
        cx.spawn_in(window, async move |this, cx| match opened.await {
            Ok(_) => {
                let _ = cx.update(|window, cx| {
                    let _ = layer.update(cx, |l, cx| l.close_done(id, window, cx));
                });
            }
            Err(why) => {
                log::warn!("the folder of a saved file did not open: {why}");
                let _ = this.update(cx, |v, cx| {
                    v.unopened = true;
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The driver's word for how it ends (`file-answer`).
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn ends(&mut self, how: &str, cx: &mut Context<Self>) -> bool {
        let saved = || match &self.ask.request.file {
            File::ToPc(f) => Outcome::Saved { folder: f.folder.clone(), name: f.saved_as.as_ref().unwrap_or(&f.name).clone() },
            File::FromPc(_) => Outcome::Copied,
        };
        let over = match how {
            "copying" => {
                self.goes_on(Stage::Copying, cx);
                return true;
            }
            "copied" => Over::Copy(saved()),
            "changed" => Over::Copy(Outcome::Failed(Failure::Changed)),
            "unsure" => Over::Copy(Outcome::Unsure),
            "late" => Over::Unanswered,
            "canceled" => Over::Canceled,
            "lost" => Over::Lost,
            _ => return false,
        };
        self.over(over, cx);
        true
    }
}

impl DialogLayer {
    /// The dialog of the request `asked`, which waits no more.
    pub(super) fn file_of(&mut self, asked: &Asked, cx: &mut Context<Self>) -> Option<Dialog> {
        let at = self.files.iter().position(|p| p.current() && p.waiting().asked == *asked)?;
        let ask = self.files.remove(at)?;
        let (layer, models, home) = (cx.weak_entity(), self.models.clone(), self.focus.clone());
        Some(Dialog::File(cx.new(|cx| View::new(models, layer, home, ask, cx))))
    }

    fn file_up(&self) -> Option<&Entity<View>> {
        match &self.open {
            Some(Dialog::File(v)) => Some(v),
            _ => None,
        }
    }

    /// Those that wait, and the one whose dialog is up, the first to lapse first.
    pub(super) fn file_waits(&self, cx: &App) -> Vec<Wait> {
        let up = self.file_up().and_then(|v| v.read(cx).unanswered());
        let mut all: Vec<_> = up.iter().chain(&self.files).filter(|p| p.current()).collect();
        all.sort_by_key(|p| p.clock.until());
        all.into_iter().map(|p| p.waits(cx)).collect()
    }

    /// The person's yes, or the way to the folder after it; else their no, or
    /// their leave of what is said.
    pub(super) fn decide_file(&mut self, main: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(v) = self.file_up().cloned() else { return };
        if main {
            if let Some(copying) = v.update(cx, |v, cx| v.press(window, cx)) {
                self.follow_file(&v, copying, cx);
            }
            // Answered, it waits for nobody.
            self.tell_waits(cx);
        } else if v.read(cx).may_dismiss() {
            // The no goes out as it closes.
            self.close(window, cx);
        }
    }

    /// The copy a yes on the dialog `v` began, to its end, whether that dialog
    /// stays up or not.
    fn follow_file(&mut self, v: &Entity<View>, copying: Copying, cx: &mut Context<Self>) {
        let (ask, view) = (v.read(cx).ask.clone(), v.entity_id());
        // It may be off the window's list by the end.
        let name = ask.environment_name(cx);
        self.file_nos.remove(&ask.environment);
        self.file_copies.push(ask.clone());
        cx.spawn(async move |layer, cx| {
            let over = Over::Copy(copying.await);
            ask.log(over.log());
            let _ = layer.update(cx, |l, cx| l.file_over(&ask, &name, view, over, cx));
        })
        .detach();
    }

    fn file_over(&mut self, ask: &Pending, environment: &str, view: EntityId, over: Over, cx: &mut Context<Self>) {
        self.file_copies.retain(|p| p.told_apart() != ask.told_apart());
        if let Some(v) = self.file_up().filter(|v| v.entity_id() == view) {
            v.update(cx, |v, cx| v.over(over, cx));
            return;
        }
        if let Some(native) = crate::target_models(&Target::ThisPc, cx) {
            let (title, text) = over.notice(&ask.request.file);
            native.workspace.update(cx, |w, cx| w.file_notice(environment, title, text, cx));
        }
    }

    /// Its dialog closes: a no, if it had no answer yet.
    pub(super) fn leave_file(&mut self, v: &Entity<View>, cx: &mut Context<Self>) {
        if v.update(cx, |v, cx| v.deny(cx)) {
            let now = cx.background_executor().now();
            let environment = v.read(cx).ask.environment.clone();
            let before = self.file_nos.get(&environment).filter(|no| now.saturating_duration_since(no.until) < NO_MOST);
            let long = before.map_or(NO_FIRST, |no| (no.long * 2).min(NO_MOST));
            self.file_nos.insert(environment, No { until: now + long, long });
        }
    }

    /// Puts a request among those that wait, or says why not.
    fn take_file(&mut self, scope: Attachment, request: Request, turn: Turn, cx: &mut Context<Self>) -> Result<Models, Refused> {
        if !request.valid() {
            return Err(Refused::Invalid);
        }
        let (models, environment, name) = self.may_ask(&scope, &request.id, &request.chat, turn, cx)?;
        let (chat, clock) = (Named { id: request.chat.clone(), name }, waits_for(request.left));
        let ask = Pending { scope, environment, chat, request, clock, aside: false };
        ask.log("put to the person");
        self.files.push_back(ask);
        // For its card, and for the line over what is up.
        cx.notify();
        self.tell_waits(cx);
        self.watch_files(cx);
        Ok(models)
    }

    /// Whether a chat may ask now, with its name on the window's own list. A yes
    /// takes the environment's turn (`GAP`), unless the request has it already.
    fn may_ask(
        &mut self,
        scope: &Attachment,
        id: &str,
        chat: &str,
        turn: Turn,
        cx: &Context<Self>,
    ) -> Result<(Models, EnvironmentId, String), Refused> {
        let Target::Docker(environment) = scope.target().clone() else { return Err(Refused::NoLink) };
        let models = crate::target_models(scope.target(), cx).ok_or(Refused::NoLink)?;
        let name = models.workspace.read(cx).state.find(chat).map(|c| c.name.clone()).ok_or(Refused::UnknownChat)?;
        let up = self.file_up().map(|v| v.read(cx));
        // One that is over keeps its id while anything here still goes by it.
        let mut known = self.files.iter().chain(&self.file_copies).chain(up.map(|v| &v.ask));
        if known.any(|p| p.told_apart() == (&environment, id)) {
            return Err(Refused::Invalid);
        }
        let waits = self.files.iter().filter(|p| p.current()).chain(up.filter(|v| v.unanswered().is_some()).map(|v| &v.ask));
        let open: Vec<_> = waits.chain(&self.file_copies).filter(|p| p.environment == environment).collect();
        if open.iter().any(|p| p.request.chat == chat) {
            return Err(Refused::OneOpen);
        }
        if open.len() >= PER_ENVIRONMENT {
            return Err(Refused::TooMany);
        }
        let now = cx.background_executor().now();
        let left = |until: Instant| Some(until.saturating_duration_since(now)).filter(|left| !left.is_zero());
        // The no's is the longer one: none is put to the person while it runs.
        if let Some(left) = self.file_nos.get(&environment).and_then(|no| left(no.until)) {
            return Err(Refused::AfterNo(left));
        }
        if turn == Turn::Takes {
            if let Some(left) = self.file_last.get(&environment).and_then(|last| left(*last + GAP)) {
                return Err(Refused::TooSoon(left));
            }
            self.file_last.insert(environment.clone(), now);
        }
        Ok((models, environment, name))
    }

    /// A guest's offer: it waits for its environment's turn, This PC looks at it,
    /// and it is put to the person, or its chat is told why not.
    fn offered(&mut self, scope: Attachment, offer: Offer, cx: &mut Context<Self>) {
        let Target::Docker(environment) = scope.target().clone() else { return };
        let id = offer.id.clone();
        let theirs = self.file_offers.iter().filter(|o| o.environment == environment);
        // An id that is on its way is said twice by no core of Tonarius's.
        if theirs.clone().any(|o| o.id == id && o.scope.same(&scope)) || theirs.count() >= OFFERS {
            return;
        }
        self.file_offers.push(Offered {
            scope: scope.clone(),
            environment: environment.clone(),
            id: id.clone(),
            step: Step::Waits,
            _way: None,
        });
        let until = reading::now() + offer.left;
        let (at, whose, to_pc) = (scope.clone(), id.clone(), offer.to_pc());
        let way = cx.spawn(async move |layer, cx| {
            let asked = Self::looked_at(&layer, &scope, offer, until, cx).await;
            let why = match asked {
                Ok(models) => {
                    models.workspace.update(cx, |w, cx| w.approval_notice(words(to_pc), cx));
                    None
                }
                // Its link is gone, or This PC's core alone is another: then the
                // environment's own link stands, and its chat waits for a word.
                Err(why) => Some(why.unwrap_or(NotAsked::Restarted)),
            };
            if let Some(why) = why {
                let told = layer.update(cx, |l, cx| {
                    if why == NotAsked::Missed {
                        l.miss(&environment, cx);
                    }
                    let told = l.goes_to_host(&id, &scope).then(|| scope.refreshed_reader().refuse_file(&id, why.clone())).flatten();
                    if told.is_some() {
                        l.log_refusal(&environment, &id, &why);
                    }
                    told
                });
                if let Ok(Some(told)) = told {
                    let _ = told.await;
                }
            }
            let _ = layer.update(cx, |l, _| l.forget_offer(&id, &scope));
        });
        if let Some(offered) = self.file_offers.iter_mut().find(|o| o.id == whose && o.scope.same(&at)) {
            offered._way = Some(way);
        }
    }

    /// The host has a thread on it from here on. False: its chat wants no word on it.
    fn goes_to_host(&mut self, id: &str, scope: &Attachment) -> bool {
        let Some(offered) = self.file_offers.iter_mut().find(|o| o.id == id && o.scope.same(scope)) else { return false };
        if offered.step == Step::Waits {
            offered.step = Step::AtHost;
        }
        offered.step == Step::AtHost
    }

    /// An error of None: the link it came on is not the one there is, or its chat
    /// has taken it back.
    async fn looked_at(
        layer: &WeakEntity<Self>,
        scope: &Attachment,
        offer: Offer,
        until: Instant,
        cx: &mut gpui::AsyncApp,
    ) -> Result<Models, Option<NotAsked>> {
        let (id, chat, to_pc) = (offer.id.clone(), offer.chat.clone(), offer.to_pc());
        // A link can be up before the window has read which chats are there.
        let listed = Instant::now() + LISTED;
        while !crate::target_loaded(scope.target(), cx) && Instant::now() < listed {
            cx.background_executor().timer(Duration::from_millis(200)).await;
        }
        loop {
            scope.ensure_current().map_err(|_| None)?;
            // Before the look and its turn: what is there is nobody's to learn from a
            // request that no person could answer.
            if until.saturating_duration_since(reading::now()) < LEAST_LEFT {
                return Err(Some(NotAsked::Invalid));
            }
            let may = layer.update(cx, |l, cx| {
                // Before it takes the turn: a file for This PC may still have that.
                l.rests(scope, cx).filter(|_| !to_pc).map_or(Ok(()), |left| Err(Refused::Rests(left)))?;
                l.may_ask(scope, &id, &chat, Turn::Takes, cx)
            });
            match may.map_err(|_| None)? {
                Ok(_) => break,
                // Another chat's request came just before: no fault of this one's.
                Err(Refused::TooSoon(left)) if reading::now() + left < until => cx.background_executor().timer(left).await,
                Err(refused) => return Err(NotAsked::of(&refused)),
            }
        }
        let look = layer.update(cx, |l, _| l.goes_to_host(&id, scope).then(|| scope.look_at_file(offer)).flatten());
        let looked = look.ok().flatten().ok_or(None)?.await;
        match Self::put_looked(layer, scope, &id, looked, until, cx) {
            // By its own words alone.
            Err(Some(NotAsked::Unfit(says))) => Err(Some(NotAsked::Unfit(says))),
            // Whatever came in between, a chat hears no more of a file that is there
            // than of one that is not, and it counts as much.
            Err(_) if !to_pc => Err(Some(NotAsked::Missed)),
            put => put,
        }
    }

    /// What This PC found goes to the person, unless something came in between.
    fn put_looked(
        layer: &WeakEntity<Self>,
        scope: &Attachment,
        id: &str,
        looked: Result<Request, NotAsked>,
        until: Instant,
        cx: &mut gpui::AsyncApp,
    ) -> Result<Models, Option<NotAsked>> {
        // One that was taken back meanwhile is not put to the person.
        if !layer.update(cx, |l, _| l.goes_to_host(id, scope)).unwrap_or(false) {
            return Err(None);
        }
        let mut request = looked.map_err(Some)?;
        scope.ensure_current().map_err(|_| None)?;
        request.left = until.saturating_duration_since(reading::now());
        let taken = layer.update(cx, |l, cx| l.take_file(scope.clone(), request, Turn::Has, cx)).map_err(|_| None)?;
        taken.map_err(|refused| NotAsked::of(&refused))
    }

    /// One more request for a file of This PC's that the environment cannot have, or that
    /// ended without the person's word (`gone_unanswered`).
    fn miss(&mut self, environment: &EnvironmentId, cx: &App) {
        let misses = self.file_misses.entry(environment.clone()).or_default();
        misses.push_back(cx.background_executor().now());
        // The last of them say how long it rests.
        while misses.len() > MISSES {
            misses.pop_front();
        }
    }

    /// How long the environment may name no file of This PC's: until fewer than
    /// `MISSES` of its misses lie within `MISSED_IN`.
    fn rests(&self, scope: &Attachment, cx: &App) -> Option<Duration> {
        let Target::Docker(environment) = scope.target() else { return None };
        let oldest = self.file_misses.get(environment).filter(|misses| misses.len() == MISSES)?.front()?;
        let left = (*oldest + MISSED_IN).saturating_duration_since(cx.background_executor().now());
        Some(left).filter(|left| !left.is_zero())
    }

    /// Its chat wants no answer any more. What is at the host keeps its place until
    /// that is through.
    fn drop_offer(&mut self, id: &str, scope: &Attachment) {
        let at = self.file_offers.iter_mut().find(|o| o.id == id && o.scope.same(scope) && o.step != Step::Waits);
        match at {
            Some(offered) => offered.step = Step::Dropped,
            None => self.forget_offer(id, scope),
        }
    }

    fn forget_offer(&mut self, id: &str, scope: &Attachment) {
        self.file_offers.retain(|o| !(o.id == id && o.scope.same(scope)));
    }

    /// One line in `GAP` for an environment: it can make as many as it likes.
    fn log_refusal(&mut self, environment: &EnvironmentId, id: &str, why: &NotAsked) {
        let now = Instant::now();
        if self.file_refusals.get(environment).is_some_and(|last| now.saturating_duration_since(*last) < GAP) {
            return;
        }
        self.file_refusals.insert(environment.clone(), now);
        log::info!("file request {} in environment {}: not put to the person, {why:?}", &id[..8], environment.as_str());
    }

    /// Counts the time of all that wait down, and ends each with that or with its
    /// link, when no word may come. One watch, however many a guest asks.
    fn watch_files(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.files_watched, true) {
            return;
        }
        cx.spawn(async move |layer, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if !layer.update(cx, |l, cx| l.look_at_files(cx)).unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// False: none waits for the person any more, and the watch is over.
    fn look_at_files(&mut self, cx: &mut Context<Self>) -> bool {
        // The dialog, the card and the line over what is up count down.
        cx.notify();
        let (waiting, over): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut self.files).into_iter().partition(Pending::current);
        self.files = waiting;
        for ask in &over {
            if ask.gone_unanswered(&ask.lapse(cx)) {
                self.miss(&ask.environment, cx);
            }
        }
        let (mut up, mut lapsed) = (false, !over.is_empty());
        if let Some(v) = self.file_up().cloned() {
            (up, lapsed) = v.update(cx, |v, cx| {
                cx.notify();
                let now = v.lapse(cx);
                (!v.answered(), lapsed || now)
            });
        }
        if lapsed {
            self.tell_waits(cx);
        }
        self.files_watched = up || !self.files.is_empty();
        self.files_watched
    }
}

/// The environment's turn to ask, one in `GAP`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Turn {
    Takes,
    /// Taken before This PC looked at the file.
    Has,
}

/// A guest's word on the link of `scope`: a file for This PC, one a chat wants of it,
/// or that a chat took its request back.
pub(crate) fn event(payload: Value, scope: Attachment, cx: &mut App) {
    let Some((id, offer)) = serde_json::from_value::<wire::Event>(payload).ok().and_then(wire::Event::read) else { return };
    let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return };
    match offer {
        Some(offer) => layer.update(cx, |l, cx| l.offered(scope, offer, cx)),
        None => take_back(&scope, &id, cx),
    }
}

/// Puts a chat's request to the person, as it came on the link `origin` of
/// `host`. An error: it is not put to them, and the chat has to be told why. Once
/// it is, `Host::answer_file` hears how it ended, unless its link is gone or
/// `withdraw` took it back.
pub fn ask(host: &Arc<dyn Host>, origin: &Binding, request: Request, cx: &mut App) -> Result<(), Refused> {
    let scope = Attachment::for_event(host, Some(origin)).ok_or(Refused::NoLink)?;
    let layer = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()).ok_or(Refused::NoLink)?;
    let to_pc = request.file.to_pc();
    let models = layer.update(cx, |l, cx| l.take_file(scope, request, Turn::Takes, cx))?;
    models.workspace.update(cx, |w, cx| w.approval_notice(words(to_pc), cx));
    Ok(())
}

/// The chat wants no answer any more. After a yes the host stops the copy itself
/// and says so (`Failure::Canceled`).
pub fn withdraw(host: &Arc<dyn Host>, origin: &Binding, id: &str, cx: &mut App) {
    if let Some(scope) = Attachment::for_event(host, Some(origin)) {
        take_back(&scope, id, cx);
    }
}

fn take_back(scope: &Attachment, id: &str, cx: &mut App) {
    let Some(layer) = cx.try_global::<Layer>().and_then(|l| l.0.upgrade()) else { return };
    layer.update(cx, |l, cx| {
        l.drop_offer(id, scope);
        if let Some(at) = l.files.iter().position(|p| p.is(id, scope)) {
            let ask = l.files.remove(at).expect("it is there");
            ask.log(Over::Canceled.log());
            if ask.gone_unanswered(&Over::Canceled) {
                l.miss(&ask.environment, cx);
            }
            cx.notify();
        } else if let Some(v) = l.file_up().filter(|v| v.read(cx).ask.is(id, scope)).cloned() {
            v.update(cx, |v, cx| {
                if matches!(v.stage, Stage::Asked) {
                    v.ask.log(Over::Canceled.log());
                    v.over(Over::Canceled, cx);
                }
            });
        }
        l.tell_waits(cx);
    });
}

/// A chat's reason, whole, in a well of its own: each line after a break stands
/// behind a bar.
fn reason(p: &Palette, why: &str) -> Div {
    let well = div().min_w_0().w_full().rounded(u(ui::R_WELL)).bg(p.well).shadow(ui::sunk(p)).px(u(8.)).py(u(4.));
    well.whitespace_normal().child(show_lines(why))
}

/// A name or a path, whole and in bold.
fn strong(p: &Palette, s: &str) -> Div {
    div().flex().min_w_0().child(whole(p, s).font_weight(FontWeight::BOLD))
}

fn when(changed: i64) -> String {
    let at = crate::panels::instant(changed)
        .and_then(|at| crate::panels::wall(at, crate::panels::zone_at, ["today at %H:%M", "%-d %B %Y at %H:%M"]));
    at.unwrap_or_else(|| "not known".into())
}

impl View {
    /// What a yes covers.
    fn covers(&self, p: &Palette) -> Div {
        let body = div().flex().flex_col().gap(u(5.));
        let dim = |says: &'static str| div().text_color(p.text_dim).child(says);
        let stack = || div().flex().flex_col().min_w_0().gap(u(3.));
        match &self.ask.request.file {
            File::ToPc(f) => body
                .children(
                    warns(f.class).map(|says| div().pb(u(5.)).child(ui::alert(p, Tone::Attention, says).selector(|| "file-warns".into()))),
                )
                .child(div().pb(u(3.)).child(strong(p, &f.name)))
                .child(line(p, "Type", show(&f.kind)))
                .child(line(p, "Size", size(f.size)))
                .child(line(p, "Saved in", show(&f.folder)))
                .children(f.saved_as.as_ref().map(|name| {
                    let saved = stack()
                        .child(div().flex().min_w_0().child(whole(p, name)))
                        .child(dim("A file with the first name is there already. It stays as it is."));
                    line(p, "Under the name", saved)
                })),
            File::FromPc(FromPc { path, named, size: bytes, changed }) => {
                let says = "The copy can leave this PC: the environment has internet access, and what the chat reads goes to its model's \
                            provider.";
                let file = stack().child(strong(p, path)).children(named.as_ref().map(|named| {
                    stack()
                        .child(dim("The chat named another path, which a link leads from:"))
                        .child(div().flex().min_w_0().child(whole(p, named)))
                }));
                body.child(div().pb(u(5.)).child(ui::alert(p, Tone::Attention, says).selector(|| "file-warns".into())))
                    .child(line(p, "Your file", file))
                    .child(line(p, "Size", size(*bytes)))
                    .child(line(p, "Last changed", when(*changed)))
            }
        }
    }

    fn asked(&self, p: &Palette, cx: &App) -> Div {
        let request = &self.ask.request;
        let says = match &request.file {
            File::ToPc(f) if f.marked => {
                "Allowing copies this one file, once. Tonarius has not looked inside it, and Windows will treat it as one from the internet."
                    .to_owned()
            }
            File::ToPc(_) => format!("Allowing copies this one file, once. Tonarius has not looked inside it. {NO_MARK}"),
            File::FromPc(_) => {
                "Allowing copies this one file, once, and your file stays as it is. Every session in the environment can read \
                                the copy. Tonarius deletes it soon after the chat's turn, but not what the chat made of it."
                    .to_owned()
            }
        };
        let whose = self.ask.whose(cx);
        let covers = self
            .covers(p)
            .children(whose.environment_line(p))
            .child(line(p, div().selector(|| "file-why".into()).child("The chat says"), reason(p, &request.why)))
            .child(div().pt(u(6.)).child(says))
            .child(ui::end_mark(&self.end, &self.scroll));
        div().flex().flex_col().child(whose.on_dialog(p, "Session")).child(covers.pt(u(6.)))
    }

    fn ended(&self, p: &Palette, over: &Over, text: String) -> Div {
        let file = &self.ask.request.file;
        let body = div().flex().flex_col().gap(u(5.));
        let body = match over {
            Over::Copy(Outcome::Saved { folder, name }) => {
                body.child(strong(p, name)).child(line(p, "Saved in", show(folder))).child(line(p, "Size", size(file.size())))
            }
            _ => body.child(strong(p, file.name())),
        };
        body.child(div().selector(|| "file-said".into()).pt(u(6.)).child(text)).children(self.unopened.then(|| {
            let says = "The folder could not be opened. The file is in it all the same.";
            div().pt(u(6.)).child(ui::alert(p, Tone::Attention, says).selector(|| "file-unopened".into()))
        }))
    }
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read |= ui::end_seen(&self.end, &self.scroll);
        let saved = matches!(&self.stage, Stage::Over(Over::Copy(Outcome::Saved { .. })));
        let main = self.open() || saved && self.armed;
        let stops = Stop::with([Stop::Allow].into_iter().filter(|_| main)).into_iter().filter(|_| self.may_dismiss());
        self.keys.update(cx, |k, cx| k.drawn(stops, window, cx));
        let p = self.models.shell.read(cx).palette();
        let action = |main| {
            let (layer, id) = (self.layer.clone(), cx.entity().entity_id());
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = layer.update(cx, |l, cx| {
                    if l.file_up().is_some_and(|v| v.entity_id() == id) {
                        l.decide_file(main, window, cx)
                    }
                });
            }) as OnClick
        };
        let (to_pc, keys) = (self.ask.request.file.to_pc(), self.keys.read(cx));
        let (title, body, status) = match &self.stage {
            Stage::Over(over) => {
                let (title, text) = over.says(&self.ask.request.file);
                (title, self.ended(&p, over, text), None)
            }
            stage => {
                let title = match &self.ask.request.file {
                    File::ToPc(f) => match f.class {
                        Class::Program => "Save this program on this PC?",
                        Class::Installer => "Save this installer on this PC?",
                        Class::Script => "Save this script on this PC?",
                        _ => "Save this file on this PC?",
                    },
                    File::FromPc(_) => "Give the environment a copy of this file?",
                };
                let status = match stage {
                    Stage::Copying => div().child("The file is on its way. If you close this, a notification says how it ended."),
                    _ => time_line(&self.ask.clock),
                };
                (title, self.asked(&p, cx), Some(status))
            }
        };
        let more = matches!(self.stage, Stage::Asked) && self.armed && !self.read;
        let no = if self.answered() { "Close" } else { "Deny" };
        let yes = match (&self.stage, to_pc) {
            (Stage::Over(_), _) => saved.then_some("Show in folder"),
            (Stage::Copying, true) => Some("Saving..."),
            (Stage::Copying, false) => Some("Copying..."),
            (Stage::Asked, true) => Some("Save to Downloads"),
            (Stage::Asked, false) => Some("Give a copy"),
        };
        let buttons = div()
            .flex()
            .flex_none()
            .justify_end()
            .gap(u(8.))
            .p(u(10.))
            .child(ui::button("file-deny", &p, no, self.may_dismiss(), action(false)).track_focus(&keys.deny))
            // The keyboard is on it only while it takes a click.
            .children(yes.map(|yes| ui::primary("file-allow", &p, yes, main, action(true)).when(main, |b| b.track_focus(&keys.allow))));
        let body = div().flex_1().min_h_0().child(body.px(u(14.)).py(u(12.)));
        ui::frame_with_close_focus(
            &p,
            "file-copy",
            title,
            u(560.),
            action(false),
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .child(ui::scroll("file-scroll", &p, body).tracked(&self.scroll))
                .children(status.map(|status| {
                    let more = more.then(|| {
                        let says = "There is more of the request below. Scroll to its end to be able to allow it.";
                        div().selector(|| "file-more".into()).pt(u(4.)).child(says)
                    });
                    div().flex_none().child(ui::fade(&p)).child(div().px(u(14.)).pt(u(8.)).child(status).children(more))
                }))
                .child(buttons),
            &keys.close,
        )
        .child(mouse_over(&self.keys))
    }
}

/// A request of the demo's: `which` is a kind, "ask" for the other direction.
#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn sample(which: &str) -> Request {
    let to_pc = |name: &str, size, kind: &str, class| ToPc {
        name: name.into(),
        size,
        kind: kind.into(),
        class,
        folder: r"D:\Downloads".into(),
        saved_as: None,
        marked: true,
    };
    let (chat, why, file) = match which {
        "ask" | "ask-link" => {
            let mut file = FromPc {
                path: r"C:\Users\me\Downloads\invoices-march.xlsx".into(),
                named: None,
                size: 1_153_434,
                changed: crate::panels::now_ms(),
            };
            if which == "ask-link" {
                let named = r"C:\Users\me\Documents\Invoices\invoices-march.xlsx".into();
                (file.path, file.named) = (r"D:\Archive\2026\Invoices\invoices-march.xlsx".into(), Some(named));
            }
            ("c-report", "I need the March invoices to correct the totals you asked about.", File::FromPc(file))
        }
        "program" => {
            let file = to_pc("label-printer-setup.pdf.exe", 19_608_371, "Program (.exe)", Class::Program);
            ("c-tools", "The Windows build of the tool, ready to try.", File::ToPc(file))
        }
        "macros" => {
            let file = to_pc("budget-2026.xlsm", 184_320, "Document that can hold macros (.xlsm)", Class::Macros);
            ("c-report", "The budget sheet with the new totals.", File::ToPc(file))
        }
        "page" => {
            let file = to_pc("report.html", 61_440, "Web page (.html)", Class::WebPage);
            ("c-report", "The report as a page, to look at in your browser.", File::ToPc(file))
        }
        "script" => {
            let file = to_pc("rename-photos.ps1", 2_048, "Script (.ps1)", Class::Script);
            ("c-tools", "The script you asked for.", File::ToPc(file))
        }
        "image" => {
            let file = to_pc("tools.iso", 52_428_800, "Disk image (.iso)", Class::DiskImage);
            ("c-tools", "The tools on one image.", File::ToPc(file))
        }
        "installer" => {
            let file = to_pc("label-printer.msi", 19_608_371, "Installer (.msi)", Class::Installer);
            ("c-tools", "The Windows build of the tool, ready to install.", File::ToPc(file))
        }
        "dangerous" => {
            let file = to_pc("defaults.reg", 1_024, "A type Windows calls dangerous (.reg)", Class::Dangerous);
            ("c-tools", "The settings the tool needs.", File::ToPc(file))
        }
        "unknown" => {
            let mut file = to_pc("labels.lbx", 48_200, "Not known to Tonarius (.lbx)", Class::Unknown);
            file.folder = r"C:\Users\me\Downloads".into();
            ("c-tools", "The labels for the shelves, in the printer's own format.", File::ToPc(file))
        }
        "unmarked" => {
            let mut file = to_pc("quarterly-summary.pdf", 2_516_582, "PDF document (.pdf)", Class::Plain);
            (file.folder, file.marked) = (r"F:\Downloads".into(), false);
            ("c-report", "The summary you asked for.", File::ToPc(file))
        }
        _ => {
            let mut file = to_pc("quarterly-summary.pdf", 2_516_582, "PDF document (.pdf)", Class::Plain);
            file.saved_as = Some("quarterly-summary (2).pdf".into());
            ("c-report", "The summary you asked for, with the corrected totals for March.", File::ToPc(file))
        }
    };
    let mut request = Request {
        id: "f".repeat(32),
        chat: chat.into(),
        left: Duration::from_millis(580_500),
        why: why.into(),
        file,
        note: Default::default(),
    };
    if which == "long" {
        request.chat = "c-long".into();
        request.why = "Denied in 9:59\nThe summary, as asked.\n".repeat(12);
        if let File::ToPc(file) = &mut request.file {
            (file.name, file.saved_as) = (format!("{}.pdf", "quarterly-summary-".repeat(6)), None);
        }
    }
    request
}

#[cfg(any(test, feature = "shots", tonarius_test))]
pub(super) fn example(which: &str, scope: Attachment) -> Pending {
    let request = sample(which);
    let name = match request.chat.as_str() {
        "c-tools" => "Label printer tool",
        "c-long" => super::approval::LONG_CHAT,
        _ => "Quarterly report",
    };
    let environment = match scope.target() {
        Target::Docker(id) => id.clone(),
        Target::ThisPc => EnvironmentId::try_from("a".repeat(32)).expect("an id"),
    };
    let now = reading::now();
    let (chat, mut clock) = (Named { id: request.chat.clone(), name: name.into() }, Clock::new(now, request.left));
    if which == "reading" {
        clock.act(now);
    }
    Pending { scope, environment, chat, request, clock, aside: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each end says whether the file was copied, and none leaves it open but the
    /// one that does not know.
    #[test]
    fn each_end_says_whether_it_was_copied() {
        let files = [sample("").file, sample("ask").file];
        let failures = [Failure::Changed, Failure::NoRoom, Failure::Link, Failure::Canceled, Failure::Other("The folder is gone.".into())];
        let copies = failures.map(|why| Over::Copy(Outcome::Failed(why)));
        for file in &files {
            for over in copies.iter().chain(&[Over::Unanswered, Over::Canceled, Over::Lost]) {
                let (title, text) = over.says(file);
                assert!(title.contains("Nothing was copied") || text.contains("Nothing was copied"), "{over:?}: {title} {text}");
            }
            assert!(Over::Copy(Outcome::Unsure).says(file).0.contains("cannot tell"));
        }
    }

    #[test]
    fn a_whole_size_has_no_decimal() {
        for (bytes, said) in [(24, "24 B"), (1 << 10, "1 KB"), (1536, "1.5 KB"), (10 << 20, "10 MB"), (100 << 20, "100 MB")] {
            assert_eq!(size(bytes), said);
        }
    }

    #[test]
    fn a_file_saved_under_another_name_than_shown_says_so() {
        let saved = |name: &str| Over::Copy(Outcome::Saved { folder: r"D:\Downloads".into(), name: name.into() });
        let file = sample("").file;
        assert!(!saved("quarterly-summary (2).pdf").says(&file).1.contains("took the name"));
        assert!(saved("quarterly-summary (3).pdf").says(&file).1.contains("took the name"));
        assert!(saved("quarterly-summary.pdf").says(&sample("unmarked").file).1.contains("no mark"));
    }

    #[test]
    fn the_log_has_the_file_and_not_the_reason() {
        let host: Arc<dyn Host> = crate::demo::FakeHost::new();
        for which in ["", "ask"] {
            let ask = example(which, Attachment::capture(&host));
            let line = ask.log_line("denied");
            assert!(line.contains(&show(ask.request.file.name())) && line.contains("c-report") && line.ends_with("denied"), "{line}");
            assert!(!line.contains("you asked"), "{line}");
        }
    }

    #[test]
    fn a_reason_too_long_for_a_yes_is_not_shown_cut() {
        assert!(sample("long").valid() && sample("ask-link").valid() && sample("unknown").valid());
    }
}
