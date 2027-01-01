//! What of the Library waits for the person, told outside it (waits.rs): the
//! rows in Review on This PC, as one thing, and each shared hook that is to be
//! approved or does not run as it was set. The core tells of Review's rows as
//! they change. Nothing watches the Library's folder: the hooks are asked for
//! as each of the core's epochs begins, every `HOOKS_EVERY`, and when the core
//! says that an environment told of them. The Library's own page hands over
//! what each of its answers says, so a hook approved there is settled at once.

use crate::kit::Tone;
use crate::models::{HooksTold, Models, NewEpoch};
use crate::shared_hooks::Listing;
use crate::waits::{self, Key, Open, Source, Tier, Wait};
use gpui::{App, AppContext, Context, Entity, Subscription, Task};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// How often the hooks are looked at. A look reads the files of the shared
/// hooks and of each account's settings.
pub(crate) const HOOKS_EVERY: Duration = Duration::from_secs(300);

/// How long what passes by itself mostly (a file another program is writing, an
/// environment that does not answer yet) stands before it is told.
pub(crate) const SECOND_LOOK: Duration = Duration::from_secs(10);

#[derive(Default)]
pub struct Signal {
    models: Option<Models>,
    /// The hooks with something that may pass, each where it is, since when.
    passing: BTreeMap<Key, Instant>,
    _second: Option<Task<()>>,
    /// Of the looks at the hooks, the newest that was asked or came another
    /// way: an older answer says less than what is shown.
    hooks_at: u64,
    /// The last look failed, and the log says so.
    failed: bool,
    /// The environments that a hook ticked there did not get to, by id.
    unsent: BTreeSet<String>,
    /// Why the Library's folder of hooks does not read, as told last.
    folder: Option<String>,
    _every: Option<Task<()>>,
    _core: Vec<Subscription>,
}

struct Global(Entity<Signal>);

impl gpui::Global for Global {}

pub(crate) fn entity(cx: &mut App) -> Entity<Signal> {
    if let Some(global) = cx.try_global::<Global>() {
        return global.0.clone();
    }
    let signal = cx.new(|_| Signal::default());
    cx.set_global(Global(signal.clone()));
    signal
}

/// Asks This PC's core as each of its epochs begins, and now.
pub(crate) fn watch(models: &Models, cx: &mut App) {
    if !waits::of_this_pc(models) {
        return;
    }
    let signal = entity(cx);
    let models = models.clone();
    signal.update(cx, |s, cx| {
        let (epochs, told) = (models.clone(), models.clone());
        s._core = vec![
            cx.subscribe(&models.core, move |s, _, _: &NewEpoch, cx| {
                fetch(&epochs, cx);
                s.look(&epochs, cx);
            }),
            cx.subscribe(&models.core, move |s, _, _: &HooksTold, cx| s.look(&told, cx)),
        ];
        s.models = Some(models.clone());
        let again = models.clone();
        s._every = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(HOOKS_EVERY).await;
                if this.update(cx, |s, cx| s.look(&again, cx)).is_err() {
                    break;
                }
            }
        }));
        fetch(&models, cx);
        s.look(&models, cx);
    });
}

fn up(models: &Models, cx: &App) -> bool {
    models.core.read(cx).link().state == crate::dto::LinkState::Up
}

fn fetch(models: &Models, cx: &mut Context<Signal>) {
    if !up(models, cx) {
        return;
    }
    let read = crate::panels::ask::<serde_json::Value>(&models.host, crate::panels::cmd::LIBRARY_PENDING, json!({}));
    cx.spawn(async move |_, cx| {
        if let Ok(answer) = read.await
            && let Some(n) = answer["pending"].as_u64()
        {
            cx.update(|cx| set(n as usize, cx));
        }
    })
    .detach();
}

/// The rows in Review as the core or Review last told it.
pub(crate) fn set(count: usize, cx: &mut App) {
    waits::put(Source::Review, review(count).into_iter().collect(), cx);
}

fn review(count: usize) -> Option<Wait> {
    let items = format!("{count} item{}", if count == 1 { "" } else { "s" });
    (count > 0).then(|| Wait {
        key: Key::Review,
        tier: Tier::Notify,
        rank: 0,
        tone: Tone::Attention,
        short: format!("Review {count}"),
        name: format!("{items} in Library Review"),
        says: "Your agents changed skills or instructions. The Library keeps its own until you accept.".into(),
        place: "Library, Review",
        open: Open::Review,
        notice: Some(("Library review".into(), format!("{items} waiting in Tonarius."))),
    })
}

impl Signal {
    fn look(&mut self, models: &Models, cx: &mut Context<Self>) {
        if !up(models, cx) {
            return;
        }
        self.hooks_at += 1;
        let mine = self.hooks_at;
        let signal = entity(cx);
        let asked = models.host.clone();
        let read = crate::panels::ask::<Listing>(&models.host, crate::panels::cmd::LIBRARY_HOOKS, json!({}));
        let scope = crate::host::Attachment::capture(&asked);
        cx.spawn(async move |_, cx| {
            let got = read.await;
            cx.update(|cx| {
                // Another look, or the Library's page, was newer; or the core is
                // another now.
                if mine != signal.read(cx).hooks_at || scope.ensure_current().is_err() {
                    return;
                }
                match got {
                    Ok(listing) => {
                        signal.update(cx, |s, _| s.failed = false);
                        // A page left open shows what is told of it.
                        crate::panels::hooks_looked(&listing, &scope, cx);
                        tell(&listing, cx);
                    }
                    Err(why) => {
                        signal.update(cx, |s, _| {
                            // An older core knows no such question, and is asked again.
                            if !std::mem::replace(&mut s.failed, true) {
                                log::warn!("looking at the Library's hooks: {why}");
                            }
                        });
                        // What was held back for this answer goes out now.
                        waits::look_soon(cx);
                    }
                }
            });
        })
        .detach();
    }
}

