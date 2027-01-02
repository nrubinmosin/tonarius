//! What of Tonarius's core and of the CLIs waits for the person, told outside
//! Settings, Updates (waits.rs): the core of another version that runs on after
//! an update, and in each place (This PC and every environment) a CLI with no
//! copy that works, one whose update failed and one that Tonarius went back with.
//!
//! What a place says of its CLIs (`Vitals::clis`, `cli_versions`) comes over
//! its own link and counts for its own rows alone, four at most
//! (`Thing::Cli`), in Tonarius's sentences. A row of an environment goes with it,
//! and is not told while This PC says the same of the same CLI: the release or
//! the network is at fault then, not the environment.

use super::{CliVersions, updates::went_back};
use crate::dto::{CliOfferWhy, LinkState};
use crate::host::{Attachment, CommandSource};
use crate::identity::Target;
use crate::kit::Tone;
use crate::library::list;
use crate::models::Models;
use crate::panels::{Provider, ask, cmd};
use crate::waits::{self, Key, Open, Source, Tier, Wait};
use gpui::{App, AppContext, Context, Entity, EntityId, Subscription, Task};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// A core found again right after an update is mostly replaced by itself.
pub(crate) const CORE_AFTER: Duration = Duration::from_secs(30);
/// A CLI's first download begins, or a failed one is tried again, meanwhile.
pub(crate) const CLI_AFTER: Duration = Duration::from_secs(60);
/// How soon the versions are asked for again where that failed.
pub(crate) const VERSIONS_AGAIN: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Fault {
    /// There is no copy of it that a chat starts on. By CLI: the second to go stops
    /// chats that the first did not.
    Missing(Provider),
    /// Its last update failed, and the one before runs on.
    Failed,
    /// Tonarius went back from a version by itself.
    Back,
}

/// What waits, the same for as long as it does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Thing {
    OldCore,
    /// Of a CLI, or of both, in an environment, by its id; None: on This PC.
    Cli {
        environment: Option<String>,
        what: Fault,
    },
}

impl Thing {
    /// The environment that has a say in it.
    pub(crate) fn environment(&self) -> Option<&str> {
        match self {
            Thing::Cli { environment, .. } => environment.as_deref(),
            Thing::OldCore => None,
        }
    }

    pub(crate) fn kept(&self) -> String {
        match self {
            Thing::OldCore => "core".into(),
            Thing::Cli { environment, what } => {
                let what = match what {
                    Fault::Missing(cli) => format!("missing-{}", cli.key()),
                    Fault::Failed => "failed".into(),
                    Fault::Back => "back".into(),
                };
                format!("{what}:{}", environment.as_deref().unwrap_or(THIS_PC))
            }
        }
    }
}

const CLIS: usize = Provider::ALL.len();
/// This PC in a kept name, where an environment has its id.
const THIS_PC: &str = "this-pc";

/// The question for one CLI's versions: one at a time, however often a place
/// says that they moved.
#[derive(Default)]
struct Read {
    on_its_way: bool,
    /// They moved since it was asked.
    again: bool,
    /// When it was last not answered, until it is asked again.
    failed: Option<Instant>,
    /// The log has it that they do not read.
    logged: bool,
}

/// The CLIs of one place, as it said last.
struct Clis {
    status: EntityId,
    scope: Option<Attachment>,
    passing: [bool; CLIS],
    versions: [Option<CliVersions>; CLIS],
    reads: [Read; CLIS],
    /// Since when, by what is wrong and with which.
    met: BTreeMap<(Fault, usize), Instant>,
    /// Those of `met` that stood long enough.
    told: Vec<(Fault, usize)>,
    _subs: [Subscription; 2],
}

