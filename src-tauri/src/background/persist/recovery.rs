//! Snapshot the old generation once, before any new helper can start.
//! helpers.json is rewritten after restore, so preserve unresolved jobs
//! separately until they are seen gone or the container restarts.
use super::*;
use crate::keeper::{self, LastTies, Unfinished};
use keeper::{container_start, stale_start};
use std::path::{Path, PathBuf};

pub(crate) struct Retired {
    pub(super) ties: LastTies,
    pub(super) loaded: Loaded<Records>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Pending {
    start: Option<String>,
    account: Option<String>,
    cli: Option<(u32, u64)>,
    job: Option<Unfinished>,
}

#[derive(Default, Serialize, Deserialize)]
pub(crate) struct Waiting {
    #[serde(skip)]
    start: Option<String>,
    /// Helpers of the last core are yet to be read (`Store::is_unread`): any of
    /// them may still be at work, on any account. For this core only, as the
    /// next one tries the file again.
    #[serde(skip)]
    unread: bool,
    pending: Vec<Pending>,
}

impl Waiting {
    fn add(&mut self, account: Option<String>, cli: Option<(u32, u64)>, job: Option<Unfinished>) {
        let pending = Pending { start: self.start.clone(), account, cli, job };
        if !self.pending.contains(&pending) {
            self.pending.push(pending);
        }
    }

    fn unknown(&mut self) {
        self.add(None, None, None);
    }

    pub fn scan(&mut self) {
        self.pending.retain(|p| !p.job.as_ref().map_or_else(|| cli_gone(p.cli), Unfinished::gone));
    }

    pub fn blocks(&self, path: &str) -> bool {
        self.unread || self.pending.iter().any(|p| p.account.as_deref().is_none_or(|a| a == path))
    }