/// Whether a hook that is to run in that environment did not get there, as the
/// last look found. The environment's own row says it (environments/signal.rs),
/// one for all of its hooks.
pub(crate) fn unsent(environment: &str, cx: &App) -> bool {
    cx.try_global::<Global>().is_some_and(|g| g.0.read(cx).unsent.contains(environment))
}

/// Why the Library's folder of hooks does not read; it is one thing to fix
/// among the rest (fix.rs).
pub(super) fn hooks_folder(cx: &App) -> Option<String> {
    cx.try_global::<Global>()?.0.read(cx).folder.clone()
}

/// Looks at the hooks now: ahead of a notification, or for a second time.
pub(crate) fn look_again(cx: &mut App) {
    let Some(signal) = cx.try_global::<Global>().map(|g| g.0.clone()) else { return };
    signal.update(cx, |s, cx| {
        if let Some(models) = s.models.clone() {
            s.look(&models, cx);
        }
    });
}

/// What the Library's page was answered: newer than any look under way.
pub(crate) fn hooks_are(listing: &Listing, cx: &mut App) {
    entity(cx).update(cx, |s, _| s.hooks_at += 1);
    tell(listing, cx);
}

fn tell(listing: &Listing, cx: &mut App) {
    let at = cx.background_executor().now();
    let before = entity(cx).update(cx, |s, _| std::mem::take(&mut s.passing));
    let (mut now, mut stands, mut passing) = (Vec::new(), Vec::new(), BTreeMap::new());
    let mut second: Option<Duration> = None;
    let (mut unsent, mut untold) = (BTreeSet::new(), BTreeSet::new());
    let told = waits::of(Source::Hooks, cx);
    let since = |key: &Key| before.get(key).copied().unwrap_or(at);
    let left = |key: &Key| SECOND_LOOK.saturating_sub(at.saturating_duration_since(since(key)));
    for hook in &listing.hooks {
        for place in hook.waits(&listing.environments, |key| left(key).is_zero()) {
            let (left, key) = (left(&place.key), place.key);
            let soon = place.passes && !left.is_zero();
            if soon {
                second = Some(second.map_or(left, |s| s.min(left)));
            }
            if place.wait.is_none() {
                stands.extend(told.iter().filter(|w| soon && w.key == key).cloned());
                // One that does not answer has its own row, and this none: but
                // it is not settled.
                untold.extend(key.kept().filter(|_| soon || place.untold));
            }
            if place.passes {
                passing.insert(key.clone(), since(&key));
            }
            now.extend(place.wait);
        }
        unsent.extend(hook.unsent(&listing.environments).map(str::to_owned));
    }
    let folder_moved = entity(cx).update(cx, |s, cx| {
        if listing.problem.is_none() && s.unsent != unsent {
            s.unsent = unsent;
            cx.notify();
        }
        s.passing = passing;
        s._second = second.map(|left| {
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(left).await;
                cx.update(look_again);
            })
        });
        std::mem::replace(&mut s.folder, listing.problem.clone()) != listing.problem
    });
    if folder_moved {
        super::fix::hooks_folder_moved(cx);
    }
    if listing.problem.is_some() {
        // The folder does not read: what it said of a hook last stands.
        let of = |wait: &Wait| now.iter().chain(&stands).all(|w| w.key != wait.key);
        let more: Vec<_> = told.iter().filter(|w| of(w)).cloned().collect();
        stands.extend(more);
    }
    let unread = listing.problem.is_some();
    // Of an environment that is listed and that the answer leaves out, none can
    // be told.
    let known: BTreeSet<_> = listing.environments.iter().map(|of| of.id.clone()).collect();
    let listed = crate::environments::signal::registered(cx);
    let untold = move |name: &str| {
        let left_out = |id: &str| !known.contains(id) && listed.as_ref().is_none_or(|ids| ids.contains(id));
        unread || untold.contains(name) || waits::hook_in(name).is_some_and(left_out)
    };
    waits::put_some(Source::Hooks, now, stands, untold, cx);
    waits::within::hooks_told(cx);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_is_one_thing_and_keeps_its_own_notification() {
        assert_eq!(review(0), None);
        let (one, more) = (review(1).unwrap(), review(3).unwrap());
        assert_eq!((one.short.as_str(), one.notice.unwrap().1.as_str()), ("Review 1", "1 item waiting in Tonarius."));
        assert_eq!((more.name.as_str(), more.notice.unwrap().1.as_str()), ("3 items in Library Review", "3 items waiting in Tonarius."));
        assert_eq!(one.key, more.key, "rows that come and go are one stretch");
    }
}
