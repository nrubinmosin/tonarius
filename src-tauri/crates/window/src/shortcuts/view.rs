//! The page: its sources beside it, and of the one shown whose bindings they
//! are, the search, and the table. What a line says is worked out as
//! something changes, not as it is drawn (`rebuild`).

use super::cli::{self, Clash, Yours};
use super::listen::{Heard, Listen};
use super::mine::{Mine, Takes, mine};
use super::own::{COMMAND, OwnFile, OwnKeys};
use super::reach::{Reach, System, reach};
use super::stroke::{self, Chord, Stroke, shown};
use crate::dto::LinkState;
use crate::host::Attachment;
use crate::identity::Target;
use crate::kit::{self as ui, DropItem, Dropdown, OnClick, Ringed, Segment, Segmented, Tipped, Tone};
use crate::models::Models;
use crate::panels::{PanelLayer, Provider, ask};
use crate::scale::{self, u};
use crate::selector::Selector;
use crate::theme::Palette;
use crate::{Targets, TargetsChanged};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement,
    Render, ScrollHandle, SharedString, Stateful, StatefulInteractiveElement, Styled, Subscription, WeakEntity, Window, div, relative,
};
use gpui_component::input::{InputEvent, InputState};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::rc::Rc;

/// Below it the sources stand over the page in one row.
const NARROW: f32 = 800.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    Tonarius,
    Cli(Provider),
}

impl Source {
    const ALL: [Source; 3] = [Source::Tonarius, Source::Cli(Provider::Claude), Source::Cli(Provider::Codex)];

    fn key(self) -> &'static str {
        match self {
            Source::Tonarius => "tonarius",
            Source::Cli(provider) => provider.key(),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Source::Tonarius => "Tonarius",
            Source::Cli(provider) => provider.label(),
        }
    }

    fn says(self) -> &'static str {
        match self {
            Source::Tonarius => "Window and terminal",
            Source::Cli(_) => "Defaults and your bindings",
        }
    }
}

/// Which of a CLI's lines are up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Show {
    All,
    Yours,
    Clashes,
}

impl Show {
    const ALL: [(Show, &'static str, &'static str); 3] =
        [(Show::All, "all", "All"), (Show::Yours, "yours", "Your bindings"), (Show::Clashes, "clashes", "Clashes")];
}

/// The chat the page was opened over.
struct InChat {
    id: String,
    provider: Provider,
    account: Account,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Account {
    target: Target,
    name: String,
}

const UNREAD: &str = "Your bindings could not be read. These are the defaults.";

/// An account's bindings, or the kind of what came instead. What was said is
/// dropped here: it can be an environment's own, and no log keeps it either.
fn told(answer: Result<Value, String>) -> Result<OwnKeys, &'static str> {
    OwnKeys::read(answer.map_err(|_| "no answer")?).map_err(|_| "an answer the page does not know")
}

/// What is known of the bindings of the account shown.
enum Own {
    /// Nothing is asked: there is no account.
    NoAccount,
    /// The account's place is not up to be asked.
    Away,
    Asking,
    Read(OwnKeys),
    /// No answer, or none this page knows (`told`).
    Failed,
}

/// One CLI's half of the page.
struct Side {
    account: Option<Account>,
    own: Own,
    /// What the last question was asked over.
    scope: Option<Attachment>,
}

/// A line of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub keys: Vec<SharedString>,
    chords: Vec<Chord>,
    pub does: SharedString,
    pub when: SharedString,
    pub badges: Vec<Badge>,
    pub notes: SharedString,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Badge {
    Yours,
    Unbound,
    Unknown,
    Taken,
    Unavailable,
}

impl Badge {
    fn words(self) -> &'static str {
        match self {
            Badge::Yours => "Your binding",
            Badge::Unbound => "Unbound",
            Badge::Unknown => "Not known",
            Badge::Taken => "Taken by Tonarius",
            Badge::Unavailable => "Unavailable here",
        }
    }

    fn fill(self, p: &Palette) -> Option<Hsla> {
        match self {
            Badge::Yours => Some(p.ok),
            Badge::Taken => Some(p.attention),
            // The kit has no orange but Claude Code's own.
            Badge::Unbound | Badge::Unknown | Badge::Unavailable => None,
        }
    }
}

pub struct ShortcutsPanel {
    models: Models,
    layer: WeakEntity<PanelLayer>,
    pub(crate) focus: FocusHandle,
    nav_focus: [FocusHandle; Source::ALL.len()],
    source: Source,
    show: Show,
    mine: Vec<Mine>,
    chat: Option<InChat>,
    sides: [Side; 2],
    search: Entity<InputState>,
    /// The key caught, while the search still says it.
    caught: Option<Chord>,
    listen: Option<Listen>,
    /// The accounts' list is down.
    menu: bool,
    open_failed: Option<String>,
    /// The chords of two keys there are, by their first.
    firsts: HashSet<Stroke>,
    lines: Vec<Line>,
    scroll: ScrollHandle,
    /// The page as a stop of the keyboard's, to scroll it by.
    page: FocusHandle,
    _subs: Vec<Subscription>,
}

fn slot(provider: Provider) -> usize {
    match provider {
        Provider::Claude => 0,
        Provider::Codex => 1,
    }
}