pub(crate) struct Signal {
    models: Models,
    /// Tonarius's own version, as the host says it.
    version: Option<String>,
    old_core: Option<Instant>,
    old_told: Option<String>,
    places: BTreeMap<Option<String>, Clis>,
    timer: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

struct Global(Entity<Signal>);

impl gpui::Global for Global {}

/// Begins to look, for as long as the window is there.
pub(crate) fn watch(models: &Models, cx: &mut App) {
    if models.host.binding().target != Target::ThisPc || models.host.session_paths().is_guest() {
        return;
    }
    let signal = cx.new(|cx| Signal {
        models: models.clone(),
        version: None,
        old_core: None,
        old_told: None,
        places: BTreeMap::new(),
        timer: None,
        // An environment comes and goes with a word of the shell's.
        _subs: vec![cx.observe(&models.shell, |s: &mut Signal, _, cx| s.look(cx)), cx.observe(&models.core, |s, _, cx| s.look(cx))],
    });
    cx.set_global(Global(signal.clone()));
    let version = ask::<String>(&models.host, cmd::APP_VERSION, json!({}));
    signal.update(cx, |s, cx| {
        cx.spawn(async move |this, cx| {
            if let Ok(version) = version.await {
                let _ = this.update(cx, |s, cx| {
                    s.version = Some(version);
                    s.look(cx);
                });
            }
        })
        .detach();
        s.look(cx);
    });
}

/// A CLI's versions moved outside an update (`cli://canary`), in the place
/// whose event it was.
pub(crate) fn versions_moved(models: &Models, provider: Provider, cx: &mut App) {
    let Some(signal) = cx.try_global::<Global>().map(|g| g.0.clone()) else { return };
    signal.update(cx, |s, cx| s.read_versions(place_of(models), provider as usize, cx));
}

fn place_of(models: &Models) -> Option<String> {
    match models.host.binding().target {
        Target::ThisPc => None,
        Target::Docker(id) => Some(id.as_str().to_owned()),
    }
}

impl Signal {
    fn look(&mut self, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let targets = cx.try_global::<crate::Targets>().map(|t| t.0.clone()).unwrap_or_default();
        let found: BTreeMap<_, _> = targets.into_iter().map(|(name, models)| (place_of(&models), (name, models))).collect();
        self.places.retain(|place, clis| found.get(place).is_some_and(|(_, models)| models.status.entity_id() == clis.status));
        for (place, (_, models)) in &found {
            self.places.entry(place.clone()).or_insert_with(|| Clis {
                status: models.status.entity_id(),
                scope: None,
                passing: Default::default(),
                versions: Default::default(),
                reads: Default::default(),
                met: BTreeMap::new(),
                told: Vec::new(),
                _subs: [cx.observe(&models.status, |s, _, cx| s.look(cx)), cx.observe(&models.core, |s, _, cx| s.look(cx))],
            });
        }

        // What cannot be told now, by its kept name: each thing by itself.
        let (mut untold, mut next, mut ask) = (BTreeSet::new(), None::<Duration>, Vec::new());
        let mut hold = |thing| untold.extend(Key::Updates(thing).kept());
        let mut due = |since: Instant, after: Duration| {
            let left = after.saturating_sub(now.saturating_duration_since(since));
            if !left.is_zero() {
                next = Some(next.map_or(left, |n| n.min(left)));
            }
            left.is_zero()
        };
        let link = self.models.core.read(cx).link();
        match (&self.version, link.core.as_ref().filter(|_| link.state == LinkState::Up)) {
            (Some(ours), Some(core)) if *ours != core.version => {
                let since = *self.old_core.get_or_insert(now);
                match due(since, CORE_AFTER) {
                    true => self.old_told = Some(core.version.clone()),
                    false => hold(Thing::OldCore),
                }
            }
            (Some(_), Some(_)) => (self.old_core, self.old_told) = (None, None),
            _ => {
                self.old_core = None;
                hold(Thing::OldCore);
            }
        }
        for (place, clis) in &mut self.places {
            let models = &found[place].1;
            let mut hold = |what| hold(Thing::Cli { environment: place.clone(), what });
            match models.core.read(cx).link().state {
                LinkState::Up => {}
                // Nothing runs in it, and its CLIs are looked at as it starts.
                LinkState::Stopped => {
                    clis.met.clear();
                    clis.told.clear();
                    (clis.scope, clis.versions) = (None, Default::default());
                    continue;
                }
                _ => {
                    clis.met.retain(|of, _| clis.told.contains(of));
                    FAULTS.into_iter().for_each(hold);
                    continue;
                }
            }
            if clis.scope.as_ref().is_none_or(|scope| scope.ensure_current().is_err()) {
                (clis.scope, clis.reads) = (Some(Attachment::capture(&models.host)), Default::default());
                ask.extend((0..CLIS).map(|i| (place.clone(), i)));
            }
            for (i, provider) in Provider::ALL.into_iter().enumerate() {
                let status = models.status.read(cx).clis().iter().find(|cli| cli.provider == Some(provider.into())).cloned();
                let passing = status.as_ref().is_some_and(|s| s.phase == "checking" || s.phase == "downloading");
                let ended = std::mem::replace(&mut clis.passing[i], passing) && !passing;
                if ended || clis.reads[i].failed.is_some_and(|at| due(at, VERSIONS_AGAIN)) {
                    ask.push((place.clone(), i));
                }
                match status.filter(|_| !passing) {
                    // Not said yet, or under way: what was told stands.
                    None => [Fault::Missing(provider), Fault::Failed].into_iter().for_each(&mut hold),
                    Some(status) => {
                        // One that was never here waits for a yes, which the first start,
                        // the chip and the chat that needs it ask for: no fault.
                        let first = status.on_offer().is_some_and(|offer| offer.why == CliOfferWhy::Missing);
                        let never = first && clis.versions[i].as_ref().is_none_or(|versions| versions.versions.is_empty());
                        let never = never && status.phase == "idle";
                        let (missing, failed) = (!status.runs() && !never, status.runs() && status.phase == "error");
                        clis.set(Fault::Missing(provider), i, missing, now);
                        clis.set(Fault::Failed, i, failed, now);
                    }
                }
                match &clis.versions[i] {
                    None => hold(Fault::Back),
                    Some(versions) => {
                        let back = went_back(versions).is_some();
                        clis.set(Fault::Back, i, back, now);
                    }
                }
            }
            for (of, since) in &clis.met {
                if clis.told.contains(of) {
                } else if of.0 == Fault::Back || due(*since, CLI_AFTER) {
                    clis.told.push(*of);
                } else {
                    hold(of.0);
                }
            }
        }

        let mut waiting: Vec<_> = self.old_told.iter().map(|old| old_core(old, self.version.as_deref())).collect();
        let here = self.places.get(&None);
        for (place, clis) in &self.places {
            // The same of This PC's copy: not this place's fault.
            let shared = |(what, i): &(Fault, usize)| {
                place.is_some()
                    && !matches!(what, Fault::Missing(_))
                    && here.is_some_and(|here| {
                        let bad = |of: &Clis| of.versions[*i].as_ref().and_then(went_back).map(str::to_owned);
                        here.told.contains(&(*what, *i)) && (*what != Fault::Back || bad(here) == bad(clis))
                    })
            };
            let at = match place {
                None => "on This PC".to_owned(),
                Some(_) => format!("in {}", waits::named(&found[place].0)),
            };
            for what in FAULTS {
                let of: Vec<_> = (0..CLIS).filter(|i| clis.told.contains(&(what, *i)) && !shared(&(what, *i))).collect();
                if !of.is_empty() {
                    waiting.push(cli(place.clone(), what, &of, &clis.versions, &at));
                }
            }
        }
        // Of an environment that is listed and has no link yet, none can be told.
        let known: BTreeSet<_> = found.into_keys().flatten().collect();
        let listed = crate::environments::signal::registered(cx);
        let untold = move |name: &str| {
            untold.contains(name)
                || name.rsplit_once(':').is_some_and(|(what, id)| {
                    what != "updates" && id != THIS_PC && !known.contains(id) && listed.as_ref().is_none_or(|ids| ids.contains(id))
                })
        };
        waits::put_some(Source::Updates, waiting, vec![], untold, cx);
        self.timer = next.map(|after| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(after).await;
                let _ = this.update(cx, |s, cx| s.look(cx));
            })
        });
        for (place, i) in ask {
            self.read_versions(place, i, cx);
        }
    }

    fn read_versions(&mut self, place: Option<String>, i: usize, cx: &mut Context<Self>) {
        let Some(clis) = self.places.get_mut(&place) else { return };
        let Some(scope) = clis.scope.clone() else { return };
        let read = &mut clis.reads[i];
        read.failed = None;
        if std::mem::replace(&mut read.on_its_way, true) {
            read.again = true;
            return;
        }
        // Not by `ask`, which would log each failure of a place that never answers.
        let answer = scope.command(cmd::CLI_VERSIONS, json!({ "provider": Provider::ALL[i] }));
        cx.spawn(async move |this, cx| {
            let answer = answer.await.and_then(|value| serde_json::from_value::<Option<CliVersions>>(value).map_err(|e| e.to_string()));
            let _ = this.update(cx, |s, cx| {
                let Some(clis) = s.places.get_mut(&place).filter(|clis| clis.scope.as_ref().is_some_and(|now| now.same(&scope))) else {
                    return;
                };
                if scope.ensure_current().is_err() {
                    return;
                }
                let read = &mut clis.reads[i];
                read.on_its_way = false;
                if std::mem::take(&mut read.again) {
                    // Of before they moved.
                    return s.read_versions(place, i, cx);
                }
                match answer {
                    Ok(Some(versions)) => {
                        read.logged = false;
                        clis.versions[i] = Some(versions);
                    }
                    // It changes nothing, and is asked again after a while.
                    failure => {
                        read.failed = Some(cx.background_executor().now());
                        if !std::mem::replace(&mut read.logged, true) {
                            log::warn!(
                                "{}: {}; asked again every few minutes",
                                cmd::CLI_VERSIONS,
                                failure.err().unwrap_or_else(|| "no answer".into())
                            );
                        }
                    }
                }
                s.look(cx);
            });
        })
        .detach();
    }
}

