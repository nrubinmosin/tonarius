//! Whether a CLI may be downloaded, run for its probe and made current
//! (ADR-0054). Each of those takes a `Permit` for one exact version
//! (`cli.rs` `update_in`, `Source::fetch`), and only this module makes one:
//!
//! - from the person's yes (`say_yes`), which names the version they were
//!   shown, and holds for it once;
//! - from the setting, where it is Automatic (`by_setting`), for as long as it
//!   stays so, and in an environment for as long as a link to This PC is there:
//!   both are asked again all through the download and before each step after it
//!   (`Permit::stands`).
//!
//! A yes is in this process's memory alone. A core that ends in the middle
//! takes it along: the next one offers the version again and installs
//! nothing.
//!
//! An environment has no setting of its own. This PC tells it
//! (environments/seed.rs), and it is kept in memory too, out of reach of a
//! session that writes the environment's files; with no link to This PC the
//! setting permits nothing there, whatever it was told last.

use crate::provider::Provider;
use crate::settings::CliUpdates;
use std::sync::{Mutex, MutexGuard};

/// A word for one version of one CLI to be fetched, probed and made current.
pub(crate) struct Permit {
    version: String,
    by: By,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Person,
    Setting,
}

impl Permit {
    pub(crate) fn version(&self) -> &str {
        &self.version
    }

    /// Whether it still holds. The person's does, whatever the setting says
    /// since. The setting's ends with the setting, and in an environment with the
    /// last link to This PC: what was told over it may be out of date.
    pub(crate) fn stands(&self) -> Result<(), String> {
        if self.by == By::Person {
            return Ok(());
        }
        if setting() != CliUpdates::Automatic {
            return Err(format!("{} was not installed: CLI updates wait for a yes now", self.version));
        }
        if crate::core_volume::root().is_some() && !pc(Pc::may_go_on) {
            return Err(format!("{} is installed once this environment is connected to This PC again", self.version));
        }
        Ok(())
    }

    /// The person's, for a test of what comes after it.
    #[cfg(test)]
    pub(crate) fn of_person(version: &str) -> Permit {
        Permit { version: version.into(), by: By::Person }
    }

    /// The setting's, for a test of it changing.
    #[cfg(test)]
    pub(crate) fn of_setting(version: &str) -> Permit {
        Permit { version: version.into(), by: By::Setting }
    }
}

// ----------------------------------------------------------------- setting --

/// What the setting says in this process: in an environment what This PC
/// told it, elsewhere what settings.json has now. One that does not read says
/// Ask, whatever it said before.
pub(crate) fn setting() -> CliUpdates {
    #[cfg(tonarius_test)]
    if unattended() {
        return CliUpdates::Automatic;
    }
    if crate::core_volume::root().is_some() {
        return pc(|pc| pc.told).unwrap_or_default();
    }
    crate::settings::cli_updates_from_file()
}

/// What holds on this PC where settings.json has `kept`, for its environments
/// (environments/seed.rs).
pub(crate) fn in_force(kept: CliUpdates) -> CliUpdates {
    #[cfg(tonarius_test)]
    if unattended() {
        return CliUpdates::Automatic;
    }
    kept
}

/// The test build's own way to go on with nobody there: its scripts set it
/// (scripts/test-build.ps1). No release reads it.
#[cfg(tonarius_test)]
fn unattended() -> bool {
    std::env::var("TONARIUS_TEST_CLI_UPDATES").as_deref() == Ok("automatic")
}

/// The setting's permit for `version`, or why there is none: None where the
/// person is asked, a reason where an environment has no link to This PC.
pub(super) fn by_setting(version: &str) -> Result<Permit, Option<String>> {
    if setting() != CliUpdates::Automatic {
        return Err(None);
    }
    let permit = Permit { version: version.into(), by: By::Setting };
    permit.stands().map(|()| permit).map_err(Some)
}

/// What an environment has from This PC.
#[derive(Default)]
struct Pc {
    /// The setting as it was told last; None before the first time.
    told: Option<CliUpdates>,
    /// The control links open now that have brought it (environments/control.rs).
    links: usize,
    /// A pass found no link, and is run again once there is one.
    held: bool,
}

