//! What a provider's tree is, in one file: `<root>/state.json`. The version
//! sessions start from and the one to go back to, the versions turned away,
//! and the watch over the current version's first sessions all change
//! together, so they are one record, and every change of it is one atomic
//! write (`secret::write_private_synced`: a temp file in the same folder,
//! flushed, renamed over the old) made under `state.lock` by whichever
//! process makes it: the window's update pass, the core's canary and its
//! rollback (ADR-0030). A crash leaves the record as it was or as it was
//! to be, never between; the only change that takes two writes, a canary
//! that trips and the rollback it calls for, is read back from the record
//! by the next core (`cli.rs` `finish_rollbacks`).
//!
//! A reader that only looks (a launch, Settings) reads the file without the
//! lock: the rename that replaces it is atomic where the platform lets it
//! happen (on Windows a scanner holding the file can refuse it: the change
//! then fails, and is made again by the next one). Flushed before the rename,
//! and on Unix the folder after it; Windows cannot flush a folder, so there a
//! power cut may undo a recent change. Version folders are only deleted by
//! the sweep (`cli.rs` `prune_in`), which spares every folder the record
//! names, read afresh once the folder is held, and every one an in-use hold
//! covers.
//!
//! A record lost or garbled is rebuilt from the versions on disk that passed
//! their probe here and whose files still match their sha256 (`cli.rs`
//! `recover_in`); its marks are lost with it.

use super::canary::Canary;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The fields a kept record holds that this build does not know: a newer one's,
/// written back as they were and gone with the record they are on.
pub(crate) type Extra = serde_json::Map<String, serde_json::Value>;

const FILE: &str = "state.json";
const LOCK: &str = "state.lock";
pub(super) const FILES: [&str; 2] = [FILE, LOCK];

/// A version folder the record names.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Slot {
    /// Its name under `versions/`.
    pub(crate) dir: String,
    pub(crate) version: String,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

/// Who turned a version away.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(from = "String", into = "String")]
pub(crate) enum By {
    /// The offline probe found it wrong.
    Probe,
    /// Its first sessions failed and Tonarius rolled back from it.
    Rollback,
    /// An origin this build has no name for, in a record another build wrote:
    /// the version stays turned away, the rest of the record is read, and the
    /// word is written back as it was.
    Unknown(String),
}

impl From<String> for By {
    fn from(word: String) -> By {
        match word.as_str() {
            "probe" => By::Probe,
            "rollback" => By::Rollback,
            _ => By::Unknown(word),
        }
    }
}

impl From<By> for String {
    fn from(by: By) -> String {
        match by {
            By::Probe => "probe".into(),
            By::Rollback => "rollback".into(),
            By::Unknown(word) => word,
        }
    }
}

/// One version turned away. It holds while the release pointer names it:
/// the pass drops every mark of another version as it reads the pointer
/// (`choice::plan`'s caller), so a release is tried at most once.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Mark {
    pub(crate) why: String,
    pub(crate) by: By,
    /// A person asked for the rollback this mark came of (`cli.rs`
    /// `cli_roll_back`; its `by` is `Rollback`).
    #[serde(default, skip_serializing_if = "is_false")]
    pub(crate) person: bool,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

fn is_false(b: &bool) -> bool {
    !*b
}

impl Mark {
    pub(crate) fn new(why: impl Into<String>, by: By) -> Self {
        Mark { why: why.into(), by, person: false, extra: Extra::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct State {
    /// The folder sessions start from; None until the first install.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) current: Option<Slot>,
    /// The folder to go back to from `current`, while there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) previous: Option<Slot>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) bad: BTreeMap<String, Mark>,
    /// The watch over `current`'s first sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) canary: Option<Canary>,
    #[serde(flatten)]
    pub(crate) extra: Extra,
}

impl State {
    /// The versions turned away, each with why.
    pub(crate) fn bad_whys(&self) -> BTreeMap<String, String> {
        self.bad.iter().map(|(v, m)| (v.clone(), m.why.clone())).collect()
    }

    /// The folders the record names: none of them is swept.
    pub(crate) fn named(&self) -> Vec<String> {
        self.current.iter().chain(&self.previous).map(|s| s.dir.clone()).collect()
    }
}

/// Why the record says nothing.
#[derive(Debug)]
pub(crate) enum Bad {
    /// It is there and will not read: what it says is not known, and may be in
    /// a moment.
    Unread(String),
    /// It does not parse.
    Damaged(String),
}

impl std::fmt::Display for Bad {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let (Bad::Unread(why) | Bad::Damaged(why)) = self;
        f.write_str(why)
    }
}

/// What each tree's record named current when this process last read or wrote
/// it.
static CURRENT: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());

fn noted(root: &Path, state: State) -> State {
    let mut all = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    match &state.current {
        Some(slot) => drop(all.insert(root.to_path_buf(), slot.dir.clone())),
        None => drop(all.remove(root)),
    }
    state
}

/// The folder it named, for a start while it cannot be read.
pub(crate) fn last_current(root: &Path) -> Option<String> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).get(root).cloned()
}

