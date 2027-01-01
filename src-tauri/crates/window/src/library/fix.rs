//! What there is to fix in the Library: the list on its page, and the part of
//! it told outside (waits.rs) with the Library closed. That is asked of This
//! PC's core as each of its epochs begins and every `HOOKS_EVERY`, as nothing
//! watches the folders; the page hands over what it is answered. Shared hooks
//! have rows of their own (signal.rs), and what only the page says is told
//! there alone (`remarks`).

use super::gets::{Item, World};
use super::hooks::{Entry as HookEntry, Hooks, Owner, Source as HookSource};
use super::placement::{AccountFile, Scope, account_files, competing};
use super::shared::SharedHooks;
use super::signal::{HOOKS_EVERY, SECOND_LOOK};
use super::view::Sel;
use super::{Overview, Place, PlaceTarget};
use crate::host::Attachment;
use crate::kit::Tone;
use crate::kit::text::visible;
use crate::models::{Models, NewEpoch};
use crate::waits::{self, Key, Open, Source, Tier, Wait};
use gpui::{App, AppContext, Context, Entity, Subscription, Task};
use serde_json::json;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// One line of what to put right, and where that is done.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Problem {
    pub name: String,
    pub text: String,
    pub open: Option<Sel>,
}

#[derive(Default)]
struct List(Vec<Problem>);

impl List {
    fn say(&mut self, name: &str, text: String, open: Option<Sel>) {
        if !self.0.iter().any(|p| p.name == name && p.text == text) {
            self.0.push(Problem { name: visible(name), text, open });
        }
    }
}

/// All of it, as the page lists it.
pub(super) fn problems(world: &World, entries: &[HookEntry], sources: &[HookSource], shared: &SharedHooks) -> Vec<Problem> {
    let folder = shared.listing.as_ref().and_then(|l| l.problem.as_deref());
    let mut out = List(to_fix(world, entries, sources, folder));
    for h in shared.hooks() {
        for text in shared.to_fix(h) {
            out.say(&h.name, text, Some(Sel::Shared(h.name.clone())));
        }
    }
    remarks(&world.pc, &mut out);
    out.0
}

/// What is told nowhere else. `hooks`: why the Library's folder of hooks
/// cannot be read.
fn to_fix(world: &World, entries: &[HookEntry], sources: &[HookSource], hooks: Option<&str>) -> Vec<Problem> {
    let o = &world.pc;
    let mut out = List::default();
    let instructions = |name: &str| o.instructions.iter().any(|i| i.name == name).then(|| Sel::Instructions(name.to_owned()));
    for item in o.instructions.iter().map(Item::from).chain(o.skills.iter().map(Item::from)) {
        let sel = Sel::of(&item.entry());
        if let Some(problem) = &item.problem {
            out.say(&item.name, format!("{}. No session gets it.", visible(problem.trim_end_matches('.'))), Some(sel.clone()));
        }
        for text in world.own_files(&item) {
            out.say(&item.name, text, Some(sel.clone()));
        }
    }
    // What an account has of its own is told with the item above.
    let own = |p: &Place| p.instructions.is_some() || matches!(p.target, Some(PlaceTarget::Account(_)));
    for p in o.places.iter().filter(|p| !own(p) || !matches!(p.status.as_str(), "taken" | "occupied")) {
        let why = p
            .problem
            .clone()
            .or_else(|| (p.status == "taken").then(|| "This is a skill of the account's own. Tonarius leaves it alone.".into()));
        let Some(why) = why else { continue };
        let (name, open) = match (&p.skill, &p.instructions) {
            (Some(n), _) => (n.as_str(), Some(Sel::Skill(n.clone()))),
            (_, Some(n)) => (n.as_str(), instructions(n)),
            _ => ("Copies", None),
        };
        out.say(name, format!("{}: {why}", p.dest), open);
    }
    for p in &o.role_problems {
        out.say(&p.entry, format!("{}: {}", p.account, visible(&p.message)), instructions(&p.entry));
    }
    for scope in Scope::all(o).iter().filter(|s| competing(o, s)) {
        let files: Vec<_> = account_files(o, scope).iter().map(|f| f.label().to_owned()).collect();
        let open = account_files(o, scope).iter().find_map(|f| instructions(f.name()?));
        out.say(&scope.label(), format!("More than one main file is chosen: {}. Tick the one to read.", super::gets::list(&files)), open);
    }
    for i in &o.missing_instructions {
        let file = AccountFile::File(i.name.clone());
        let who: Vec<_> = Scope::all(o).iter().filter(|s| account_files(o, s).contains(&file)).map(Scope::label).collect();
        let text = match who.is_empty() {
            true => "No longer in the library.".into(),
            false => format!(
                "No longer in the library, and still chosen for {}, which get the next wider choice or none. Tick another file for them.",
                super::gets::list(&who)
            ),
        };
        out.say(&i.name, text, None);
    }
    for e in entries {
        for text in e.to_fix() {
            out.say(&e.name, text.into(), Some(Sel::Hook(e.key.clone())));
        }
    }
    if let Some(why) = hooks {
        out.say("Shared hooks", format!("The Library's folder of hooks cannot be read: {}", visible(why)), None);
    }
    for s in sources {
        for text in s.to_fix() {
            let page = Sel::HooksOf(s.owner.scope.target().clone(), s.owner.account.clone());
            out.say(&s.owner.named(), text, Some(page));
        }
    }
    for s in &o.system {
        if let Some(problem) = &s.problem {
            out.say(&s.name, visible(problem), Some(Sel::System(s.name.clone())));
        }
    }
    for text in &o.settings_problems {
        out.say("Library settings", text.clone(), None);
    }
    out.0
}

