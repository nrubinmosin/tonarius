use super::{
    check::Until,
    driver::sidecar::{bind_inventory, BindContainer},
    store::{BindReservation, BindReservations, Entry, Grants, Store, FULL},
    EnvironmentId,
};
use crate::{desktop::volume, held::Dir};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tonarius_docker_proxy::host_bind::{self, Action, Bind, Full, Probe, Resolved, Source};
use windows::Win32::Globalization::{CompareStringOrdinal, CSTR_EQUAL};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_TRAVERSE,
};

const UNVERIFIED: &str = "Tonarius could not verify the Windows path.";
const DRIVE_ROOT: &str = "Tonarius refuses a whole Windows drive because it can contain private files and credentials.";
const TOO_LARGE: &str = "Tonarius could not check all entries in the Windows folder.";

/// How much of the registry one environment's bind reservations may take. All
/// environments keep them there, beside the journals of updates and removals.
const OWN_ROWS: usize = 512;
const OWN_BYTES: usize = 256 * 1024;
/// How much those of all environments may take, which leaves a quarter of the
/// registry to everything else in it.
const ALL_BYTES: usize = 768 * 1024;

/// Held while the reservations are read, changed and written back, and for
/// nothing that asks Docker or opens a folder: every environment's checks wait
/// for it. What was asked before it is a `Seen`.
static ADMISSION: Mutex<()> = Mutex::new(());

#[derive(Debug, Default)]
pub(super) struct ProbeFailure {
    pub blocked_by: Option<String>,
    pub full: Option<Full>,
    /// For Tonarius's log. The guest is never sent it.
    pub why: String,
}

impl ProbeFailure {
    fn because(why: impl Into<String>) -> Self {
        Self { why: why.into(), ..Default::default() }
    }
}

/// An error of the registry. Its text stays out: it can quote what the file
/// holds of other environments.
impl From<String> for ProbeFailure {
    fn from(why: String) -> Self {
        if why == FULL {
            return Self { full: Some(Full::Shared), ..Self::because(FULL) };
        }
        Self::because("Tonarius could not read or change its registry of environments")
    }
}

pub(super) fn probe(entry: &Entry, probe: &Probe, until: &Until) -> Result<Vec<Resolved>, ProbeFailure> {
    let root = crate::paths::data_dir();
    if matches!(probe.action, Action::Commit | Action::Release) {
        let own = |rows: &BindReservations| rows.get(&probe.id).is_some_and(|row| owns_reservation(entry, row));
        if !own(&Store::bind_reservations(&root)?) {
            return Ok(Vec::new());
        }
        let inventory = if probe.action == Action::Release { bind_inventory(entry, until.at)? } else { Vec::new() };
        let _admission = ADMISSION.lock().unwrap();
        let mut rows = Store::bind_reservations(&root)?;
        if let Some(row) = rows.get_mut(&probe.id).filter(|row| owns_reservation(entry, row)) {
            if probe.action == Action::Commit || in_inventory(&probe.id, row, &inventory) {
                row.observed = true;
            } else {
                rows.remove(&probe.id);
            }
            Store::write_bind_reservations(&root, rows)?;
        }
        return Ok(Vec::new());
    }

    let identities = if probe.action == Action::Verify {
        Vec::new()
    } else {
        let mut grants = Store::grants(&root)?;
        folder_ids(&grants.remove(entry.record.id.as_str()).unwrap_or_default().host_read)
    };
    let mut policy = Policy::current().map_err(|_| ProbeFailure::because("Tonarius could not tell which folders it protects"))?;
    let result = policy.resolve_probe_binds(&probe.binds, &identities)?;
    if matches!(probe.action, Action::Check | Action::Reserve) && !result.is_empty() {
        let sources = result.iter().map(|bind| bind.source.clone()).collect::<Vec<_>>();
        let keep = probe.action == Action::Reserve;
        // A check comes before the person is asked. Docker says which rows no
        // longer count, which matters only where they leave no room.
        if keep || room(&Store::bind_reservations(&root)?, &probe.id, &reservation(entry, sources.clone(), now())).is_err() {
            admit(&root, entry, &probe.id, sources, keep, || bind_inventory(entry, until.at), || until.over())?;
        }
    }
    Ok(result)
}

/// The reservations, then what Docker had, in this order and with no lock: a
/// row that came or was confirmed in between has its container maybe not in
/// this inventory, and is not judged by it. A container whose row went in
/// between counts with what that row held.
struct Seen<'a> {
    rows: BindReservations,
    inventory: &'a [BindContainer],
    /// What the containers without a row mount, which takes opening it. None
    /// for one that cannot be told.
    mounts: BTreeMap<&'a str, Option<Vec<Source>>>,
}

impl<'a> Seen<'a> {
    fn new(rows: BindReservations, inventory: &'a [BindContainer], engine: &str, writes: bool) -> Self {
        let without = inventory.iter().filter(|container| !recorded(&rows, engine, container));
        let mounts = without.map(|container| (container.id.as_str(), mounted(container, writes))).collect();
        Self { rows, inventory, mounts }
    }

    /// What a container without a row now has of the host, None where it cannot
    /// be told.
    fn sources(&self, container: &BindContainer) -> Option<&[Source]> {
        match self.mounts.get(container.id.as_str()) {
            Some(looked) => looked.as_deref(),
            None => self.rows.get(container.labels[host_bind::STAMP].as_str()?).map(|row| row.sources.as_slice()),
        }
    }

    /// Whether the inventory is younger than what the row says.
    fn knows(&self, id: &str, row: &BindReservation) -> bool {
        self.rows.get(id).is_some_and(|before| before.observed == row.observed)
    }
}

fn recorded(rows: &BindReservations, engine: &str, container: &BindContainer) -> bool {
    container.labels[host_bind::STAMP]
        .as_str()
        .and_then(|id| rows.get(id))
        .is_some_and(|row| row.engine == engine && container.labels[host_bind::WORKLOAD] == row.environment)
}

/// The host folders and files a container has, without the read-only ones where
/// the new sources write nothing.
fn mounted(container: &BindContainer, writes: bool) -> Option<Vec<Source>> {
    let mut found = Vec::new();
    for mount in container.mounts.as_array()?.iter().filter(|mount| mount["Type"] == "bind") {
        let read_only = !mount["RW"].as_bool()?;
        if read_only && !writes {
            continue;
        }
        let text = mount["Source"].as_str().and_then(host_bind::windows_source)?;
        let file = open(Path::new(&text)).ok()?;
        let path = final_path(&file.file).ok()?;
        found.push(identity(&path, &file, read_only).ok()?);
    }
    Some(found)
}

/// Whether the registry takes a reservation, and with `keep` puts it there.
/// Rows found to be over are taken out whatever the answer.
fn admit(
    root: &Path,
    entry: &Entry,
    id: &str,
    sources: Vec<Source>,
    keep: bool,
    inventory: impl Fn() -> Result<Vec<BindContainer>, String>,
    over: impl Fn() -> bool,
) -> Result<(), ProbeFailure> {
    let engine = &entry.record.engine_id;
    let writes = sources.iter().any(|source| !source.read_only);
    let before = Store::bind_reservations(root)?;
    // Docker's own words can name anything.
    let inventory = inventory().map_err(|_| ProbeFailure::because("Docker's containers with Windows binds could not be listed"))?;
    let seen = Seen::new(before, &inventory, engine, writes);
    let _admission = ADMISSION.lock().unwrap();
    if over() {
        // The request was refused meanwhile.
        return Err(ProbeFailure::because("the check was given up"));
    }
    let entries = Store::snapshot(root)?;
    let removed = |id: &str| !entries.iter().any(|entry| entry.record.id.as_str() == id);
    let mut rows = Store::bind_reservations(root)?;
    let before = rows.len();
    let answer = if keep {
        reserve(&mut rows, entry, id, sources, &seen, removed, now())
    } else {
        retire(&mut rows, engine, &seen, removed, now());
        room(&rows, id, &reservation(entry, sources, now()))
    };
    if answer.is_ok() && keep {
        Store::write_bind_reservations(root, rows)?;
    } else if rows.len() < before {
        // The answer stands without this.
        let _ = Store::write_bind_reservations(root, rows);
    }
    answer
}

fn reservation(entry: &Entry, sources: Vec<Source>, created: u64) -> BindReservation {
    BindReservation {
        engine: entry.record.engine_id.clone(),
        environment: entry.record.id.as_str().into(),
        observed: false,
        created,
        sources,
    }
}