    #[cfg(test)]
    pub fn any(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Holds the accounts of the helpers in `loaded` that may still be at work,
    /// but for those `known_job` answers for. Returns the account of each one
    /// that names it.
    fn collect(
        &mut self,
        loaded: &mut Loaded<Records>,
        ties: &LastTies,
        known_job: impl Fn(&str) -> bool,
    ) -> HashMap<String, Option<String>> {
        let mut accounts = HashMap::new();
        if loaded.torn {
            self.unknown();
        }
        for records in loaded.main.iter().chain(&loaded.since) {
            for v in &records.bad {
                let account = v["spec"]["accountPath"].as_str().filter(|a| account_path(a)).map(String::from);
                if let Some(id) = v["id"].as_str() {
                    accounts.insert(id.to_owned(), account.clone());
                }
                if !stale_start(v["containerStart"].as_str(), self.start.as_deref()) {
                    self.add(account, None, None);
                }
            }
        }
        // One set aside held its account in the start it was first read in.
        for s in loaded.main.iter_mut().chain(&mut loaded.since).chain(&mut loaded.aside).flat_map(|r| &mut r.saved) {
            let account = Some(s.spec.account_path.clone()).filter(|a| account_path(a));
            // The same helper as an earlier file has it is not taken up.
            let first = accounts.insert(s.id.clone(), account.clone()).is_none();
            if stale_start(s.container_start.as_deref(), self.start.as_deref()) {
                s.cli_gone = true;
                s.unsure = false;
                s.cli = None;
            } else if first && (s.running || s.unsure) && !s.cli_gone && !ties.confirmed(&s.id) && !known_job(&s.id) && !cli_gone(s.cli) {
                self.add(account, s.cli, None);
            }
        }
        accounts
    }

    /// The jobs `retire_guest` could not see out.
    fn hold_jobs(&mut self, accounts: &HashMap<String, Option<String>>, left: Vec<Unfinished>, broken: Vec<Option<String>>) {
        for job in left {
            self.add(accounts.get(job.id()).cloned().flatten(), None, Some(job));
        }
        for id in broken {
            self.add(id.and_then(|id| accounts.get(&id).cloned().flatten()), None, None);
        }
    }

    fn read_late(&mut self, loaded: &mut Loaded<Records>, ties: &LastTies, more: bool) {
        // Their jobs are held for since the start.
        let held: Vec<String> = self.pending.iter().filter_map(|p| p.job.as_ref()).map(|j| j.id().to_owned()).collect();
        self.collect(loaded, ties, |id| held.iter().any(|h| h == id));
        self.unread = more;
    }

    fn publish(&mut self, path: &Path, persist: impl FnOnce(&Path, &[u8]) -> std::io::Result<()>) {
        self.scan();
        let persisted = serde_json::to_vec(&*self).map_err(std::io::Error::other).and_then(|b| persist(path, &b));
        if persisted.is_err() {
            self.unknown();
            crate::log::warn("background", "Could not save guest job recovery status");
        }
    }
}

fn account_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    if crate::core_volume::root().is_none() {
        return true;
    }
    let Ok(root) = crate::accounts::default_accounts_root() else { return false };
    let Some(name) = Path::new(path).file_name().and_then(|n| n.to_str()) else { return false };
    crate::accounts::validate_name(name).is_ok()
        && [Provider::Claude, Provider::Codex].iter().any(|p| root.join(p.accounts_dir()).join(name).to_str() == Some(path))
}

fn recover(
    path: &Path,
    helpers: &Store,
    start: Option<String>,
    retire: impl FnOnce(Option<&str>) -> (LastTies, Vec<Unfinished>, Vec<Option<String>>),
    persist: impl FnOnce(&Path, &[u8]) -> std::io::Result<()>,
) -> (Retired, Waiting) {
    use crate::secret::read_private;
    let mut waiting = match read_private(path, 4 << 20) {
        Ok(None) => Waiting::default(),
        result => result.ok().flatten().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_else(|| {
            let mut w = Waiting { start: start.clone(), ..Waiting::default() };
            w.unknown();
            w
        }),
    };
    // A previous launch may have failed to publish recovery state
    // before new jobs started. No snapshot-wide generation is authoritative.
    waiting.pending.retain(|p| !stale_start(p.start.as_deref(), start.as_deref()));
    waiting.start = start;
    let mut loaded = helpers.load(split);
    waiting.unread = helpers.is_unread();
    let (ties, left, broken) = retire(waiting.start.as_deref());
    let accounts = waiting.collect(&mut loaded, &ties, |id| left.iter().any(|j| j.id() == id));
    waiting.hold_jobs(&accounts, left, broken);
    waiting.publish(path, persist);
    (Retired { ties, loaded }, waiting)
}

static WAITING: LazyLock<Mutex<Waiting>> = LazyLock::new(Default::default);

/// Why the account at `path` is left alone: a helper of the last core may still
/// be at its files.
pub(crate) fn guest_account_held(path: &str) -> Option<String> {
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    waiting.scan();
    waiting.blocks(path).then(|| unread_why().filter(|_| waiting.unread).unwrap_or_else(|| "A previous helper exit is unconfirmed".into()))
}

fn state_file() -> PathBuf {
    crate::paths::data_dir().join("guest-retirement.json")
}

pub(crate) fn retire_guest() -> Retired {
    let (retired, waiting) =
        recover(&state_file(), &KEEP.store, container_start(), keeper::retire_guest, crate::secret::write_private_synced);
    *WAITING.lock().unwrap_or_else(|e| e.into_inner()) = waiting;
    retired
}

/// The helpers of the last core that could not be read before: each holds its
/// own account now, where all were held for them.
pub(super) fn read_late(loaded: &mut Loaded<Records>, ties: &LastTies) {
    // Outside an environment nothing is held.
    if crate::core_volume::root().is_none() {
        return;
    }
    let mut waiting = WAITING.lock().unwrap_or_else(|e| e.into_inner());
    waiting.read_late(loaded, ties, KEEP.store.unread().len() > 1);
    waiting.publish(&state_file(), crate::secret::write_private_synced);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::background::testkit::with_lines;
    use crate::secret::write_private_synced;
    use serde_json::json;
    use std::fs;

    fn helpers(root: &tempfile::TempDir) -> Store {
        Store::for_test(root.path(), "helpers")
    }

    fn saved(retired: &Retired) -> &[Saved] {
        retired.loaded.main.as_ref().map_or(&[], |records| &records.saved)
    }

    #[test]
    fn an_unread_file_holds_every_account_until_it_reads() {
        let root = tempfile::tempdir().unwrap();
        let state = root.path().join("recovery");
        let mut working = with_lines(false);
        working.queue = Vec::new();
        working.running = true;
        working.cli = None;
        working.spec.account_path = "busy".into();
        fs::write(root.path().join("helpers.json"), json!([working]).to_string()).unwrap();
        let store = helpers(&root);
        let unread = crate::records::Unreadable::hold(&store.main());
        let (retired, mut waiting) = recover(&state, &store, Some("first".into()), |_| Default::default(), write_private_synced);
        assert!(saved(&retired).is_empty() && waiting.blocks("busy") && waiting.blocks("idle"));
        drop(unread);
        let kept: Waiting = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
        assert!(!kept.blocks("idle"), "the next core looks for itself");
        store.open();
        assert!(store.catch_up(split, |mut loaded| {
            waiting.read_late(&mut loaded, &retired.ties, false);
            assert_eq!(loaded.main.unwrap().saved.len(), 1);
        }));
        assert!(waiting.blocks("busy") && !waiting.blocks("idle"));
    }

    #[test]
    fn unreadable_and_partial_records_block_only_what_they_can_affect() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("helpers.json");
        let state = root.path().join("recovery");
        let run = |id: &str| recover(&state, &helpers(&root), Some(id.into()), |_| Default::default(), write_private_synced);
        let mut valid = with_lines(false);
        valid.queue = Vec::new();
        valid.running = false;
        valid.spec.account_path = "good".into();
        fs::write(&file, json!([valid,{"id":"bad","spec":{"accountPath":"bad"}}]).to_string()).unwrap();
        let (retired, waiting) = run("first");
        assert_eq!(saved(&retired).len(), 1);
        assert!(waiting.blocks("bad") && !waiting.blocks("good"));
        fs::write(&file, "[]").unwrap();
        assert!(run("first").1.blocks("bad"), "restore may replace the old snapshot");
        fs::write(&file, "{").unwrap();
        assert!(run("first").1.blocks("good"));
        fs::write(&file, "[]").unwrap(); // restore replaces the torn snapshot
        assert!(!run("second").1.any());
        assert!(!run("second").1.any(), "an immediate crash must not revive stale evidence");
        fs::write(&file, "[{}]").unwrap();
        assert!(run("second").1.blocks("good"));
    }