/// What a pass or an update left behind: nothing is missing in a session for
/// it, so the page alone says it.
fn remarks(o: &Overview, out: &mut List) {
    for text in &o.not_removed {
        out.say("Not taken out", text.clone(), None);
    }
    for path in &o.system_aside {
        out.say("Tonarius's texts", format!("Set aside at {path}, and read by nothing."), None);
    }
}

/// What passes by itself mostly, as a file half written does: it stands
/// `SECOND_LOOK` before it is told.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Passing {
    Folder,
    Problem(String, String),
    /// One that an account's hooks told as they were read.
    Hook(String, String),
}

#[derive(Default)]
struct Fix {
    models: Option<Models>,
    overview: Option<Overview>,
    hooks: Option<Entity<Hooks>>,
    since: BTreeMap<Passing, Instant>,
    /// Of the looks, the newest that was asked or came another way.
    at: u64,
    /// The last look failed, and the log says so.
    failed: bool,
    _second: Option<Task<()>>,
    _every: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

struct Global(Entity<Fix>);

impl gpui::Global for Global {}

pub(crate) fn watch(models: &Models, cx: &mut App) {
    if !waits::of_this_pc(models) {
        return;
    }
    let models = models.clone();
    let fix = cx.new(|cx| {
        let hooks = cx.new(|_| Hooks::new());
        let mut fix = Fix {
            _subs: vec![
                cx.subscribe(&models.core, |f: &mut Fix, _, _: &NewEpoch, cx| f.look(cx)),
                cx.observe(&hooks, |f, _, cx| f.tell(cx)),
            ],
            _every: Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(HOOKS_EVERY).await;
                    if this.update(cx, |f: &mut Fix, cx| f.look(cx)).is_err() {
                        break;
                    }
                }
            })),
            hooks: Some(hooks),
            models: Some(models),
            ..Fix::default()
        };
        fix.look(cx);
        fix
    });
    cx.set_global(Global(fix));
}