#[cfg(not(test))]
fn pc<T>(f: impl FnOnce(&mut Pc) -> T) -> T {
    static PC: Mutex<Pc> = Mutex::new(Pc { told: None, links: 0, held: false });
    f(&mut PC.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Each test thread is an environment of its own.
#[cfg(test)]
fn pc<T>(f: impl FnOnce(&mut Pc) -> T) -> T {
    thread_local! {
        static PC: std::cell::RefCell<Pc> = const { std::cell::RefCell::new(Pc { told: None, links: 0, held: false }) };
    }
    PC.with_borrow_mut(f)
}

impl Pc {
    fn may_go_on(&mut self) -> bool {
        self.held = self.links == 0;
        !self.held
    }

    /// Whether a pass is due for what was told.
    #[cfg(any(test, target_os = "linux"))]
    fn tell(&mut self, setting: CliUpdates) -> bool {
        self.told.replace(setting) != Some(setting) && setting == CliUpdates::Automatic
    }

    /// Whether a pass is due for the link that is there now.
    #[cfg(any(test, target_os = "linux"))]
    fn link(&mut self) -> bool {
        self.links += 1;
        std::mem::take(&mut self.held)
    }

    #[cfg(any(test, target_os = "linux"))]
    fn unlink(&mut self) {
        self.links = self.links.saturating_sub(1);
    }
}

/// This PC's setting, as a delivery of its settings brought it.
#[cfg(any(test, target_os = "linux"))]
pub(crate) fn told_by_this_pc(setting: CliUpdates) {
    let due = pc(|pc| pc.tell(setting));
    super::setting_changed(due);
}

/// A control link that has brought This PC's setting, for as long as it is kept.
#[cfg(any(test, target_os = "linux"))]
pub(crate) struct Linked(());

#[cfg(any(test, target_os = "linux"))]
pub(crate) fn linked() -> Linked {
    if pc(Pc::link) {
        super::setting_changed(true);
    }
    Linked(())
}

#[cfg(any(test, target_os = "linux"))]
impl Drop for Linked {
    fn drop(&mut self) {
        pc(Pc::unlink);
    }
}

// --------------------------------------------------------------------- yes --

/// One CLI's versions as the person was told of them, and the yes they gave.
#[derive(Default)]
struct Desk {
    /// Those on offer since this process started, the newest last: a yes may
    /// come for one a later look has moved on from.
    shown: Vec<String>,
    yes: Option<String>,
}

/// How many of them a yes may still name.
const SHOWN: usize = 8;

impl Desk {
    const fn new() -> Desk {
        Desk { shown: Vec::new(), yes: None }
    }

    fn show(&mut self, version: &str) {
        if self.shown.last().is_some_and(|last| last == version) {
            return;
        }
        self.shown.retain(|v| v != version);
        self.shown.push(version.to_string());
        let over = self.shown.len().saturating_sub(SHOWN);
        self.shown.drain(..over);
    }

    fn withdraw(&mut self, version: &str) {
        self.shown.retain(|v| v != version);
        if self.yes.as_deref() == Some(version) {
            self.yes = None;
        }
    }

    fn on_offer(&self, version: &str) -> Result<(), String> {
        if !self.shown.iter().any(|v| v == version) {
            return Err(format!("{version} is not on offer now; look at Settings → Updates again"));
        }
        Ok(())
    }

    fn say_yes(&mut self, version: &str) -> Result<(), String> {
        self.on_offer(version)?;
        self.yes = Some(version.to_string());
        Ok(())
    }

    fn take_yes(&mut self) -> Option<Permit> {
        self.yes.take().map(|version| Permit { version, by: By::Person })
    }
}

static DESKS: [Mutex<Desk>; 2] = [Mutex::new(Desk::new()), Mutex::new(Desk::new())];

fn desk(provider: Provider) -> MutexGuard<'static, Desk> {
    DESKS[provider.index()].lock().unwrap_or_else(|e| e.into_inner())
}

/// `version` is what the window is about to be told a yes would install.
pub(super) fn show(provider: Provider, version: &str) {
    desk(provider).show(version);
}

/// `version` was turned away: no yes given for it before holds, and none is
/// taken until it is on offer again.
pub(super) fn withdraw<'a>(provider: Provider, versions: impl Iterator<Item = &'a String>) {
    let mut desk = desk(provider);
    versions.for_each(|version| desk.withdraw(version));
}