/// As another process finds it.
#[cfg(test)]
pub(crate) fn forget_current(root: &Path) {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).remove(root);
}

fn unread(root: &Path, e: &std::io::Error) -> String {
    format!("{} cannot be read: {e}", root.join(FILE).display())
}

/// The record as it is on disk, for a reader that only looks. A tree with
/// none reads as empty (`lost_in`). A record that does not parse is an Err,
/// which a launch refuses as damaged until it is rebuilt.
pub(crate) fn read_in(root: &Path) -> Result<State, Bad> {
    match fs::read(root.join(FILE)) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(|state| noted(root, state))
            .map_err(|e| Bad::Damaged(format!("its {FILE} does not read: {e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(Bad::Unread(unread(root, &e))),
    }
}

/// Whether the tree has no record to go by: `state.json` missing, or there but
/// not parsing. Such a tree is rebuilt from what is on disk (`cli.rs`
/// `recover_in`).
pub(crate) fn lost_in(root: &Path) -> bool {
    match fs::read(root.join(FILE)) {
        Ok(bytes) => serde_json::from_slice::<State>(&bytes).is_err(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// `state.lock`, held: the one change of the record under way.
pub(crate) struct Held {
    _lock: fs::File,
    root: PathBuf,
}

/// Takes `state.lock`. Held only for a read and a write of the record,
/// never across a download, a probe, a hash or a sweep.
pub(crate) fn lock_in(root: &Path) -> Result<Held, String> {
    crate::secret::own_dir(root).map_err(|e| format!("mkdir {}: {e}", root.display()))?;
    let lock = crate::secret::open_private(&root.join(LOCK)).map_err(|e| format!("{LOCK}: {e}"))?;
    lock.lock().map_err(|e| format!("{LOCK}: {e}"))?;
    Ok(Held { _lock: lock, root: root.to_path_buf() })
}

impl Held {
    /// The record; with none there, an empty one. One that does not parse
    /// reads as empty and is not written back unless a change
    /// makes something of it (the pass's flip): an empty record is never
    /// written over it for nothing (`cli.rs` `recover_in` rebuilds it).
    /// One that will not read, though it is there, is an Err: what it says is
    /// not known, and nothing may be written over it.
    pub(crate) fn load(&self) -> Result<State, String> {
        Ok(match fs::read(self.root.join(FILE)) {
            Ok(bytes) => match serde_json::from_slice(&bytes) {
                Ok(state) => noted(&self.root, state),
                Err(e) => {
                    crate::log::warn("cli", &format!("{}: {e}", self.root.join(FILE).display()));
                    State::default()
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(unread(&self.root, &e)),
        })
    }

    /// Writes `state` in one atomic step.
    pub(crate) fn save(&self, state: &State) -> Result<(), String> {
        super::step("state")?;
        let bytes = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
        crate::secret::write_private_synced(&self.root.join(FILE), &bytes).map_err(|e| format!("write {FILE}: {e}"))?;
        noted(&self.root, state.clone());
        Ok(())
    }
}

/// One change of the record: read under the lock, changed by `f`, written
/// back in one step where it changed.
pub(crate) fn change<T>(root: &Path, f: impl FnOnce(&mut State) -> T) -> Result<T, String> {
    let held = lock_in(root)?;
    let mut state = held.load()?;
    let before = state.clone();
    let out = f(&mut state);
    if state != before {
        held.save(&state)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tonarius-cli-state-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_change_writes_the_record_whole_and_only_when_it_changed() {
        let root = scratch("change");
        assert_eq!(read_in(&root).unwrap(), State::default(), "nothing installed");
        change(&root, |_| ()).unwrap();
        assert!(!root.join(FILE).exists(), "nothing changed, nothing written");
        change(&root, |s| s.bad.insert("1.0.0".into(), Mark::new("x", By::Probe))).unwrap();
        assert_eq!(read_in(&root).unwrap().bad["1.0.0"].by, By::Probe);
        fs::write(root.join(FILE), "{not json").unwrap();
        assert!(matches!(read_in(&root), Err(Bad::Damaged(_))), "a launch refuses it");
        assert!(lost_in(&root));
        change(&root, |s| s.bad.clear()).unwrap();
        assert!(read_in(&root).is_err(), "no empty record written over it for nothing");
        change(&root, |s| s.bad.insert("2.0.0".into(), Mark::new("y", By::Probe))).unwrap();
        assert_eq!(read_in(&root).unwrap().bad.len(), 1, "a change that makes something of it writes it");
        assert!(!lost_in(&root));
        let _ = fs::remove_dir_all(&root);
    }

    /// The record of another build: its mark holds, and nothing beside it is lost.
    #[test]
    fn a_mark_of_an_unknown_origin_leaves_the_record_readable() {
        let root = scratch("origin");
        let record = r#"{
            "current": {"dir": "2.0.0-a", "version": "2.0.0"},
            "previous": {"dir": "1.0.0-a", "version": "1.0.0"},
            "bad": {
                "3.0.0": {"why": "x", "by": "somethingElse"},
                "3.1.0": {"why": "z", "by": "unknown"},
                "4.0.0": {"why": "y", "by": "probe"},
                "5.0.0": {"why": "w", "by": "rollback"}
            }
        }"#;
        fs::write(root.join(FILE), record).unwrap();
        assert!(!lost_in(&root));
        let read = read_in(&root).unwrap();
        assert_eq!(read.current.as_ref().map(|s| s.version.as_str()), Some("2.0.0"));
        assert_eq!(read.previous.as_ref().map(|s| s.version.as_str()), Some("1.0.0"));
        assert_eq!((read.bad["3.0.0"].why.as_str(), &read.bad["3.0.0"].by), ("x", &By::Unknown("somethingElse".into())));
        assert_eq!(read.bad["4.0.0"].by, By::Probe);
        // Written back with a change beside it, it is still turned away, and
        // by the word the other build gave.
        change(&root, |s| s.bad.remove("4.0.0")).unwrap();
        let again = read_in(&root).unwrap();
        assert_eq!((again.bad.len(), again.previous), (3, read.previous));
        let written: serde_json::Value = serde_json::from_slice(&fs::read(root.join(FILE)).unwrap()).unwrap();
        for (version, by) in [("3.0.0", "somethingElse"), ("3.1.0", "unknown"), ("5.0.0", "rollback")] {
            assert_eq!(written["bad"][version]["by"], by, "{version}");
        }
        let _ = fs::remove_dir_all(&root);
    }

    /// A field this build does not know stays with the record it is on, and
    /// goes with it.
    #[test]
    fn unknown_fields_are_written_back_and_go_with_their_record() {
        let root = scratch("extra");
        let record = r#"{
            "current": {"dir": "2.0.0-a", "version": "2.0.0", "wren": 1},
            "previous": {"dir": "1.0.0-a", "version": "1.0.0", "wren": [2]},
            "bad": {
                "3.0.0": {"why": "x", "by": "probe", "wren": {"a": null}},
                "4.0.0": {"why": "y", "by": "rollback", "person": true, "wren": "gone"}
            },
            "canary": {"version": "2.0.0", "run": "ab", "watched": 1, "settled": 0, "failures": [], "warned": false, "wren": 1.5},
            "wren": "whole"
        }"#;
        fs::write(root.join(FILE), record).unwrap();
        change(&root, |s| {
            s.canary.as_mut().unwrap().watched = 2;
            s.bad.remove("4.0.0");
        })
        .unwrap();
        let mut due: serde_json::Value = serde_json::from_str(record).unwrap();
        due["canary"]["watched"] = 2.into();
        due["bad"].as_object_mut().unwrap().remove("4.0.0");
        let written = || serde_json::from_slice::<serde_json::Value>(&fs::read(root.join(FILE)).unwrap()).unwrap();
        assert_eq!(written(), due);
        // Gone back to, a version keeps its own, and the one left takes its.
        change(&root, |s| s.current = s.previous.take()).unwrap();
        due["current"] = due["previous"].take();
        due.as_object_mut().unwrap().remove("previous");
        assert_eq!(written(), due);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_record_that_will_not_read_is_not_written_over() {
        let root = scratch("held");
        change(&root, |s| s.bad.insert("1.0.0".into(), Mark::new("x", By::Probe))).unwrap();
        let held = crate::records::Unreadable::hold(&root.join(FILE));
        assert!(change(&root, |s| s.bad.insert("2.0.0".into(), Mark::new("y", By::Probe))).is_err());
        assert!(!lost_in(&root), "one held by another program is not lost");
        drop(held);
        assert!(read_in(&root).unwrap().bad.contains_key("1.0.0"));
        let _ = fs::remove_dir_all(&root);
    }
}