fn owns_reservation(entry: &Entry, row: &BindReservation) -> bool {
    row.engine == entry.record.engine_id && row.environment == entry.record.id.as_str()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn in_inventory(id: &str, row: &BindReservation, inventory: &[BindContainer]) -> bool {
    inventory.iter().any(|c| c.labels[host_bind::STAMP] == id && c.labels[host_bind::WORKLOAD] == row.environment)
}

fn expired(row: &BindReservation, time: u64) -> bool {
    time.saturating_sub(row.created) >= host_bind::RESERVATION_GRACE_SECS
}

/// Which old reservations the sidecar has no receipt for, as `missing` says.
pub(super) fn unconfirmed(
    entry: &Entry,
    mut missing: impl FnMut(&[String]) -> Result<Vec<String>, String>,
) -> Result<BTreeSet<String>, String> {
    let time = now();
    let candidates = Store::bind_reservations(&crate::paths::data_dir())?
        .into_iter()
        .filter_map(|(id, row)| (owns_reservation(entry, &row) && expired(&row, time) && !row.observed).then_some(id))
        .collect::<Vec<_>>();
    let mut absent = BTreeSet::new();
    for batch in candidates.chunks(64) {
        let ids = missing(batch)?;
        if ids.len() > batch.len() || ids.iter().any(|id| !batch.contains(id)) {
            return Err(UNVERIFIED.into());
        }
        absent.extend(ids);
    }
    Ok(absent)
}

/// Takes those of them out that Docker has no container for either.
pub(super) fn reconcile(
    entry: &Entry,
    absent: &BTreeSet<String>,
    until: &Until,
    current: impl FnOnce() -> Result<bool, String>,
) -> Result<(), String> {
    let root = crate::paths::data_dir();
    let inventory = bind_inventory(entry, until.at)?;
    let _admission = ADMISSION.lock().unwrap();
    if until.over() || !current()? {
        return Ok(());
    }
    let mut rows = Store::bind_reservations(&root)?;
    if retire_missing(&mut rows, entry, now(), absent, &inventory) {
        Store::write_bind_reservations(&root, rows)?;
    }
    Ok(())
}

fn retire_missing(rows: &mut BindReservations, entry: &Entry, time: u64, absent: &BTreeSet<String>, inventory: &[BindContainer]) -> bool {
    let before = rows.len();
    rows.retain(|id, row| {
        !absent.contains(id) || !owns_reservation(entry, row) || !expired(row, time) || row.observed || in_inventory(id, row, inventory)
    });
    rows.len() != before
}

/// What a row takes of the registry's JSON.
fn row_bytes(id: &str, row: &BindReservation) -> Result<usize, String> {
    // Two quotes, a colon and a comma.
    Ok(serde_json::to_vec(row).map_err(|why| why.to_string())?.len() + id.len() + 4)
}

/// Whether one more row fits. Rows already there stay, however many they are:
/// only a new reservation is held to the limits.
fn room(rows: &BindReservations, id: &str, new: &BindReservation) -> Result<(), ProbeFailure> {
    let (mut count, mut own, mut all) = (1, row_bytes(id, new)?, row_bytes(id, new)?);
    for (id, row) in rows {
        let bytes = row_bytes(id, row)?;
        all += bytes;
        if row.environment == new.environment {
            count += 1;
            own += bytes;
        }
    }
    let full = if count > OWN_ROWS || own > OWN_BYTES {
        Full::Environment
    } else if all > ALL_BYTES {
        Full::Shared
    } else {
        return Ok(());
    };
    Err(ProbeFailure { full: Some(full), ..ProbeFailure::because(full.reason()) })
}

/// Drops the rows whose container is gone.
fn retire(rows: &mut BindReservations, engine: &str, seen: &Seen, removed: impl Fn(&str) -> bool, time: u64) {
    rows.retain(|id, row| {
        // Removing the environment can destroy the sidecar's release queue.
        let expired = expired(row, time) && removed(&row.environment);
        if row.engine != engine {
            // A former engine cannot be asked. Should it return, `reserve`
            // checks the mounts of its containers that have no row.
            return !expired;
        }
        let present = in_inventory(id, row, seen.inventory);
        if !present && (row.observed || expired) && seen.knows(id, row) {
            return false;
        }
        row.observed |= present;
        true
    });
}

fn reserve(
    rows: &mut BindReservations,
    entry: &Entry,
    id: &str,
    sources: Vec<Source>,
    seen: &Seen,
    removed: impl Fn(&str) -> bool,
    time: u64,
) -> Result<(), ProbeFailure> {
    let engine = &entry.record.engine_id;
    retire(rows, engine, seen, removed, time);
    // The other bind can be another environment's, so neither path is named.
    let overlaps = || ProbeFailure::because("it overlaps another bind of a container, and one of the two is writable");
    for (i, source) in sources.iter().enumerate() {
        let existing = rows.values().filter(|row| &row.engine == engine).flat_map(|row| &row.sources);
        if sources[..i].iter().chain(existing).any(|old| host_bind::overlaps(source, old)) {
            return Err(overlaps());
        }
    }
    for container in seen.inventory.iter().filter(|container| !recorded(rows, engine, container)) {
        let Some(mounts) = seen.sources(container) else {
            let why = format!("what container {} mounts of this PC could not be checked", container.id);
            return Err(ProbeFailure { blocked_by: Some(container.id.clone()), ..ProbeFailure::because(why) });
        };
        if mounts.iter().any(|old| sources.iter().any(|source| host_bind::overlaps(source, old))) {
            return Err(overlaps());
        }
    }
    if rows.contains_key(id) {
        return Err(ProbeFailure::because("this request has a reservation already"));
    }
    let row = reservation(entry, sources, time);
    room(rows, id, &row)?;
    rows.insert(id.into(), row);
    Ok(())
}

fn folder_ids(folders: &[String]) -> Vec<String> {
    folders
        .iter()
        .filter_map(|folder| {
            let file = open(Path::new(folder)).ok()?;
            // A saved real path that has become a link cannot grant its target.
            (!file.redirected && file.file.metadata().ok()?.is_dir()).then(|| Dir::file_id(&file.file).ok()).flatten()
        })
        .collect()
}

pub(super) fn edit(id: &EnvironmentId, path: String, add: bool) -> Result<(), String> {
    let root = crate::paths::data_dir();
    if add {
        let folder = Policy::current()?.grant_folder(&path)?;
        give(&root, id, folder)
    } else {
        Store::edit_grants(
            &root,
            id,
            |_| true,
            |grants| {
                grants.host_read.retain(|folder| folder != &path);
                Ok(())
            },
        )
    }
}

pub(super) fn give(root: &Path, id: &EnvironmentId, folder: String) -> Result<(), String> {
    Store::give_grants(root, id, |_| true, |grants| add_folders(grants, [folder]))
}

pub(super) fn verify_folders(folders: &[String]) -> Result<Vec<String>, String> {
    let policy = Policy::current()?;
    folders
        .iter()
        .map(|folder| policy.grant_folder(folder).and_then(|path| if path == *folder { Ok(path) } else { Err(UNVERIFIED.into()) }))
        .collect()
}

pub(super) fn add_folders(grants: &mut Grants, folders: impl IntoIterator<Item = String>) -> Result<(), String> {
    grants.host_read.extend(folders);
    grants.host_read.sort_unstable();
    grants.host_read.dedup();
    if grants.host_read.len() > 128 {
        return Err("This environment already has the maximum of 128 host-read folders.".into());
    }
    Ok(())
}

pub(super) struct Policy {
    protected: Vec<(PathBuf, ProtectedFolder)>,
    deadline: Instant,
    entries_left: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ProtectedFolder {
    Profile,
    TonariusData,
    Accounts,
    TestAccounts,
    Library,
}

impl ProtectedFolder {
    fn reason(self) -> &'static str {
        match self {
            Self::Profile => "Tonarius protects the Windows user profile because it can contain personal files and credentials.",
            Self::TonariusData => "Tonarius protects its data folder because it holds private settings and session data.",
            Self::Accounts => "Tonarius protects CLI account folders because they can contain sign-in credentials.",
            Self::TestAccounts => "Tonarius protects the test build's account folders because they can contain sign-in credentials.",
            Self::Library => "Tonarius protects the Library folder because sessions in every project follow what it holds.",
        }
    }
}

impl Policy {
    // The guest gets a single refusal for path-policy errors
    // (`host_bind::refusal`). Tonarius's log has the path and the reason, and the
    // local folder picker can explain the category through grant_folder.
    fn resolve_probe_binds(&mut self, binds: &[Bind], identities: &[String]) -> Result<Vec<Resolved>, ProbeFailure> {
        binds
            .iter()
            .map(|bind| self.resolve(bind, identities).map_err(|why| ProbeFailure::because(format!("{}: {why}", clipped(&bind.source)))))
            .collect()
    }

    /// Tonarius's own folders as they are now, the Library's among them
    /// (`keep_library`). They are looked for with the walk for files, which finds
    /// one in OneDrive too: each has to be found before anything can be told to
    /// lie outside them. What is bound is still walked to as strictly as ever
    /// (`source`).
    pub fn current() -> Result<Self, String> {
        let sessions = crate::agents::account_paths_of_sessions;
        // Other tests' sessions are on accounts at no real path.
        #[cfg(test)]
        let sessions = || if tests::ALONE.get() { Vec::new() } else { sessions() };
        let sessions: Vec<PathBuf> = sessions();
        let home = dirs::home_dir().ok_or("The Windows user profile is unavailable.")?;
        let roots = [crate::accounts::accounts_root()?, crate::accounts::default_accounts_root()?];
        let library = crate::library::root_by(&crate::settings::known()?);
        let mut policy = Self::around(home, crate::paths::data_dir(), roots, sessions.into_iter())?;
        policy.keep_library(&library);
        Ok(policy)
    }

    /// The Library's folder, wherever the person keeps it, the last of the list.
    /// A letter `subst` made is written out first. One the walk cannot follow (on a
    /// share, its drive away) is no reason to refuse every bind, as nothing is
    /// bound from there: it counts as it is written, and where the system says it
    /// leads. A letter mapped to a share of this computer's own is a share too, and
    /// which of its folders that is is not known here.
    fn keep_library(&mut self, root: &Path) {
        let written_out = volume::unaliased(root);
        let local = written_out.as_deref().unwrap_or(root);
        let mut places = vec![root.to_path_buf()];
        match protection_path(local) {
            Ok(real) => places.push(real),
            Err(_) => {
                places.push(local.to_path_buf());
                // No share is asked: nothing on one can be bound.
                if volume::local_drive(local) {
                    let real = crate::library::resolved(local);
                    places.extend(real.to_str().and_then(|real| real.strip_prefix(r"\\?\")).map(PathBuf::from));
                }
            }
        }
        self.protected.extend(places.into_iter().map(|path| (path, ProtectedFolder::Library)));
        // A drive that had to wake for this took none of the time a bind has.
        self.deadline = Self::deadline();
    }

    /// Leaves the rest of the check its share of `check::LIMIT`.
    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(4)
    }

    fn around(home: PathBuf, data: PathBuf, roots: [PathBuf; 2], sessions: impl Iterator<Item = PathBuf>) -> Result<Self, String> {
        let mut policy = Self::new(Vec::new());
        let mut protected = vec![
            (home, ProtectedFolder::Profile),
            (data.join("accounts"), ProtectedFolder::Accounts),
            (data, ProtectedFolder::TonariusData),
        ];
        for root in roots {
            for provider in crate::provider::Provider::ALL {
                let path = root.join(provider.accounts_dir());
                let parent = match open_with(&path, Walk::File) {
                    Ok(parent) => parent,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => return Err(UNVERIFIED.into()),
                };
                let path = final_path_with(&parent.file, Walk::File)?;
                match fs::read_dir(verbatim(&path)) {
                    Ok(entries) => {
                        for entry in entries {
                            policy.step()?;
                            let entry = entry.map_err(|_| UNVERIFIED)?;
                            let meta = entry.metadata().map_err(|_| UNVERIFIED)?;
                            if meta.is_dir() || reparse(&meta) {
                                protected.push((path.join(entry.file_name()), ProtectedFolder::Accounts));
                            }
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(_) => return Err(UNVERIFIED.into()),
                }
            }
            protected.push((root, ProtectedFolder::Accounts));
        }
        protected.extend(sessions.map(|path| (path, ProtectedFolder::Accounts)));
        protected.sort_unstable();
        protected.dedup();
        for (path, folder) in protected {
            policy.step()?;
            policy.protected.push((protection_path(&path)?, folder));
        }
        Ok(policy)
    }

    pub fn new(protected: Vec<(PathBuf, ProtectedFolder)>) -> Self {
        Self { protected, deadline: Self::deadline(), entries_left: 150_000 }
    }

    pub fn grant_folder(&self, source: &str) -> Result<String, String> {
        let (path, file) = self.source(source).map_err(|refused| refused.why)?;
        if !file.file.metadata().map_err(|_| UNVERIFIED)?.is_dir() {
            return Err("Choose a Windows folder to grant read access.".into());
        }
        path.into_os_string().into_string().map_err(|_| UNVERIFIED.into())
    }

    pub fn resolve(&mut self, bind: &Bind, folders: &[String]) -> Result<Resolved, String> {
        let (path, file) = self.source(&bind.source).map_err(Refused::whole)?;
        let directory = file.file.metadata().map_err(|_| UNVERIFIED)?.is_dir();
        let source = identity(&path, &file, bind.read_only)?;
        if directory {
            self.check_tree(&path, file)?;
        } else if !Dir::single_link(&file.file).map_err(|_| UNVERIFIED)? {
            return Err("A host file bind must have only one hard link.".into());
        }
        let granted = bind.read_only && folders.iter().any(|id| id == &source.identity || source.parents.contains(id));
        let remember = if directory { Some(path.as_path()) } else { path.parent() };
        let remember_folder = (bind.read_only && !granted)
            .then(|| remember.and_then(Path::to_str).and_then(|folder| self.grant_folder(folder).ok()))
            .flatten();
        Ok(Resolved { source, granted, remember_folder })
    }

    fn source(&self, source: &str) -> Result<(PathBuf, OpenPath), Refused> {
        let source =
            host_bind::windows_source(source).ok_or_else(|| if drive_root(Path::new(source)) { DRIVE_ROOT } else { UNVERIFIED })?;
        let source = Path::new(&source);
        self.check_private(source, false)?;
        let file = open(source).map_err(|e| Refused { why: UNVERIFIED.into(), cause: e.raw_os_error() })?;
        let path = final_path(&file.file)?;
        if host_bind::windows_source(path.to_str().ok_or(UNVERIFIED)?).is_none() {
            return Err(
                if drive_root(&path) { DRIVE_ROOT } else { "The folder resolves to a Windows path Docker cannot share safely." }.into()
            );
        }
        self.check_private(&path, false)?;
        Ok((path, file))
    }

    fn check_private(&self, path: &Path, include_ancestors: bool) -> Result<(), String> {
        self.protected_by(path, include_ancestors, |_| true).map_or(Ok(()), |folder| Err(folder.reason().into()))
    }

    /// Why no file of an environment's goes into the folder at `path`: it is one
    /// of Tonarius's data, of the CLI accounts or of the Library. The profile as a
    /// whole is closed to binds alone (`host_file/places.rs`).
    pub fn kept_back(&self, path: &Path) -> Option<&'static str> {
        self.protected_by(path, false, |folder| folder != ProtectedFolder::Profile).map(ProtectedFolder::reason)
    }

    /// Why not even one allowed file comes from `path`. One of the Library may:
    /// the person says yes to that very file, and it holds no sign-in.
    pub fn kept_from_reading(&self, path: &Path) -> Option<&'static str> {
        let counts = |folder| !matches!(folder, ProtectedFolder::Profile | ProtectedFolder::Library);
        self.protected_by(path, false, counts).map(ProtectedFolder::reason)
    }

    fn protected_by(&self, path: &Path, include_ancestors: bool, counts: impl Fn(ProtectedFolder) -> bool) -> Option<ProtectedFolder> {
        let test_accounts = path
            .iter()
            .zip(path.iter().skip(1))
            .any(|(a, b)| a.eq_ignore_ascii_case(OsStr::new("test-build")) && b.eq_ignore_ascii_case(OsStr::new("accounts")));
        if test_accounts {
            return Some(ProtectedFolder::TestAccounts);
        }
        self.protected
            .iter()
            .filter(|(root, folder)| counts(*folder) && (below(path, root) || (include_ancestors && below(root, path))))
            .max_by_key(|(root, folder)| (root.components().count(), Reverse(*folder)))
            .map(|(_, folder)| *folder)
    }

    fn step(&mut self) -> Result<(), String> {
        self.entries_left = self.entries_left.checked_sub(1).ok_or(TOO_LARGE)?;
        if Instant::now() >= self.deadline {
            return Err(TOO_LARGE.into());
        }
        Ok(())
    }

    fn check_tree(&mut self, root: &Path, root_open: OpenPath) -> Result<(), String> {
        self.check_private(root, true)?;
        let mut dirs = vec![root.to_path_buf()];
        while let Some(dir) = dirs.pop() {
            self.step()?;
            let opened = if dir == root { None } else { Some(open(&dir).map_err(|_| UNVERIFIED)?) };
            let held = opened.as_ref().unwrap_or(&root_open);
            if final_path(&held.file)? != dir {
                return Err(UNVERIFIED.into());
            }
            for entry in fs::read_dir(verbatim(&dir)).map_err(|_| UNVERIFIED)? {
                self.step()?;
                let entry = entry.map_err(|_| UNVERIFIED)?;
                let meta = entry.metadata().map_err(|_| UNVERIFIED)?;
                if reparse(&meta) {
                    let name = entry.file_name();
                    let link =
                        Dir::host_path_component(&held.file, name.to_str().ok_or(UNVERIFIED)?, false, false).map_err(|_| UNVERIFIED)?;
                    if !reparse(&link.metadata().map_err(|_| UNVERIFIED)?) {
                        return Err(UNVERIFIED.into());
                    }
                    let link = local_target(&dir, &fs::read_link(entry.path()).map_err(|_| UNVERIFIED)?).map_err(|_| UNVERIFIED)?;
                    let target = final_path(&open(&link).map_err(|_| UNVERIFIED)?.file)?;
                    self.check_private(&target, true)?;
                    // Inside links reach only entries this same walk checks.
                    if !target.starts_with(root) {
                        return Err("A link inside the bind points outside its Windows folder.".into());
                    }
                } else if meta.is_dir() {
                    let path = dir.join(entry.file_name());
                    if entry.file_name().eq_ignore_ascii_case(OsStr::new("accounts")) {
                        self.check_private(&path, false)?;
                    }
                    dirs.push(path);
                }
            }
        }
        Ok(())
    }
}

/// Why a source does not pass, with Windows' error where that is the reason:
/// the number alone, as another error could name where a link leads. The folder
/// picker shows the first part alone.
struct Refused {
    why: String,
    cause: Option<i32>,
}

impl Refused {
    fn whole(self) -> String {
        match self.cause {
            Some(code) => format!("{} {}", self.why, io::Error::from_raw_os_error(code)),
            None => self.why,
        }
    }
}

impl From<String> for Refused {
    fn from(why: String) -> Self {
        Self { why, cause: None }
    }
}

impl From<&str> for Refused {
    fn from(why: &str) -> Self {
        why.to_owned().into()
    }
}

/// A path for a line of the log, as a guest wrote it: `LIMIT` bytes at most, and
/// three dots where it was longer. Cut after it is escaped, which can make ten
/// characters of one.
pub(super) fn clipped(path: &str) -> String {
    const LIMIT: usize = 300;
    let head = &path[..path.floor_char_boundary(LIMIT)];
    let mut shown = crate::library::exchange::legible(head);
    if head.len() < path.len() || shown.len() > LIMIT {
        shown.truncate(shown.floor_char_boundary(LIMIT));
        shown.push_str("...");
    }
    shown
}

fn drive_root(path: &Path) -> bool {
    path.is_absolute()
        && path.parent().is_none()
        && matches!(path.components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

/// What a path is walked for. OneDrive and its like make each file and folder
/// they keep in step a reparse point. Windows decides whether a program sees
/// that; Tonarius, on build 26100, sees plain files and folders.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Walk {
    /// To mount what is there. Such a file or folder is refused where it shows
    /// as a reparse point, as every one that is no link to a local place, and
    /// nobody puts anything into the folders on the way meanwhile.
    Bind,
    /// To read one file, or to find a folder of Tonarius's own. Such a file or
    /// folder is the one it is, whose content the first read fetches and not
    /// this walk, and others go on working in the folders on the way.
    File,
}

pub(super) struct OpenPath {
    pub file: File,
    pub parents: Vec<File>,
    pub redirected: bool,
}

fn identity(path: &Path, file: &OpenPath, read_only: bool) -> Result<Source, String> {
    let id = |file: &File| Dir::file_id(file).map_err(|_| UNVERIFIED.to_owned());
    Ok(Source {
        path: path.to_str().ok_or(UNVERIFIED)?.into(),
        read_only,
        identity: id(&file.file)?,
        parents: file.parents.iter().map(id).collect::<Result<_, _>>()?,
    })
}

fn open(path: &Path) -> io::Result<OpenPath> {
    open_with(path, Walk::Bind)
}

pub(super) fn open_with(path: &Path, walk: Walk) -> io::Result<OpenPath> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let path = path.to_str().ok_or_else(invalid)?;
    let mut path = PathBuf::from(path.strip_prefix(r"\\?\").unwrap_or(path));
    let shared = walk == Walk::File;
    for hop in 0..=16 {
        if !volume::local_drive(&path) {
            return Err(invalid());
        }
        let root = path.ancestors().last().ok_or_else(invalid)?;
        let drive = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0 | FILE_TRAVERSE.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE).0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(root)?;
        let mut parents = vec![drive];
        let mut walked = root.to_path_buf();
        let mut steps = path.strip_prefix(root).map_err(|_| invalid())?.components().peekable();
        let mut redirected = None;
        while let Some(Component::Normal(name)) = steps.next() {
            let parent = parents.last().unwrap();
            let name = name.to_str().ok_or_else(invalid)?;
            let has_child = steps.peek().is_some();
            let file = Dir::host_path_component(parent, name, has_child, shared)?;
            let meta = file.metadata()?;
            if reparse(&meta) && !(walk == Walk::File && Dir::in_cloud(&file)?) {
                // Every parent and the link itself are held against writes
                // and deletion. Read the link without opening its target.
                let link = fs::read_link(verbatim(&walked.join(name)))?;
                let mut target = local_target(&walked, &link)?;
                target.extend(steps);
                redirected = Some(target);
                break;
            }
            if has_child && !meta.is_dir() {
                return Err(invalid());
            }
            walked.push(name);
            // FILE_TRAVERSE means FILE_EXECUTE on a regular file. Only a
            // directory used as the root of further traversal needs it.
            if meta.is_dir() && !has_child {
                parents.push(Dir::host_path_component(parent, name, true, shared)?);
            } else {
                parents.push(file);
            }
        }
        match redirected {
            Some(target) => path = target,
            None if walked == path => return Ok(OpenPath { file: parents.pop().unwrap(), parents, redirected: hop != 0 }),
            None => return Err(invalid()),
        }
    }
    Err(invalid())
}

pub(super) fn verbatim(path: &Path) -> PathBuf {
    let mut exact = OsString::from(r"\\?\");
    exact.push(path);
    exact.into()
}

fn local_target(parent: &Path, link: &Path) -> io::Result<PathBuf> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
    let link = match link.components().next() {
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::VerbatimDisk(_)) => {
            Path::new(link.to_str().and_then(|path| path.strip_prefix(r"\\?\")).ok_or_else(invalid)?)
        }
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)) && link.is_absolute() => link,
        Some(Component::Prefix(_) | Component::RootDir) | None => return Err(invalid()),
        _ => link,
    };
    let mut path = if link.is_absolute() { PathBuf::new() } else { parent.to_path_buf() };
    let mut descended = link.is_absolute();
    for step in link.components() {
        match step {
            Component::ParentDir if descended || !path.pop() => return Err(invalid()),
            Component::ParentDir | Component::CurDir => {}
            Component::Normal(name) => {
                if name.to_str().is_none_or(|name| name.ends_with(['.', ' ']) || name.contains(':')) {
                    return Err(invalid());
                }
                descended = true;
                path.push(step);
            }
            _ => path.push(step),
        }
    }
    if !volume::local_drive(&path) {
        return Err(invalid());
    }
    Ok(path)
}

fn final_path(file: &File) -> Result<PathBuf, String> {
    final_path_with(file, Walk::Bind)
}

pub(super) fn final_path_with(file: &File, walk: Walk) -> Result<PathBuf, String> {
    let path = volume::final_path(file).map_err(|_| UNVERIFIED)?;
    let dos = path.strip_prefix(r"\\?\").ok_or(UNVERIFIED)?;
    let path = PathBuf::from(dos);
    let plain =
        !reparse(&file.metadata().map_err(|_| UNVERIFIED)?) || (walk == Walk::File && Dir::in_cloud(file).map_err(|_| UNVERIFIED)?);
    if !volume::local_drive(&path) || !plain {
        return Err(UNVERIFIED.into());
    }
    Ok(path)
}

/// Where a folder of Tonarius's own, or one its rules go by, really is.
pub(super) fn protection_path(path: &Path) -> Result<PathBuf, String> {
    match open_with(path, Walk::File) {
        Ok(file) => final_path_with(&file.file, Walk::File),
        // The default accounts folder may not have been created. Keep its
        // intended location protected even if an existing parent is an alias.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let parent = protection_path(path.parent().ok_or(UNVERIFIED)?)?;
            Ok(parent.join(path.file_name().ok_or(UNVERIFIED)?))
        }
        Err(_) => Err(UNVERIFIED.into()),
    }
}

fn reparse(meta: &fs::Metadata) -> bool {
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
}

pub(super) fn below(path: &Path, root: &Path) -> bool {
    let mut parts = path.components();
    root.components().all(|part| {
        parts.next().is_some_and(|candidate| {
            use std::os::windows::ffi::OsStrExt;
            let a: Vec<_> = part.as_os_str().encode_wide().collect();
            let b: Vec<_> = candidate.as_os_str().encode_wide().collect();
            // SAFETY: both UTF-16 slices are live for the duration of the call.
            unsafe { CompareStringOrdinal(&a, &b, true) == CSTR_EQUAL }
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_knows_each_refusal_of_a_folder_by_its_words() {
        for folder in [
            ProtectedFolder::Profile,
            ProtectedFolder::TonariusData,
            ProtectedFolder::Accounts,
            ProtectedFolder::TestAccounts,
            ProtectedFolder::Library,
        ] {
            assert!(tonarius_window::panels::refusal(folder.reason()), "{}", folder.reason());
        }
        assert!(tonarius_window::panels::refusal(DRIVE_ROOT));
        assert!(!tonarius_window::panels::refusal(UNVERIFIED), "a check that failed is for someone to look into");
    }

    #[test]
    fn host_read_refusals_name_only_the_protected_folder_category() {
        let mut policy = Policy::new(vec![
            (PathBuf::from(r"E:\fixture\profile"), ProtectedFolder::Profile),
            (PathBuf::from(r"E:\fixture\profile\tonarius"), ProtectedFolder::TonariusData),
        ]);
        for (picked, folder) in [
            (r"E:\fixture\profile\pictures", ProtectedFolder::Profile),
            (r"E:\fixture\profile\tonarius\settings", ProtectedFolder::TonariusData),
            (r"E:\fixture\test-build\accounts", ProtectedFolder::TestAccounts),
        ] {
            assert_eq!(policy.grant_folder(picked).unwrap_err(), folder.reason());
            assert!(policy.resolve_probe_binds(&[bind(Path::new(picked), true)], &[]).unwrap_err().blocked_by.is_none());
        }
        assert_eq!(policy.grant_folder(r"E:\").unwrap_err(), DRIVE_ROOT);
        assert!(policy.resolve_probe_binds(&[bind(Path::new(r"E:\"), true)], &[]).unwrap_err().blocked_by.is_none());
    }

    /// The profile is closed to binds alone, Tonarius's own folders to one file
    /// too, also where one is the profile itself.
    #[test]
    fn host_read_only_tonarius_own_folders_are_kept_back_from_a_single_file() {
        let (home, data) = (PathBuf::from(r"E:\fixture\profile"), PathBuf::from(r"E:\fixture\profile\tonarius"));
        let policy = Policy::new(vec![(home.clone(), ProtectedFolder::Profile), (data.clone(), ProtectedFolder::TonariusData)]);
        let picture = home.join("picture.png");
        assert_eq!((policy.kept_back(&picture), policy.kept_from_reading(&picture)), (None, None));
        assert_eq!(policy.grant_folder(picture.to_str().unwrap()).unwrap_err(), ProtectedFolder::Profile.reason());
        for kept in [Policy::kept_back, Policy::kept_from_reading] {
            assert_eq!(kept(&policy, &data.join("settings.json")), Some(ProtectedFolder::TonariusData.reason()));
        }
        assert!(policy.kept_back(Path::new(r"E:\fixture\test-build\accounts\a")).is_some());
        let same = Policy::new(vec![(home.clone(), ProtectedFolder::Profile), (home, ProtectedFolder::Accounts)]);
        assert_eq!(same.kept_back(&picture), Some(ProtectedFolder::Accounts.reason()));
        assert_eq!(same.grant_folder(picture.to_str().unwrap()).unwrap_err(), ProtectedFolder::Profile.reason());
    }

    /// The accounts and the Library kept outside the data folder are closed to a
    /// bind in them, of them, above them and through a link, granted folders
    /// included; what lies beside them is open.
    #[test]
    fn host_read_the_accounts_and_the_library_kept_elsewhere_are_closed_to_binds() {
        let temp = tempfile::tempdir().unwrap();
        let base = protection_path(temp.path()).unwrap();
        let (accounts, library) = (base.join(r"work\cli-accounts"), base.join(r"work\Library of mine"));
        let (temp, other) = (base.join(r"work\drafts"), base.join(r"work\Library of mine 2"));
        for folder in [accounts.join(r"anthropic\orchid"), library.join(r"skills\review"), temp.clone(), other.clone()] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(library.join(r"skills\review\SKILL.md"), "x").unwrap();
        let around = |library: &Path| {
            let roots = [accounts.clone(), accounts.clone()];
            let mut policy = Policy::around(base.join("profile"), base.join("tonarius"), roots, std::iter::empty()).unwrap();
            policy.keep_library(library);
            policy
        };
        let mut policy = around(&library);
        let granted = folder_ids(&[base.join("work").to_str().unwrap().to_owned()]);
        assert_eq!(granted.len(), 1);
        let mut refused = |path: &Path, folder: ProtectedFolder| {
            for read_only in [true, false] {
                let why = policy.resolve(&bind(path, read_only), &granted).unwrap_err();
                assert_eq!(why, folder.reason(), "{}", path.display());
            }
        };
        refused(&accounts, ProtectedFolder::Accounts);
        refused(&accounts.join(r"anthropic\orchid"), ProtectedFolder::Accounts);
        for path in [library.clone(), library.join("skills"), library.join(r"skills\review\SKILL.md")] {
            refused(&path, ProtectedFolder::Library);
            refused(Path::new(&path.to_str().unwrap().to_uppercase()), ProtectedFolder::Library);
        }
        if let Some(short) = crate::checkout::short_alias(&library) {
            refused(&short, ProtectedFolder::Library);
        }
        let alias = temp.join("alias");
        junction(&alias, &library.join("skills"));
        refused(&alias, ProtectedFolder::Library);
        // A folder with a link into it.
        refused(&temp, ProtectedFolder::Library);
        fs::remove_dir(&alias).unwrap();
        assert!(policy.resolve(&bind(&base.join("work"), true), &granted).is_err(), "above both");
        assert_eq!(policy.grant_folder(library.to_str().unwrap()).unwrap_err(), ProtectedFolder::Library.reason());
        for open in [&temp, &other] {
            assert!(policy.resolve(&bind(open, true), &granted).unwrap().granted, "{}", open.display());
        }

        // Above the Library alone, as a project that has it: its other folders stay open.
        let project = base.join("project");
        fs::create_dir_all(project.join("library")).unwrap();
        fs::create_dir_all(project.join("src")).unwrap();
        let mut policy = around(&project.join("library"));
        assert_eq!(policy.resolve(&bind(&project, true), &[]).unwrap_err(), ProtectedFolder::Library.reason());
        assert!(policy.resolve(&bind(&project.join("src"), true), &[]).is_ok());
        assert!(policy.resolve(&bind(&library, true), &[]).is_ok(), "no longer the Library");

        // Named by a link, and one that is away.
        junction(&alias, &library);
        let mut policy = around(&alias);
        assert_eq!(policy.resolve(&bind(&library, true), &[]).unwrap_err(), ProtectedFolder::Library.reason());
        fs::remove_dir(&alias).unwrap();
        for away in [Path::new(r"\\box.invalid\share\library"), &base.join("gone")] {
            let mut policy = around(away);
            assert!(policy.resolve(&bind(&temp, true), &[]).is_ok(), "{}: other binds go on", away.display());
        }
        let away = base.join("gone");
        let policy = around(&away);
        assert_eq!(policy.grant_folder(away.join("skills").to_str().unwrap()).unwrap_err(), ProtectedFolder::Library.reason());
    }

    thread_local! {
        /// Whether this thread's `Policy::current` leaves out the accounts of the
        /// sessions other tests made.
        pub(super) static ALONE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// The list as a check makes it, from the settings as they are.
    #[test]
    fn host_read_the_settings_say_where_the_accounts_and_the_library_are() {
        ALONE.set(true);
        let own = crate::settings::OwnSettings::new("host-read-current", None);
        let base = protection_path(&own.dir).unwrap();
        for folder in [r"cli-accounts\anthropic\orchid", r"texts\skills", r"more texts\skills"] {
            fs::create_dir_all(base.join(folder)).unwrap();
        }
        let refused = |folder: &str| {
            let mut policy = Policy::current().unwrap();
            policy.resolve(&bind(&base.join(folder), true), &[]).err()
        };
        let reason = |folder: ProtectedFolder| Some(folder.reason().to_owned());
        for (library, other) in [("texts", "more texts"), ("more texts", "texts")] {
            let (accounts, library_root) = (base.join("cli-accounts"), base.join(library));
            own.write(&serde_json::json!({ "accountsRoot": accounts, "library": { "source": library_root } }).to_string());
            assert_eq!(refused(r"cli-accounts\anthropic\orchid"), reason(ProtectedFolder::Accounts));
            assert_eq!(refused(&format!(r"{library}\skills")), reason(ProtectedFolder::Library));
            // A temp folder is in the profile, which is closed as a whole.
            assert_ne!(refused(&format!(r"{other}\skills")), reason(ProtectedFolder::Library));
        }
        ALONE.set(false);
    }

    #[test]
    fn host_read_a_library_named_by_a_subst_letter_is_closed_by_its_real_path() {
        let temp = tempfile::tempdir().unwrap();
        let base = protection_path(temp.path()).unwrap();
        for folder in [r"work\library\skills", r"work\cli-accounts\anthropic\orchid", r"work\drafts"] {
            fs::create_dir_all(base.join(folder)).unwrap();
        }
        let letter = volume::Subst::of(&base.join("work"));
        // There, not there yet, and below a junction.
        junction(&base.join(r"work\alias"), &base.join(r"work\library"));
        for (named, real) in [("library", "library"), ("new", "new"), (r"alias\skills", r"library\skills")] {
            let mut policy = Policy::new(Vec::new());
            policy.keep_library(&letter.root.join(named));
            let real = base.join("work").join(real);
            for path in [real.join("x"), letter.root.join(named).join("x")] {
                assert_eq!(policy.kept_back(&path), Some(ProtectedFolder::Library.reason()), "{named}: {}", path.display());
            }
            assert!(policy.resolve(&bind(&base.join(r"work\drafts"), true), &[]).is_ok(), "{named}: a neighbor");
        }
        fs::remove_dir(base.join(r"work\alias")).unwrap();
        // Accounts named so are not followed, and nothing at all is bound.
        let accounts = letter.root.join("cli-accounts");
        let around = Policy::around(base.join("profile"), base.join("tonarius"), [accounts.clone(), accounts], std::iter::empty());
        assert_eq!(around.err().as_deref(), Some(UNVERIFIED));
    }

    /// The Library's drive may sleep, and a bind is not "too large" for that.
    #[test]
    fn host_read_the_time_a_bind_has_starts_after_the_library_was_looked_at() {
        let temp = tempfile::tempdir().unwrap();
        let base = protection_path(temp.path()).unwrap();
        fs::create_dir(base.join("work")).unwrap();
        let mut policy = Policy::new(Vec::new());
        policy.deadline = Instant::now();
        let work = bind(&base.join("work"), true);
        assert_eq!(policy.resolve(&work, &[]).unwrap_err(), TOO_LARGE);
        policy.keep_library(&base.join("library"));
        assert!(policy.resolve(&work, &[]).is_ok());
    }

    /// One file of the Library goes by the person's yes to it, and none goes in.
    #[test]
    fn host_read_one_file_of_the_library_may_be_read_and_none_written() {
        let library = PathBuf::from(r"E:\fixture\library");
        let skill = library.join(r"skills\review\SKILL.md");
        let policy = Policy::new(vec![(library.clone(), ProtectedFolder::Library)]);
        assert_eq!(policy.kept_from_reading(&skill), None);
        assert_eq!(policy.kept_back(&library), Some(ProtectedFolder::Library.reason()));
        // In the data folder or the accounts it is closed as they are.
        for folder in [ProtectedFolder::TonariusData, ProtectedFolder::Accounts] {
            let policy = Policy::new(vec![(library.clone(), ProtectedFolder::Library), (PathBuf::from(r"E:\fixture"), folder)]);
            assert_eq!(policy.kept_from_reading(&skill), Some(folder.reason()));
        }
    }

    /// The default accounts folder is in Documents, which OneDrive can keep.
    #[test]
    fn host_read_accounts_kept_in_onedrive_are_protected_and_other_folders_can_be_bound() {
        kept_in_onedrive(false);
        kept_in_onedrive(true);
    }

    fn kept_in_onedrive(as_they_are: bool) {
        use super::super::host_file::online::{placeholder, Root, View};
        let _view = View::new(as_they_are);
        let temp = tempfile::tempdir().unwrap();
        let base = protection_path(temp.path()).unwrap();
        let (online, work) = (base.join("OneDrive"), base.join("work"));
        fs::create_dir(&online).unwrap();
        fs::create_dir(&work).unwrap();
        let Some(_root) = Root::new(&online) else { return };
        let mut account = online.clone();
        for name in ["Documents", "tonarius-accounts", crate::provider::Provider::ALL[0].accounts_dir(), "team"] {
            placeholder(&account, name, -1, 0);
            account.push(name);
        }
        placeholder(&online, "Pictures", -1, 0);
        let accounts = online.join(r"Documents\tonarius-accounts");
        assert_eq!(open(&accounts).is_err(), as_they_are, "the walk for binds");
        let roots = [accounts.clone(), accounts.clone()];
        let mut policy = Policy::around(base.join("profile"), base.join("tonarius"), roots, std::iter::empty()).unwrap();

        assert!(policy.resolve(&bind(&work, true), &[]).is_ok());
        assert_eq!(policy.grant_folder(work.to_str().unwrap()).unwrap(), work.to_str().unwrap());
        // The accounts are refused, from above and by a link too.
        for path in [&account, &accounts, &account.join("settings.json")] {
            assert_eq!(policy.grant_folder(path.to_str().unwrap()).unwrap_err(), ProtectedFolder::Accounts.reason());
        }
        assert!(policy.resolve(&bind(&base, true), &[]).is_err());
        let alias = work.join("alias");
        junction(&alias, &account);
        assert!(policy.resolve(&bind(&alias, true), &[]).is_err());
        assert!(policy.resolve(&bind(&work, true), &[]).is_err());
        fs::remove_dir(&alias).unwrap();
        // Anything else kept there goes by what the walk for binds sees.
        let pictures = online.join("Pictures").to_str().unwrap().to_owned();
        let expected = if as_they_are { Err(UNVERIFIED.into()) } else { Ok(pictures.clone()) };
        assert_eq!(policy.grant_folder(&pictures), expected);
    }

    #[test]
    fn host_read_a_guessed_profile_is_refused_as_the_real_one_and_only_the_log_knows_which() {
        let temp = tempfile::tempdir().unwrap();
        let profiles = protection_path(temp.path()).unwrap();
        let real = profiles.join("Sample Person Profile");
        fs::create_dir(&real).unwrap();
        fs::write(real.join("notes.txt"), "x").unwrap();
        let mut policy = Policy::new(vec![(real.clone(), ProtectedFolder::Profile)]);
        let plain = |path: &Path| path.to_str().unwrap().to_owned();
        let mut spelled = vec![plain(&real), plain(&real.join("notes.txt")), plain(&real.join("missing"))];
        spelled.extend(crate::checkout::short_alias(&real).map(|short| plain(&short)));
        let guessed = spelled.iter().map(|path| path.replace("Sample Person Profile", "Nobody").replace("SAMPLE~1", "NOBODY~1"));
        let guessed = guessed.collect::<Vec<_>>();
        let mut why = |path: &str| {
            let forms = [path.to_owned(), path.replace('\\', "/"), path.to_uppercase(), path.to_lowercase(), format!(r"\\?\{path}")];
            forms.map(|source| {
                let refused = policy.resolve_probe_binds(&[Bind { source: source.clone(), read_only: true }], &[]).unwrap_err();
                // All that is sent of a refusal.
                assert!(refused.blocked_by.is_none() && refused.full.is_none(), "{source}");
                assert!(refused.why.contains(&source), "{}", refused.why);
                refused.why
            })
        };
        let protected = ProtectedFolder::Profile.reason();
        for path in &spelled {
            let [plain, slashes, upper, lower, verbatim] = why(path);
            assert!([plain, slashes, upper, lower].iter().all(|why| why.ends_with(protected)), "{path}");
            assert!(verbatim.ends_with(UNVERIFIED));
        }
        for path in &guessed {
            let [plain, ..] = why(path);
            assert!(plain.contains(UNVERIFIED) && plain.contains("os error"), "{plain}");
        }
        // The folder picker says no more than before.
        assert_eq!(policy.grant_folder(&guessed[0]).unwrap_err(), UNVERIFIED);
    }

    #[test]
    fn host_read_the_log_gets_a_guests_path_cut_and_with_nothing_hidden_in_it() {
        for tail in ["c", "\u{10fffd}", "\u{202e}", "\n", "\u{4e2d}", "\\"] {
            for lead in ["", "a", "ab", "abc"] {
                let source = format!("E:\\{lead}\u{202e}b\n{}", tail.repeat(5000));
                let shown = clipped(&source);
                assert!((290..=303).contains(&shown.len()) && shown.ends_with("..."), "{} {shown}", shown.len());
                let refused = Policy::new(Vec::new()).resolve_probe_binds(&[Bind { source, read_only: true }], &[]).unwrap_err();
                assert!(refused.why.starts_with(&shown) && refused.why.len() < 400, "{}", refused.why);
                assert!(!refused.why.contains(['\u{202e}', '\n', '\u{10fffd}']), "{}", refused.why);
            }
        }
        // Short enough as asked, and not once it is spelled out.
        assert!(clipped(&format!("E:\\{}", "\u{10fffd}".repeat(70))).len() <= 303);
        assert_eq!(clipped(r"E:\work\notes.txt"), r"E:\work\notes.txt");
    }

    #[test]
    fn host_read_the_log_gets_no_text_of_docker_or_the_registry() {
        let theirs = r"E:\theirs\secret";
        let fixed = ProbeFailure::from(format!("invalid type at {theirs}"));
        assert!(fixed.full.is_none() && !fixed.why.is_empty() && !fixed.why.contains("theirs"), "{}", fixed.why);
        assert_eq!(ProbeFailure::from(FULL.to_owned()).full, Some(Full::Shared));

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = super::super::driver::test_creation_entry("first");
        drop(super::super::store::Target::insert(root, a.clone()).unwrap());
        let source = vec![Source { path: theirs.into(), identity: "x".into(), parents: vec![], read_only: false }];
        let refused = admit(root, &a, "new", source.clone(), true, || Err(format!("Error from daemon: {theirs}")), || false).unwrap_err();
        assert!(!refused.why.is_empty() && !refused.why.contains("theirs"), "{}", refused.why);
        admit(root, &a, "one", source.clone(), true, || Ok(Vec::new()), || false).unwrap();
        let refused = admit(root, &a, "two", source, true, || Ok(Vec::new()), || false).unwrap_err();
        assert!(refused.why.contains("overlaps") && !refused.why.contains("theirs"), "{}", refused.why);
    }

    fn bind(path: &Path, read_only: bool) -> Bind {
        Bind { source: path.to_str().unwrap().into(), read_only }
    }

    fn junction(path: &Path, target: &Path) {
        let output = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(path).arg(target).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    }

    #[test]
    fn host_read_refuses_unc_and_device_link_targets_before_opening_them() {
        let parent = Path::new(r"C:\project\here");
        for target in [
            r"\\server\share\folder",
            r"\\?\UNC\server\share\folder",
            r"\\.\PIPE\app",
            r"C:relative",
            r"\rooted",
            r"C:\folder.",
            r"dir\..\other",
        ] {
            assert!(local_target(parent, Path::new(target)).is_err(), "{target}");
        }
    }

    #[test]
    fn host_read_mounts_resolve_junctions_before_matching_and_refuse_protected_paths() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        let work = base.join("Saved Project Folder");
        let private = base.join("Private Account Folder");
        let sibling = base.join("Saved Project Folder - other");
        let test_accounts = base.join(r"test-build\accounts");
        for path in [&work, &private, &sibling, &test_accounts] {
            fs::create_dir_all(path).unwrap();
        }
        let fixture = work.join("fixture.txt");
        fs::write(&fixture, "test").unwrap();
        let private = protection_path(&private).unwrap();
        let work = protection_path(&work).unwrap();
        let saved = folder_ids(&[work.to_str().unwrap().to_ascii_uppercase()]);
        assert_eq!(saved.len(), 1);
        let mut policy = Policy::new(vec![(private.clone(), ProtectedFolder::Accounts)]);

        let alias = base.join("alias");
        junction(&alias, &work);
        let public = policy.resolve(&bind(&alias.join("fixture.txt"), true), &saved).unwrap();
        assert!(public.granted);
        assert_eq!(public.source.path, work.join("fixture.txt").to_str().unwrap());
        assert!(public.remember_folder.is_none());
        if let Some(short) = crate::checkout::short_alias(&work) {
            assert!(policy.resolve(&bind(&short, true), &saved).unwrap().granted);
        }
        assert!(!policy.resolve(&bind(&sibling, true), &saved).unwrap().granted);
        assert!(!policy.resolve(&bind(&fixture, false), &saved).unwrap().granted);
        assert!(policy.resolve(&bind(&fixture, false), &saved).unwrap().remember_folder.is_none());
        assert_eq!(policy.resolve(&bind(&fixture, true), &[]).unwrap().remember_folder.as_deref(), work.to_str());

        fs::remove_dir(&alias).unwrap();
        junction(&alias, &private);
        let reason = policy.grant_folder(alias.to_str().unwrap()).unwrap_err();
        assert_eq!(reason, ProtectedFolder::Accounts.reason());
        assert!(!reason.contains(private.to_str().unwrap()));
        assert!(policy.resolve(&bind(&alias, true), &saved).is_err());
        fs::remove_dir(&alias).unwrap();
        assert!(policy.resolve(&bind(&private, false), &saved).is_err());
        assert!(policy.resolve(&bind(base, true), &saved).is_err());
        assert!(policy.resolve(&bind(&test_accounts, true), &saved).is_err());
        assert!(policy.resolve(&bind(test_accounts.parent().unwrap(), true), &saved).is_err());
        assert!(policy.resolve(&bind(base.ancestors().last().unwrap(), true), &saved).is_err());

        let nested = work.join("secrets");
        junction(&nested, &private);
        assert!(policy.resolve(&bind(&work, true), &saved).is_err());
        fs::remove_dir(&nested).unwrap();
        assert!(policy.resolve(&bind(&work, true), &saved).unwrap().granted);
    }

    #[test]
    fn host_read_refuses_direct_hard_links_but_does_not_scan_for_them_in_directories() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.txt");
        fs::write(&first, "fixture").unwrap();
        let mut policy = Policy::new(Vec::new());
        assert!(policy.resolve(&bind(&first, true), &[]).is_ok());
        let alias = dir.path().join("alias.txt");
        fs::hard_link(&first, &alias).unwrap();
        assert!(policy.resolve(&bind(&first, true), &[]).is_err());
        assert!(policy.resolve(&bind(&alias, false), &[]).is_err());
        assert!(policy.resolve(&bind(dir.path(), true), &[]).is_ok());
    }

    #[test]
    fn host_read_recheck_detects_a_replaced_file_at_its_original_path() {
        let dir = tempfile::tempdir().unwrap();
        let fixture = dir.path().join("fixture.txt");
        fs::write(&fixture, "original").unwrap();
        let bind = bind(&fixture, true);
        let check = || Policy::new(Vec::new()).resolve(&bind, &[]).unwrap().source;
        let original = check();
        assert_eq!(check(), original);
        fs::rename(&fixture, dir.path().join("original.txt")).unwrap();
        fs::write(&fixture, "replacement").unwrap();
        let replaced = check();
        assert_eq!(replaced.path, original.path);
        assert_ne!(replaced.identity, original.identity);
    }

    #[test]
    fn host_read_reservations_prevent_overlapping_creates_in_other_environments() {
        let a = super::super::driver::test_creation_entry("first");
        let mut b = super::super::driver::test_creation_entry("second");
        b.record.engine_id = a.record.engine_id.clone();
        let src = |path: &str, id: &str, read_only| Source { path: path.into(), identity: id.into(), parents: vec![], read_only };
        let read = src(r"E:\project\data", "data", true);
        let write = src(r"E:\project", "work", false);
        for (first, second) in [(read.clone(), write.clone()), (write, read)] {
            let mut rows = BindReservations::new();
            reserve(&mut rows, &a, "first", vec![first], &[], |_| false, 1).unwrap();
            assert!(reserve(&mut rows, &b, "second", vec![second.clone()], &[], |_| false, 2).is_err());
            rows.get_mut("first").unwrap().observed = true;
            reserve(&mut rows, &b, "second", vec![second], &[], |_| false, 3).unwrap();
            assert!(!rows.contains_key("first"));
        }
    }

    /// With an inventory taken at this moment.
    fn reserve(
        rows: &mut BindReservations,
        entry: &Entry,
        id: &str,
        sources: Vec<Source>,
        inventory: &[BindContainer],
        removed: impl Fn(&str) -> bool,
        time: u64,
    ) -> Result<(), ProbeFailure> {
        let writes = sources.iter().any(|source| !source.read_only);
        let seen = Seen::new(rows.clone(), inventory, &entry.record.engine_id, writes);
        super::reserve(rows, entry, id, sources, &seen, removed, time)
    }

    /// As another environment's check sees it whose look at Docker is older
    /// than this container.
    #[test]
    fn host_read_an_inventory_older_than_a_confirmed_container_does_not_take_its_row_out() {
        let a = super::super::driver::test_creation_entry("first");
        let mut b = super::super::driver::test_creation_entry("second");
        b.record.engine_id = a.record.engine_id.clone();
        let source = Source { path: r"E:\work".into(), identity: "work".into(), parents: vec![], read_only: false };
        let mut rows = BindReservations::new();
        let nothing = Seen::new(rows.clone(), &[], &a.record.engine_id, true);
        reserve(&mut rows, &a, "new", vec![source.clone()], &[], |_| false, 1).unwrap();
        let waiting = Seen::new(rows.clone(), &[], &a.record.engine_id, true);
        rows.get_mut("new").unwrap().observed = true;
        for seen in [nothing, waiting] {
            assert!(super::reserve(&mut rows, &b, "other", vec![source.clone()], &seen, |_| false, 2).is_err());
            assert!(rows.contains_key("new"));
        }
        // One that began after it was confirmed knows that it is gone.
        reserve(&mut rows, &b, "other", vec![source], &[], |_| false, 2).unwrap();
        assert!(!rows.contains_key("new"));
    }

    #[test]
    fn host_read_docker_is_asked_with_the_reservations_free_and_a_check_given_up_keeps_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = super::super::driver::test_creation_entry("first");
        let mut b = super::super::driver::test_creation_entry("second");
        b.record.engine_id = a.record.engine_id.clone();
        drop(super::super::store::Target::insert(root, a.clone()).unwrap());
        drop(super::super::store::Target::insert(root, b.clone()).unwrap());
        let source = |path: &str| vec![Source { path: path.into(), identity: path.into(), parents: vec![], read_only: false }];
        let none = || Ok(Vec::new());
        // While Docker takes its time for one, another environment is served.
        let slow = || {
            let (done, served) = std::sync::mpsc::channel();
            let (root, b, work) = (root.to_owned(), b.clone(), source(r"E:\work"));
            std::thread::spawn(move || done.send(admit(&root, &b, "quick", work, true, || Ok(Vec::new()), || false).is_ok()));
            assert_eq!(served.recv_timeout(Duration::from_secs(20)), Ok(true), "it waits for the other's Docker");
            Ok(Vec::new())
        };
        // And what that one took is seen, though the look at Docker is older.
        assert!(admit(root, &a, "slow", source(r"E:\work\inner"), true, slow, || false).is_err());
        assert_eq!(Store::bind_reservations(root).unwrap().into_keys().collect::<Vec<_>>(), ["quick"]);
        assert!(admit(root, &a, "late", source(r"E:\late"), true, none, || true).is_err());
        assert_eq!(Store::bind_reservations(root).unwrap().into_keys().collect::<Vec<_>>(), ["quick"]);
        admit(root, &a, "late", source(r"E:\late"), true, none, || false).unwrap();
    }

    /// Its row was there at the look at Docker and is not any more. Nobody
    /// looked at what it mounts, and Docker is not asked again: what the row
    /// held still counts.
    #[test]
    fn host_read_a_container_that_loses_its_row_meanwhile_counts_with_what_the_row_held() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = super::super::driver::test_creation_entry("first");
        drop(super::super::store::Target::insert(root, a.clone()).unwrap());
        let source = |path: &str, read_only| Source { path: path.into(), identity: path.into(), parents: vec![], read_only };
        for (path, read_only, taken) in [(r"E:\work\inner", false, false), (r"E:\work", true, false), (r"E:\other", false, true)] {
            let old = reservation(&a, vec![source(r"E:\work", false)], 1);
            Store::write_bind_reservations(root, [("old".into(), old)].into()).unwrap();
            let looks = std::cell::Cell::new(0);
            let inventory = || {
                looks.set(looks.get() + 1);
                Store::write_bind_reservations(root, BindReservations::new())?;
                Ok(vec![BindContainer {
                    id: "c".repeat(64),
                    labels: serde_json::json!({(host_bind::STAMP):"old",(host_bind::WORKLOAD):a.record.id}),
                    mounts: serde_json::Value::Null,
                }])
            };
            let answer = admit(root, &a, "new", vec![source(path, read_only)], true, inventory, || false);
            assert_eq!(answer.is_ok(), taken, "{path}");
            assert!(answer.err().is_none_or(|e| e.blocked_by.is_none() && e.full.is_none() && e.why.contains("overlaps")), "it overlaps");
            assert_eq!(looks.get(), 1);
        }
    }

    /// A read-only source whose row takes about `bytes` of the registry.
    fn sized(bytes: usize) -> Vec<Source> {
        vec![Source { path: format!(r"E:\{}", "f".repeat(bytes)), identity: "folder".into(), parents: vec![], read_only: true }]
    }

    /// Reserves for `entry` until it is refused, and says why and how many
    /// rows it got.
    fn fill(rows: &mut BindReservations, entry: &Entry, bytes: usize) -> (Option<Full>, usize) {
        for i in 0.. {
            let id = format!("{}-{i}", entry.record.id.as_str());
            if let Err(why) = reserve(rows, entry, &id, sized(bytes), &[], |_| false, 1) {
                assert!(why.blocked_by.is_none());
                return (why.full, i);
            }
        }
        unreachable!()
    }

    #[test]
    fn host_read_reservations_of_one_environment_are_limited_and_leave_the_others_theirs() {
        let a = super::super::driver::test_creation_entry("first");
        let b = super::super::driver::test_creation_entry("second");
        for bytes in [1, 4000] {
            let mut rows = BindReservations::new();
            let (why, count) = fill(&mut rows, &a, bytes);
            assert_eq!(why, Some(Full::Environment));
            assert_eq!(count == OWN_ROWS, bytes == 1);
            assert!(serde_json::to_vec(&rows).unwrap().len() <= OWN_BYTES + 2);
            // A refusal keeps every row, and the other has its whole share.
            assert_eq!(rows.len(), count);
            assert_eq!(fill(&mut rows, &b, bytes), (Some(Full::Environment), count));
            // One container less is room for one more.
            let id = format!("{}-0", a.record.id.as_str());
            rows.get_mut(&id).unwrap().observed = true;
            reserve(&mut rows, &a, "next", sized(bytes), &[], |_| false, 1).unwrap();
            assert!(!rows.contains_key(&id));
        }
    }

    #[test]
    fn host_read_reservations_of_all_environments_leave_room_for_updates_and_removals() {
        use super::super::store::Target;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let entries = (0..24).map(|i| super::super::driver::test_creation_entry(&format!("env-{i}"))).collect::<Vec<_>>();
        for entry in &entries {
            drop(Target::insert(root, entry.clone()).unwrap());
        }
        let mut rows = BindReservations::new();
        let why = entries.iter().map(|entry| fill(&mut rows, entry, 4000).0).find(|why| *why != Some(Full::Environment));
        assert_eq!(why, Some(Some(Full::Shared)));
        assert!(serde_json::to_vec(&rows).unwrap().len() <= ALL_BYTES + 2);
        Store::write_bind_reservations(root, rows).unwrap();
        for entry in &entries {
            let mut target = Target::open(root, &entry.record.id).unwrap();
            target.entry.core_hash = "e".repeat(64);
            target.save().unwrap();
        }
        Target::open(root, &entries[0].record.id).unwrap().remove().unwrap();
        drop(Target::insert(root, super::super::driver::test_creation_entry("late")).unwrap());
    }

    #[test]
    fn host_read_a_registry_past_the_limits_loads_whole_and_only_shrinks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = super::super::driver::test_creation_entry("first");
        let b = super::super::driver::test_creation_entry("second");
        let row = |entry: &Entry| BindReservation {
            engine: entry.record.engine_id.clone(),
            environment: entry.record.id.as_str().into(),
            observed: false,
            created: 1,
            sources: sized(200),
        };
        let mut old = BindReservations::new();
        for i in 0..OWN_ROWS + 100 {
            old.insert(format!("{i:032x}"), row(&a));
        }
        Store::write_bind_reservations(root, old).unwrap();
        let mut rows = Store::bind_reservations(root).unwrap();
        assert_eq!(rows.len(), OWN_ROWS + 100);
        assert_eq!(reserve(&mut rows, &a, "own", sized(1), &[], |_| false, 1).unwrap_err().full, Some(Full::Environment));
        reserve(&mut rows, &b, "other", sized(1), &[], |_| false, 1).unwrap();
        rows.remove(&format!("{:032x}", 0));
        Store::write_bind_reservations(root, rows).unwrap();
        assert_eq!(Store::bind_reservations(root).unwrap().len(), OWN_ROWS + 100);
    }

    #[test]
    fn host_read_rows_of_a_former_engine_go_with_their_environment() {
        let mut old = super::super::driver::test_creation_entry("old");
        old.record.engine_id = "former".into();
        let mut kept = super::super::driver::test_creation_entry("kept");
        kept.record.engine_id = "former".into();
        let new = super::super::driver::test_creation_entry("new");
        let removed = |id: &str| id == old.record.id.as_str();
        let grace = host_bind::RESERVATION_GRACE_SECS;
        let write = Source { path: r"E:\data".into(), identity: "data".into(), parents: vec![], read_only: false };
        let mut rows = BindReservations::new();
        rows.insert("gone".into(), reservation(&old, vec![write.clone()], 1));
        rows.get_mut("gone").unwrap().observed = true;
        rows.insert("kept".into(), reservation(&kept, sized(1), 1));
        reserve(&mut rows, &new, "early", sized(1), &[], removed, grace).unwrap();
        assert!(rows.contains_key("gone"));
        reserve(&mut rows, &new, "late", sized(1), &[], removed, grace + 1).unwrap();
        assert_eq!(rows.keys().map(String::as_str).collect::<Vec<_>>(), ["early", "kept", "late"]);

        // The former engine is back, with the container and without its row.
        let dir = tempfile::tempdir().unwrap();
        let path = final_path(&open(dir.path()).unwrap().file).unwrap();
        let container = [BindContainer {
            id: "c".repeat(64),
            labels: serde_json::json!({(host_bind::STAMP):"gone",(host_bind::WORKLOAD):old.record.id}),
            mounts: serde_json::json!([{"Type":"bind","Source":path.to_str().unwrap(),"RW":true}]),
        }];
        let read = identity(&path, &open(&path).unwrap(), true).unwrap();
        let why = reserve(&mut rows, &kept, "again", vec![read], &container, removed, grace + 1).unwrap_err();
        assert!(why.full.is_none() && why.blocked_by.is_none() && !rows.contains_key("again"));
    }

    #[test]
    fn host_read_a_full_environment_is_told_at_the_check_and_rows_that_are_over_leave_the_registry() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = super::super::driver::test_creation_entry("first");
        drop(super::super::store::Target::insert(root, a.clone()).unwrap());
        let mut rows = BindReservations::new();
        let (_, count) = fill(&mut rows, &a, 1);
        let none = || Ok(Vec::new());
        let count_now = || Store::bind_reservations(root).unwrap().len();
        Store::write_bind_reservations(root, rows).unwrap();
        for keep in [false, true] {
            assert_eq!(admit(root, &a, "new", sized(1), keep, none, || false).unwrap_err().full, Some(Full::Environment));
            assert_eq!(count_now(), count);
        }
        // One container is gone. A check takes its row out and adds none.
        let mut rows = Store::bind_reservations(root).unwrap();
        rows.values_mut().next().unwrap().observed = true;
        Store::write_bind_reservations(root, rows).unwrap();
        admit(root, &a, "new", sized(1), false, none, || false).unwrap();
        assert_eq!(count_now(), count - 1);
        // So does a refused reservation.
        let mut rows = Store::bind_reservations(root).unwrap();
        rows.values_mut().next().unwrap().observed = true;
        Store::write_bind_reservations(root, rows).unwrap();
        let twice = vec![Source { read_only: false, ..sized(1).remove(0) }; 2];
        assert!(admit(root, &a, "new", twice, true, none, || false).is_err());
        assert_eq!(count_now(), count - 2);
    }

    #[test]
    fn host_read_retires_an_uncertain_bind_from_a_removed_environment_only_if_absent() {
        let a = super::super::driver::test_creation_entry("first");
        let mut b = super::super::driver::test_creation_entry("second");
        b.record.engine_id = a.record.engine_id.clone();
        let mut rows = BindReservations::new();
        let source = Source { path: r"E:\test".into(), identity: "folder".into(), parents: vec![], read_only: false };
        let active = |_: &str| false;
        reserve(&mut rows, &a, "first", vec![source.clone()], &[], active, 1).unwrap();
        let removed = |id: &str| id == a.record.id.as_str();
        let grace = host_bind::RESERVATION_GRACE_SECS;
        assert!(reserve(&mut rows, &b, "second", vec![source.clone()], &[], removed, grace).is_err());
        let started = [BindContainer {
            id: "c".repeat(64),
            labels: serde_json::json!({(host_bind::STAMP):"first",(host_bind::WORKLOAD):a.record.id}),
            mounts: serde_json::json!([]),
        }];
        assert!(reserve(&mut rows, &b, "second", vec![source.clone()], &started, removed, grace + 1).is_err());
        reserve(&mut rows, &b, "second", vec![source], &[], removed, grace + 1).unwrap();
        assert!(!rows.contains_key("first"));
    }

    #[test]
    fn host_read_reconciles_old_missing_receipts_for_only_the_current_sidecar() {
        let a = super::super::driver::test_creation_entry("first");
        let mut b = super::super::driver::test_creation_entry("second");
        b.record.engine_id = a.record.engine_id.clone();
        let mut rows = BindReservations::new();
        for (i, id, entry, created) in
            [(1, "missing", &a, 1), (2, "present", &a, 1), (3, "pending", &a, 1), (4, "young", &a, 2), (5, "foreign", &b, 1)]
        {
            let source = Source { path: format!(r"E:\folder{i}"), identity: i.to_string(), parents: vec![], read_only: true };
            reserve(&mut rows, entry, id, vec![source], &[], |_| false, created).unwrap();
        }
        let present = [BindContainer {
            id: "c".repeat(64),
            labels: serde_json::json!({(host_bind::STAMP):"present",(host_bind::WORKLOAD):a.record.id}),
            mounts: serde_json::json!([]),
        }];
        let absent = ["missing", "present", "young", "foreign"].into_iter().map(str::to_owned).collect();
        assert!(retire_missing(&mut rows, &a, host_bind::RESERVATION_GRACE_SECS + 1, &absent, &present));
        assert_eq!(rows.keys().map(String::as_str).collect::<Vec<_>>(), ["foreign", "pending", "present", "young"]);
    }

    #[test]
    fn host_read_names_the_container_with_an_unverifiable_existing_bind() {
        let entry = super::super::driver::test_creation_entry("test");
        let id = "c".repeat(64);
        let inventory = [BindContainer {
            id: id.clone(),
            labels: serde_json::json!({}),
            mounts: serde_json::json!([{"Type":"bind","Source":"/unmapped","RW":true}]),
        }];
        let source = Source { path: r"E:\test".into(), identity: "fixture".into(), parents: vec![], read_only: true };
        let failure = reserve(&mut BindReservations::new(), &entry, "new", vec![source], &inventory, |_| false, 1).unwrap_err();
        assert_eq!(failure.blocked_by, Some(id));
    }
}