/// Whether a yes to `version` would be taken.
pub(super) fn on_offer(provider: Provider, version: &str) -> Result<(), String> {
    desk(provider).on_offer(version)
}

/// The person's yes to `version`, refused where it was not shown to them. The
/// one in force is the last.
pub(super) fn say_yes(provider: Provider, version: &str) -> Result<(), String> {
    desk(provider).say_yes(version)
}

/// The yes that waits, for the pass that carries it out: once.
pub(super) fn take_yes(provider: Provider) -> Option<Permit> {
    desk(provider).take_yes()
}

pub(super) fn yes_waits(provider: Provider) -> bool {
    agreed(provider).is_some()
}

/// The version of the yes that waits.
pub(super) fn agreed(provider: Provider) -> Option<String> {
    desk(provider).yes.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::OwnSettings;

    /// What nobody has chosen, and what cannot be read, permits nothing.
    #[test]
    fn only_automatic_as_it_was_read_permits_by_the_setting() {
        for (name, text) in [
            ("none", None),
            ("unnamed", Some("{}")),
            ("ask", Some(r#"{"cliUpdates":"ask"}"#)),
            ("cut", Some(r#"{"cliUpdates":"automatic""#)),
            ("unknown", Some(r#"{"cliUpdates":"always"}"#)),
        ] {
            let _own = OwnSettings::new(&format!("consent-{name}"), text);
            assert_eq!(setting(), CliUpdates::Ask, "{name}");
            assert!(matches!(by_setting("1.0.0"), Err(None)), "{name}");
        }
        let _own = OwnSettings::new("consent-automatic", Some(r#"{"cliUpdates":"automatic"}"#));
        assert_eq!(by_setting("1.0.0").ok().map(|p| p.version), Some("1.0.0".into()));
    }

    #[test]
    fn the_settings_permit_ends_with_the_setting_and_the_persons_does_not() {
        let own = OwnSettings::new("consent-ends", Some(r#"{"cliUpdates":"automatic"}"#));
        let (setting, person) = (Permit::of_setting("1.0.0"), Permit::of_person("1.0.0"));
        assert!(setting.stands().is_ok() && person.stands().is_ok());
        own.write(r#"{"cliUpdates":"ask"}"#);
        assert!(setting.stands().unwrap_err().contains("wait for a yes"));
        assert!(person.stands().is_ok());
    }

    #[test]
    fn a_yes_is_for_a_version_that_was_shown_and_holds_once() {
        let mut desk = Desk::new();
        assert!(desk.say_yes("1.0.0").unwrap_err().contains("not on offer"));
        desk.show("1.0.0");
        desk.show("1.1.0");
        desk.show("1.1.0");
        // Given on a screen from before the newer one: that version, no other.
        desk.say_yes("1.0.0").unwrap();
        assert_eq!(desk.take_yes().map(|p| p.version), Some("1.0.0".into()));
        assert!(desk.take_yes().is_none(), "once");
        // Two at once: the last.
        desk.say_yes("1.0.0").unwrap();
        desk.say_yes("1.1.0").unwrap();
        assert_eq!(desk.take_yes().map(|p| p.version), Some("1.1.0".into()));
        assert!(desk.take_yes().is_none());
    }

    #[test]
    fn a_version_turned_away_takes_its_yes_along() {
        let mut desk = Desk::new();
        desk.show("1.0.0");
        desk.say_yes("1.0.0").unwrap();
        desk.withdraw("1.0.0");
        assert!(desk.take_yes().is_none());
        assert!(desk.say_yes("1.0.0").is_err());
        desk.show("1.0.0");
        assert!(desk.say_yes("1.0.0").is_ok(), "on offer again");
    }

    #[test]
    fn only_the_last_few_versions_shown_are_kept() {
        let mut desk = Desk::new();
        (0..=SHOWN).for_each(|n| desk.show(&format!("1.0.{n}")));
        assert!(desk.say_yes("1.0.0").is_err());
        assert!(desk.say_yes("1.0.1").is_ok());
    }

    /// An environment: what This PC told it, and only over a link.
    #[test]
    fn an_environment_goes_by_this_pc_and_holds_off_without_a_link() {
        let mut pc = Pc::default();
        assert_eq!(pc.told.unwrap_or_default(), CliUpdates::Ask, "before This PC said anything");
        assert!(pc.tell(CliUpdates::Automatic), "a pass is due");
        assert!(!pc.tell(CliUpdates::Automatic), "told again: nothing new");
        assert!(!pc.may_go_on(), "told, and not connected");
        assert!(pc.link(), "the pass that held off is due");
        assert!(pc.may_go_on());
        assert!(!pc.link(), "a second link: nothing was held off");
        pc.unlink();
        assert!(pc.may_go_on(), "one is left");
        pc.unlink();
        assert!(!pc.may_go_on());
        assert!(!pc.tell(CliUpdates::Ask), "nothing to run for Ask");
    }

    /// What the setting permitted there ends with the last link, and the pass
    /// that was held off is due with the next.
    #[test]
    fn an_environments_permit_ends_with_its_last_link() {
        let own = OwnSettings::new("consent-links", None);
        crate::core_volume::as_guest(&own.dir, || {
            told_by_this_pc(CliUpdates::Automatic);
            assert!(by_setting("1.0.0").is_err_and(|why| why.is_some_and(|why| why.contains("connected to This PC again"))));
            let (one, two) = (linked(), linked());
            let permit = by_setting("1.0.0").ok().unwrap();
            drop(one);
            assert!(permit.stands().is_ok(), "one is left");
            drop(two);
            assert!(permit.stands().unwrap_err().contains("connected to This PC again"));
            assert!(pc(|pc| pc.held), "a pass is due with the next link");
            assert!(Permit::of_person("1.0.0").stands().is_ok(), "a yes was given for it here");
            let _again = linked();
            assert!(!pc(|pc| pc.held) && permit.stands().is_ok());
            told_by_this_pc(CliUpdates::Ask);
            assert!(permit.stands().unwrap_err().contains("wait for a yes"));
        });
    }

    /// Automatic ends with a file that does not read any more, in a process that
    /// has read it, and with a word it does not know.
    #[test]
    fn a_setting_that_does_not_read_any_more_is_ask() {
        const AUTOMATIC: &str = r#"{"cliUpdates":"automatic"}"#;
        let own = OwnSettings::new("consent-broken", Some(AUTOMATIC));
        for text in [r#"{"cliUpdates":"automatic""#, r#"{"cliUpdates":"Ask"}"#, OwnSettings::CUT] {
            own.write(AUTOMATIC);
            assert_eq!(crate::settings::get().cli_updates, CliUpdates::Automatic, "read, and kept for the rest of Tonarius");
            let permit = by_setting("1.0.0").ok().unwrap();
            own.write(text);
            assert_eq!(setting(), CliUpdates::Ask, "{text}");
            assert!(permit.stands().is_err() && by_setting("1.0.0").is_err(), "{text}");
        }
        own.write(AUTOMATIC);
        assert!(by_setting("1.0.0").is_ok());
        own.remove();
        assert_eq!(setting(), CliUpdates::Ask, "gone");
    }

    /// Its own settings.json, which a session in it can write, says nothing.
    #[test]
    fn an_environments_own_settings_file_permits_nothing() {
        let own = OwnSettings::new("consent-guest", Some(r#"{"cliUpdates":"automatic"}"#));
        let permitted = crate::core_volume::as_guest(&own.dir, || by_setting("1.0.0").is_ok());
        assert!(!permitted);
    }
}
