//! What is wrong with Tonarius itself on This PC, as its core and the window tell
//! it (waits.rs): the accounts a provider refuses, shared settings that did not
//! reach an account, hooks a chat runs without, files that cannot be saved or
//! read, a core without its listener, and an awake request Windows refused. The
//! core answers for its part at once (`core_troubles`): as each of its epochs
//! begins, when it says that something changed, and every `AGAIN`.

use super::{Key, Open, Source, Tier, Wait, named};
use crate::kit::Tone;
use crate::models::{Models, NewEpoch};
use crate::panels::Provider;
use crate::settings::Page;
use crate::troubles::{Copies, Refused, Start, Troubles};
use gpui::{App, AppContext, Context, Entity, Subscription, Task};
use serde_json::json;
use std::collections::BTreeMap;
use std::time::Duration;

/// How often the core is asked with nothing said to have changed.
const AGAIN: Duration = Duration::from_secs(300);
/// Until the chats of the last core have started again, when it is asked once
/// more.
const STARTED_AFTER: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Within {
    models: Option<Models>,
    /// The last answer.
    told: Troubles,
    /// Of the asks, the newest: an older answer says less.
    asked: u64,
    /// The last ask failed, and the log says so.
    failed: bool,
    /// The window's own files cannot be saved.
    unsaved: bool,
    _started: Option<Task<()>>,
    _every: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

struct Global(Entity<Within>);

impl gpui::Global for Global {}

fn entity(cx: &mut App) -> Entity<Within> {
    if let Some(global) = cx.try_global::<Global>() {
        return global.0.clone();
    }
    let within = cx.new(|_| Within::default());
    cx.set_global(Global(within.clone()));
    within
}

pub(crate) fn watch(models: &Models, cx: &mut App) {
    if !super::of_this_pc(models) {
        return;
    }
    let models = models.clone();
    entity(cx).update(cx, |w, cx| {
        w._subs = vec![
            cx.subscribe(&models.core, |w, _, _: &NewEpoch, cx| w.ask(cx)),
            cx.observe(&models.status, |_, status, cx| {
                let status = status.read(cx);
                // Not known: what was told last stands.
                if status.power_known() {
                    let up = status.popover() == Some(crate::status::Popover::Power);
                    let waits = status.power().awake_refused.then(awake).into_iter().collect();
                    put_changed(Source::Power, waits, cx);
                    // Its panel is no page that tells it came into view.
                    if up {
                        super::look_soon(cx);
                    }
                }
            }),
        ];
        w.models = Some(models);
        w._every = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(AGAIN).await;
                if this.update(cx, |w, cx| w.ask(cx)).is_err() {
                    break;
                }
            }
        }));
        w.ask(cx);
    });
}

/// Something the core answers for may have changed.
pub(crate) fn look_again(cx: &mut App) {
    if let Some(within) = cx.try_global::<Global>().map(|g| g.0.clone()) {
        within.update(cx, |w, cx| w.ask(cx));
    }
}

/// Whether the window's own files cannot be saved, as its host says it.
pub(crate) fn window_unsaved(stuck: bool, cx: &mut App) {
    let core = entity(cx).update(cx, |w, _| {
        w.unsaved = stuck;
        w.told.unsaved
    });
    put_changed(Source::Saves, (stuck || core).then(unsaved).into_iter().collect(), cx);
}

/// The Library's hooks were told anew: a chat's start says only what they do
/// not say themselves.
pub(crate) fn hooks_told(cx: &mut App) {
    if let Some(within) = cx.try_global::<Global>().map(|g| g.0.clone())
        && !within.read(cx).told.starts.is_empty()
    {
        let told = within.read(cx).told.clone();
        starts(&told, cx);
    }
}

/// What the last copy of a CLI's shared settings came to, for its page.
pub(crate) fn copies(provider: Provider, cx: &App) -> Option<Copies> {
    let told = &cx.try_global::<Global>()?.0.read(cx).told;
    told.copies.iter().flatten().find(|c| c.provider == provider).cloned()
}