    #[test]
    fn pre_spawn_crash_and_reused_pid_only_hold_this_container_start() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("helpers.json");
        let state = root.path().join("recovery");
        let mut record = with_lines(false);
        record.queue = Vec::new();
        record.container_start = Some("first".into());
        record.cli = None;
        record.spec.account_path = "a".into();
        let mut other = with_lines(false);
        other.queue = Vec::new();
        other.container_start = Some("first".into());
        other.id = "second".into();
        other.spec.account_path = "b".into();
        let pid = std::process::id();
        other.cli = Some((pid, keeper::inspect_start(pid as i32).unwrap().unwrap()));
        fs::write(&file, json!([record, other]).to_string()).unwrap();
        let run = |id: &str| recover(&state, &helpers(&root), Some(id.into()), |_| Default::default(), write_private_synced);
        let (retired, waiting) = run("first");
        assert_eq!(saved(&retired).len(), 2);
        assert!(waiting.blocks("a") && waiting.blocks("b") && !waiting.blocks("c"));
        let (retired, waiting) = run("second");
        assert!(!waiting.any());
        assert!(saved(&retired).iter().all(|s| s.cli_gone && s.cli.is_none() && !s.unsure));
    }

    #[test]
    fn failed_retirement_write_cannot_mark_new_jobs_stale_after_a_second_crash() {
        let root = tempfile::tempdir().unwrap();
        let state = root.path().join("recovery");
        let file = root.path().join("helpers.json");
        // Even a legacy summary still naming A cannot clear a B record.
        write_private_synced(&state, br#"{"start":"A","pending":[{"start":"A","account":"old"}]}"#).unwrap();
        let (_, held) =
            recover(&state, &helpers(&root), Some("B".into()), |_| Default::default(), |_, _| Err(std::io::Error::other("disk full")));
        assert!(held.any());
        let mut current = with_lines(false);
        current.queue = Vec::new();
        current.container_start = Some("B".into());
        current.spec.account_path = "current".into();
        current.cli = None;
        fs::write(&file, json!([current, {"containerStart":"A","spec":{"accountPath":"old"}}]).to_string()).unwrap();
        let (jobs, held) = recover(
            &state,
            &helpers(&root),
            Some("B".into()),
            |start| {
                assert_eq!(start, Some("B"));
                Default::default()
            },
            write_private_synced,
        );
        assert!(held.blocks("current") && !held.blocks("old"));
        assert!(!saved(&jobs)[0].cli_gone);
    }

    #[test]
    fn a_later_scan_releases_only_confirmed_jobs() {
        let mut waiting = Waiting::default();
        waiting.add(Some("one".into()), Some((0x3fff_fffc, 1)), None);
        waiting.add(Some("two".into()), None, None);
        assert!(waiting.blocks("one"));
        waiting.scan();
        assert!(!waiting.blocks("one") && waiting.blocks("two"));
        assert!(container_start().is_some());
    }
}
