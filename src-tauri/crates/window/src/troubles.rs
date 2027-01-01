//! What This PC's core knows to be wrong with itself and tells the window in
//! one answer (src/troubles.rs), and the tracker of saves that keep failing,
//! which each of the two processes has one of. Shared by both.

use crate::panels::Provider;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The answer to `core_troubles`. A list the core cannot make now is None:
/// what was told of it before stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Troubles {
    /// The accounts their provider refuses.
    pub refused: Option<Vec<Refused>>,
    /// The providers whose shared settings did not reach every account.
    pub copies: Option<Vec<Copies>>,
    /// The person's chats that run without a hook they were to run.
    pub starts: Vec<Start>,
    /// The chats of the last core are still being started again: `starts` may
    /// lack some.
    pub starting: bool,
    /// Something the core saves by itself has not been written for a while.
    pub unsaved: bool,
    /// The files, by name, of what its last run saved that this one has yet to
    /// read.
    pub unread: Vec<String>,
    /// Those that were damaged, and are set aside whole.
    pub damaged: Vec<String>,
    /// The core has no listener: no hook of a session reaches it, and no
    /// session has Tonarius's tools.
    pub hooks_off: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Refused {
    pub provider: Provider,
    pub name: String,
    /// Tonarius's words for the provider's reason.
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Copies {
    pub provider: Provider,
    /// The account the settings are copied from.
    pub from: String,
    /// That account is no longer there.
    #[serde(default)]
    pub gone: bool,
    /// The accounts the last copy did not reach.
    #[serde(default)]
    pub failed: Vec<Missed>,
}

/// An account a copy did not reach, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Missed {
    pub name: String,
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    /// The chat.
    pub id: String,
    pub folder: String,
    /// The project's hooks left out, or the files of them that could not be
    /// read, as a count.
    #[serde(default)]
    pub project: usize,
    /// The Library's hooks could not be checked as a whole.
    #[serde(default)]
    pub unchecked: bool,
    /// The Library's hooks left out, by name, without those the person's own
    /// choice keeps from running.
    #[serde(default)]
    pub shared: Vec<String>,
}

/// How long the saves of one thing fail before the person is told: a file
/// another program holds for a moment is no fault.
pub const STUCK_AFTER: Duration = Duration::from_secs(60);

/// What fails to be saved, each thing by a name of its own, since when.
#[derive(Default)]
pub struct Unsaved {
    failing: BTreeMap<String, (Instant, bool)>,
}

impl Unsaved {
    pub const fn new() -> Self {
        Self { failing: BTreeMap::new() }
    }

    /// An attempt at `what` ended. True: whether anything is stuck changed.
    /// Only another failure a while after the first says so, and only a save
    /// that works ends it.
    pub fn attempt(&mut self, what: &str, ok: bool, now: Instant) -> bool {
        let before = self.stuck();
        if ok {
            self.failing.remove(what);
        } else {
            let (since, stuck) = self.failing.entry(what.to_owned()).or_insert((now, false));
            *stuck |= now.saturating_duration_since(*since) >= STUCK_AFTER;
        }
        self.stuck() != before
    }

    pub fn stuck(&self) -> bool {
        self.failing.values().any(|(_, stuck)| *stuck)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_save_is_stuck_after_a_minute_of_failures_until_one_works() {
        let (mut all, at) = (Unsaved::new(), Instant::now());
        let later = |s| at + Duration::from_secs(s);
        assert!(!all.attempt("one", false, at));
        assert!(!all.attempt("one", false, later(59)), "a file held for a moment is no fault");
        assert!(!all.attempt("one", true, later(59)));
        assert!(!all.attempt("one", false, later(61)), "the minute starts over");
        assert!(all.attempt("one", false, later(121)));
        assert!(!all.attempt("two", false, later(121)) && !all.attempt("two", false, later(200)), "one state for all of them");
        assert!(!all.attempt("one", true, later(201)) && all.stuck());
        assert!(all.attempt("two", true, later(202)) && !all.stuck());
    }

    #[test]
    fn an_answer_without_a_field_says_nothing_of_it() {
        let got: Troubles = serde_json::from_value(serde_json::json!({ "hooksOff": true })).unwrap();
        assert_eq!(got, Troubles { hooks_off: true, ..Troubles::default() });
        assert_eq!((got.refused, got.copies), (None, None), "not that all is well");
    }
}