pub(crate) fn hooks_off(cx: &App) -> bool {
    !super::of(Source::Core, cx).is_empty()
}

pub(crate) fn cannot_save(cx: &App) -> bool {
    !super::of(Source::Saves, cx).is_empty()
}

/// The files the core has yet to read, and those it found damaged, while the
/// list says so.
pub(crate) fn unread_files(cx: &App) -> (Vec<String>, Vec<String>) {
    if super::of(Source::Unread, cx).is_empty() {
        return Default::default();
    }
    let told = cx.try_global::<Global>().map(|g| &g.0.read(cx).told);
    told.map(|told| (told.unread.clone(), told.damaged.clone())).unwrap_or_default()
}

/// `put`, where that says anything new: some of these are told again far more
/// often than they change.
fn put_changed(source: Source, waits: Vec<Wait>, cx: &mut App) {
    if !super::told(source, cx) || super::of(source, cx) != waits {
        super::put(source, waits, cx);
    }
}

impl Within {
    fn ask(&mut self, cx: &mut Context<Self>) {
        let Some(models) = self.models.clone() else { return };
        if models.core.read(cx).link().state != crate::dto::LinkState::Up {
            return;
        }
        self.asked += 1;
        let mine = self.asked;
        let read = crate::panels::ask::<Troubles>(&models.host, crate::panels::cmd::CORE_TROUBLES, json!({}));
        let scope = crate::host::Attachment::capture(&models.host);
        cx.spawn(async move |this, cx| {
            let got = read.await;
            let taken = this.update(cx, |w, cx| {
                if mine != w.asked || scope.ensure_current().is_err() {
                    return None;
                }
                match got {
                    Ok(mut told) => {
                        w.failed = false;
                        // What could not be told now stands as it was.
                        told.refused = told.refused.or(w.told.refused.take());
                        told.copies = told.copies.or(w.told.copies.take());
                        w._started = told.starting.then(|| {
                            cx.spawn(async move |this, cx| {
                                cx.background_executor().timer(STARTED_AFTER).await;
                                let _ = this.update(cx, |w, cx| w.ask(cx));
                            })
                        });
                        w.told = told.clone();
                        Some((told, w.unsaved))
                    }
                    Err(why) => {
                        // An older core knows no such question, and is asked again.
                        if !std::mem::replace(&mut w.failed, true) {
                            log::warn!("asking the core what is wrong with it: {why}");
                        }
                        None
                    }
                }
            });
            if let Ok(Some((told, window))) = taken {
                cx.update(|cx| tell(&told, window, cx));
            }
        })
        .detach();
    }
}

fn tell(told: &Troubles, window: bool, cx: &mut App) {
    if let Some(refused) = &told.refused {
        put_changed(Source::Accounts, refused.iter().map(account).collect(), cx);
    }
    if let Some(all) = &told.copies {
        put_changed(Source::Copies, all.iter().map(copied).collect(), cx);
    }
    put_changed(Source::Core, told.hooks_off.then(deaf).into_iter().collect(), cx);
    put_changed(Source::Saves, (told.unsaved || window).then(unsaved).into_iter().collect(), cx);
    let (missing, lost) = (!told.unread.is_empty(), !told.damaged.is_empty());
    put_changed(Source::Unread, missing.then(unread).into_iter().chain(lost.then(damaged)).collect(), cx);
    starts(told, cx);
}

fn starts(told: &Troubles, cx: &mut App) {
    let own: Vec<Key> = super::of(Source::Hooks, cx).into_iter().map(|w| w.key).collect();
    let now = started(&told.starts, |hook| own.contains(&Key::Hook(hook.to_owned())));
    if told.starting {
        let before = super::of(Source::Starts, cx);
        let stands = before.into_iter().filter(|w| now.iter().all(|n| n.key != w.key)).collect();
        super::put_some(Source::Starts, now, stands, |_| true, cx);
    } else {
        super::put(Source::Starts, now, cx);
    }
}