/// The worst first.
const FAULTS: [Fault; 4] = [Fault::Missing(Provider::Claude), Fault::Missing(Provider::Codex), Fault::Failed, Fault::Back];

impl Clis {
    fn set(&mut self, what: Fault, i: usize, on: bool, now: Instant) {
        if on {
            self.met.entry((what, i)).or_insert(now);
        } else {
            self.met.remove(&(what, i));
            self.told.retain(|of| *of != (what, i));
        }
    }
}

fn wait(thing: Thing, tier: Tier, tone: Tone, short: &str, name: String, says: String) -> Wait {
    Wait {
        key: Key::Updates(thing),
        tier,
        rank: 0,
        tone,
        short: short.into(),
        name,
        says,
        place: "Settings, Updates",
        open: Open::Settings(super::Page::Updates),
        notice: None,
    }
}

fn old_core(old: &str, new: Option<&str>) -> Wait {
    let new = new.unwrap_or("The new one");
    let says = format!("Tonarius {new} is installed. Restart its core in Settings to finish the update.");
    let name = format!("Your chats still run on Tonarius {}", waits::named(old));
    wait(Thing::OldCore, Tier::Mark, Tone::Attention, "Restart to finish", name, says)
}

fn cli(environment: Option<String>, what: Fault, of: &[usize], versions: &[Option<CliVersions>; CLIS], at: &str) -> Wait {
    let names = list(&of.iter().map(|i| Provider::ALL[*i].label().to_owned()).collect::<Vec<_>>());
    let one = of.len() == 1;
    let thing = Thing::Cli { environment, what };
    match what {
        Fault::Missing(_) => {
            let says = format!("No copy of it there works, so no {names} chat starts. Install one in Settings, Updates.");
            wait(thing, Tier::Notify, Tone::Trouble, "No working CLI", format!("{names} does not work {at}"), says)
        }
        Fault::Failed => {
            let (was, says) = match one {
                true => ("was", "It goes on with the version it has. Try again in Settings, Updates."),
                false => ("were", "They go on with the versions they have. Try again in Settings, Updates."),
            };
            wait(thing, Tier::Mark, Tone::Attention, "CLI not updated", format!("{names} {was} not updated {at}"), says.into())
        }
        Fault::Back => {
            let each = |i: &usize| {
                let versions = versions[*i].as_ref()?;
                let bad = waits::named(went_back(versions)?);
                let to = versions.current().map(|row| format!(" to {}", waits::named(&row.version))).unwrap_or_default();
                Some(format!("{} {bad} did not work, so Tonarius went back{to}.", Provider::ALL[*i].label()))
            };
            let mut says: Vec<_> = of.iter().filter_map(each).collect();
            says.push("It waits for a newer version.".into());
            let name = format!("{names} went back to an older version {at}");
            wait(thing, Tier::Mark, Tone::Attention, "CLI went back", name, says.join(" "))
        }
    }
}

/// One of each, for a picture of the list.
#[cfg(any(test, feature = "shots"))]
pub(crate) fn examples() -> Vec<Wait> {
    let read = |version: &str, bad: &str| {
        let versions = serde_json::json!({ "provider": "claude", "versions": [{ "dir": version, "version": version, "current": true }],
            "bad": { bad: "rolled back: 2 of the 3 sessions failed soon after starting" } });
        serde_json::from_value::<CliVersions>(versions).ok()
    };
    let versions = [read("2.1.328", "2.1.330"), None];
    vec![
        old_core("1.0.0", Some("1.0.1")),
        cli(None, Fault::Missing(Provider::Codex), &[1], &versions, "on This PC"),
        cli(Some("1".into()), Fault::Failed, &[0, 1], &versions, "in dev-box"),
        cli(None, Fault::Back, &[0], &versions, "on This PC"),
    ]
}