impl ShortcutsPanel {
    pub fn new(models: Models, layer: WeakEntity<PanelLayer>, window: &mut Window, cx: &mut Context<Self>) -> ShortcutsPanel {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search keys, actions or contexts"));
        let subs = vec![
            cx.observe(&models.shell, |_, _, cx| cx.notify()),
            // A place came up or went, or said which accounts it has.
            cx.subscribe(&models.shell, |v, _, _: &TargetsChanged, cx| v.settle(false, cx)),
            cx.observe(&models.workspace, |v, _, cx| v.settle(false, cx)),
            cx.observe_window_activation(window, |v, window, cx| {
                if window.is_window_active() {
                    // Back from the editor, maybe, with the file changed.
                    v.settle(true, cx);
                } else if v.listen.is_some() {
                    // The key's release goes to another window.
                    v.listen = None;
                    cx.notify();
                }
            }),
            cx.on_release(|v, cx| {
                if let Some(listen) = v.listen.take() {
                    listen.outlived(cx);
                }
            }),
            cx.subscribe_in(&search, window, |v, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    v.searched(cx);
                }
            }),
        ];
        let chat = in_chat(&models, cx);
        let side = || Side { account: None, own: Own::NoAccount, scope: None };
        let mut panel = ShortcutsPanel {
            models,
            layer,
            focus: cx.focus_handle(),
            nav_focus: Source::ALL.map(|_| cx.focus_handle()),
            source: Source::Tonarius,
            show: Show::All,
            mine: mine(),
            chat,
            sides: [side(), side()],
            search,
            caught: None,
            listen: None,
            menu: false,
            open_failed: None,
            firsts: HashSet::new(),
            lines: Vec::new(),
            scroll: ScrollHandle::new(),
            page: cx.focus_handle().tab_stop(true),
            _subs: subs,
        };
        panel.settle(false, cx);
        panel.rebuild(cx);
        panel
    }

    fn act(&self, cx: &Context<Self>, f: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> OnClick {
        let this = cx.weak_entity();
        Rc::new(move |window, cx| {
            let _ = this.update(cx, |v, cx| f(v, window, cx));
        })
    }

    pub(crate) fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        if std::mem::take(&mut self.menu) {
            cx.notify();
            return false;
        }
        true
    }

    // ------------------------------------------------------- whose bindings

    /// Every account of `provider` there is to choose, with its place's name.
    fn accounts(provider: Provider, cx: &App) -> Vec<(SharedString, Account)> {
        let Some(targets) = cx.try_global::<Targets>() else { return Vec::new() };
        let of_place = |(place, models): &(String, Models)| {
            let (place, target) = (SharedString::from(place.clone()), models.host.binding().target);
            let listed = models.workspace.read(cx).accounts().unwrap_or_default().iter().filter(|a| a.provider == provider.into());
            listed.map(|a| (place.clone(), Account { target: target.clone(), name: a.name.clone() })).collect::<Vec<_>>()
        };
        targets.0.iter().flat_map(of_place).collect()
    }

    /// An account for each CLI that has none yet, and its bindings asked for
    /// where they were not, or were over a connection that is gone. `again`:
    /// all of them.
    fn settle(&mut self, again: bool, cx: &mut Context<Self>) {
        let mut changed = false;
        for provider in Provider::ALL {
            let side = &mut self.sides[slot(provider)];
            if side.account.is_none() {
                let of_chat = self.chat.as_ref().filter(|chat| chat.provider == provider).map(|chat| chat.account.clone());
                side.account = of_chat.or_else(|| Self::accounts(provider, cx).into_iter().next().map(|(_, account)| account));
                changed |= side.account.is_some();
            }
            let Some(account) = &side.account else { continue };
            let up = crate::target_models(&account.target, cx).is_some_and(|m| m.core.read(cx).link().state == LinkState::Up);
            let stands = side.scope.as_ref().is_some_and(|scope| scope.ensure_current().is_ok());
            if !up {
                if !matches!(side.own, Own::Away) {
                    (side.own, side.scope, changed) = (Own::Away, None, true);
                }
            } else if again || !stands {
                self.ask(provider, cx);
                changed = true;
            }
        }
        if changed {
            self.rebuild(cx);
        }
    }

    fn ask(&mut self, provider: Provider, cx: &mut Context<Self>) {
        let side = &self.sides[slot(provider)];
        let Some(account) = side.account.clone() else { return };
        let Some(models) = crate::target_models(&account.target, cx) else { return };
        let scope = Attachment::capture(&models.host);
        let session = self.of_chat(provider, &account).map(|chat| chat.id.clone());
        let answer = ask::<Value>(&scope, COMMAND, json!({ "provider": provider, "name": account.name, "session": session }));
        let side = &mut self.sides[slot(provider)];
        // What was read stays up while it is read once more.
        if !matches!(side.own, Own::Read(_)) || side.scope.as_ref().is_none_or(|asked| !asked.same(&scope)) {
            side.own = Own::Asking;
        }
        side.scope = Some(scope.clone());
        cx.spawn(async move |this, cx| {
            let got = told(answer.await);
            let _ = this.update(cx, |v, cx| {
                let side = &mut v.sides[slot(provider)];
                if side.account.as_ref() != Some(&account) || scope.ensure_current().is_err() {
                    return;
                }
                side.own = match got {
                    Ok(keys) => Own::Read(keys),
                    Err(why) => {
                        log::warn!("the bindings of a {} account were not read: {why}", provider.label());
                        Own::Failed
                    }
                };
                v.rebuild(cx);
            });
        })
        .detach();
    }

    fn of_chat(&self, provider: Provider, account: &Account) -> Option<&InChat> {
        self.chat.as_ref().filter(|chat| chat.provider == provider && chat.account == *account)
    }

    fn pick(&mut self, provider: Provider, account: Account, cx: &mut Context<Self>) {
        (self.menu, self.open_failed) = (false, None);
        self.sides[slot(provider)] = Side { account: Some(account), own: Own::Away, scope: None };
        self.settle(false, cx);
    }

    fn open_file(&mut self, path: String, cx: &mut Context<Self>) {
        self.open_failed = None;
        let answer = self.models.host.call(crate::host::cmd::OPEN_TEXT_FILE_EDITOR, json!({ "path": path }));
        cx.spawn(async move |this, cx| {
            let Err(why) = answer.await else { return };
            let _ = this.update(cx, |v, cx| {
                v.open_failed = Some(why);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ------------------------------------------------------------ the lines

    fn system(&self, provider: Provider) -> System {
        match self.sides[slot(provider)].account.as_ref().map(|account| &account.target) {
            Some(Target::Docker(_)) => System::Linux,
            _ => System::HERE,
        }
    }

    fn cli_rows(&self, provider: Provider) -> Vec<cli::Row> {
        let own = match &self.sides[slot(provider)].own {
            Own::Read(keys) => cli::read(&keys.file),
            _ => &[],
        };
        cli::rows(provider, own, self.system(provider), &self.mine)
    }

    /// The key the search is for: caught, or typed as one.
    fn key(&self, cx: &App) -> Option<Chord> {
        let text = self.search.read(cx).value();
        match &self.caught {
            Some(caught) if shown(caught) == text.as_ref() => Some(caught.clone()),
            _ => typed(&text),
        }
    }

    fn rebuild(&mut self, cx: &mut Context<Self>) {
        let rows = Provider::ALL.map(|provider| (provider, self.cli_rows(provider)));
        self.firsts = rows
            .iter()
            .flat_map(|(_, rows)| rows.iter().flat_map(|row| &row.chords))
            .filter(|chord| chord.len() > 1)
            .map(|chord| chord[0].clone())
            .collect();
        let text = self.search.read(cx).value().to_lowercase();
        let key = self.key(cx);
        self.lines = if let Some(key) = &key {
            let here = |line: &Line| line.chords.iter().any(|chord| chord.starts_with(key));
            let ours = self.mine.iter().map(|row| of_mine(row, true));
            let theirs = rows.into_iter().flat_map(|(provider, rows)| rows.into_iter().map(move |row| of_cli(row, Some(provider))));
            ours.chain(theirs).filter(here).collect()
        } else {
            let all: Vec<Line> = match self.source {
                Source::Tonarius => self.mine.iter().map(|row| of_mine(row, false)).collect(),
                Source::Cli(shown) => {
                    let rows = rows.into_iter().filter(|(provider, _)| *provider == shown).flat_map(|(_, rows)| rows);
                    let rows = rows.filter(|row| match self.show {
                        Show::All => true,
                        Show::Yours => row.yours.is_some(),
                        Show::Clashes => row.clash.is_some(),
                    });
                    rows.map(|row| of_cli(row, None)).collect()
                }
            };
            all.into_iter().filter(|line| line.has(&text)).collect()
        };
        cx.notify();
    }

    fn searched(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value();
        if self.caught.as_ref().is_some_and(|caught| shown(caught) != text.as_ref()) {
            self.caught = None;
        }
        self.rebuild(cx);
    }

    fn look_for(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        let text = shown(&chord);
        self.caught = Some(chord);
        self.search.update(cx, |field, cx| field.set_value(text, window, cx));
        self.scroll.set_offset(Default::default());
        self.rebuild(cx);
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.caught = None;
        self.search.update(cx, |field, cx| {
            field.set_value("", window, cx);
            field.focus(window, cx);
        });
        self.rebuild(cx);
    }

    pub(crate) fn go(&mut self, source: Source, cx: &mut Context<Self>) {
        (self.source, self.show, self.menu, self.open_failed) = (source, Show::All, false, None);
        self.scroll.set_offset(Default::default());
        self.rebuild(cx);
    }

    pub(crate) fn set_show(&mut self, show: Show, cx: &mut Context<Self>) {
        self.show = show;
        self.rebuild(cx);
    }

    // ---------------------------------------------------------- Press a key…

    pub(crate) fn start_listening(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = false;
        let (ear, cancel) = (cx.focus_handle(), cx.focus_handle());
        ear.focus(window, cx);
        let (this, own) = (cx.weak_entity(), window.window_handle());
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle() == own && this.update(cx, |v, cx| v.hear(&event.keystroke, window, cx)).unwrap_or(false) {
                cx.stop_propagation();
            }
        });
        self.listen = Some(Listen::new(keys, ear, cancel, cx));
        cx.notify();
    }

    /// Whether the key is the page's.
    fn hear(&mut self, ks: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(listen) = &mut self.listen else { return false };
        let firsts = &self.firsts;
        match listen.hear(ks, |stroke| firsts.contains(stroke), window, cx) {
            Heard::Not => {
                if listen.over || !listen.has_keyboard(window) {
                    self.listen = None;
                    cx.notify();
                }
                return false;
            }
            Heard::Nothing => {}
            Heard::First(chord) => self.look_for(chord, window, cx),
            Heard::Caught(chord) => {
                self.look_for(chord, window, cx);
                self.end_listening(window, cx);
            }
            Heard::End => self.end_listening(window, cx),
        }
        cx.notify();
        true
    }

    fn end_listening(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(listen) = &mut self.listen {
            listen.over = true;
        }
        self.listen.take_if(|listen| listen.done());
        self.search.update(cx, |field, cx| field.focus(window, cx));
        cx.notify();
    }

    fn listens(&self) -> bool {
        self.listen.as_ref().is_some_and(|listen| !listen.over)
    }

    // -------------------------------------------------------------- drawing

    fn sources(&self, p: &Palette, tips: bool, narrow: bool, cx: &Context<Self>) -> Div {
        if narrow {
            let row = Source::ALL.into_iter().zip(&self.nav_focus).fold(Segmented::new(), |row, (source, _)| {
                row.segment(Segment {
                    id: format!("shortcuts-{}", source.key()),
                    label: source.label().into(),
                    on: source == self.source,
                    tip: None,
                    on_click: self.act(cx, move |v, _, cx| v.go(source, cx)),
                })
            });
            return div()
                .flex()
                .child(row.keyboard().tracked(self.nav_focus.iter().map(|f| f.clone().tab_stop(true)).collect()).render(p, tips));
        }
        let rows = Source::ALL.into_iter().zip(&self.nav_focus).map(|(source, focus)| {
            let (chosen, id) = (source == self.source, format!("shortcuts-{}", source.key()));
            let selector = id.clone();
            ui::list::row_for(p, chosen, focus)
                .h(u(41.))
                .child(ui::list::two_lines(p, chosen, source.label(), None::<Div>, source.says()))
                .id(SharedString::from(id))
                .selector(move || selector.clone())
                .track_focus(&focus.clone().tab_stop(true))
                .tip(tips, p, vec![source.label().into(), source.says().into()])
                .on_click(cx.listener(move |v, _, _, cx| v.go(source, cx)))
        });
        let col = div().size_full().flex().flex_col().py(u(4.)).children(rows);
        ui::inset(p, ui::scroll("shortcuts-list", p, col)).flex_none().w(u(240.))
    }

    /// The account the page shows the bindings of, to choose another by.
    fn chooser(&self, provider: Provider, p: &Palette, tips: bool, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let now = self.sides[slot(provider)].account.as_ref()?;
        let mut all = Self::accounts(provider, cx);
        if !all.iter().any(|(_, account)| account == now) {
            let place = crate::target_name(&now.target, cx).unwrap_or("Unavailable").to_owned();
            all.insert(0, (place.into(), now.clone()));
        }
        let place = all.iter().find(|(_, account)| account == now).map(|(place, _)| place.clone()).unwrap_or_default();
        let several = cx.try_global::<Targets>().is_some_and(|targets| targets.0.len() > 1);
        let items = all.into_iter().map(|(place, account)| DropItem {
            label: account.name.clone().into(),
            chosen: account == *now,
            enabled: true,
            group: several.then_some(place),
            pick: self.act(cx, move |v, _, cx| v.pick(provider, account.clone(), cx)),
        });
        let set = |open: bool| {
            self.act(cx, move |v, _, cx| {
                v.menu = open && !v.menu;
                cx.notify();
            })
        };
        let chooser = Dropdown {
            id: "shortcuts-account".into(),
            face: format!("{} · {place}", now.name).into(),
            open: self.menu,
            enabled: true,
            width: u(240.),
            items: items.collect(),
            on_toggle: set(true),
            on_close: set(false),
        };
        Some(chooser.render_fitted(p, u(240.), tips).focusable().tab_stop(true))
    }

    /// Whose defaults, and what was made of the person's file, over the search.
    fn about(&self, p: &Palette, cx: &Context<Self>) -> Vec<AnyElement> {
        let Source::Cli(provider) = self.source else {
            return vec![ui::bold("Tonarius shortcuts are fixed. In a chat, some keys go to Tonarius first.", p.text).into_any_element()];
        };
        let side = &self.sides[slot(provider)];
        let mut all =
            vec![div().child(ui::bold(&self.version_line(provider), p.text)).selector(|| "shortcuts-version".into()).into_any_element()];
        let again = || {
            let again = self.act(cx, move |v, _, cx| {
                v.ask(provider, cx);
                cx.notify();
            });
            ui::Button::new("shortcuts-again", "Try again").small().on_click_rc(again).render(p).focusable().tab_stop(true)
        };
        let here = side.account.as_ref().is_some_and(|account| account.target == Target::ThisPc);
        let open = |path: &str| {
            let path = path.to_owned();
            let open = self.act(cx, move |v, _, cx| v.open_file(path.clone(), cx));
            here.then(|| ui::Button::new("shortcuts-open", "Open file").small().on_click_rc(open).render(p).focusable().tab_stop(true))
        };
        let trouble = |text: String, buttons: Vec<Option<Stateful<Div>>>| {
            let words = div().flex_1().min_w(u(200.)).child(text);
            let line = div().flex().flex_wrap().items_center().gap(u(8.)).child(words).children(buttons.into_iter().flatten());
            ui::alert_content(p, Tone::Trouble, line).selector(|| "shortcuts-trouble".into()).into_any_element()
        };
        let said = |text: String| ui::well(p, div().truncate().child(text)).selector(|| "shortcuts-own".into()).into_any_element();
        match &side.own {
            Own::NoAccount => all.push(said(format!("There is no {} account yet. These are the defaults.", provider.label()))),
            Own::Away => {
                let place = side.account.as_ref().and_then(|account| crate::target_name(&account.target, cx)).unwrap_or("Its environment");
                all.push(said(format!("{place} is not connected, so its bindings cannot be read. These are the defaults.")));
            }
            Own::Asking => all.push(said("Reading your bindings…".into())),
            Own::Failed => all.push(trouble(UNREAD.into(), vec![Some(again())])),
            Own::Read(OwnKeys { file: OwnFile::Missing, .. }) => all.push(said("You have no bindings of your own.".into())),
            Own::Read(OwnKeys { file: OwnFile::Unread { why }, path, .. }) => {
                let file = path.rsplit(['/', '\\']).next().unwrap_or_default();
                let text = format!("Tonarius does not show your bindings from {file}: {}. These are the defaults.", sentence(why));
                all.push(trouble(text, vec![open(path), Some(again())]));
            }
            Own::Read(OwnKeys { file: OwnFile::Read { bindings, .. }, .. }) if bindings.is_empty() => {
                all.push(said("You have no bindings of your own.".into()));
            }
            Own::Read(OwnKeys { file: OwnFile::Read { bindings, cut }, path, .. }) => {
                let account = side.account.as_ref().and_then(|account| crate::target_models(&account.target, cx));
                let paths = account.map_or_else(|| self.models.host.session_paths(), |models| models.host.session_paths());
                let title = div().flex_none().font_weight(FontWeight::BOLD).text_color(p.text).child("Your bindings");
                let line = div().flex().items_center().min_w_0().w_full().gap(u(8.)).child(title);
                let line = line.child(ui::target_path(p, paths, path).flex_1()).children(open(path));
                all.push(ui::well(p, line).h(u(30.)).selector(|| "shortcuts-own".into()).into_any_element());
                if *cut {
                    let text = format!("The file holds more: the first {} are shown.", bindings.len());
                    all.push(ui::note(p, text).into_any_element());
                }
            }
        }
        if let Some(why) = &self.open_failed {
            all.push(ui::alert(p, Tone::Trouble, format!("The file did not open: {}.", sentence(why))).into_any_element());
        }
        if provider == Provider::Codex {
            all.push(ui::note(p, "A project's own config, a profile or a launch option may change these keys too.").into_any_element());
        }
        all
    }

    pub(crate) fn version_line(&self, provider: Provider) -> String {
        let of = cli::version(provider);
        let side = &self.sides[slot(provider)];
        let chat = side.account.as_ref().and_then(|account| self.of_chat(provider, account));
        let runs = match (&side.own, chat) {
            (Own::Read(OwnKeys { chat_version: Some(runs), .. }), Some(_)) if runs == of => " This chat runs the same version.".into(),
            (Own::Read(OwnKeys { chat_version: Some(runs), .. }), Some(_)) => format!(" This chat runs {runs}. Some defaults may differ."),
            _ => String::new(),
        };
        format!("**Defaults as of {of}.**{runs}")
    }

    fn search_row(&self, p: &Palette, cx: &Context<Self>) -> Div {
        let clear = (!self.search.read(cx).value().is_empty()).then(|| {
            let clear = self.act(cx, |v, window, cx| v.clear(window, cx));
            ui::button("shortcuts-clear", p, "Clear", true, clear).focusable().tab_stop(true)
        });
        let press = self.act(cx, |v, window, cx| v.start_listening(window, cx));
        let press = ui::Button::new("shortcuts-press", "Press a key…").on(self.listens()).on_click_rc(press).render(p);
        div()
            .flex()
            .items_center()
            .gap(u(8.))
            .child(ui::field(p, &self.search, true).flex_1().selector(|| "shortcuts-search".into()))
            .children(clear)
            .child(press.focusable().tab_stop(true))
    }

    fn listening_box(&self, p: &Palette, cx: &Context<Self>) -> Option<AnyElement> {
        let listen = self.listen.as_ref().filter(|listen| !listen.over)?;
        let (title, text) = match &listen.first {
            None => (
                "Press a key or chord".to_owned(),
                "For a chord, press both parts in order. Tab moves to Cancel, and Esc ends this: to look those two up, type Tab or Esc in the search."
                    .to_owned(),
            ),
            Some(first) => (format!("{} begins a chord", first.shown()), "Press its second key, or Esc to stay with the first.".to_owned()),
        };
        let cancel = self.act(cx, |v, window, cx| v.end_listening(window, cx));
        let cancel = ui::button("shortcuts-cancel", p, "Cancel", true, cancel).track_focus(&listen.cancel);
        let card = ui::card(p)
            .gap(u(6.))
            .child(div().font_weight(FontWeight::BOLD).child(title))
            .child(div().child(text))
            .child(div().flex().child(cancel))
            .selector(|| "shortcuts-listening".into())
            .track_focus(&listen.ear);
        Some(card.into_any_element())
    }

    /// What the lines are, and which of a CLI's.
    fn heading(&self, key: Option<&Chord>, p: &Palette, tips: bool, cx: &Context<Self>) -> Div {
        let bold = |text: String| div().font_weight(FontWeight::BOLD).child(text);
        let line = div().flex().flex_wrap().items_center().gap(u(6.)).min_h(u(26.));
        if let Some(key) = key {
            let n = self.lines.len();
            let count = format!("{n} {} for", if n == 1 { "match" } else { "matches" });
            return line
                .child(bold(count))
                .child(ui::quoted(p, shown(key)).font_weight(FontWeight::BOLD))
                .child(bold("· All sources".into()));
        }
        let Source::Cli(_) = self.source else { return line.child(bold("All Tonarius shortcuts".into())) };
        let shows = Show::ALL.into_iter().fold(Segmented::new().keyboard(), |row, (show, key, label)| {
            row.segment(Segment {
                id: format!("shortcuts-show-{key}"),
                label: label.into(),
                on: show == self.show,
                tip: None,
                on_click: self.act(cx, move |v, _, cx| v.set_show(show, cx)),
            })
        });
        line.justify_between().child(bold("Bindings".into())).child(shows.render(p, tips))
    }

    /// What a chat gets of the key looked for, where it is not the key itself.
    pub(crate) fn arrives(&self, key: &[Stroke]) -> Option<String> {
        let [stroke] = key else { return None };
        let says = Provider::ALL.map(|provider| match reach(&self.mine, stroke, provider, self.system(provider)) {
            Reach::As(other) => Some(format!("arrives as {}", other.shown())),
            Reach::Never => Some("does not arrive: this terminal has no way to send it".into()),
            Reach::Sent | Reach::SentUnless(_) | Reach::Taken(_) => None,
        });
        match says {
            [None, None] => None,
            [Some(claude), Some(codex)] if claude == codex => Some(format!("In a chat this key {claude}.")),
            says => {
                let each = says
                    .into_iter()
                    .zip(Provider::ALL)
                    .filter_map(|(says, provider)| Some(format!("In {} this key {}.", provider.label(), says?)));
                Some(each.collect::<Vec<_>>().join(" "))
            }
        }
    }

    fn table(&self, p: &Palette) -> Div {
        let cell = |width: f32| div().w(relative(width)).flex_none().min_w_0().px(u(8.));
        let head = [("Key", KEY), ("Does", DOES), ("When", WHEN), ("Notes", NOTES)];
        let head =
            div().flex().py(u(6.)).bg(p.well).font_weight(FontWeight::BOLD).children(head.map(|(name, width)| cell(width).child(name)));
        let rows = self.lines.iter().enumerate().map(|(i, line)| {
            let keys = div().flex().flex_wrap().gap(u(5.)).children(line.keys.iter().map(|key| cap(p, key.clone())));
            let badges = line.badges.iter().map(|badge| ui::badge(p, badge.fill(p), badge.words()));
            let notes = div().flex().flex_wrap().items_center().gap(u(6.)).children(badges);
            let notes = notes.when(!line.notes.is_empty(), |d| d.child(div().min_w_0().child(line.notes.clone())));
            div()
                .flex()
                .items_start()
                .py(u(6.))
                .when(i % 2 == 1, |d| d.bg(p.raise.opacity(0.4)))
                .child(cell(KEY).child(keys))
                .child(cell(DOES).font_weight(FontWeight::BOLD).child(line.does.clone()))
                .child(cell(WHEN).child(line.when.clone()))
                .child(cell(NOTES).child(notes))
        });
        let table = div().flex().flex_col().flex_none().overflow_hidden().rounded(u(ui::R_CARD)).bg(p.surface).shadow(ui::card_shadow(p));
        table.child(head).children(rows)
    }

    fn empty(&self, p: &Palette, key: bool, cx: &Context<Self>) -> Div {
        let text = self.search.read(cx).value();
        let (title, hint) = match (text.is_empty(), self.show) {
            (false, _) if key => ("Nothing uses this key".into(), "Tonarius, Claude Code and Codex have no shortcut on it."),
            (false, _) => (format!("No shortcuts match “{}”", super::own::plain(&text)), "Try a key name or a shorter search."),
            (true, Show::Yours) => ("You have no bindings of your own here".into(), "The defaults are under All."),
            (true, _) => ("No clashes".into(), "Every key here reaches the chat."),
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(u(4.))
            .py(u(24.))
            .selector(|| "shortcuts-empty".into())
            .child(div().font_weight(FontWeight::BOLD).child(title))
            .child(ui::note(p, hint))
    }

    /// For the tests: the lines as they stand.
    #[cfg(test)]
    pub(crate) fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// How far the page is scrolled, and whether the keyboard is on it.
    #[cfg(test)]
    pub(crate) fn scrolled(&self, window: &Window) -> (gpui::Pixels, bool) {
        (-self.scroll.offset().y, self.page.is_focused(window))
    }

    /// What is said where an account's file gave no bindings.
    #[cfg(test)]
    pub(crate) fn trouble(&self, provider: Provider) -> Option<String> {
        match &self.sides[slot(provider)].own {
            Own::Failed => Some(UNREAD.into()),
            Own::Read(OwnKeys { file: OwnFile::Unread { why }, .. }) => Some(why.clone()),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(crate) fn said(&self, cx: &App) -> String {
        self.search.read(cx).value().to_string()
    }

    /// The driver's lines: `shortcuts tonarius|claude|codex`, `shortcuts-find
    /// <text>`, `shortcuts-key <key>` as if it were caught, `shortcuts-press`
    /// (Press a key…), `shortcuts-show all|yours|clashes`, `shortcuts-accounts`
    /// (their list down), `shortcuts-account <place>/<name>`.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(crate) fn drive(&mut self, verb: &str, rest: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match (verb, self.source) {
            ("shortcuts", _) => {
                let source = Source::ALL.into_iter().find(|source| source.key() == rest);
                source.map(|source| self.go(source, cx)).is_some()
            }
            ("shortcuts-find", _) => {
                self.search.update(cx, |field, cx| field.set_value(rest.to_owned(), window, cx));
                self.searched(cx);
                true
            }
            ("shortcuts-key", _) => {
                let Ok(ks) = gpui::Keystroke::parse(rest.to_owned().leak()) else { return false };
                self.look_for(vec![Stroke::pressed(&ks)], window, cx);
                true
            }
            ("shortcuts-press", _) => {
                self.start_listening(window, cx);
                true
            }
            ("shortcuts-show", _) => {
                let show = Show::ALL.into_iter().find(|(_, key, _)| *key == rest);
                show.map(|(show, ..)| self.set_show(show, cx)).is_some()
            }
            ("shortcuts-accounts", Source::Cli(_)) => {
                self.menu = true;
                cx.notify();
                true
            }
            ("shortcuts-account", Source::Cli(provider)) => {
                let all = Self::accounts(provider, cx);
                let account = all.into_iter().find(|(place, account)| format!("{place}/{}", account.name) == rest);
                account.map(|(_, account)| self.pick(provider, account, cx)).is_some()
            }
            _ => false,
        }
    }
}

const KEY: f32 = 0.26;
const DOES: f32 = 0.25;
const WHEN: f32 = 0.16;
const NOTES: f32 = 0.33;

/// A key in its box, in the table. One longer than the column is at its
/// narrowest, as anything can stand in a key's place in a file, takes the
/// column's width and breaks over lines.
fn cap(p: &Palette, key: SharedString) -> Div {
    let long = key.chars().count() > 16;
    let text = div().when(long, |d| d.flex_1().min_w_0()).child(key);
    ui::quoted(p, text).font_weight(FontWeight::BOLD).when(long, |d| d.w_full().h_auto().whitespace_normal())
}

/// Whether the page, with the keyboard on it, scrolls by the key.
pub(super) fn scrolls(key: &gpui::Keystroke) -> bool {
    !key.modifiers.modified() && ui::is_scroll_key(&key.key)
}

/// The end of a reason, without the full stop the page's own sentence has.
fn sentence(why: &str) -> &str {
    why.trim_end().trim_end_matches('.')
}

fn in_chat(native: &Models, cx: &App) -> Option<InChat> {
    let place = native.workspace.read(cx).boards(cx).home_chat()?.clone();
    let target = place.target();
    let models = crate::target_models(&target, cx)?;
    let chat = models.workspace.read(cx).state.find(place.id())?;
    let provider = Provider::ALL.into_iter().find(|provider| chat.provider == (*provider).into())?;
    Some(InChat { id: chat.id.clone(), provider, account: Account { target, name: chat.account.clone() } })
}

/// `text` as a key to look for, where it can be nothing else: one with a
/// modifier, or by a name that is no word for what a key does.
fn typed(text: &str) -> Option<Chord> {
    let text = text.trim();
    let chord = stroke::claude(text).or_else(|| stroke::codex(text))?;
    let named = |stroke: &Stroke| {
        stroke.ctrl
            || stroke.alt
            || stroke.cmd
            || matches!(stroke.key.as_str(), "enter" | "escape" | "tab" | "backspace" | "pageup" | "pagedown")
            || stroke.key.len() > 1 && stroke.key.starts_with('f')
    };
    named(&chord[0]).then_some(chord)
}

fn of_mine(row: &Mine, among_all: bool) -> Line {
    let notes = match row.takes {
        _ if !row.note.is_empty() => row.note,
        Takes::Always if among_all => "Tonarius takes this key in a chat",
        _ if among_all => "",
        _ => "Fixed",
    };
    Line {
        keys: match &row.shown {
            Some(run) => vec![run.clone().into()],
            None => row.keys.iter().map(|key| key.shown().into()).collect(),
        },
        chords: row.keys.iter().map(|key| vec![key.clone()]).collect(),
        does: row.does.into(),
        when: if among_all { format!("Tonarius · {}", row.when).into() } else { row.when.into() },
        badges: Vec::new(),
        notes: notes.into(),
    }
}

/// `among_all`: the CLI, named where the sources stand in one table.
fn of_cli(row: cli::Row, among_all: Option<Provider>) -> Line {
    let yours = row.yours.map(|yours| match yours {
        Yours::Bound => Badge::Yours,
        Yours::Unbound => Badge::Unbound,
        Yours::Unknown => Badge::Unknown,
    });
    let clash = row.clash.map(|clash| match clash {
        Clash::Taken => Badge::Taken,
        Clash::Unavailable => Badge::Unavailable,
    });
    let badges: Vec<Badge> = yours.into_iter().chain(clash).collect();
    let notes = if badges.is_empty() && row.notes.is_empty() { "Default".into() } else { row.notes.join(". ").replace("..", ".") };
    Line {
        keys: row.keys.into_iter().map(Into::into).collect(),
        chords: row.chords,
        does: row.does.into(),
        when: among_all.map_or_else(|| row.when.clone(), |provider| format!("{} · {}", provider.label(), row.when)).into(),
        badges,
        notes: notes.into(),
    }
}

impl Line {
    /// Whether every word of `text`, in small letters, is somewhere on it.
    fn has(&self, text: &str) -> bool {
        let keys = self.keys.iter().chain([&self.does, &self.when, &self.notes]).map(|part| part.as_ref());
        let all = keys.chain(self.badges.iter().map(|badge| badge.words())).collect::<Vec<_>>().join("\n").to_lowercase();
        text.split_whitespace().all(|word| all.contains(word))
    }
}

impl Render for ShortcutsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The keyboard went elsewhere, by a click or a dialog that came up.
        if self.listens() && self.listen.as_ref().is_some_and(|listen| !listen.has_keyboard(window)) {
            self.listen = None;
        }
        let p = self.models.shell.read(cx).palette();
        let (tips, narrow) = (ui::tips_on(window), scale::width(window) < NARROW);
        let key = self.key(cx);
        let close = self.act(cx, |v, _, cx| {
            let _ = v.layer.update(cx, |layer, cx| layer.close(cx));
        });
        let title = div().flex_1().min_w_0().truncate().text_size(u(14.)).font_weight(FontWeight::BOLD).child(self.source.label());
        let chooser = match self.source {
            Source::Cli(provider) => self.chooser(provider, &p, tips, cx),
            Source::Tonarius => None,
        };
        let arrives = key.as_ref().and_then(|key| self.arrives(key)).map(|text| ui::note(&p, text).selector(|| "shortcuts-arrives".into()));
        let area = div()
            .size_full()
            .flex()
            .flex_col()
            .gap(u(8.))
            .px(u(4.))
            .pb(u(6.))
            .children(narrow.then(|| self.sources(&p, tips, true, cx)))
            .child(div().flex().flex_none().items_center().gap(u(8.)).min_h(u(26.)).child(title).children(chooser))
            .children(self.about(&p, cx).into_iter().map(|part| div().flex_none().child(part)))
            .child(self.search_row(&p, cx).flex_none())
            .children(self.listening_box(&p, cx))
            .child(self.heading(key.as_ref(), &p, tips, cx).flex_none())
            .children(arrives)
            .child(if self.lines.is_empty() { self.empty(&p, key.is_some(), cx) } else { self.table(&p) });
        let menu_up = self.menu;
        let dismiss = self.act(cx, |v, _, cx| {
            v.menu = false;
            cx.notify();
        });
        let page = div()
            .id("shortcuts-page-body")
            .track_focus(&self.page)
            .ring_inside(&p, ui::R_WELL)
            .on_key_down(cx.listener(|v, event: &gpui::KeyDownEvent, window, cx| {
                // What the field and the buttons have no use for comes by here too.
                if v.page.is_focused(window) && scrolls(&event.keystroke) {
                    ui::scroll_key(&v.scroll, &event.keystroke.key);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .flex_1()
            .min_w_0()
            .min_h_0()
            // The list of accounts is drawn over the page and would stay where
            // it was.
            .on_scroll(move |_, window, cx| {
                if menu_up {
                    dismiss(window, cx);
                }
            })
            .child(ui::scroll("shortcuts-scroll", &p, area).tracked(&self.scroll));
        let body = div()
            .flex()
            .flex_1()
            .min_h_0()
            .p(u(if narrow { 8. } else { 10. }))
            .gap(u(10.))
            .children((!narrow).then(|| self.sources(&p, tips, false, cx)))
            .child(page);
        ui::frame(&p, "shortcuts", "Shortcuts", u(1100.), close, body).h(u(1080.)).relative().track_focus(&self.focus).capture_key_up(
            cx.listener(|v, event: &gpui::KeyUpEvent, _, cx| {
                if let Some(listen) = &mut v.listen {
                    listen.up(event);
                    if listen.done() {
                        v.listen = None;
                        cx.notify();
                    }
                }
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_question_is_logged_by_its_kind_alone() {
        assert_eq!(told(Err("no such file: /a/invented-notes".into())), Err("no answer"));
        let odd = json!({ "path": "/a/config.toml", "file": { "state": "missing" }, "chatVersion": null, "text": "invented" });
        assert_eq!(told(Ok(odd)), Err("an answer the page does not know"));
    }
}