fn account(refused: &Refused) -> Wait {
    let key = format!("{}/{}", refused.provider.key(), refused.name);
    Wait {
        tier: Tier::Notify,
        rank: 0,
        tone: Tone::Trouble,
        short: "Account refused".into(),
        name: format!("{} is refused by its provider", named(&key)),
        says: format!("{} Tonarius starts nothing on it until it answers again.", refused.reason),
        place: "Accounts",
        open: Open::Account(refused.provider, refused.name.clone()),
        notice: None,
        key: Key::Refused(key),
    }
}

fn copied(copies: &Copies) -> Wait {
    let cli = copies.provider.label();
    let from = named(&format!("{}/{}", copies.provider.key(), copies.from));
    let (name, says) = match copies.failed.as_slice() {
        _ if copies.gone => (
            format!("{from}, whose settings are shared, is gone"),
            format!("The other {cli} accounts keep what they have, and no change reaches them until you choose another."),
        ),
        [one] => (
            format!("Shared settings did not reach {}", named(&format!("{}/{}", copies.provider.key(), one.name))),
            format!("It works with the settings it had until {from} is copied again."),
        ),
        several => (
            format!("Shared settings did not reach {} {cli} accounts", several.len()),
            format!("They work with the settings they had until {from} is copied again."),
        ),
    };
    Wait {
        key: Key::Copies(copies.provider),
        tier: Tier::Mark,
        rank: 0,
        tone: Tone::Attention,
        short: "Settings not copied".into(),
        name,
        says,
        place: "Accounts, Shared settings",
        open: Open::Shared(copies.provider),
        notice: None,
    }
}

/// A row for each project, one for the Library's hooks as a whole, and one for
/// each of them that has none of its own on This PC (`told`), whatever number
/// of chats each is of.
fn started(starts: &[Start], told: impl Fn(&str) -> bool) -> Vec<Wait> {
    let mut out: BTreeMap<Key, Wait> = BTreeMap::new();
    let mut add = |key: Key, short: &str, name: String, says: &str, place, open: Open| {
        out.entry(key.clone()).or_insert_with(|| Wait {
            key,
            tier: Tier::Notify,
            rank: 0,
            tone: Tone::Trouble,
            short: short.into(),
            name,
            says: says.into(),
            place,
            open,
            notice: None,
        });
    };
    for start in starts {
        let page = || Open::Properties(start.id.clone());
        let place = "The chat's Properties";
        if start.project > 0 {
            let leaf = start.folder.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(&start.folder);
            let name = format!("Hooks of {} do not run", named(leaf));
            let says =
                "A Codex chat works there without them. Its Properties say why. Type /hooks in it to review them, then start it again.";
            add(Key::Project(start.folder.clone()), "Project hooks off", name, says, place, page());
        }
        if start.unchecked {
            let says = "A chat works without knowing that they run. Start it again once the Library opens as usual.";
            add(Key::Unchecked, "Hooks not checked", "The Library's hooks could not be checked".into(), says, place, page());
        }
        for hook in start.shared.iter().filter(|hook| !told(hook)) {
            let says = "The chat began while it could not. Start the chat again once the hook's page shows nothing wrong.";
            let name = format!("{} does not run in a chat", named(hook));
            add(Key::Skipped(hook.clone()), "Hook does not run", name, says, "Library, Hooks", Open::Hook(hook.clone()));
        }
    }
    out.into_values().collect()
}

fn awake() -> Wait {
    Wait {
        key: Key::Awake,
        tier: Tier::Notify,
        rank: 0,
        tone: Tone::Trouble,
        short: "Not kept awake".into(),
        name: "Windows does not keep the PC awake".into(),
        says: "Tonarius asked it to and was refused, so the PC may go to sleep in the middle of work.".into(),
        place: "Power",
        open: Open::Power,
        notice: None,
    }
}