/// What the Library's page was answered of This PC: newer than any look under
/// way.
pub(super) fn overview_is(overview: &Overview, cx: &mut App) {
    let Some(fix) = cx.try_global::<Global>().map(|g| g.0.clone()) else { return };
    fix.update(cx, |f, cx| {
        if f.overview.as_ref() != Some(overview) {
            f.at += 1;
            f.take(overview.clone(), cx);
        }
    });
}

/// The Library's folder of hooks reads again, or no longer: one of the things
/// told here.
pub(super) fn hooks_folder_moved(cx: &mut App) {
    if let Some(fix) = cx.try_global::<Global>().map(|g| g.0.clone()) {
        fix.update(cx, |f, cx| f.tell(cx));
    }
}

/// A hook of an account was changed on the Library's page.
pub(super) fn hooks_changed(cx: &mut App) {
    let Some(hooks) = cx.try_global::<Global>().and_then(|g| g.0.read(cx).hooks.clone()) else { return };
    hooks.update(cx, |hooks, cx| hooks.reload(cx));
}

impl Fix {
    fn look(&mut self, cx: &mut Context<Self>) {
        let Some(models) = self.models.clone() else { return };
        if models.core.read(cx).link().state != crate::dto::LinkState::Up {
            return;
        }
        self.at += 1;
        let mine = self.at;
        let read = crate::panels::ask::<Option<Overview>>(&models.host, crate::panels::cmd::LIBRARY_OVERVIEW, json!({}));
        let scope = Attachment::capture(&models.host);
        cx.spawn(async move |this, cx| {
            let got = read.await;
            let _ = this.update(cx, |f, cx| {
                if mine != f.at || scope.ensure_current().is_err() {
                    return;
                }
                match got {
                    Ok(Some(overview)) => {
                        f.failed = false;
                        // An account new to it is read by `take`.
                        if let Some(hooks) = &f.hooks {
                            hooks.update(cx, |hooks, cx| hooks.reload(cx));
                        }
                        f.take(overview, cx);
                    }
                    Ok(None) => {}
                    Err(why) => {
                        if !std::mem::replace(&mut f.failed, true) {
                            log::warn!("looking at what there is to fix in the Library: {why}");
                        }
                    }
                }
            });
        })
        .detach();
    }

    fn take(&mut self, overview: Overview, cx: &mut Context<Self>) {
        let Some(models) = &self.models else { return };
        let scope = Attachment::capture(&models.host);
        let owners = overview.accounts.iter().map(|a| Owner { scope: scope.clone(), env: None, account: a.clone() }).collect();
        self.overview = Some(overview);
        if let Some(hooks) = &self.hooks {
            hooks.update(cx, |hooks, cx| hooks.reconcile(owners, cx));
        }
        self.tell(cx);
    }