fn deaf() -> Wait {
    Wait {
        key: Key::HooksOff,
        tier: Tier::Mark,
        rank: 0,
        tone: Tone::Trouble,
        short: "Sessions cut off".into(),
        name: "Sessions cannot reach Tonarius".into(),
        says: "New ones have no Tonarius tools, and Tonarius learns late that a turn is over. Restarting its core may help.".into(),
        place: "Settings, Updates",
        open: Open::Settings(Page::Updates),
        notice: None,
    }
}

fn unsaved() -> Wait {
    Wait {
        key: Key::Unsaved,
        tier: Tier::Mark,
        rank: 0,
        tone: Tone::Trouble,
        short: "Settings not saved".into(),
        name: "Tonarius cannot save its settings".into(),
        says: "What you change now may be lost when Tonarius closes. The disk may be full, or another program may hold a file.".into(),
        place: "Settings, This PC",
        open: Open::Settings(Page::Pc),
        notice: None,
    }
}

fn unread() -> Wait {
    Wait {
        key: Key::Unread,
        tier: Tier::Mark,
        rank: 0,
        tone: Tone::Trouble,
        short: "Helpers not read".into(),
        name: "Tonarius cannot read what it saved".into(),
        says: "Helpers, or messages to chats, from before its core started are missing. Tonarius keeps trying; Settings names the file, and the way on without it.".into(),
        place: "Settings, This PC",
        open: Open::Settings(Page::Pc),
        notice: None,
    }
}

fn damaged() -> Wait {
    Wait {
        key: Key::Damaged,
        tier: Tier::Mark,
        rank: 0,
        tone: Tone::Trouble,
        short: "Helpers file damaged".into(),
        name: "What Tonarius saved was damaged".into(),
        says: "Helpers, or messages to chats, from before its core started did not come back. Settings says where the file is kept.".into(),
        place: "Settings, This PC",
        open: Open::Settings(Page::Pc),
        notice: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(id: &str, folder: &str) -> Start {
        Start { id: id.into(), folder: folder.into(), project: 0, unchecked: false, shared: Vec::new() }
    }

    #[test]
    fn starts_are_told_by_their_cause_and_not_by_chat() {
        let project = |id: &str, folder: &str| Start { project: 2, ..start(id, folder) };
        let library = |id: &str| Start { unchecked: true, shared: vec!["guard".into()], ..start(id, "C:/work/site") };
        let all = [project("a", "C:/work/site"), project("b", "C:/work/site"), project("c", "/srv/docs/"), library("d"), library("e")];
        let told = started(&all, |_| false);
        let names: Vec<_> = told.iter().map(|w| w.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Hooks of docs do not run",
                "Hooks of site do not run",
                "The Library's hooks could not be checked",
                "guard does not run in a chat"
            ]
        );
        assert_eq!(told[1].open, Open::Properties("a".into()));
        // The hook's own row says it already.
        assert_eq!(started(&all, |hook| hook == "guard").len(), 3);
        assert!(started(&[start("a", "C:/work/site")], |_| false).is_empty());
    }

    #[test]
    fn a_copy_says_which_account_it_did_not_reach() {
        let missed = |name: &str| crate::troubles::Missed { name: name.into(), why: "in use".into() };
        let mut copies = Copies { provider: Provider::Codex, from: "work".into(), gone: false, failed: vec![missed("spare")] };
        assert_eq!(copied(&copies).name, "Shared settings did not reach codex/spare");
        copies.failed.push(missed("other"));
        assert_eq!(copied(&copies).name, "Shared settings did not reach 2 Codex accounts");
        copies.gone = true;
        assert_eq!(copied(&copies).name, "codex/work, whose settings are shared, is gone");
    }
}