    fn tell(&mut self, cx: &mut Context<Self>) {
        let (Some(overview), Some(hooks)) = (&self.overview, &self.hooks) else { return };
        let before = waits::of(Source::Library, cx);
        if overview.settings_unread {
            // Tonarius's settings do not read, which the line under the title bar
            // says; what is here was read before that.
            return;
        }
        let at = cx.background_executor().now();
        if let Some(why) = &overview.source_problem {
            // Nothing in it reads: what was told of it stands.
            let stood = self.stood(&Passing::Folder, at);
            let stands = before.into_iter().filter(|w| w.key != Key::LibraryFolder || !stood).collect();
            let now = if stood { vec![folder(why)] } else { Vec::new() };
            let since = self.since.get(&Passing::Folder).copied().unwrap_or(at);
            self.since.insert(Passing::Folder, since);
            self.again_at(since, at, cx);
            let own = Key::LibraryFolder.kept();
            waits::put_some(Source::Library, now, stands, move |name| !stood || Some(name) != own.as_deref(), cx);
            return;
        }
        // An account still being read says nothing yet.
        let hooks = hooks.read(cx);
        if hooks.loading() {
            return;
        }
        let folder = super::signal::hooks_folder(cx);
        let world = World::new(overview.clone(), vec![], vec![]);
        let rest = to_fix(&world, &[], &[], folder.as_deref());
        let problems = to_fix(&world, &hooks.entries(), &hooks.sources, folder.as_deref());
        // An account whose hooks were never read, as after a restart of the
        // core, may still have what was told of them.
        let unread = hooks.sources.iter().any(|s| s.error.is_some() && !s.read);
        // Why an account does not read is of this read alone.
        let failed: Vec<_> = hooks.sources.iter().filter_map(|s| s.error.as_deref().map(visible)).collect();
        let of_hooks = |p: &Problem| !rest.contains(p) && !failed.contains(&p.text);
        let removal = overview.removal_confirmation.as_ref().map(|pending| removal(pending.replacement, pending.first_line()));
        let mut since: BTreeMap<_, _> = problems
            .into_iter()
            .map(|p| if of_hooks(&p) { Passing::Hook(p.name, p.text) } else { Passing::Problem(p.name, p.text) })
            .map(|p| {
                let since = self.since.get(&p).copied().unwrap_or(at);
                (p, since)
            })
            .collect();
        if unread {
            let before = std::mem::take(&mut self.since);
            since.extend(before.into_iter().filter(|(p, _)| matches!(p, Passing::Hook(..))));
        }
        self.since = since;
        let stood = self.since.values().filter(|since| at.saturating_duration_since(**since) >= SECOND_LOOK).count();
        let young = self.since.values().filter(|since| at.saturating_duration_since(**since) < SECOND_LOOK).min().copied();
        let mut now: Vec<_> = removal.into_iter().collect();
        now.extend((stood > 0).then(|| to_settle(stood)));
        match young {
            Some(since) => self.again_at(since, at, cx),
            None => self._second = None,
        }
        if young.is_some() || unread {
            let stands = before.into_iter().filter(|w| w.key == Key::Fix && stood == 0).collect();
            let own = Key::Fix.kept();
            waits::put_some(Source::Library, now, stands, move |name| Some(name) == own.as_deref(), cx);
        } else {
            waits::put(Source::Library, now, cx);
        }
    }

    fn stood(&self, what: &Passing, at: Instant) -> bool {
        self.since.get(what).is_some_and(|since| at.saturating_duration_since(*since) >= SECOND_LOOK)
    }

    /// Looks a second time once what waits since `since` has stood long enough.
    fn again_at(&mut self, since: Instant, at: Instant, cx: &mut Context<Self>) {
        let left = SECOND_LOOK.saturating_sub(at.saturating_duration_since(since));
        self._second = (left > Duration::ZERO).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left).await;
                let _ = this.update(cx, |f, cx| f.look(cx));
            })
        });
    }
}

fn folder(why: &str) -> Wait {
    Wait {
        key: Key::LibraryFolder,
        tier: Tier::Notify,
        rank: 0,
        tone: Tone::Trouble,
        short: "Library not read".into(),
        name: "The Library cannot be used".into(),
        says: format!("Sessions keep the copies they have, and no change reaches them. {}", waits::sentence(why)),
        place: "Library",
        open: Open::Library,
        notice: None,
    }
}

fn removal(replaces: bool, first_line: &str) -> Wait {
    Wait {
        key: Key::Removal,
        tier: Tier::Mark,
        rank: 0,
        tone: Tone::Attention,
        short: "Library asks".into(),
        name: if replaces { "Library asks before it replaces copies" } else { "Library asks before it takes copies out" }.into(),
        says: waits::sentence(first_line),
        place: "Library",
        open: Open::Library,
        notice: None,
    }
}

fn to_settle(count: usize) -> Wait {
    Wait {
        key: Key::Fix,
        tier: Tier::Mark,
        rank: 0,
        tone: Tone::Attention,
        short: format!("{count} to fix"),
        name: format!("{count} to fix in the Library"),
        says: "Some of your skills, instructions or hooks do not reach every session as you set them.".into(),
        place: "Library",
        open: Open::Fix,
        notice: None,
    }
}
