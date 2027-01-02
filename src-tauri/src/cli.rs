//! Tonarius's own copies of the CLIs it drives.
//!
//! Running whatever `claude` is on PATH would tie every Tonarius install to a
//! global CLI living under the user profile — and to that CLI's own updater
//! writing into `~/.local/bin`. Each provider keeps a private copy
//! under Tonarius's data dir instead, fetched straight from its release channel,
//! so the whole thing (app, accounts, CLIs) can sit on one drive and move
//! with it.
//!
//! Layout, one tree per provider:
//!
//! ```text
//! <data>/claude-cli/
//!   state.json, state.lock      the record: current, the one to go back to, the versions
//!                               turned away, the canary (`state`)
//!   versions/<ver>/claude.exe   one directory per installed version
//!   versions/<ver>/tonarius-install.json   its completion record
//!   versions/<ver>/tonarius-passed.json    that it passed its probe here and was let be made
//!                               current (`Proof`)
//!   staging/<ver>-<random>/     a download in progress
//!   in-use/<dir>                held (shared) by each process started from <dir>, and by a
//!                               promotion until its flip (`in_use`)
//! <data>/codex-cli/
//!   versions/<ver>/bin/codex.exe (+ codex-path/, codex-resources/ from the package)
//!   (and the rest as for Claude Code)
//! ```
//!
//! Versions are never overwritten in place: Windows will not let a running
//! exe be replaced, and a session that is mid-turn keeps the old one open
//! for hours. A new version is fetched into `staging/`, held to what its
//! release says the package is, given its completion record last, and
//! renamed into `versions/` under a name nothing has (`<ver>`, or `<ver>~<n>`
//! while an older `<ver>` directory is still there). The record then names
//! it current and what it named before the one to go back to, in one write,
//! and old directories are swept whenever nothing names or holds them any
//! more; the one before stays, for the canary to roll back to when the new
//! one's first sessions fail.
//! A directory counts as installed by its record alone, so a crash
//! mid-download or mid-unpack leaves nothing that passes for one. With
//! `state.json` lost or not to be read it is started or made current only
//! with its proof: one that waits for its probe has none.
//!
//! Which version: always the newest the release pointer names, never below
//! the floor compiled into this Tonarius (`floor`), never a step down from what
//! runs, never one turned away (`choice`, ADR-0030). When: on the person's yes
//! to that exact version, or as soon as it is out where the setting says
//! Automatic (`consent`, ADR-0054). Nothing is fetched, run or made current
//! without the one or the other; going back to a version kept here asks nobody.
//!
//! This module is the machinery — layout, download, checksum, status, the
//! periodic check, the rollback. Where a version comes from is each
//! provider's `Source` (`claude::cli`, `codex::cli`).

pub(crate) mod authenticode;
mod canary;
mod choice;
pub(crate) mod consent;
mod in_use;
pub(crate) mod probe;
pub(crate) use probe::Tree as ProbeTree;
mod state;
pub(crate) use state::Extra;

pub(crate) use canary::{cause_outside, guest_sandbox_bootstrap, guest_sandbox_thread_open, session_account_observed};
pub use canary::{
    session_awaits_start, session_ended, session_exited, session_running, session_start_through, session_stopped, Canary, LastWords,
};
pub(crate) use in_use::forget_session;
pub use in_use::{session_version, InUse};
#[cfg(test)]
pub(crate) use probe::covers as probe_covers;

use crate::http;
use crate::provider::Provider;
use crate::settings::CliUpdates;
pub(crate) use consent::Permit;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tonarius_window::dto::{CliLacks, CliOffer as Offer, CliOfferWhy as OfferWhy};

const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
const EVENT: &str = "cli://status";

/// Where a provider's releases come from and how one is put on disk.
pub struct Source {
    /// Directory under `<data>` that holds this provider's tree.
    pub root_name: &'static str,
    /// The executable, relative to a version directory, `/`-separated.
    pub bin_rel: &'static str,
    pub latest: fn(&http::Agent) -> Result<String, String>,
    /// Puts the version permitted into `dir`, an empty staging directory, and
    /// says what it put there. What it leaves on failure goes with the
    /// directory.
    pub(crate) fetch: fn(&http::Agent, &Permit, &Path, &mut Progress<'_>) -> Result<Package, String>,
}

/// Told how far a download has got; its Err ends the download.
pub(crate) type Progress<'a> = dyn FnMut(u64, Option<u64>) -> Result<(), String> + 'a;

/// What a fetch vouches for, from the release's own account of it: every
/// file of the package. `validate` holds the staged directory to it.
pub struct Package {
    pub files: Vec<PackageFile>,
    /// How the source checked what it fetched, kept in the record.
    pub verified: String,
}

pub struct PackageFile {
    /// Relative to the version directory, `/`-separated.
    pub rel: String,
    pub size: u64,
    /// Where the release publishes one for this very file.
    pub sha256: Option<String>,
}

/// The completion record: written into the staged directory after
/// everything else, before the rename that makes it a version.
const RECORD: &str = "tonarius-install.json";

#[derive(Serialize, Deserialize)]
pub(crate) struct Record {
    version: String,
    verified: String,
    files: Vec<RecordFile>,
}

#[derive(Serialize, Deserialize)]
struct RecordFile {
    path: String,
    size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<String>,
}

/// Beside the completion record: this version passed its probe here, and there
/// was a permit to make it current. `state.json` names only such ones, but it can
/// be lost, or not read, while another waits in `versions/` for its probe; what is
/// taken from there without it (`recover_in`, `launch_unread`) is taken by this.
const PROOF: &str = "tonarius-passed.json";

#[derive(Serialize, Deserialize)]
struct Proof {
    /// The sha256 of the completion record it was given for.
    record: String,
}

fn record_sha256(dir: &Path) -> std::io::Result<String> {
    Ok(format!("{:x}", Sha256::digest(fs::read(dir.join(RECORD))?)))
}

fn proven(dir: &Path) -> bool {
    let proof = || -> std::io::Result<bool> {
        let path = dir.join(PROOF);
        let meta = fs::symlink_metadata(&path)?;
        let proof: Proof = serde_json::from_slice(&fs::read(&path)?)?;
        Ok(meta.is_file() && !is_link(&meta) && proof.record == record_sha256(dir)?)
    };
    proof().unwrap_or(false)
}

/// Gives `dir` its proof, on disk before this returns. Whether it had none.
fn prove(dir: &Path) -> Result<bool, String> {
    if proven(dir) {
        return Ok(false);
    }
    let write = || -> std::io::Result<()> {
        let proof = serde_json::to_vec_pretty(&Proof { record: record_sha256(dir)? })?;
        crate::secret::write_private_synced(&dir.join(PROOF), &proof)
    };
    write().map_err(|e| format!("write {PROOF}: {e}"))?;
    Ok(true)
}

/// Takes it back: the version was turned away, or is not made current after all.
fn unprove(dir: &Path) {
    match fs::remove_file(dir.join(PROOF)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            crate::log::warn("cli", &format!("{}: {e}", dir.join(PROOF).display()));
        }
        _ => {}
    }
}

fn source(provider: Provider) -> &'static Source {
    #[cfg(test)]
    if let Some(stand_in) = stand_in::get() {
        return stand_in.source;
    }
    match provider {
        Provider::Claude => &crate::claude::cli::SOURCE,
        Provider::Codex => &crate::codex::cli::SOURCE,
    }
}

#[derive(Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct CliStatus {
    pub provider: Option<Provider>,
    /// `idle` | `checking` | `downloading` | `error`.
    pub phase: String,
    /// The version sessions spawn right now; None until the first download.
    pub version: Option<String>,
    /// Where that binary lives; empty while there is no managed copy to start.
    pub path: String,
    /// The newest version the CLI's own release channel offers, once a check
    /// has come back.
    pub latest: Option<String>,
    pub got: u64,
    pub total: Option<u64>,
    pub error: Option<String>,
    /// Why the last pass left `current` where it was, when that was on
    /// purpose rather than for want of anything newer.
    pub note: Option<String>,
    pub checked_at_ms: Option<u64>,
    /// The version being installed now; a pass that only looks has none.
    pub target: Option<String>,
    /// The version of a yes (`cli_install`) that waits for its pass: behind
    /// the one under way, as a rule.
    pub agreed: Option<String>,
    /// What the person's yes (`cli_install`) would install.
    pub offer: Option<Offer>,
    /// `version` is older than the floor: nothing starts on it.
    pub below_floor: bool,
    /// Who says when a new version is installed here (`consent::setting`).
    pub updates: CliUpdates,
}

fn state() -> &'static Mutex<HashMap<Provider, CliStatus>> {
    static S: OnceLock<Mutex<HashMap<Provider, CliStatus>>> = OnceLock::new();
    S.get_or_init(|| {
        let mut map = HashMap::new();
        for p in Provider::ALL {
            let mut status = CliStatus { provider: Some(p), phase: "idle".into(), ..Default::default() };
            reread(p, &mut status);
            map.insert(p, status);
        }
        Mutex::new(map)
    })
}

/// One update per provider at a time: the periodic check and a click on the
/// status-bar field must not start two downloads of the same 100MB.
static BUSY: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------------------------------------------------------------- layout --

pub fn root(provider: Provider) -> PathBuf {
    #[cfg(test)]
    if let Some(stand_in) = stand_in::get() {
        return stand_in.root;
    }
    crate::paths::data_dir().join(source(provider).root_name)
}

/// What the record names current: the directory sessions spawn from and the
/// version in it.
struct Current {
    dir: String,
    version: String,
}

/// A directory name out of the record, or one component of a package path.
/// Not a Windows device name either, on any system: `NUL`, `CON`, `COM1`
/// and the rest open the device, with any extension and in any case.
fn plain_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':']) && !device_name(name)
}

/// Whether Windows takes `name` for a device: its part before the first dot,
/// trailing spaces dropped, is one of the reserved names (the serial and
/// parallel ports also with a superscript digit).
fn device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end_matches(' ').to_ascii_uppercase();
    if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&base.as_str()) {
        return true;
    }
    let port = base.strip_prefix("COM").or_else(|| base.strip_prefix("LPT"));
    port.is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"))
}

/// A relative path out of a package: plain components only.
pub(crate) fn plain_rel(rel: &str) -> bool {
    rel.split('/').all(plain_name)
}

fn read_record(dir: &Path) -> std::io::Result<Record> {
    let bytes = fs::read(dir.join(RECORD))?;
    serde_json::from_slice(&bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Every file the record lists is there, a file and not a link, at its size,
/// the executable among them. Sizes only: this runs for every spawn, and the
/// hashes were checked before the record was written.
fn intact(dir: &Path, record: &Record, bin_rel: &str) -> bool {
    record.files.iter().any(|f| f.path == bin_rel)
        && record.files.iter().all(|f| {
            plain_rel(&f.path) && fs::symlink_metadata(dir.join(&f.path)).is_ok_and(|m| m.is_file() && !is_link(&m) && m.len() == f.size)
        })
}

fn current_in(root: &Path, bin_rel: &str) -> Option<Current> {
    current_or_why(root, bin_rel).ok()
}

/// Why the record gives nothing to start.
#[derive(Debug, PartialEq)]
enum NoCurrent {
    /// Nothing current yet: the first install has not finished.
    NotInstalled,
    /// A record that does not parse, or names nothing runnable, and why.
    Damaged(String),
    /// A record that is there and cannot be read, and why.
    Unread(String),
}

fn current_or_why(root: &Path, bin_rel: &str) -> Result<Current, NoCurrent> {
    let record = state::read_in(root).map_err(|bad| match bad {
        state::Bad::Unread(why) => NoCurrent::Unread(why),
        state::Bad::Damaged(why) => NoCurrent::Damaged(why),
    })?;
    current_of(root, bin_rel, record)
}

/// `current_or_why` for a record already read, so a caller that needs more
/// of it sees one state.
fn current_of(root: &Path, bin_rel: &str, record: state::State) -> Result<Current, NoCurrent> {
    let slot = record.current.ok_or(NoCurrent::NotInstalled)?;
    let name = slot.dir.as_str();
    if !plain_name(name) {
        return Err(NoCurrent::Damaged(format!("its record names {name:?} current, which is no version directory")));
    }
    let dir = root.join("versions").join(name);
    let damaged = |why: &str| NoCurrent::Damaged(format!("versions/{name}, which its record names current, {why}"));
    match read_record(&dir) {
        Ok(record) if record.version == slot.version && intact(&dir, &record, bin_rel) => {
            Ok(Current { dir: slot.dir.clone(), version: record.version })
        }
        Ok(_) => Err(damaged("is missing files its completion record lists, or has them at another size")),
        Err(e) => Err(damaged(&format!("has no completion record that reads ({e})"))),
    }
}

/// A recorded, intact directory of `version` under `versions/`: one a pass
/// left between its promotion and its flip.
fn installed_in(root: &Path, bin_rel: &str, version: &str) -> Option<String> {
    let suffixed = format!("{version}~");
    fs::read_dir(root.join("versions")).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name != version && !name.starts_with(&suffixed) {
            return None;
        }
        let meta = fs::symlink_metadata(entry.path()).ok()?;
        if is_link(&meta) || !meta.is_dir() {
            return None;
        }
        let record = read_record(&entry.path()).ok()?;
        (record.version == version && intact(&entry.path(), &record, bin_rel)).then_some(name)
    })
}

pub(crate) fn current_version(provider: Provider) -> Option<String> {
    current_in(&root(provider), source(provider).bin_rel).map(|c| c.version)
}

/// The managed copy the record names current, for the live suite; None while
/// there is none to start.
#[cfg(test)]
pub fn binary(provider: Provider) -> Option<PathBuf> {
    let src = source(provider);
    let root = root(provider);
    current_in(&root, src.bin_rel).map(|c| root.join("versions").join(c.dir).join(src.bin_rel))
}

/// What a session should spawn: the managed copy the record names current,
/// with a hold on its version directory that the caller keeps until the
/// process has exited, so the sweep leaves that directory be (`in_use`).
/// `session` is the chat or helper it is for, whose version
/// `tonarius_session_get` then shows.
///
/// Nothing else is started, the CLI on PATH included: only a managed copy has
/// been through the checks a version passes before it runs (its signature or
/// checksums, the probe, the floor), and a bare name
/// is found wherever the process's search looks first. A start downloads
/// nothing either: without a copy it is refused. The live suite's test
/// executables, which keep no managed copy, take the one its script names
/// (`live_cli`).
fn launch(provider: Provider, session: Option<&str>) -> Result<(PathBuf, Option<InUse>), String> {
    let src = source(provider);
    let root = root(provider);
    #[cfg(test)]
    if let Some(exe) = live_cli(provider).filter(|_| current_in(&root, src.bin_rel).is_none()) {
        return Ok((exe, None));
    }
    let (path, version, held) = launch_in(&root, src.bin_rel, floor(provider))?;
    if let Some(session) = session {
        in_use::note_session(session, provider, &version);
        canary::session_started(provider, &root, &version, session);
    }
    Ok((path, Some(held)))
}

/// An executable and its fixed prefix, before any provider arguments.
pub(crate) fn for_account(
    provider: Provider,
    _account: &str,
    session: Option<&str>,
) -> Result<(PathBuf, Option<InUse>, &'static [&'static str]), String> {
    #[cfg(tonarius_test)]
    if let Some(prefix) = crate::fake_cli::prefix(provider, _account)? {
        let exe = std::env::current_exe().map_err(|e| format!("cannot locate the test executable: {e}"))?;
        return Ok((exe, None, prefix));
    }
    let (exe, hold) = launch(provider, session)?;
    Ok((exe, hold, &[]))
}

/// The CLI scripts/live-tests.ps1 resolved for the live suite, by its full
/// path: `TONARIUS_LIVE_CLAUDE_CLI` or `TONARIUS_LIVE_CODEX_CLI`. Test executables
/// only; a shipped Tonarius starts nothing but its managed copy.
#[cfg(test)]
pub fn live_cli(provider: Provider) -> Option<PathBuf> {
    let var = match provider {
        Provider::Claude => "TONARIUS_LIVE_CLAUDE_CLI",
        Provider::Codex => "TONARIUS_LIVE_CODEX_CLI",
    };
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute())
}

/// How often a launch tries for its hold: the record moving under it or not to
/// be read, or the lock file not to be had for a moment.
const HOLD_TRIES: u32 = 5;

/// The exe the record names current under `root`, its version, and a hold
/// on its directory taken before the record is read a second time: a flip
/// and a sweep between the two reads would have taken the directory the
/// first one named. An Err where nothing is current, saying whether nothing
/// has been installed yet or what is there is damaged; an Err rather than a
/// start without the hold: the sweep could later take the folder from under
/// the process. An Err too for a current version below `floor`: a Tonarius
/// release that raised its floor runs nothing older, and waits for the word
/// that moves it (`consent`). With the record there and not to be read, see `launch_unread`.
fn launch_in(root: &Path, bin_rel: &str, floor: &str) -> Result<(PathBuf, String, InUse), String> {
    let mut why = String::new();
    let mut unread = false;
    for attempt in 0..HOLD_TRIES {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(20 * u64::from(attempt)));
        }
        // A record lost or garbled is rebuilt from the versions on disk
        // first: an intact install is not left unstartable for want of it.
        let c = match current_or_why(root, bin_rel) {
            Err(_) if attempt == 0 && recover_in(root, bin_rel, floor) => current_or_why(root, bin_rel),
            got => got,
        };
        unread = matches!(c, Err(NoCurrent::Unread(_)));
        let c = match c {
            Ok(c) => c,
            Err(NoCurrent::Unread(said)) => {
                why = said;
                continue;
            }
            Err(NoCurrent::NotInstalled) => {
                return Err(format!(
                    "not started: Tonarius has not installed this CLI in {} yet; the person installs it in Tonarius's window, \
                     Settings → Updates",
                    root.display()
                ))
            }
            Err(NoCurrent::Damaged(why)) => {
                return Err(format!(
                    "not started: Tonarius's copy of this CLI in {} is damaged: {why}; Settings → Updates installs it again",
                    root.display()
                ))
            }
        };
        if version_cmp(&c.version, floor).is_lt() {
            return Err(format!(
                "not started: version {} is older than {floor}, the oldest this Tonarius lets run; the person installs a newer one in \
                 Tonarius's window, Settings → Updates",
                c.version
            ));
        }
        let Some(held) = in_use::hold(root, &c.dir) else {
            why = format!("cannot hold {} in {} (a lock file there cannot be had)", c.dir, root.join(in_use::DIR).display());
            continue;
        };
        if current_in(root, bin_rel).is_some_and(|again| again.dir == c.dir) {
            return Ok((root.join("versions").join(&c.dir).join(bin_rel), c.version, held));
        }
        why = "the current version kept changing while it was read".into();
    }
    if unread {
        return launch_unread(root, bin_rel, floor, &why);
    }
    Err(format!("not started: {why}"))
}

/// A start with the record there and not to be read, which may last: the access
/// rights may refuse it. It goes by what the record named when this process last
/// read it, and else by the versions on disk, as `recover_in` would had the
/// record been lost: the newest at or above `floor`, either only where it has its
/// proof (`proven`) and its every file verifies. The record is left as it is, and
/// nothing is swept while it does not read (`prune_in`), so what it says holds
/// again as soon as it does.
fn launch_unread(root: &Path, bin_rel: &str, floor: &str, why: &str) -> Result<(PathBuf, String, InUse), String> {
    let last = state::last_current(root);
    let mut versions = installed_all(root, bin_rel);
    versions.sort_by_key(|(dir, _)| last.as_ref() != Some(dir));
    for (dir, record) in versions {
        if version_cmp(&record.version, floor).is_lt() {
            continue;
        }
        // Held before the look at its files: the record may read again by now,
        // and a sweep with it.
        let Some(held) = in_use::hold(root, &dir) else { continue };
        let path = root.join("versions").join(&dir);
        if !proven(&path) {
            crate::log::info("cli", &format!("not starting versions/{dir}: it has not passed its probe here"));
            continue;
        }
        match reverify(&path, &record) {
            Ok(()) => {
                crate::log::warn("cli", &format!("{why}; starting versions/{dir}, which is whole"));
                return Ok((path.join(bin_rel), record.version, held));
            }
            Err(e) => crate::log::info("cli", &format!("not starting versions/{dir}: {e}")),
        }
    }
    Err(format!(
        "not started: {why}. It says which version of this CLI to start, and no version beside it is whole and has passed its checks here. Another program may hold the \
         file, or your account may not be allowed to open it. Once it is moved out of that folder, Settings → Updates installs the CLI again"
    ))
}

// ------------------------------------------------------- first install --

/// Whether a pass has ended in this process, per provider.
static LOOKED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

/// How often a wait for the first install looks again.
const AWAIT_EVERY: Duration = Duration::from_millis(250);

/// What of a CLI keeps a start waiting, or has it refused.
#[derive(Debug, PartialEq)]
enum Lacks {
    /// None is installed.
    Copy,
    /// The one current is this version, below the floor.
    Newer(String),
}

/// Why `provider`'s CLI cannot be asked anything, for the window to say: there is
/// none here, or one below the floor. None for a damaged one too, which a launch
/// says.
pub(crate) fn lacks(provider: Provider) -> Option<CliLacks> {
    lacks_in(&root(provider), source(provider).bin_rel, floor(provider)).map(|lacks| match lacks {
        Lacks::Copy => CliLacks::Missing,
        Lacks::Newer(_) => CliLacks::BelowFloor,
    })
}

/// The version sessions start from, where it may run.
pub(crate) fn runnable_version(provider: Provider) -> Option<String> {
    runnable_in(&root(provider), source(provider).bin_rel, floor(provider))
}

fn lacks_in(root: &Path, bin_rel: &str, floor: &str) -> Option<Lacks> {
    match current_or_why(root, bin_rel) {
        Err(NoCurrent::NotInstalled) => Some(Lacks::Copy),
        Ok(c) if version_cmp(&c.version, floor).is_lt() => Some(Lacks::Newer(c.version)),
        _ => None,
    }
}

/// For a helper's turn that came before Tonarius's first copy of its CLI, or
/// before one at the floor. It
/// starts no download: whoever asked for the turn is no person who could say
/// yes to one. An install already agreed to and on its way is waited for, at
/// most `at_most`; without one the turn is refused at once, saying where the
/// person says yes. Ok where a copy that may run is current, or the record is damaged
/// rather than empty: `launch` says what is wrong then. An Err too once
/// `go_on` (asked at every look) says the start is off. A chat's pane waits by
/// itself, on the status the window has (term/ `Phase::ForCli`).
pub fn await_install(provider: Provider, at_most: Duration, go_on: &dyn Fn() -> Result<(), String>) -> Result<(), String> {
    // A unit test's helper waits for nothing: it finds no CLI as it would
    // before, or takes the live suite's (`launch`). Its tests stand in for
    // the pass (`await_in`), or for its source (`stand_in`).
    #[cfg(test)]
    if stand_in::get().is_none() {
        return Ok(());
    }
    let src = source(provider);
    let root = root(provider);
    let name = canary::name_of(provider);
    let floor = floor(provider);
    let lacks = || lacks_in(&root, src.bin_rel, floor);
    let missing = || lacks().is_some();
    // A record lost is rebuilt from the versions on disk, as `launch` does.
    if missing() && recover_in(&root, src.bin_rel, floor) {
        return Ok(());
    }
    let why_not = || {
        let s = cli_status(provider);
        let has = match lacks() {
            Some(Lacks::Newer(version)) => Some((version, floor)),
            _ => None,
        };
        not_installed(name, has, crate::core_volume::root().is_some(), s.error.or(s.note))
    };
    let progress = || {
        let s = cli_status(provider);
        match (s.phase.as_str(), s.total) {
            ("downloading", Some(total)) if total > 0 => format!("{}% of {} MB", s.got * 100 / total, total.div_ceil(1 << 20)),
            ("downloading", _) => format!("{} MB so far", s.got >> 20),
            _ => "looking up its version".into(),
        }
    };
    let coming = || coming(provider);
    await_in(name, Waits { missing: &missing, coming: &coming, why_not: &why_not, progress: &progress, go_on, at_most, every: AWAIT_EVERY })
}

/// Why a helper does not start without its CLI, for the session that asked:
/// the way on is the person's. `has`: the version there, and the floor it is
/// below.
fn not_installed(name: &str, has: Option<(String, &str)>, guest: bool, last: Option<String>) -> String {
    let place = if guest { "in this environment" } else { "on this PC" };
    let is = match has {
        Some((version, floor)) => format!("{version} {place}, older than {floor}, the oldest this Tonarius lets run"),
        None => format!("not installed {place}"),
    };
    let last = last.map(|why| format!(" The last try: {why}.")).unwrap_or_default();
    format!(
        "{name} is {is}, and a helper's start downloads nothing.{last} Only the person can have it installed, in \
         Tonarius's window, Settings → Updates; no tool does it. Tell them, and start the helper again once it is in"
    )
}

/// Whether a version somebody agreed to is on its way in: a yes not taken up
/// yet, the install under way, or with Automatic the pass that would find it.
fn coming(provider: Provider) -> bool {
    // In this order: a pass takes the yes and names its target in one hold of
    // the status (`update_inner`).
    if consent::yes_waits(provider) || state().lock().is_ok_and(|all| all.get(&provider).is_some_and(|s| s.target.is_some())) {
        return true;
    }
    let (busy, looked) = (&BUSY[provider.index()], &LOOKED[provider.index()]);
    consent::setting() == CliUpdates::Automatic && (busy.load(Ordering::SeqCst) || !looked.load(Ordering::SeqCst))
}

/// What `await_in` looks at, as closures so a test can stand in for the
/// update pass.
struct Waits<'a> {
    /// Nothing that may run is current yet.
    missing: &'a dyn Fn() -> bool,
    /// An install that was agreed to is on its way (`coming`).
    coming: &'a dyn Fn() -> bool,
    /// Why there is no copy and none to wait for.
    why_not: &'a dyn Fn() -> String,
    /// How far the download has got, for a wait past `at_most`.
    progress: &'a dyn Fn() -> String,
    go_on: &'a dyn Fn() -> Result<(), String>,
    at_most: Duration,
    every: Duration,
}

fn await_in(name: &str, w: Waits) -> Result<(), String> {
    let since = std::time::Instant::now();
    let mut told = false;
    while (w.missing)() {
        (w.go_on)()?;
        // One that ended may have put the copy in since the look above.
        if !(w.coming)() {
            return if (w.missing)() { Err(format!("not started: {}", (w.why_not)())) } else { Ok(()) };
        }
        if since.elapsed() >= w.at_most {
            return Err(format!(
                "not started: Tonarius is still installing {name} ({}); start it again once the download is in",
                (w.progress)()
            ));
        }
        if !std::mem::replace(&mut told, true) {
            crate::log::info("cli", &format!("a start waits for {name} to be installed"));
        }
        std::thread::sleep(w.every);
    }
    Ok(())
}

// ---------------------------------------------------------------- status --

/// Changes the status and tells the windows of it, in one hold: they take the
/// last they hear for how it stands, so what is published first has to be sent
/// first. A core's sink only queues (coreproc.rs `broadcast`), and takes no lock
/// under which this one is taken.
fn publish(provider: Provider, f: impl FnOnce(&mut CliStatus)) {
    let Ok(mut map) = state().lock() else { return };
    let Some(s) = map.get_mut(&provider) else { return };
    f(s);
    #[cfg(test)]
    BEFORE_EMIT.with(|hook| hook.borrow_mut().take()).into_iter().for_each(|hook| hook());
    crate::emit::to_ui(EVENT, &*s);
}

/// The status as this process last published it, with what the tree says read
/// afresh: the core's rollback moves `current` without this process's pass.
///
/// Read in one hold of the status, as `publish` does: a pass publishes a newer
/// `latest` before it drops the marks of the older ones, so by a `latest` from
/// before that a version turned away would look like one to offer.
pub fn cli_status(provider: Provider) -> CliStatus {
    let Ok(all) = state().lock() else { return CliStatus::default() };
    let mut s = all.get(&provider).cloned().unwrap_or_default();
    reread(provider, &mut s);
    s
}

#[cfg(test)]
thread_local! {
    /// For this test thread: called once, just before `reread` reads the tree.
    static BEFORE_REREAD: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
    /// The same, between a change of the status and its event.
    static BEFORE_EMIT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> = const { std::cell::RefCell::new(None) };
}

/// What of `s` the tree, the settings and the person's yes say: the version,
/// what a yes would put in its place by the newest version the last look found,
/// and the yes that waits. Only with the status held (`cli_status`).
fn reread(provider: Provider, s: &mut CliStatus) {
    #[cfg(test)]
    BEFORE_REREAD.with(|hook| hook.borrow_mut().take()).into_iter().for_each(|hook| hook());
    let (root, bin_rel, floor) = (root(provider), source(provider).bin_rel, floor(provider));
    let record = state::read_in(&root).unwrap_or_default();
    let current = current_of(&root, bin_rel, record.clone()).ok();
    s.path = current.as_ref().map(|c| root.join("versions").join(&c.dir).join(bin_rel).to_string_lossy().into_owned()).unwrap_or_default();
    s.version = current.map(|c| c.version);
    s.below_floor = s.version.as_deref().is_some_and(|v| version_cmp(v, floor).is_lt());
    s.offer = s.latest.as_deref().and_then(|latest| offer_of(s.version.as_deref(), floor, &record.bad_whys(), latest));
    s.updates = consent::setting();
    s.agreed = consent::agreed(provider);
    if let Some(offer) = &s.offer {
        // For the tests alone, which share one process's status and desk: one
        // without a stand-in (corecmd.rs, the choices on updates) reads the
        // `latest` a stand-in's pass has published over a root that has none of
        // its marks, and would offer again what that one turned away.
        #[cfg(test)]
        if stand_in::get().is_none() {
            return;
        }
        consent::show(provider, &offer.version);
    }
}

/// What a yes would install, `latest` being the newest the last look found:
/// what the pass would take (`choice::plan`), unless it runs already.
fn offer_of(current: Option<&str>, floor: &str, bad: &std::collections::BTreeMap<String, String>, latest: &str) -> Option<Offer> {
    let runs = current.filter(|c| version_cmp(c, floor).is_ge());
    match choice::plan(runs, floor, bad, Ok(latest)) {
        Ok(choice::Plan::Install(version)) if runs != Some(version.as_str()) => {
            let why = match (current, runs) {
                (None, _) => OfferWhy::Missing,
                (Some(_), None) => OfferWhy::Required,
                _ => OfferWhy::Newer,
            };
            Some(Offer { version, why })
        }
        _ => None,
    }
}

/// Check, in the window: looks up the newest version now. It is installed
/// where the setting says Automatic, and is on offer otherwise.
pub fn cli_update_now(provider: Provider) {
    #[cfg(test)]
    let stand_in = stand_in::get();
    std::thread::spawn(move || {
        #[cfg(test)]
        stand_in::set(stand_in);
        update(provider);
    });
}

/// The person's yes, from the window: `version`, as it was shown to them, is
/// installed and made current, and no other, whatever is newest by then. What
/// comes of it is told by the status. An Err where it is not to be had: it was
/// not on offer in this process, or Tonarius runs as administrator.
pub fn cli_install(provider: Provider, version: String) -> Result<(), String> {
    let version = sane_version(&version, "the window")?;
    // The second of two yeses, the first one done.
    if current_version(provider).as_deref() == Some(version.as_str()) {
        return Ok(());
    }
    consent::on_offer(provider, &version)?;
    if let Some(why) = held_for_elevation() {
        return Err(why);
    }
    #[cfg(tonarius_test)]
    if crate::fake_cli::offline_requested() {
        return Err("no CLI is installed with the fake ones".into());
    }
    consent::say_yes(provider, &version)?;
    crate::log::info("cli", &format!("{} {version}: the person said yes to installing it", provider.as_str()));
    // Before the answer: whoever asks from now on is told of it.
    publish(provider, |s| reread(provider, s));
    cli_update_now(provider);
    Ok(())
}

/// Settings → Updates: who says when a new CLI version is installed. This PC's
/// holds in its environments too, which take it from there alone.
pub fn set_cli_updates(value: CliUpdates) -> Result<CliUpdates, String> {
    if crate::core_volume::root().is_some() {
        return Err("An environment's CLI updates follow This PC's setting.".into());
    }
    let was = consent::setting();
    crate::settings::update(|s| s.cli_updates = value)?;
    crate::log::info("cli", &format!("CLI updates: {value:?}"));
    setting_changed(value == CliUpdates::Automatic && was != value);
    Ok(value)
}

/// The services of this core run: a changed setting may start a pass.
static STARTED: AtomicBool = AtomicBool::new(false);

/// The window is told of the setting with each CLI's status, and where `due` a
/// pass goes by it at once. Before the core's own first pass nothing is
/// started: an environment is told its setting before anything of it runs.
pub(crate) fn setting_changed(due: bool) {
    for provider in Provider::ALL {
        publish(provider, |s| reread(provider, s));
        if due && STARTED.load(Ordering::SeqCst) {
            cli_update_now(provider);
        }
    }
}

/// What a manual rollback did.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RolledBack {
    /// The version turned away, now marked as by a person.
    pub from: String,
    /// The version now current.
    pub to: String,
}

/// Settings → Updates → Back to: goes back to the version the record keeps
/// (`CliVersions::way_back`) by the path of the canary's rollback
/// (`roll_back_by`: only a whole install above the floor not turned away,
/// its files held to their sha256), and turns the version left away, by a
/// person. `from` is the version the person saw current: the rollback is
/// made only while it still is, so a click on a screen a pass has since moved
/// on from turns nothing away. The pass then does not take `from` again while
/// the pointer names it (`pass_in`), only a different release. An Err says
/// why nothing moved: the current version is not `from` any more, nothing is
/// current or kept to go back to, the one before is below the floor, turned
/// away, no longer whole or no longer matches its sha256, or the record would
/// not read or write. Running sessions keep their version.
pub fn cli_roll_back(provider: Provider, from: String) -> Result<RolledBack, String> {
    let done = roll_back_by_hand_in(&root(provider), source(provider).bin_rel, floor(provider), &from)?;
    crate::log::info("cli", &format!("{} rolled back by hand from {} to {}", provider.as_str(), done.from, done.to));
    // Read afresh inside the publish: a pass that has moved on since is not
    // shown the version rolled back to, and the path goes with the version.
    publish(provider, |s| reread(provider, s));
    crate::emit::to_ui("cli://canary", serde_json::json!({ "provider": provider, "version": done.from }));
    Ok(done)
}

fn roll_back_by_hand_in(root: &Path, bin_rel: &str, floor: &str, from: &str) -> Result<RolledBack, String> {
    let to = roll_back_by(root, bin_rel, floor, from, "rolled back by hand", true).map_err(|e| e.to_string())?;
    Ok(RolledBack { from: from.to_string(), to })
}

/// One installed version, as Settings → Updates lists it.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VersionRow {
    /// Its directory under `versions/`.
    pub dir: String,
    pub version: String,
    pub current: bool,
    pub previous: bool,
    /// A process of Tonarius's runs from it now.
    pub in_use: bool,
    /// Older than the floor: left from before a Tonarius release raised it, and
    /// neither run nor rolled back to.
    pub below_floor: bool,
    /// Turned away, and why.
    pub bad: Option<String>,
}

/// A provider's installed versions and what each is to Tonarius.
#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct CliVersions {
    pub provider: Option<Provider>,
    /// Newest first.
    pub versions: Vec<VersionRow>,
    /// Nothing older runs (`floor`).
    pub floor: String,
    /// The versions turned away that are newer than the current one,
    /// installed or not, and why: what Tonarius skips. One rolled back from is
    /// swept, and is here alone.
    pub bad: std::collections::BTreeMap<String, String>,
    /// The watch over the current version's first sessions, while it is the
    /// current one's.
    pub canary: Option<Canary>,
    /// The version Back to goes to, when the record keeps one.
    pub way_back: Option<WayBack>,
}

/// The version `cli_roll_back` goes back to.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WayBack {
    /// Its directory under `versions/`.
    pub dir: String,
    pub version: String,
    /// Why Back to would be refused now, from what is cheap to see (the
    /// hashing is left to the command): None where it is open.
    pub refusal: Option<String>,
}

/// Every recorded, intact install under `root`, newest first.
fn installed_all(root: &Path, bin_rel: &str) -> Vec<(String, Record)> {
    let Ok(entries) = fs::read_dir(root.join("versions")) else { return Vec::new() };
    let mut out: Vec<(String, Record)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let meta = fs::symlink_metadata(entry.path()).ok()?;
            if !plain_name(&name) || is_link(&meta) || !meta.is_dir() {
                return None;
            }
            let record = read_record(&entry.path()).ok()?;
            intact(&entry.path(), &record, bin_rel).then_some((name, record))
        })
        .collect();
    out.sort_by(|a, b| version_cmp(&b.1.version, &a.1.version).then_with(|| b.0.cmp(&a.0)));
    out
}

fn versions_in(root: &Path, bin_rel: &str, floor: &str) -> CliVersions {
    let record = state::read_in(root).unwrap_or_default();
    let current = current_of(root, bin_rel, record.clone()).ok();
    let canary = record.canary.clone().filter(|c| current.as_ref().is_some_and(|cur| cur.version == c.version));
    let way_back = current.as_ref().and_then(|cur| way_back_of(root, bin_rel, floor, &record, &cur.version));
    let previous = record.previous.as_ref().map(|p| p.dir.clone());
    let mut bad = record.bad_whys();
    let versions = installed_all(root, bin_rel)
        .into_iter()
        .map(|(dir, record)| VersionRow {
            current: current.as_ref().is_some_and(|c| c.dir == dir),
            previous: previous.as_deref() == Some(dir.as_str()),
            in_use: in_use::busy(root, &dir),
            below_floor: version_cmp(&record.version, floor).is_lt(),
            bad: bad.get(&record.version).cloned(),
            version: record.version,
            dir,
        })
        .collect();
    // A mark stands until the pointer is read again, though a newer version
    // may run by then.
    bad.retain(|version, _| current.as_ref().is_none_or(|c| version_cmp(version, &c.version).is_gt()));
    CliVersions { provider: None, versions, floor: floor.to_string(), bad, canary, way_back }
}

/// The record's way back from `current`, and what already refuses it: the
/// checks of `roll_back_by` that cost no hashing.
fn way_back_of(root: &Path, bin_rel: &str, floor: &str, record: &state::State, current: &str) -> Option<WayBack> {
    let prev = record.previous.as_ref()?;
    let dir = root.join("versions").join(&prev.dir);
    let whole = read_record(&dir).map_err(|e| e.to_string()).and_then(|kept| {
        if kept.version != prev.version || !intact(&dir, &kept, bin_rel) {
            Err("no longer whole".to_string())
        } else if kept.files.iter().any(|f| f.sha256.is_none()) {
            Err("its record keeps no sha256 to check it against".to_string())
        } else {
            Ok(())
        }
    });
    let refusal = if prev.version == current {
        Some(format!("the version kept before it is {current} too"))
    } else if version_cmp(&prev.version, floor).is_lt() {
        Some(format!("{} is older than {floor}, the oldest this Tonarius runs", prev.version))
    } else if let Some(mark) = record.bad.get(&prev.version) {
        Some(format!("{} was turned away ({})", prev.version, mark.why))
    } else {
        whole.err().map(|e| format!("{}: {e}", prev.version))
    };
    Some(WayBack { dir: prev.dir.clone(), version: prev.version.clone(), refusal })
}

pub fn cli_versions(provider: Provider) -> CliVersions {
    let src = source(provider);
    CliVersions { provider: Some(provider), ..versions_in(&root(provider), src.bin_rel, floor(provider)) }
}

// ----------------------------------------------------------------- floor --

/// The oldest version of each CLI this Tonarius release downloads, makes current,
/// rolls back to or starts. It rises only here, in a Tonarius release, when an
/// older version is found unsafe: nothing on this machine moves it
/// (ADR-0030). The release pointer is not signed, so this is what keeps a
/// pointer in other hands from bringing back a release with known flaws.
/// Claude Code 2.1.325 fixed a security issue in how zstd-compressed
/// responses are decoded, and some compound Bash commands running without
/// asking or under an allow rule for another program; before 2.1.323,
/// `--permission-mode auto` (which Tonarius spawns and inherits) could start in
/// a mode that allows more when auto mode was unavailable. Codex 0.169.0 is
/// the `codex app-server` protocol Tonarius's helpers speak (experimental:
/// background/appserver.rs, docs/cli-compatibility.md), seen live on it.
pub(crate) fn floor(provider: Provider) -> &'static str {
    match provider {
        Provider::Claude => "2.1.325",
        Provider::Codex => "0.169.0",
    }
}

/// Refuses `version` below `floor`.
pub(crate) fn at_or_above(floor: &str, version: &str) -> Result<(), String> {
    if version_cmp(version, floor).is_lt() {
        return Err(format!("refusing {version}: older than {floor}, the oldest this Tonarius lets run"));
    }
    Ok(())
}

/// Every file of an install held again to the sha256 its record kept, for a
/// version rolled back to, reused or taken back after a lost record: it has
/// sat on disk unwatched since it ran. Nothing but those files, the record and
/// its proof may be in its folder either: one added since would run unchecked. A record
/// without a hash for each file cannot be held so and is refused.
fn reverify(dir: &Path, record: &Record) -> Result<(), String> {
    for f in &record.files {
        let Some(want) = &f.sha256 else {
            return Err(format!("its record keeps no sha256 for {} to check it against", f.path));
        };
        let path = dir.join(&f.path);
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{} is missing: {e}", f.path))?;
        if is_link(&meta) || !meta.is_file() {
            return Err(format!("{} is not a file", f.path));
        }
        let got = sha256_of(&path)?;
        if !got.eq_ignore_ascii_case(want) {
            return Err(format!("{} no longer matches its sha256", f.path));
        }
    }
    let listed: std::collections::HashSet<&str> = record.files.iter().map(|f| f.path.as_str()).chain([RECORD, PROOF]).collect();
    match unlisted(dir, "", &listed)? {
        Some(stray) => Err(format!("{stray:?} is in its folder but not in its record")),
        None => Ok(()),
    }
}

/// Startup: one update pass right away, then one every few hours. The first
/// is not delayed: on a fresh machine it finds what there is to say yes to.
pub fn refresh_periodically() {
    STARTED.store(true, Ordering::SeqCst);
    for provider in Provider::ALL {
        std::thread::spawn(move || loop {
            update(provider);
            std::thread::sleep(CHECK_EVERY);
        });
    }
}

// ---------------------------------------------------------------- update --

/// For the version lookups and the downloads: no deadline on the whole, a
/// download of hundreds of MB taking as long as the line needs.
pub fn http() -> Result<http::Agent, String> {
    http::Agent::new(http::Timeouts { connect: Duration::from_secs(10), read: Duration::from_secs(60), total: None })
}

/// A version string that came off the network and is about to become a
/// directory name: digits-and-dots, nothing an HTML error page could pass for.
pub fn sane_version(v: &str, what: &str) -> Result<String, String> {
    let v = v.trim().to_string();
    let ok = v.split('.').take(3).all(|p| p.chars().take_while(|c| c.is_ascii_digit()).count() > 0)
        && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    if !ok || v.len() > 64 {
        return Err(format!("unexpected version text from {what}: {:?}", v.chars().take(40).collect::<String>()));
    }
    Ok(v)
}

/// Orders two `sane_version`s as semver does: by their dotted numbers (each
/// part's leading digits; a missing part counts as 0), so 2.1.100 is above
/// 2.1.99; then a pre-release (`-alpha.1`) below the release it leads to,
/// two pre-releases by their dotted identifiers (numbers by value and below
/// words, words by their bytes, a longer list above its own start). Build
/// metadata (`+…`) does not count. Numbers are compared as digit strings, by
/// length once their leading zeros are gone and then digit by digit, so no
/// number is too long to order.
pub(crate) fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering::{Equal, Greater, Less};
    fn number(x: &str, y: &str) -> std::cmp::Ordering {
        let (x, y) = (x.trim_start_matches('0'), y.trim_start_matches('0'));
        x.len().cmp(&y.len()).then_with(|| x.cmp(y))
    }
    let digits = |p: &str| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>();
    let split = |v: &'_ str| -> (Vec<String>, Option<String>) {
        let v = v.split('+').next().unwrap_or(v);
        let (core, pre) = match v.split_once('-') {
            Some((core, pre)) => (core, Some(pre.to_string())),
            None => (v, None),
        };
        (core.split('.').map(digits).collect(), pre)
    };
    let ((a, a_pre), (b, b_pre)) = (split(a), split(b));
    let zero = String::new();
    let core = (0..a.len().max(b.len())).map(|i| number(a.get(i).unwrap_or(&zero), b.get(i).unwrap_or(&zero))).find(|o| o.is_ne());
    if let Some(o) = core {
        return o;
    }
    match (a_pre, b_pre) {
        (None, None) => Equal,
        (None, Some(_)) => Greater,
        (Some(_), None) => Less,
        (Some(a), Some(b)) => {
            let (a, b): (Vec<&str>, Vec<&str>) = (a.split('.').collect(), b.split('.').collect());
            let numeric = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
            let id = |x: &str, y: &str| match (numeric(x), numeric(y)) {
                (true, true) => number(x, y),
                (true, false) => Less,
                (false, true) => Greater,
                (false, false) => x.cmp(y),
            };
            a.iter().zip(&b).map(|(x, y)| id(x, y)).find(|o| o.is_ne()).unwrap_or(a.len().cmp(&b.len()))
        }
    }
}

/// Streams `url` into `part`, hashing as it goes, and returns the sha256 hex.
/// The caller compares it and decides what the file becomes. An Err of
/// `progress` ends it, what was written so far left in `part`.
pub(crate) fn download_to(agent: &http::Agent, url: &str, part: &Path, progress: &mut Progress<'_>) -> Result<String, String> {
    let resp = agent.get(url).call().map_err(|e| format!("download: {e}"))?;
    let total = resp.header("Content-Length").and_then(|s| s.parse::<u64>().ok());
    progress(0, total)?;

    let mut file = fs::File::create(part).map_err(|e| format!("create {}: {e}", part.display()))?;
    let mut hasher = Sha256::new();
    let mut got: u64 = 0;
    let mut last_report = std::time::Instant::now();
    let mut write_err = None;
    resp.each_piece(|piece| {
        if let Err(e) = file.write_all(piece) {
            write_err = Some(format!("write: {e}"));
            return Err(String::new());
        }
        hasher.update(piece);
        got += piece.len() as u64;
        // A 100MB file comes in thousands of pieces; a progress event every
        // 200ms is plenty for a progress label.
        if last_report.elapsed() > Duration::from_millis(200) {
            last_report = std::time::Instant::now();
            if let Err(why) = progress(got, total) {
                write_err = Some(why);
                return Err(String::new());
            }
        }
        Ok(())
    })
    .map_err(|e| write_err.take().unwrap_or_else(|| format!("download: {e}")))?;
    file.flush().map_err(|e| e.to_string())?;
    drop(file);
    Ok(format!("{:x}", hasher.finalize()))
}

/// A pass asked for while one runs (a click on "Check" meanwhile, say),
/// for that one to run again once it is done rather than be lost.
static AGAIN: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

fn update(provider: Provider) {
    update_with(provider, pass);
}

fn update_with(provider: Provider, pass: impl Fn(Provider)) {
    #[cfg(tonarius_test)]
    if crate::fake_cli::offline_requested() {
        return;
    }
    let busy = &BUSY[provider.index()];
    let again = &AGAIN[provider.index()];
    again.store(true, Ordering::SeqCst);
    if busy.swap(true, Ordering::SeqCst) {
        return;
    }
    loop {
        again.store(false, Ordering::SeqCst);
        pass(provider);
        LOOKED[provider.index()].store(true, Ordering::SeqCst);
        busy.store(false, Ordering::SeqCst);
        // Asked again meanwhile, and nobody else took the pass up since.
        if !again.load(Ordering::SeqCst) || busy.swap(true, Ordering::SeqCst) {
            break;
        }
    }
}

/// Seed an inert but otherwise launchable managed copy in the smoke run's
/// fresh data directory. Never execute it. The regular chooser must refuse it.
#[cfg(tonarius_test)]
pub(crate) fn fake_smoke_seed_managed(provider: Provider) -> Result<(), String> {
    let root = root(provider);
    let version = floor(provider);
    let bin_rel = source(provider).bin_rel;
    let dir = root.join("versions").join(version);
    let bin = dir.join(bin_rel);
    fs::create_dir_all(bin.parent().ok_or("no fixture binary parent")?).map_err(|e| e.to_string())?;
    let fixture = b"not an executable";
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&bin)
        .and_then(|mut file| file.write_all(fixture))
        .map_err(|e| e.to_string())?;
    let record = Record {
        version: version.into(),
        verified: "fake smoke".into(),
        files: vec![RecordFile {
            path: bin_rel.into(),
            size: fixture.len() as u64,
            sha256: Some(format!("{:x}", Sha256::digest(fixture))),
        }],
    };
    persist(&dir, &record)?;
    state::change(&root, |state| {
        state.current = Some(state::Slot { dir: version.into(), version: version.into(), extra: Default::default() });
    })?;
    let (eligible, _) = launch(provider, None)?;
    assert_eq!(eligible, bin);
    Ok(())
}

#[cfg(tonarius_test)]
pub(crate) fn fake_smoke_assert_no_update(provider: Provider) {
    // Both startup refresh and explicit update use this same guarded entry.
    // Inject the work below the guard so a regression cannot reach a vendor.
    update_with(provider, |_| panic!("offline fake CLI allowed the managed update pass"));
}

fn pass(provider: Provider) {
    let before = current_version(provider);
    let result = update_inner(provider);
    publish(provider, |s| {
        s.checked_at_ms = Some(now_ms());
        s.got = 0;
        s.total = None;
        s.target = None;
        match &result {
            Ok(note) => {
                s.phase = "idle".into();
                s.error = None;
                s.note = note.clone();
            }
            Err(e) => {
                s.phase = "error".into();
                s.error = Some(e.clone());
                s.note = None;
            }
        }
        reread(provider, s);
    });
    // Another version is there to be asked for its models: one switched to on its
    // permit, or taken back with a lost record. A look alone, and one below the
    // floor, tell nobody.
    if let Some(version) = runnable_version(provider).filter(|now| Some(now) != before.as_ref()) {
        lists_due(provider, &version);
    }
    match result {
        Err(e) => crate::log::warn("cli", &format!("{} update failed: {e}", provider.as_str())),
        Ok(Some(note)) => crate::log::info("cli", &format!("{}: {note}", provider.as_str())),
        Ok(None) => {}
    }
}

/// The model lists are asked for again, of the version current now.
fn lists_due(provider: Provider, version: &str) {
    #[cfg(test)]
    if let Some(stand_in) = stand_in::get() {
        return stand_in.steps.at("lists", version);
    }
    crate::log::info("cli", &format!("asking {} {version} for its models", provider.as_str()));
    crate::chat_models::cli_installed(provider);
}

/// One pass: the version a yes waits for, made current; without one, what the
/// release pointer names, where the setting permits it (`consent`). Ok with a
/// note where `current` was left where it is on purpose.
fn update_inner(provider: Provider) -> Result<Option<String>, String> {
    let root = root(provider);
    let mut yes = None;
    publish(provider, |s| {
        yes = consent::take_yes(provider);
        s.target = yes.as_ref().map(|permit| permit.version().to_string());
        s.agreed = None;
        s.phase = "checking".into();
        s.error = None;
    });
    // Before the pass drops their marks: one shown before it was turned away
    // is not to be had by a yes given on that old screen.
    if let Ok(record) = state::read_in(&root) {
        consent::withdraw(provider, record.bad.keys());
    }
    if let Some(why) = held_for_elevation() {
        return Ok(Some(why));
    }
    let src = source(provider);
    // A client that cannot be made fails the lookup and the download as an
    // unreachable server would.
    let agent = http().map_err(|e| format!("no HTTP client: {e}"));
    let look = || {
        let latest = agent.as_ref().map_err(String::clone).and_then(|a| (src.latest)(a));
        if let Ok(l) = &latest {
            publish(provider, |s| s.latest = Some(l.clone()));
        }
        latest
    };
    let probe = |exe: &Path, version: &str| probe_in(&root, provider, exe, version);
    let mut fetch = |permit: &Permit, dir: &Path| {
        let version = permit.version();
        crate::log::info("cli", &format!("downloading {} {version}", provider.as_str()));
        publish(provider, |s| {
            s.phase = "downloading".into();
            s.target = Some(version.to_string());
            s.got = 0;
            s.total = None;
        });
        let mut progress = |got: u64, total: Option<u64>| {
            permit.stands()?;
            publish(provider, |s| {
                s.got = got;
                s.total = total;
            });
            Ok(())
        };
        let agent = agent.as_ref().map_err(String::clone)?;
        (src.fetch)(agent, permit, dir, &mut progress)
    };
    if let Some(permit) = yes {
        let done = take_in(&root, src.bin_rel, floor(provider), &permit, &probe, &mut fetch);
        // It may be gone from the release: what is on offer then is what there
        // is now, and the failure is told beside it.
        if done.is_err() {
            let _ = look();
        }
        return done;
    }
    let latest = look();
    let latest = latest.as_ref().map(String::as_str).map_err(String::as_str);
    pass_in(&root, src.bin_rel, floor(provider), latest, &consent::by_setting, &probe, &mut fetch)
}

/// Why the pass changes nothing in a process that runs as administrator: a
/// new version would have to pass the offline probe, which runs the CLI, and
/// nothing of Tonarius's runs a CLI elevated (elevation.rs, F11). Nothing is
/// fetched or turned away meanwhile; the next pass of a Tonarius not run so goes on.
fn held_for_elevation() -> Option<String> {
    // It runs no CLI.
    #[cfg(test)]
    stand_in::get().is_none().then_some(())?;
    crate::elevation::refusal().map(|why| format!("no CLI update while Tonarius runs as administrator: {why}"))
}

/// `probe::probe` of `exe` in a scratch home under `staging/`, which the next
/// pass sweeps if this one cannot. A scratch home not to be had is Tonarius's
/// fault, not the version's.
fn probe_in(root: &Path, provider: Provider, exe: &Path, version: &str) -> Result<(), probe::Failed> {
    #[cfg(test)]
    if let Some(stand_in) = stand_in::get() {
        stand_in.steps.at("probe", version);
        return Ok(());
    }
    let home = clean_staging(root).map_err(probe::Failed::Unasked)?.join(format!("probe-{}", crate::secret::random_hex(4)));
    fs::create_dir(&home).map_err(|e| probe::Failed::Unasked(format!("mkdir {}: {e}", home.display())))?;
    crate::log::info("cli", &format!("probing {} {version}", provider.as_str()));
    let probed = probe::probe(provider, exe, version, &home);
    let _ = remove_tree(&home);
    probed
}

/// Gives the permit for a version the pass would take, or why there is none:
/// None where it is the person's to give (`consent::by_setting`).
type Permits<'a> = &'a dyn Fn(&str) -> Result<Permit, Option<String>>;
type Probes<'a> = &'a dyn Fn(&Path, &str) -> Result<(), probe::Failed>;
type Fetches<'a> = &'a mut dyn FnMut(&Permit, &Path) -> Result<Package, String>;

/// The pass on one provider's tree once the release pointer has been asked
/// (`latest`, an error where it could not be read). The pointer read, every
/// mark of another version goes from the record; `choice::plan` names the
/// version, and with a permit for it `make_current` takes it. Without one
/// nothing is fetched, run or changed but the sweep: it is on offer
/// (`offer_of`).
fn pass_in(
    root: &Path,
    bin_rel: &str,
    floor: &str,
    latest: Result<&str, &str>,
    permits: Permits,
    probe: Probes,
    fetch: Fetches,
) -> Result<Option<String>, String> {
    recover_in(root, bin_rel, floor);
    let record = state::change(root, |s| {
        if let Ok(named) = latest {
            s.bad.retain(|v, _| v == named);
        }
        s.clone()
    })?;
    let current = runnable_in(root, bin_rel, floor);
    // A pass that installs nothing still sweeps: a version rolled away from
    // while a session held it goes once that session is over, though the
    // pointer has not moved.
    let version = match choice::plan(current.as_deref(), floor, &record.bad_whys(), latest) {
        Ok(choice::Plan::Stay(why)) => {
            prune_in(root, bin_rel);
            return Ok(Some(why));
        }
        Ok(choice::Plan::Install(version)) => version,
        Err(e) => {
            prune_in(root, bin_rel);
            return Err(e);
        }
    };
    if current.as_deref() == Some(version.as_str()) {
        prune_in(root, bin_rel);
        return Ok(None);
    }
    match permits(&version) {
        Ok(permit) => make_current(root, bin_rel, floor, &permit, probe, fetch),
        Err(why) => {
            prune_in(root, bin_rel);
            Ok(why)
        }
    }
}

/// The person's yes carried out: the version it names, whatever the release
/// pointer says by now, unless the floor, a mark or a newer version here
/// stands against it since.
fn take_in(root: &Path, bin_rel: &str, floor: &str, permit: &Permit, probe: Probes, fetch: Fetches) -> Result<Option<String>, String> {
    recover_in(root, bin_rel, floor);
    let record = state::read_in(root).map_err(|bad| bad.to_string())?;
    let current = runnable_in(root, bin_rel, floor);
    if let Some(why) = choice::refusal(current.as_deref(), floor, &record.bad_whys(), permit.version()) {
        return Err(why);
    }
    make_current(root, bin_rel, floor, permit, probe, fetch)
}

/// The version current, unless it is below the floor: that one runs nothing,
/// and holds nothing back.
fn runnable_in(root: &Path, bin_rel: &str, floor: &str) -> Option<String> {
    current_in(root, bin_rel).map(|c| c.version).filter(|v| version_cmp(v, floor).is_ge())
}

/// `update_in` on `permit`. One that ends on the way is no failure: the
/// version is on offer, and the note says so.
fn make_current(root: &Path, bin_rel: &str, floor: &str, permit: &Permit, probe: Probes, fetch: Fetches) -> Result<Option<String>, String> {
    let version = permit.version();
    let probe = |exe: &Path| probe(exe, version);
    match update_in(root, bin_rel, Target { permit, floor, probe: &probe }, &mut |dir: &Path| fetch(permit, dir)) {
        Ok((dir, flipped)) => {
            if flipped {
                crate::log::info("cli", &format!("{version} is now current ({})", root.join("versions").join(dir).display()));
            }
            Ok(None)
        }
        Err(e) => match permit.stands() {
            Err(why) => {
                prune_in(root, bin_rel);
                Ok(Some(why))
            }
            Ok(()) => Err(e),
        },
    }
}

/// What an update pass is to make current.
#[derive(Clone, Copy)]
struct Target<'a> {
    /// The word for the version, without which there is no target.
    permit: &'a Permit,
    /// Nothing older is taken however it is named.
    floor: &'a str,
    /// The offline probe (`probe`) of the exe at the path given, which a
    /// version must pass before it becomes current.
    probe: &'a dyn Fn(&Path) -> Result<(), probe::Failed>,
}

/// The one way a version is fetched, run for its probe and made current: on a
/// `Permit`, looked at again before each of the three, the last time with the
/// record's lock held (`activate`). Nothing to fetch when
/// the record names an install of it current, or when one already in
/// `versions/` still matches its record's sha256; otherwise `fetch` stages a
/// fresh one. Nothing below the floor is
/// fetched or made current. From its promotion to its flip the version is
/// held (`in_use`), so no sweep takes it meanwhile. One the probe finds wrong
/// is turned away; one it could not ask is left for the next pass. Then the
/// flip, one write of the record (`activate`), and the sweep. Returns the
/// directory now current and whether it moved.
fn update_in(
    root: &Path,
    bin_rel: &str,
    target: Target,
    fetch: &mut dyn FnMut(&Path) -> Result<Package, String>,
) -> Result<(String, bool), String> {
    let version = target.permit.version();
    if let Some(c) = current_in(root, bin_rel).filter(|c| c.version == version) {
        prune_in(root, bin_rel);
        return Ok((c.dir, false));
    }
    at_or_above(target.floor, version)?;
    target.permit.stands()?;
    // One a pass left between its promotion and its flip has sat there
    // unwatched: held first, then held to every sha256 its record kept, or
    // fetched afresh beside it.
    let found = installed_in(root, bin_rel, version).and_then(|dir| in_use::hold(root, &dir).map(|held| (dir, held)));
    let found = found.filter(|(dir, _)| {
        let path = root.join("versions").join(dir);
        match read_record(&path).map_err(|e| e.to_string()).and_then(|record| reverify(&path, &record)) {
            Ok(()) => true,
            Err(e) => {
                crate::log::info("cli", &format!("fetching {version} again: versions/{dir} {e}"));
                false
            }
        }
    });
    let (dir, being_made_current) = match found {
        Some(found) => found,
        None => install_in(root, bin_rel, version, fetch)?,
    };
    target.permit.stands()?;
    // Whole and where it will run from, before anything runs it as a
    // session.
    match (target.probe)(&root.join("versions").join(&dir).join(bin_rel)) {
        Ok(()) => {}
        // Not offered again while the pointer names it; the sweep takes it.
        Err(probe::Failed::Wrong(e)) => {
            unprove(&root.join("versions").join(&dir));
            drop(being_made_current);
            let why = format!("failed the offline probe: {e}");
            state::change(root, |s| s.bad.insert(version.to_string(), state::Mark::new(short(&why), state::By::Probe)))?;
            step("sweep")?;
            prune_in(root, bin_rel);
            return Err(format!("{version} {why}"));
        }
        Err(probe::Failed::Unasked(e)) => return Err(format!("{version} could not be probed ({e}); the next pass tries again")),
    }
    if let Err(e) = activate(root, &dir, target.permit) {
        drop(being_made_current);
        prune_in(root, bin_rel);
        return Err(e);
    }
    step("sweep")?;
    prune_in(root, bin_rel);
    drop(being_made_current);
    Ok((dir, true))
}

/// Words for a person to read: one line, kept short.
fn short(why: &str) -> String {
    why.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect()
}

#[cfg(test)]
thread_local! {
    /// For this test thread: the step of this name fails, as the process
    /// dying just before it would leave the tree.
    static FAIL_AT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// A step of a change to the tree, about to be taken: `state`, the record's
/// one write; `sweep`, the sweep after it.
fn step(name: &'static str) -> Result<(), String> {
    #[cfg(test)]
    if FAIL_AT.with(std::cell::Cell::get) == Some(name) {
        return Err(format!("stopped before {name}, as a crash would"));
    }
    let _ = name;
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// For this test thread: called just before `activate` or `recover_in` takes
    /// the record's lock.
    static BEFORE_LOCK: std::cell::RefCell<Option<Box<dyn FnMut()>>> = const { std::cell::RefCell::new(None) };
}

/// Makes `dir`, whose version passed its probe, current (`flip`). The permit is
/// asked once more with `state.lock` held, right before the write: another change
/// of the record may have kept it waiting for that lock. The proof goes before
/// the write, so there is no version current without one, and is taken back where
/// the write does not come: what was not made current then is not by a lost
/// record either.
fn activate(root: &Path, dir: &str, permit: &Permit) -> Result<(), String> {
    permit.stands()?;
    #[cfg(test)]
    BEFORE_LOCK.with(|hook| hook.borrow_mut().as_mut().map(|f| f()));
    let held = state::lock_in(root)?;
    permit.stands()?;
    let mut record = held.load()?;
    flip(&mut record, dir, permit.version())?;
    let folder = root.join("versions").join(dir);
    let new = prove(&folder)?;
    let written = permit.stands().and_then(|()| held.save(&record));
    if written.is_err() && new {
        unprove(&folder);
    }
    written
}

/// Makes the installed directory `dir`, of `version`, current in the record.
/// What ran until now becomes the one to go back to, unless it
/// was on its way out itself (turned away, or its canary tripped): then the
/// one before it stays. A version not current before gets a fresh canary in
/// the same write, so no session on it starts unwatched. A folder the record
/// names already keeps its slot, with what this build does not know of it.
/// Refused for a version turned away since the pass chose it (the core's
/// rollback from it).
fn flip(s: &mut state::State, dir: &str, version: &str) -> Result<(), String> {
    if let Some(mark) = s.bad.get(version) {
        return Err(format!("{version} was turned away meanwhile ({})", mark.why));
    }
    let named = [&s.current, &s.previous].into_iter().flatten().find(|o| o.dir == dir && o.version == version).cloned();
    let slot = named.unwrap_or_else(|| state::Slot { dir: dir.to_string(), version: version.to_string(), extra: Default::default() });
    let old = s.current.take();
    let leaving = old
        .as_ref()
        .is_some_and(|o| s.bad.contains_key(&o.version) || s.canary.as_ref().is_some_and(|c| c.version == o.version && c.warned));
    if old.as_ref().is_none_or(|o| o.version != version) {
        s.canary = Some(canary::fresh(version));
    }
    match old {
        Some(o) if o.dir == dir => {}
        Some(o) if !leaving => s.previous = Some(o),
        _ => {}
    }
    s.current = Some(slot);
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// For this test thread: called between the rollback's checks and its
    /// write, as another process's change would land there.
    static BEFORE_ROLLBACK_WRITE: std::cell::RefCell<Option<Box<dyn FnMut()>>> = const { std::cell::RefCell::new(None) };
}

/// Why a rollback was not made.
#[derive(Debug, PartialEq)]
pub(crate) enum NoRollback {
    /// The tree does not allow it (nothing to go back to, or nothing Tonarius
    /// can vouch for): noted with the canary, not tried again.
    Refused(String),
    /// The record could not be read or written: tried again at the next
    /// core's start.
    Failed(String),
    /// The version to roll back from is no longer the current one (a pass,
    /// or the person's own rollback, moved on): nothing to roll back, and
    /// nothing to announce.
    Moved(String),
}

impl std::fmt::Display for NoRollback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NoRollback::Refused(why) | NoRollback::Failed(why) | NoRollback::Moved(why) => f.write_str(why),
        }
    }
}

/// The canary's rollback (`canary`): `version`'s first sessions failed for
/// `why`. Returns the version now current.
fn roll_back(provider: Provider, root: &Path, version: &str, why: &str) -> Result<String, NoRollback> {
    let to = roll_back_in(root, source(provider).bin_rel, floor(provider), version, why)?;
    crate::log::info("cli", &format!("{} rolled back from {version} to {to}: {why}", provider.as_str()));
    Ok(to)
}

/// `roll_back_by` for the canary's rollback, not asked for by a person.
fn roll_back_in(root: &Path, bin_rel: &str, floor: &str, version: &str, why: &str) -> Result<String, NoRollback> {
    roll_back_by(root, bin_rel, floor, version, why, false)
}

/// Makes the version the record keeps to go back to current again in place
/// of `version`, and turns `version` away (marked as asked for by a person where `person`), in one write of the
/// record: only while `version` is still current (a pass may have moved on),
/// only to a whole install of another version, not below `floor` nor turned
/// away itself, once every file matches the sha256 its record kept (hashed
/// before the write, outside the lock; held to the record again in the write:
/// the same slots, the one before still not turned away). Afterwards nothing
/// is kept to go back to: the only version left is the one just turned away,
/// whose directory the sweep takes once nothing runs from it. So a version
/// gone back to whose first sessions fail too stays: the failures were then
/// not the version's.
fn roll_back_by(root: &Path, bin_rel: &str, floor: &str, version: &str, why: &str, person: bool) -> Result<String, NoRollback> {
    let refused = |why: String| NoRollback::Refused(why);
    let moved = |now: &str| NoRollback::Moved(format!("the current version changed (it is {now} now); look again"));
    let record = state::read_in(root).map_err(|bad| NoRollback::Failed(bad.to_string()))?;
    let current = record.current.ok_or_else(|| refused("nothing is current to roll back from".into()))?;
    if current.version != version {
        return Err(moved(&current.version));
    }
    let prev = record.previous.ok_or_else(|| refused("no version before it is kept".into()))?;
    let to = prev.version.clone();
    if to == version {
        return Err(refused(format!("the version kept before it is {version} too")));
    }
    if version_cmp(&to, floor).is_lt() {
        return Err(refused(format!("{to}, the one before, is older than {floor}, the oldest this Tonarius runs")));
    }
    if let Some(bad) = record.bad.get(&to) {
        return Err(refused(format!("{to}, the one before, was turned away too ({})", bad.why)));
    }
    let dir = root.join("versions").join(&prev.dir);
    let kept = read_record(&dir).map_err(|e| refused(format!("{to}, the one before: {e}")))?;
    if kept.version != to || !intact(&dir, &kept, bin_rel) {
        return Err(refused(format!("{to}, the one before, is no longer whole")));
    }
    reverify(&dir, &kept).map_err(|e| refused(format!("{to}, the one before: {e}")))?;
    #[cfg(test)]
    BEFORE_ROLLBACK_WRITE.with(|hook| hook.borrow_mut().as_mut().map(|f| f()));
    state::change(root, |s| {
        if s.current.as_ref().map(|c| &c.version) != Some(&current.version) {
            return Err(moved(s.current.as_ref().map_or("nothing", |c| c.version.as_str())));
        }
        if s.current.as_ref() != Some(&current) || s.previous.as_ref() != Some(&prev) {
            return Err(NoRollback::Failed("the versions changed while it was checked".to_string()));
        }
        if let Some(bad) = s.bad.get(&to) {
            return Err(refused(format!("{to}, the one before, was turned away meanwhile ({})", bad.why)));
        }
        s.bad.insert(version.to_string(), state::Mark { person, ..state::Mark::new(short(why), state::By::Rollback) });
        s.canary = Some(canary::fresh(&to));
        s.current = Some(prev.clone());
        s.previous = None;
        Ok(())
    })
    .map_err(NoRollback::Failed)??;
    // It may stay in `versions/` while a session runs it, and its mark would be
    // lost with the record.
    unprove(&root.join("versions").join(&current.dir));
    step("sweep").map_err(NoRollback::Failed)?;
    prune_in(root, bin_rel);
    Ok(to)
}

/// A rollback the record says is due and not done: the current version's
/// canary tripped, with nothing come of it (the core went away between the
/// trip and the rollback, or the rollback's write failed). The version, what
/// was seen of it, and what the rollback came to.
fn resume_in(provider: Provider, root: &Path, bin_rel: &str, floor: &str) -> Option<(String, String, Result<String, NoRollback>)> {
    let record = state::read_in(root).ok()?;
    let version = record.current?.version;
    let tripped = record.canary.filter(|c| c.version == version && c.warned && c.outcome.is_none())?;
    let seen = canary::seen_of(provider, &tripped);
    let rolled = roll_back_in(root, bin_rel, floor, &version, &format!("rolled back: {seen}"));
    Some((version, seen, rolled))
}

/// At the core's start, before any session: a lost record rebuilt from the
/// disk (`recover_in`), the canary's watches the last core held in memory
/// given back (`canary::release_orphans`), and each rollback the record says
/// is due made, the person told as for any.
pub fn finish_rollbacks() {
    for provider in Provider::ALL {
        let root = root(provider);
        let (bin_rel, floor) = (source(provider).bin_rel, floor(provider));
        recover_in(&root, bin_rel, floor);
        if let Err(e) = canary::release_orphans(&root) {
            crate::log::warn("cli", &format!("canary: {e}"));
        }
        let Some((version, seen, rolled)) = resume_in(provider, &root, bin_rel, floor) else { continue };
        canary::settle_rollback(provider, &root, &version, &seen, rolled);
    }
}

/// A tree with no record to go by (`state::lost_in`: lost, or not parsing)
/// rebuilt from what is on disk: the newest installed version at or above
/// the floor that has its proof (`proven`) and whose every file still matches
/// the sha256 its completion record kept made current, the next such version the one to go back to.
/// Hashed outside the lock, written only from what verified and only while
/// the record is still lost. The proof is asked for again under the lock: an
/// activation that held it may have taken its own back meanwhile (`activate`).
/// Where nothing is left nothing is written, and
/// the pass goes on as on a fresh install. Marks and the canary are lost
/// with the record. Returns whether a record was written.
fn recover_in(root: &Path, bin_rel: &str, floor: &str) -> bool {
    if !state::lost_in(root) {
        return false;
    }
    let mut verified: Vec<state::Slot> = Vec::new();
    for (dir, record) in installed_all(root, bin_rel) {
        if verified.len() == 2 {
            break;
        }
        if version_cmp(&record.version, floor).is_lt() || verified.iter().any(|v| v.version == record.version) {
            continue;
        }
        let path = root.join("versions").join(&dir);
        if !proven(&path) {
            crate::log::info("cli", &format!("not taking versions/{dir} back: it has not passed its probe here"));
            continue;
        }
        match reverify(&path, &record) {
            Ok(()) => verified.push(state::Slot { dir, version: record.version, extra: Default::default() }),
            Err(e) => crate::log::info("cli", &format!("not taking versions/{dir} back: {e}")),
        }
    }
    if verified.is_empty() {
        return false;
    }
    #[cfg(test)]
    BEFORE_LOCK.with(|hook| hook.borrow_mut().as_mut().map(|f| f()));
    let written = state::lock_in(root).and_then(|held| {
        let mut left = verified.into_iter().filter(|slot| proven(&root.join("versions").join(&slot.dir)));
        match left.next() {
            Some(current) if state::lost_in(root) => {
                let rebuilt = state::State { current: Some(current), previous: left.next(), ..Default::default() };
                held.save(&rebuilt).map(|()| true)
            }
            _ => Ok(false),
        }
    });
    match written {
        Ok(true) => {
            crate::log::warn("cli", &format!("{}: its record was lost; rebuilt from the versions on disk", root.display()));
            true
        }
        Ok(false) => false,
        Err(e) => {
            crate::log::warn("cli", &format!("{}: {e}", root.display()));
            false
        }
    }
}

/// Fetches `version` into a fresh staging directory, holds it to what the
/// fetch vouched for, puts it and its record on disk, and renames it into
/// `versions/`, held (`in_use`) from before the rename, so no sweep takes it
/// before its flip. Returns the name it got there and the hold. Whatever
/// fails, the staged directory goes.
fn install_in(
    root: &Path,
    bin_rel: &str,
    version: &str,
    fetch: &mut dyn FnMut(&Path) -> Result<Package, String>,
) -> Result<(String, InUse), String> {
    let staging = clean_staging(root)?;
    let staged = staging.join(format!("{version}-{}", crate::secret::random_hex(4)));
    let versions = root.join("versions");
    fs::create_dir(&staged).map_err(|e| format!("mkdir {}: {e}", staged.display()))?;
    let done = fetch(&staged)
        .and_then(|package| validate(&staged, version, bin_rel, package))
        .and_then(|record| persist(&staged, &record))
        .and_then(|()| promote(root, &staged, version));
    let done = done.and_then(|name| {
        // The rename made durable before `current` names its result. Where
        // the platform cannot (Windows, `secret::sync_dir`), a rename a power
        // cut undoes leaves the staged copy, which the next pass sweeps and
        // fetches again; one that stays finds its files already on disk.
        crate::secret::sync_dir(&versions)
            .and_then(|()| crate::secret::sync_dir(&staging))
            .map_err(|e| format!("sync {}: {e}", versions.display()))?;
        Ok(name)
    });
    if done.is_err() && fs::symlink_metadata(&staged).is_ok() {
        if let Err(e) = remove_tree(&staged) {
            crate::log::info("cli", &format!("leaving {} for the next pass: {e}", staged.display()));
        }
    }
    done
}

/// Puts the validated package on disk before anything can name it: every
/// file flushed, then the record written and flushed, then (on Unix) every
/// directory below, so a rename that survives a power cut finds whole
/// files, never names and sizes over contents still in the cache.
fn persist(staged: &Path, record: &Record) -> Result<(), String> {
    for f in &record.files {
        let path = staged.join(&f.path);
        sync_file(&path).map_err(|e| format!("sync {}: {e}", path.display()))?;
    }
    let json = serde_json::to_vec_pretty(record).map_err(|e| e.to_string())?;
    // A plain new file in a directory made for this install: nothing reads it
    // before the rename, so no temp name is needed to keep it whole.
    let path = staged.join(RECORD);
    let mut file = crate::secret::create_private(&path).map_err(|e| format!("write {RECORD}: {e}"))?;
    file.write_all(&json).and_then(|()| file.sync_all()).map_err(|e| format!("write {RECORD}: {e}"))?;
    drop(file);
    sync_dirs(staged).map_err(|e| format!("sync {}: {e}", staged.display()))
}

/// Flushes a file's data to disk. Windows flushes only through a handle open
/// for writing (`FlushFileBuffers`), Unix through any; a file unpacked
/// read-only cannot be opened for writing there.
fn sync_file(path: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    let file = fs::OpenOptions::new().write(true).open(path)?;
    #[cfg(not(windows))]
    let file = fs::File::open(path)?;
    file.sync_all()
}

/// `secret::sync_dir` on `dir` and every directory below it, links not
/// followed; nothing to do where a directory cannot be flushed.
fn sync_dirs(dir: &Path) -> std::io::Result<()> {
    if !cfg!(unix) {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.is_dir() && !is_link(&meta) {
            sync_dirs(&path)?;
        }
    }
    crate::secret::sync_dir(dir)
}

/// Holds the staged directory to the package: every file it names is there,
/// a regular file at its size, and at its sha256 where the release publishes
/// one, and nothing else is: the folder is promoted whole, so a file the
/// list leaves out (one an unpacker wrote under another name than the
/// listed) would be installed unchecked. The executable must be among them.
pub(crate) fn validate(dir: &Path, version: &str, bin_rel: &str, package: Package) -> Result<Record, String> {
    if !package.files.iter().any(|f| f.rel == bin_rel) {
        return Err(format!("{version}: the package has no {bin_rel}"));
    }
    let mut files = Vec::with_capacity(package.files.len());
    for f in package.files {
        if !plain_rel(&f.rel) || f.rel == RECORD || f.rel == PROOF {
            return Err(format!("{version}: unexpected file {:?} in the package", f.rel));
        }
        let path = dir.join(&f.rel);
        let meta = fs::symlink_metadata(&path).map_err(|e| format!("{version}: {} is missing: {e}", f.rel))?;
        if is_link(&meta) || !meta.is_file() {
            return Err(format!("{version}: {} is not a file", f.rel));
        }
        if meta.len() != f.size {
            return Err(format!("{version}: {} is {} bytes, the package says {}", f.rel, meta.len(), f.size));
        }
        // Every file's sha256 goes into the record, the release's or, where
        // it publishes none (Codex's files inside its tarball), the one it
        // has now, held to the release's sizes and its tarball's checksum:
        // what going back to the version later checks it against again
        // (`reverify`).
        let got = sha256_of(&path)?;
        if let Some(want) = &f.sha256 {
            if !got.eq_ignore_ascii_case(want) {
                return Err(format!("{version}: checksum mismatch for {}: expected {want}, got {got}", f.rel));
            }
        }
        files.push(RecordFile { path: f.rel, size: f.size, sha256: Some(got) });
    }
    let listed: std::collections::HashSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
    if let Some(stray) = unlisted(dir, "", &listed)? {
        return Err(format!("{version}: {stray:?} is in the package's folder but not in the package"));
    }
    Ok(Record { version: version.into(), verified: package.verified, files })
}

/// The first entry under `dir` (its path below the staged root being
/// `prefix`) that is neither a folder nor a file `listed` names, exactly as
/// named on disk; a link or junction counts as one, and is not gone into.
fn unlisted(dir: &Path, prefix: &str, listed: &std::collections::HashSet<&str>) -> Result<Option<String>, String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("read {}: {e}", dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let meta = fs::symlink_metadata(entry.path()).map_err(|e| format!("read {rel}: {e}"))?;
        if meta.is_dir() && !is_link(&meta) {
            if let Some(stray) = unlisted(&entry.path(), &rel, listed)? {
                return Ok(Some(stray));
            }
        } else if is_link(&meta) || !meta.is_file() || !listed.contains(rel.as_str()) {
            return Ok(Some(rel));
        }
    }
    Ok(None)
}

fn sha256_of(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(|e| format!("read {}: {e}", path.display()))?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// Renames the staged directory into `versions/` under a name nothing has:
/// `<ver>`, or `<ver>~<n>` while an older directory of that version is still
/// there — one a running session may hold, which is left exactly as it is.
/// One rename on one volume, so the directory appears whole or not at all.
/// The name is held (`in_use`) before the rename: the sweep, which takes a
/// folder only under its exclusive lock, cannot take the new one before the
/// flip makes the record name it.
fn promote(root: &Path, staged: &Path, version: &str) -> Result<(String, InUse), String> {
    let versions = make_in(root, "versions")?;
    for n in 0..1000u32 {
        let name = if n == 0 { version.to_string() } else { format!("{version}~{n}") };
        let target = versions.join(&name);
        if fs::symlink_metadata(&target).is_ok() {
            continue;
        }
        let held = in_use::hold(root, &name).ok_or_else(|| format!("cannot hold {name} in {}", root.join(in_use::DIR).display()))?;
        match fs::rename(staged, &target) {
            Ok(()) => return Ok((name, held)),
            // Taken meanwhile: Windows refuses a directory rename onto
            // anything, Unix onto a directory with anything in it.
            Err(_) if fs::symlink_metadata(&target).is_ok() => continue,
            Err(e) => return Err(format!("move {} into {}: {e}", staged.display(), target.display())),
        }
    }
    Err(format!("no free directory name for {version} in {}", versions.display()))
}

/// `<root>/staging`, a real directory emptied of what earlier passes left
/// there (a crash mid-download, a staged copy that would not go). Links and
/// junctions are removed as themselves, never gone into: a planted one must
/// not get Tonarius deleting outside its CLI tree.
fn clean_staging(root: &Path) -> Result<PathBuf, String> {
    let staging = root.join("staging");
    match fs::symlink_metadata(&staging) {
        Ok(meta) if is_link(&meta) || !meta.is_dir() => {
            remove_tree(&staging).map_err(|e| format!("remove {}: {e}", staging.display()))?;
        }
        Ok(_) => {
            for entry in fs::read_dir(&staging).map_err(|e| format!("read {}: {e}", staging.display()))?.flatten() {
                if let Err(e) = remove_tree(&entry.path()) {
                    crate::log::info("cli", &format!("leaving {}: {e}", entry.path().display()));
                }
            }
        }
        Err(_) => {}
    }
    make_in(root, "staging")
}

/// Whether an entry of a provider's tree is of Tonarius's making: the folders
/// `make_in` makes, and the record with its lock.
pub(crate) fn is_own(name: &str, dir: bool) -> bool {
    match dir {
        true => ["versions", "staging", in_use::DIR].contains(&name),
        false => state::FILES.contains(&name),
    }
}

/// A tree as an install leaves it, for uninstall/own.rs.
#[cfg(test)]
pub(crate) fn fill_for_test(root: &Path) {
    let staged = clean_staging(root).unwrap().join("new");
    fs::create_dir(&staged).unwrap();
    drop(promote(root, &staged, "1.2.3").unwrap());
    state::lock_in(root).unwrap().save(&state::State::default()).unwrap();
}

/// `<root>/<name>`, made where it is not there yet, in a tree that is private
/// as it is made (`secret::own_dir`): what runs as this user comes from it.
fn make_in(root: &Path, name: &str) -> Result<PathBuf, String> {
    let dir = root.join(name);
    crate::secret::own_dir(root).and_then(|()| fs::create_dir_all(&dir)).map_err(|e| format!("mkdir {}: {e}", dir.display()))?;
    Ok(dir)
}

/// A link or junction, whatever std calls it: a junction is a reparse point
/// too.
fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// No link or junction on the way from `root` down to `path`, `path`
/// included, so a delete there stays in Tonarius's tree. `root` is the boundary:
/// the data dir's own ancestry is paths.rs's to check. A component that is
/// not there ends the walk: nothing below it can be reached.
fn link_free_below(root: &Path, path: &Path) -> bool {
    let Ok(rel) = path.strip_prefix(root) else { return false };
    let mut at = root.to_path_buf();
    for part in rel.components() {
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) if is_link(&meta) => return false,
            Ok(_) => {}
            Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
        }
    }
    true
}

/// Removes `path` and what is below it without following a link or junction
/// anywhere: one is removed as itself. That `path`'s own ancestors are no
/// links is the caller's to know (`link_free_below`, or a directory it has
/// just checked or made).
fn remove_tree(path: &Path) -> std::io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if is_link(&meta) {
        // A directory link or junction goes with remove_dir on Windows; a
        // file link, and any link on Unix, with remove_file.
        return fs::remove_dir(path).or_else(|_| fs::remove_file(path));
    }
    if !meta.is_dir() {
        return fs::remove_file(path);
    }
    for entry in fs::read_dir(path)? {
        remove_tree(&entry?.path())?;
    }
    fs::remove_dir(path)
}

#[cfg(test)]
thread_local! {
    /// For this test thread: called with each folder the sweep is about to
    /// judge, before it takes the folder's hold.
    static BEFORE_SWEEP: std::cell::RefCell<Option<Box<dyn FnMut(&str)>>> = const { std::cell::RefCell::new(None) };
}

/// Drops every version directory but those the record names (current and
/// the one to go back to) and those a process of Tonarius's runs from or a
/// promotion holds (`in_use`); such a one goes on a later pass, once nothing
/// holds it. On Windows a running exe would not go anyway; on Unix the hold
/// is all that keeps a running session's directory, its helpers with it.
/// Each folder is judged only once its exclusive hold is had, by the record
/// read afresh under its lock then: a flip that named a folder after the
/// sweep began (and has let go of its promotion's hold) is seen. The folder
/// is then removed outside the record's lock: while the sweep holds it, no
/// write can come to name it, as a flip names only a folder it holds (which
/// waits on the sweep's hold) and a rollback only the one the record already
/// names. A tree with no record to go by (`state::lost_in`) is not swept at
/// all: what it would keep is unknown until it is rebuilt.
fn prune_in(root: &Path, bin_rel: &str) {
    // What the record names, read under its lock; None where it cannot be
    // read or there is none to go by.
    let named = || -> Option<Vec<String>> {
        let _held = state::lock_in(root).ok()?;
        match state::lost_in(root) {
            true => None,
            false => state::read_in(root).ok().map(|r| r.named()),
        }
    };
    let Some(keep) = named() else {
        crate::log::warn("cli", &format!("{}: no record to go by; not sweeping", root.display()));
        return;
    };
    let versions = root.join("versions");
    if !link_free_below(root, &versions) {
        crate::log::warn("cli", &format!("{} is a link or junction; not sweeping through it", versions.display()));
        return;
    }
    let Ok(entries) = fs::read_dir(&versions) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if keep.contains(&name) {
            continue;
        }
        #[cfg(test)]
        BEFORE_SWEEP.with(|hook| hook.borrow_mut().as_mut().map(|f| f(&name)));
        // Held until the directory is gone: nothing starts from it meanwhile.
        let Some(sweeping) = in_use::try_sweep(root, &name) else {
            crate::log::info("cli", &format!("keeping {name}: a process of Tonarius's runs from it"));
            continue;
        };
        if named().is_none_or(|now| now.contains(&name)) {
            continue;
        }
        let path = entry.path();
        sweep(root, bin_rel, &path);
        if fs::symlink_metadata(&path).is_err() {
            sweeping.done();
        }
    }
    // A hold's file whose directory went another way (a crash mid-sweep).
    for entry in fs::read_dir(root.join("in-use")).into_iter().flatten().flatten() {
        let name = entry.file_name();
        if crate::secret::is_set_aside(&name) {
            continue;
        }
        let name = name.to_string_lossy().into_owned();
        if plain_name(&name) && fs::symlink_metadata(versions.join(&name)).is_err() {
            if let Some(sweeping) = in_use::try_sweep(root, &name) {
                sweeping.done();
            }
        }
    }
}

/// Removes one version directory, its exe first.
fn sweep(root: &Path, bin_rel: &str, path: &Path) {
    // A link anywhere on the way to the exe (the version directory, its
    // `bin/`) is none of Tonarius's making: the directory goes by `remove_tree`,
    // which takes a link as itself, and nothing is deleted through one.
    if !link_free_below(root, &path.join(bin_rel)) {
        if let Err(e) = remove_tree(path) {
            crate::log::info("cli", &format!("keeping {}: {e}", path.display()));
        }
        return;
    }
    // The exe first: Windows refuses it while something runs it, and the
    // directory then stays whole. Removed from the top, it would lose the
    // files beside the exe (Codex's codex-path/, codex-resources/) under a
    // process started outside Tonarius's count before failing on the exe itself.
    match fs::remove_file(path.join(bin_rel)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            crate::log::info("cli", &format!("keeping {}: {e}", path.display()));
            return;
        }
        _ => {}
    }
    if let Err(e) = remove_tree(path) {
        crate::log::info("cli", &format!("keeping {}: {e}", path.display()));
    }
}

/// For a test that goes through the commands and the pass: a tree, a release
/// source and a probe in the place of `provider`'s, for its thread and the
/// passes started from it.
#[cfg(test)]
mod stand_in {
    use super::{Duration, Mutex, PathBuf, Source};
    use std::sync::{Arc, Condvar};

    #[derive(Clone)]
    pub(super) struct StandIn {
        pub root: PathBuf,
        pub source: &'static Source,
        pub steps: Arc<Steps>,
    }

    thread_local! {
        static HERE: std::cell::RefCell<Option<StandIn>> = const { std::cell::RefCell::new(None) };
    }

    pub(super) fn get() -> Option<StandIn> {
        HERE.with_borrow(Clone::clone)
    }

    pub(super) fn set(stand_in: Option<StandIn>) {
        HERE.set(stand_in);
    }

    /// What its source and its probe were asked, in order.
    #[derive(Default)]
    pub(super) struct Steps {
        now: Mutex<Now>,
        moved: Condvar,
    }

    #[derive(Default)]
    struct Now {
        taken: Vec<String>,
        held: Option<&'static str>,
        latest: String,
    }

    const LONGEST: Duration = Duration::from_secs(20);

    impl Steps {
        /// `step` is taken, and goes on once it is not held.
        pub fn at(&self, step: &'static str, version: &str) {
            let mut now = self.now.lock().unwrap();
            now.taken.push(format!("{step} {version}").trim_end().to_owned());
            self.moved.notify_all();
            drop(self.moved.wait_timeout_while(now, LONGEST, |now| now.held == Some(step)).unwrap());
        }

        pub fn hold(&self, step: Option<&'static str>) {
            self.now.lock().unwrap().held = step;
            self.moved.notify_all();
        }

        pub fn names(&self, latest: &str) {
            self.now.lock().unwrap().latest = latest.into();
        }

        pub fn latest(&self) -> String {
            self.now.lock().unwrap().latest.clone()
        }

        /// Waits until `steps` of them were taken.
        pub fn wait_for(&self, steps: usize) {
            let now = self.now.lock().unwrap();
            let (now, late) = self.moved.wait_timeout_while(now, LONGEST, |now| now.taken.len() < steps).unwrap();
            assert!(!late.timed_out(), "{:?}", now.taken);
        }

        pub fn taken(&self) -> Vec<String> {
            self.now.lock().unwrap().taken.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Codex's exe, as its `Source` names it: the canary's rollback finds the
    /// tree by it.
    #[cfg(windows)]
    const BIN: &str = "bin/codex.exe";
    #[cfg(not(windows))]
    const BIN: &str = "bin/codex";
    /// A package as Codex ships one: the exe and a helper beside it.
    const FILES: [(&str, &[u8]); 2] = [(BIN, b"the codex exe"), ("codex-resources/codex-command-runner.exe", b"the sandbox helper")];

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tonarius-cli-{tag}-{}", std::process::id()));
        let _ = remove_tree(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_files(dir: &Path, files: &[(&str, &[u8])]) {
        for (rel, bytes) in files {
            let path = dir.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
    }

    /// A fetch that writes the whole package and vouches for it by size.
    fn whole(dir: &Path) -> Result<Package, String> {
        write_files(dir, &FILES);
        let files = FILES.iter().map(|(rel, b)| PackageFile { rel: rel.to_string(), size: b.len() as u64, sha256: None }).collect();
        Ok(Package { files, verified: "test".into() })
    }

    /// A probe every version passes.
    fn passes(_: &Path) -> Result<(), probe::Failed> {
        Ok(())
    }

    /// The same, as `pass_in` takes it.
    fn passes_any(_: &Path, _: &str) -> Result<(), probe::Failed> {
        Ok(())
    }

    /// What the release pointer names, with no floor of its own.
    fn pointer(version: &str) -> Target<'_> {
        Target { permit: Box::leak(Box::new(Permit::of_person(version))), floor: "0", probe: &passes }
    }

    /// `whole`, vouched for by sha256 as well, as Claude Code's manifest does.
    fn hashed(dir: &Path) -> Result<Package, String> {
        write_files(dir, &FILES);
        let files = FILES
            .iter()
            .map(|(rel, b)| PackageFile { rel: rel.to_string(), size: b.len() as u64, sha256: Some(format!("{:x}", Sha256::digest(b))) })
            .collect();
        Ok(Package { files, verified: "test".into() })
    }

    /// A pass that is let take what it finds.
    fn passed(
        root: &Path,
        bin_rel: &str,
        floor: &str,
        latest: Result<&str, &str>,
        probe: Probes,
        fetch: Fetches,
    ) -> Result<Option<String>, String> {
        pass_in(root, bin_rel, floor, latest, &|version| Ok(Permit::of_person(version)), probe, fetch)
    }

    /// A pass with the pointer at `latest`, fetching `hashed`.
    fn pass_at(root: &Path, floor: &str, latest: &str) -> Result<Option<String>, String> {
        passed(root, BIN, floor, Ok(latest), &passes_any, &mut |_: &Permit, dir: &Path| hashed(dir))
    }

    fn entries(dir: &Path) -> usize {
        fs::read_dir(dir).map(|d| d.count()).unwrap_or(0)
    }

    fn prune(root: &Path) {
        prune_in(root, BIN);
    }

    fn current_version_in(root: &Path) -> Option<String> {
        current_in(root, BIN).map(|c| c.version)
    }

    /// The versions the record turns away, with why.
    fn bad_of(root: &Path) -> std::collections::BTreeMap<String, String> {
        state::read_in(root).unwrap().bad_whys()
    }

    /// The folder the record keeps to go back to.
    fn previous_of(root: &Path) -> Option<String> {
        state::read_in(root).unwrap().previous.map(|p| p.dir)
    }

    /// Turns `version` away, as the core's rollback from it would.
    fn mark(root: &Path, version: &str, why: &str) {
        state::change(root, |s| s.bad.insert(version.into(), state::Mark::new(why, state::By::Rollback))).unwrap();
    }

    /// The current version's canary tripped, as `fail_in` leaves it before
    /// the rollback.
    fn trip(root: &Path) {
        state::change(root, |s| {
            let c = s.canary.as_mut().unwrap();
            (c.failures, c.watched, c.warned) = (vec!["a".into(), "b".into()], 2, true);
        })
        .unwrap();
    }

    /// Runs `f` with the step `at` failing on this thread, as the process
    /// dying just before it.
    fn cut_at<T>(at: &'static str, f: impl FnOnce() -> T) -> T {
        FAIL_AT.with(|s| s.set(Some(at)));
        let out = f();
        FAIL_AT.with(|s| s.set(None));
        out
    }

    /// Every file below `dir` with its bytes, in order.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            for entry in fs::read_dir(&d).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.push((path.clone(), fs::read(&path).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    /// The flip alone, as it leaves the record.
    fn flip_in(root: &Path, dir: &str, version: &str) -> Result<(), String> {
        state::change(root, |s| flip(s, dir, version))?
    }

    fn link_dir(link: &Path, target: &Path) {
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(link).arg(target).output().unwrap();
            assert!(made.status.success());
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
    }

    /// A Windows device name opens the device, not a file, whatever follows
    /// its first dot and in any case.
    #[test]
    fn a_device_name_is_no_plain_name() {
        for name in ["NUL", "nul", "Con.txt", "aux.tar.gz", "COM1", "com9.dll", "LPT3.exe", "COM\u{b9}", "prn .x", "CONIN$", "conout$.log"]
        {
            assert!(!plain_name(name), "{name}");
        }
        assert!(!plain_rel("codex-resources/voice/bin/NUL.dll"));
        for name in ["null", "console.exe", "COM0", "COM10", "LPT", "auxiliary.dll", "nul_", "x.nul", "codex.exe"] {
            assert!(plain_name(name), "{name}");
        }
    }

    #[test]
    fn rejects_html_and_accepts_versions() {
        assert!(sane_version("2.1.252", "x").is_ok());
        assert!(sane_version("0.154.0\n", "x").is_ok());
        assert!(sane_version("<html>", "x").is_err());
        assert!(sane_version("", "x").is_err());
    }

    /// An executable needs a completion record: the exe on disk is no sign of a
    /// finished install, and an unpack cut short after it is not activated
    /// without its helpers.
    #[test]
    fn an_unpack_cut_short_after_the_exe_is_not_activated_and_is_fetched_again() {
        let root = scratch("cut");
        // What a crash mid-unpack leaves: a staged copy with only the exe,
        // and a version directory with only the exe.
        write_files(&root.join("staging").join("1.0.0-dead"), &FILES[..1]);
        write_files(&root.join("versions").join("1.0.0"), &FILES[..1]);
        assert!(installed_in(&root, BIN, "1.0.0").is_none());

        // Cut short again: the exe written, then the unpack fails.
        let cut = update_in(&root, BIN, pointer("1.0.0"), &mut |dir: &Path| {
            write_files(dir, &FILES[..1]);
            Err("unpack: unexpected end of file".into())
        });
        assert!(cut.is_err());
        assert!(current_version_in(&root).is_none(), "nothing was activated");
        assert_eq!(entries(&root.join("staging")), 0, "the staged copies are gone");

        let fetched = Cell::new(0);
        let (dir, flipped) = update_in(&root, BIN, pointer("1.0.0"), &mut |dir: &Path| {
            fetched.set(fetched.get() + 1);
            whole(dir)
        })
        .unwrap();
        assert_eq!(fetched.get(), 1, "fetched again, not taken from the half-unpacked directory");
        assert!(flipped);
        let current = current_in(&root, BIN).unwrap();
        assert!(current.version == "1.0.0" && current.dir == dir);
        assert!(root.join("versions").join(&dir).join(FILES[1].0).is_file());
        let _ = remove_tree(&root);
    }

    #[test]
    fn a_truncated_or_altered_exe_is_rejected() {
        let root = scratch("short");
        let full: &[u8] = b"the claude exe, every byte of it";
        let package = || Package {
            files: vec![PackageFile {
                rel: "claude.exe".into(),
                size: full.len() as u64,
                sha256: Some(format!("{:x}", Sha256::digest(full))),
            }],
            verified: "test".into(),
        };
        let short = install_in(&root, "claude.exe", "2.0.0", &mut |dir: &Path| {
            fs::write(dir.join("claude.exe"), &full[..10]).unwrap();
            Ok(package())
        });
        assert!(short.unwrap_err().contains("bytes"));
        let altered = install_in(&root, "claude.exe", "2.0.0", &mut |dir: &Path| {
            fs::write(dir.join("claude.exe"), b"the claude exe, every BYTE of it").unwrap();
            Ok(package())
        });
        assert!(altered.unwrap_err().contains("checksum mismatch"));
        // A file the package does not list, beside the exe or below it: the
        // folder is promoted whole, so it would be installed unchecked.
        for stray in ["claude.dll", "sub/x.dll", "CLAUDE.EXE.dll"] {
            let refused = install_in(&root, "claude.exe", "2.0.0", &mut |dir: &Path| {
                fs::write(dir.join("claude.exe"), full).unwrap();
                write_files(dir, &[(stray, b"unchecked")]);
                Ok(package())
            });
            assert!(refused.unwrap_err().contains(&format!("{stray:?} is in the package's folder but not in the package")));
        }
        assert!(!root.join("versions").exists(), "nothing was promoted");
        assert_eq!(entries(&root.join("staging")), 0);
        let _ = remove_tree(&root);
    }

    #[test]
    fn a_whole_package_is_activated_with_its_record() {
        let root = scratch("whole");
        let (dir, flipped) = update_in(&root, BIN, pointer("1.2.0"), &mut whole).unwrap();
        assert_eq!((dir.as_str(), flipped), ("1.2.0", true));
        assert_eq!(state::read_in(&root).unwrap().current.unwrap().dir, "1.2.0");
        let record = read_record(&root.join("versions").join("1.2.0")).unwrap();
        assert_eq!(record.version, "1.2.0");
        assert_eq!(record.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), [FILES[0].0, FILES[1].0]);
        assert!(current_in(&root, BIN).is_some_and(|c| c.version == "1.2.0"));
        assert_eq!(entries(&root.join("staging")), 0);

        // The next pass finds it installed and fetches nothing.
        let (_, flipped) = update_in(&root, BIN, pointer("1.2.0"), &mut |_: &Path| panic!("fetched again")).unwrap();
        assert!(!flipped);
        // A file the record names, cut short afterwards: no longer installed.
        fs::write(root.join("versions").join("1.2.0").join(FILES[1].0), b"cut").unwrap();
        assert!(current_in(&root, BIN).is_none());
        let _ = remove_tree(&root);
    }

    #[test]
    fn promotion_leaves_a_running_version_alone() {
        let root = scratch("running");
        // 3.0.0 as a session runs it, its record gone: the pass fetches 3.0.0
        // again and must put it beside this one.
        let running = root.join("versions").join("3.0.0");
        write_files(&running, &[(BIN, b"old exe"), ("codex-path/rg.exe", b"old rg")]);
        let before = snapshot(&running);
        let staged = root.join("staging").join("3.0.0-new");
        whole(&staged).unwrap();

        let (name, held) = promote(&root, &staged, "3.0.0").unwrap();
        assert_eq!(name, "3.0.0~1");
        assert_eq!(held.version(), "3.0.0");
        assert_eq!(snapshot(&running), before, "nothing in the running version changed");
        assert!(!staged.exists());
        assert_eq!(fs::read(root.join("versions").join(&name).join(BIN)).unwrap(), FILES[0].1);
        let _ = remove_tree(&root);
    }

    /// A record lost after install (a power cut before it reached the disk)
    /// must not let the bare exe pass.
    #[test]
    fn a_version_installed_here_is_not_run_without_its_record() {
        let root = scratch("unrecorded");
        update_in(&root, BIN, pointer("1.2.0"), &mut whole).unwrap();
        fs::remove_file(root.join("versions").join("1.2.0").join(RECORD)).unwrap();
        assert!(current_in(&root, BIN).is_none());
        let _ = remove_tree(&root);
    }

    /// prune removes an old version's exe first; with `bin/` a junction out,
    /// that remove would have gone through it.
    #[test]
    fn prune_deletes_nothing_through_a_junction_below_a_version() {
        let root = scratch("prune-link");
        let outside = scratch("prune-link-outside");
        write_files(&outside, &[(BIN.rsplit('/').next().unwrap(), b"not Tonarius's")]);
        update_in(&root, BIN, pointer("2.0.0"), &mut whole).unwrap();
        let old = root.join("versions").join("1.0.0");
        fs::create_dir_all(&old).unwrap();
        link_dir(&old.join("bin"), &outside);

        prune(&root);
        assert_eq!(entries(&outside), 1, "the exe outside the tree survived");
        assert!(!old.exists(), "the old version went, its junction as itself");
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        let _ = remove_tree(&root);
        let _ = remove_tree(&outside);
    }

    fn dirs(root: &Path) -> Vec<String> {
        let mut out: Vec<String> =
            fs::read_dir(root.join("versions")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        out.sort();
        out
    }

    /// The sweep keeps the rollback target and any build in use: keeping
    /// `current` alone would leave nothing to go back to, and on Unix take a
    /// running session's directory from under it.
    #[test]
    fn the_previous_version_and_those_in_use_survive_the_sweep() {
        let root = scratch("keep");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut whole).unwrap();
        assert_eq!(dirs(&root), ["1.0.0", "2.0.0"]);
        assert_eq!(previous_of(&root).as_deref(), Some("1.0.0"));

        // A session starts on 2.0.0 and runs on through two more updates.
        let (exe, version, held) = launch_in(&root, BIN, "0").unwrap();
        assert_eq!((exe, version.as_str()), (root.join("versions").join("2.0.0").join(BIN), "2.0.0"));
        update_in(&root, BIN, pointer("3.0.0"), &mut whole).unwrap();
        update_in(&root, BIN, pointer("4.0.0"), &mut whole).unwrap();
        assert_eq!(dirs(&root), ["2.0.0", "3.0.0", "4.0.0"], "1.0.0 went; 2.0.0 runs, 3.0.0 is the previous one");
        assert!(root.join("versions").join("2.0.0").join(FILES[1].0).is_file(), "its helpers too");
        let rows = versions_in(&root, BIN, "0").versions;
        assert_eq!(
            rows.iter().map(|r| (r.version.as_str(), r.current, r.previous, r.in_use)).collect::<Vec<_>>(),
            [("4.0.0", true, false, false), ("3.0.0", false, true, false), ("2.0.0", false, false, true)]
        );

        // Once it has exited, the next pass takes it.
        drop(held);
        prune(&root);
        assert_eq!(dirs(&root), ["3.0.0", "4.0.0"]);
        assert_eq!(entries(&root.join(in_use::DIR)), 4, "the lock files stay, unlocked, one per directory promoted (cli/in_use.rs)");
        let _ = remove_tree(&root);
    }

    #[cfg(windows)]
    #[test]
    fn the_orphan_lock_scan_skips_set_aside_names() {
        let root = crate::paths::data_dir().join(format!("orphan-lock-test-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        let dir = root.join(in_use::DIR);
        let aside = dir.join("0.9.0.untrusted-1234567890abcdef");
        fs::write(&aside, b"preserved").unwrap();
        let granted = std::process::Command::new("icacls").arg(&aside).args(["/grant", "*S-1-5-11:R"]).output().unwrap();
        assert!(granted.status.success(), "{}", String::from_utf8_lossy(&granted.stderr));
        let before = crate::secret::acl::dacl_sddl(&aside).unwrap();
        assert!(!crate::secret::acl::is_private(&aside).unwrap());

        for _ in 0..2 {
            prune(&root);
        }
        assert_eq!(crate::secret::acl::dacl_sddl(&aside).unwrap(), before);
        assert_eq!(fs::read(&aside).unwrap(), b"preserved");
        assert_eq!(entries(&dir), 2);
        remove_tree(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_missing_provider_tree_inherits_the_private_data_acl_on_install() {
        let data = crate::paths::data_dir().join(format!("private-cli-install-{}", std::process::id()));
        crate::secret::private_dir(&data).unwrap();
        for name in ["claude-cli", "codex-cli"] {
            let root = data.join(name);
            assert!(!root.exists());
            update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
            for path in [&root, &root.join("in-use"), &root.join("staging"), &root.join("versions/1.0.0")] {
                assert!(crate::secret::acl::private_directory(path, false).unwrap(), "{}", path.display());
            }
        }
        remove_tree(&data).unwrap();
    }

    /// A start the sweep could not see would let it take the folder from under
    /// the process: one whose hold cannot be had is refused, never started
    /// unheld.
    #[test]
    fn a_managed_copy_that_cannot_be_held_is_not_started() {
        let root = scratch("unheld");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        // The locks' folder taken by a file: no lock can be had there.
        remove_tree(&root.join(in_use::DIR)).ok();
        fs::write(root.join(in_use::DIR), b"not a folder").unwrap();
        let refused = launch_in(&root, BIN, "0").expect_err("refused");
        assert!(refused.contains("not started: cannot hold 1.0.0"), "{refused}");
        // Held again once the lock can be had.
        fs::remove_file(root.join(in_use::DIR)).unwrap();
        let (exe, version, held) = launch_in(&root, BIN, "0").unwrap();
        assert!(exe.starts_with(root.join("versions").join("1.0.0")));
        assert_eq!((version.as_str(), held.version()), ("1.0.0", "1.0.0"), "the hold names the version of the exe it came with");
        let _ = remove_tree(&root);
    }

    /// A Tonarius release that raised the floor: the current version below it
    /// starts nothing, and the CLI on PATH does not stand in for it; the next
    /// pass takes the newest release whatever ran before.
    #[test]
    fn a_current_version_below_the_floor_starts_nothing_until_a_pass_moves_it() {
        let root = scratch("unsafe");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let refused = launch_in(&root, BIN, "1.5.0").expect_err("refused");
        assert!(refused.contains("1.0.0 is older than 1.5.0"), "{refused}");
        assert!(launch_in(&root, BIN, "1.0.0").is_ok(), "at the floor it runs");
        assert_eq!(pass_at(&root, "1.5.0", "1.6.0"), Ok(None));
        assert!(launch_in(&root, BIN, "1.5.0").is_ok_and(|(_, v, _)| v == "1.6.0"));
        let _ = remove_tree(&root);
    }

    /// Nothing but a managed copy that passed its checks is started: not the
    /// CLI on PATH while none is installed yet, and not a damaged one, each
    /// refused with what it is.
    #[test]
    fn nothing_installed_or_a_damaged_copy_starts_nothing() {
        let root = scratch("damaged");
        let refused = launch_in(&root, BIN, "0").expect_err("nothing installed: refused, not the CLI on PATH");
        assert!(refused.contains("not started") && refused.contains("not installed this CLI"), "{refused}");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        assert!(launch_in(&root, BIN, "0").is_ok());
        let damaged = |root: &Path| {
            let refused = launch_in(root, BIN, "0").expect_err("damaged: refused");
            assert!(refused.contains("not started") && refused.contains("is damaged"), "{refused}");
            refused
        };
        // The exe gone from under its record.
        let exe = root.join("versions").join("1.0.0").join(BIN);
        fs::remove_file(&exe).unwrap();
        assert!(damaged(&root).contains("missing files"));
        fs::write(&exe, FILES[0].1).unwrap();
        // The record gone, in a tree this code installed into.
        let record = root.join("versions").join("1.0.0").join(RECORD);
        let kept = fs::read(&record).unwrap();
        fs::remove_file(&record).unwrap();
        assert!(damaged(&root).contains("completion record"));
        fs::write(&record, kept).unwrap();
        // The record naming no version directory, then not reading at all.
        let name = |dir: &str| state::change(&root, |s| s.current.as_mut().unwrap().dir = dir.into()).unwrap();
        name("../elsewhere");
        assert!(damaged(&root).contains("no version directory"));
        name("1.0.0");
        assert!(launch_in(&root, BIN, "0").is_ok());
        // A record that does not parse, with nothing on disk that verifies:
        // refused as damaged, and nothing written over it.
        fs::write(root.join("versions").join("1.0.0").join(FILES[1].0), b"THE SANDBOX HELPER").unwrap();
        fs::write(root.join("state.json"), "{not json").unwrap();
        assert!(damaged(&root).contains("does not read"));
        assert_eq!(fs::read(root.join("state.json")).unwrap(), b"{not json");
        // With an install that verifies, the launch rebuilds it and starts.
        fs::write(root.join("versions").join("1.0.0").join(FILES[1].0), FILES[1].1).unwrap();
        assert!(launch_in(&root, BIN, "0").is_ok());
        let _ = remove_tree(&root);
    }

    /// Held for good, as where the access rights refuse it: the newest version
    /// that is whole starts, and the record stays as it is.
    #[test]
    fn a_record_that_cannot_be_read_stops_no_start() {
        let root = scratch("record-unread");
        for version in ["1.0.0", "2.0.0"] {
            update_in(&root, BIN, pointer(version), &mut whole).unwrap();
        }
        let file = root.join("state.json");
        let before = fs::read(&file).unwrap();
        let held = crate::records::Unreadable::hold(&file);
        let started = |floor: &str| launch_in(&root, BIN, floor).map(|(exe, version, _hold)| (exe.is_file(), version));
        assert_eq!(started("0").unwrap(), (true, "2.0.0".into()));
        // One that is not whole is passed over, and one below the floor.
        fs::write(root.join("versions").join("2.0.0").join(FILES[1].0), b"THE SANDBOX HELPER").unwrap();
        assert_eq!(started("0").unwrap(), (true, "1.0.0".into()));
        let refused = started("1.5").unwrap_err();
        assert!(refused.contains(&file.display().to_string()) && refused.contains("cannot be read"), "{refused}");
        assert!(refused.contains("moved out of that folder"), "{refused}");
        // Held for a moment only, it is waited for.
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(50));
                drop(held);
            });
            assert_eq!(started("0").unwrap().1, "2.0.0", "by the record: its files have their sizes");
        });
        assert_eq!(fs::read(&file).unwrap(), before);
        let _ = remove_tree(&root);
    }

    /// One promoted and not probed is the newest there: it is not started, by
    /// this process or the next.
    #[test]
    fn a_record_that_cannot_be_read_leaves_the_last_known_version_in_use() {
        let root = scratch("record-unread-unprobed");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        let unasked = |_: &Path| Err(probe::Failed::Unasked("no scratch home".into()));
        let target = Target { probe: &unasked, ..pointer("2.0.0") };
        update_in(&root, BIN, target, &mut whole).unwrap_err();
        assert_eq!(installed_all(&root, BIN)[0].1.version, "2.0.0");
        let _held = crate::records::Unreadable::hold(&root.join("state.json"));
        let started = || launch_in(&root, BIN, "0").unwrap().1;
        assert_eq!(started(), "1.0.0");
        // The next process has nothing but what is on disk.
        state::forget_current(&root);
        assert_eq!(started(), "1.0.0");
        // With that one not whole there is none to start.
        fs::write(root.join("versions").join("1.0.0").join(FILES[1].0), b"THE SANDBOX HELPER").unwrap();
        let refused = launch_in(&root, BIN, "0").unwrap_err();
        assert!(refused.contains("has passed its checks here"), "{refused}");
    }

    #[test]
    fn versions_order_by_their_numbers() {
        use std::cmp::Ordering::*;
        assert_eq!(version_cmp("2.1.100", "2.1.99"), Greater);
        assert_eq!(version_cmp("2.1.319", "2.1.319"), Equal);
        assert_eq!(version_cmp("2.1", "2.1.0"), Equal);
        assert_eq!(version_cmp("2.0.999", "2.1.0"), Less);
        assert_eq!(version_cmp("10.0.0", "9.9.9"), Greater);
        // Pre-releases, as semver orders them: below their release.
        assert_eq!(version_cmp("0.170.0-alpha.1", "0.170.0"), Less);
        assert_eq!(version_cmp("0.170.0-alpha.1", "0.169.0"), Greater);
        assert_eq!(version_cmp("1.0.0-alpha.2", "1.0.0-alpha.10"), Less);
        assert_eq!(version_cmp("1.0.0-alpha", "1.0.0-alpha.1"), Less);
        assert_eq!(version_cmp("1.0.0-alpha.1", "1.0.0-beta"), Less);
        assert_eq!(version_cmp("1.0.0-1", "1.0.0-alpha"), Less, "a number below a word");
        assert_eq!(version_cmp("1.0.0-rc.1", "1.0.0-rc.1"), Equal);
        assert_eq!(version_cmp("1.0.0+build.5", "1.0.0"), Equal, "build metadata does not count");
        // Numbers past any machine word, ordered as numbers.
        let huge = "1.0.0-alpha.18446744073709551616";
        assert_eq!(version_cmp(huge, "1.0.0-alpha.18446744073709551615"), Greater);
        assert_eq!(version_cmp(huge, "1.0.0-alpha.beta"), Less, "still a number, below a word");
        assert_eq!(version_cmp("99999999999999999999999.0.0", "2.0.0"), Greater);
        assert_eq!(version_cmp("1.007.0", "1.7.0"), Equal, "leading zeros do not count");
    }

    /// Floors a security fix set; a Tonarius release may raise them, never lower
    /// them (`floor`, docs/cli-compatibility.md).
    #[test]
    fn the_floors_stay_at_or_above_their_security_fixes() {
        assert!(version_cmp(floor(Provider::Claude), "2.1.325").is_ge(), "{}", floor(Provider::Claude));
        assert!(version_cmp(floor(Provider::Codex), "0.167.0").is_ge(), "{}", floor(Provider::Codex));
        for p in Provider::ALL {
            sane_version(floor(p), "floor").unwrap();
        }
    }

    /// Always the newest the pointer names, at or above the floor: fetched
    /// once, never a step down, nothing below the floor fetched however the
    /// pointer names it.
    #[test]
    fn the_pass_takes_the_newest_release_above_the_floor_and_never_steps_down() {
        let root = scratch("newest");
        assert_eq!(pass_at(&root, "1.0.0", "1.2.0"), Ok(None));
        assert_eq!(pass_at(&root, "1.0.0", "2.0.0"), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        // The pointer back at 1.2.0, installed as it is: no step down.
        let stayed = passed(&root, BIN, "1.0.0", Ok("1.2.0"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched")).unwrap();
        assert!(stayed.unwrap().contains("older than 2.0.0, which runs here"));
        // Below the floor, on a fresh tree too: nothing fetched.
        let fresh = scratch("newest-fresh");
        let stayed = passed(&fresh, BIN, "1.0.0", Ok("0.9.0"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched")).unwrap();
        assert!(stayed.unwrap().contains("older than 1.0.0, the oldest this Tonarius runs"));
        let refused = update_in(&fresh, BIN, Target { floor: "1.0.0", ..pointer("0.9.0") }, &mut |_: &Path| panic!("fetched")).unwrap_err();
        assert!(refused.contains("refusing 0.9.0: older than 1.0.0"), "{refused}");
        // No pointer: an error, and `current` stays.
        assert_eq!(
            passed(&root, BIN, "1.0.0", Err("offline"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched")),
            Err("offline".into())
        );
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        let _ = remove_tree(&root);
        let _ = remove_tree(&fresh);
    }

    /// A version left installed from before the floor rose says so.
    #[test]
    fn a_version_below_the_floor_is_flagged() {
        let root = scratch("flagged");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        let rows = versions_in(&root, BIN, "1.5.0").versions;
        assert_eq!(
            rows.iter().map(|r| (r.version.as_str(), r.previous, r.below_floor)).collect::<Vec<_>>(),
            [("2.0.0", false, false), ("1.0.0", true, true)]
        );
        let _ = remove_tree(&root);
    }

    /// A version that fails the offline probe never becomes current, the
    /// sweep takes it, and it is not fetched again until a newer one is out.
    #[test]
    fn a_version_that_fails_the_probe_is_not_made_current_nor_tried_again() {
        let root = scratch("probe");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let probed = std::cell::RefCell::new(Vec::new());
        let refuse = |exe: &Path, _: &str| {
            probed.borrow_mut().push(exe.to_path_buf());
            Err(probe::Failed::Wrong("`exec` no longer lists --json".to_string()))
        };
        let e = passed(&root, BIN, "0", Ok("2.0.0"), &refuse, &mut |_: &Permit, dir: &Path| hashed(dir)).unwrap_err();
        assert!(e.contains("2.0.0 failed the offline probe: `exec` no longer lists --json"), "{e}");
        assert_eq!(*probed.borrow(), [root.join("versions").join("2.0.0").join(BIN)], "the exe where it would run from");
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
        assert_eq!(dirs(&root), ["1.0.0"], "the refused version went");
        assert!(bad_of(&root)["2.0.0"].contains("failed the offline probe"));

        let stayed = passed(&root, BIN, "0", Ok("2.0.0"), &refuse, &mut |_: &Permit, _: &Path| panic!("fetched again")).unwrap();
        assert!(stayed.unwrap().contains("2.0.0, the newest release, was turned away (failed the offline probe"));
        assert_eq!(probed.borrow().len(), 1, "nor probed again");
        assert_eq!(pass_at(&root, "0", "2.1.0"), Ok(None), "a newer one is taken");
        assert!(bad_of(&root).is_empty(), "and what it passed is forgotten");
        let _ = remove_tree(&root);
    }

    /// The canary's whole way: two early failures among a new version's
    /// first sessions roll it back to the version before, on their own; the
    /// failed one is not taken again until a newer one is out; a version gone
    /// back to whose sessions fail too stays, with nothing to go back to.
    #[test]
    fn early_failures_of_a_new_version_roll_it_back_on_their_own() {
        assert_eq!(BIN, source(Provider::Codex).bin_rel);
        let root = scratch("rollback");
        assert_eq!(pass_at(&root, "0", "1.0.0"), Ok(None));
        assert_eq!(pass_at(&root, "0", "2.0.0"), Ok(None));
        // The rollback runs on a thread of its own: done once its notice is out.
        let told_with = |title: &str| {
            let deadline = std::time::Instant::now() + Duration::from_secs(20);
            loop {
                let told = crate::emit::sent_for_test("ui://notify");
                if let Some(n) = told.into_iter().find(|n| n["title"] == title) {
                    return n;
                }
                assert!(std::time::Instant::now() < deadline, "no notice {title:?}");
                std::thread::sleep(Duration::from_millis(100));
            }
        };
        let fail = |version: &str, ids: [&str; 2]| {
            for id in ids {
                canary::session_started(Provider::Codex, &root, version, id);
                session_ended(id, true, || LastWords::of_screen(String::new()));
            }
        };
        fail("2.0.0", ["rollback-a", "rollback-b"]);
        told_with("Codex rolled back to 1.0.0");
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"), "rolled back");
        assert!(bad_of(&root)["2.0.0"].starts_with("rolled back: 2 of the 2 sessions started on Codex 2.0.0"));
        assert_eq!(previous_of(&root), None, "nothing but the failed one to go back to");
        assert_eq!(dirs(&root), ["1.0.0"], "and that one is swept, nothing running from it");
        // What the window is told of it: the mark alone.
        let told = versions_in(&root, BIN, "0");
        assert_eq!(told.versions.iter().map(|v| (v.version.as_str(), v.current, v.previous)).collect::<Vec<_>>(), [("1.0.0", true, false)]);
        assert!(told.bad["2.0.0"].starts_with("rolled back: ") && told.way_back.is_none());
        assert!(launch_in(&root, BIN, "0").is_ok_and(|(_, v, _)| v == "1.0.0"));

        // The pointer still at 2.0.0: not taken again.
        let stayed = passed(&root, BIN, "0", Ok("2.0.0"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched")).unwrap();
        assert!(stayed.unwrap().contains("was turned away (rolled back"));

        // 1.0.0's first sessions fail too: nothing to go back to, so it stays.
        fail("1.0.0", ["rollback-c", "rollback-d"]);
        let told = told_with("Codex 1.0.0 may be broken");
        assert!(told["body"].as_str().unwrap().contains("Tonarius could not roll back: no version before it is kept"), "{told}");
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
        assert!(!bad_of(&root).contains_key("1.0.0"));

        // A newer release: taken, and the old turning away forgotten.
        assert_eq!(pass_at(&root, "0", "3.0.0"), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("3.0.0"));
        assert!(bad_of(&root).is_empty());
        let _ = remove_tree(&root);
    }

    /// The rollback goes only from the version still current, only to a
    /// whole install of another version at or above the floor that was not
    /// turned away, and only once its files match their sha256 again.
    #[test]
    fn a_rollback_goes_only_to_a_kept_version_it_can_vouch_for() {
        let root = scratch("rollback-guard");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut whole).unwrap();
        let back = |floor: &str, from: &str| roll_back_in(&root, BIN, floor, from, "test").map_err(|e| e.to_string());
        assert!(back("0", "1.5.0").unwrap_err().contains("it is 2.0.0 now); look again"));
        assert!(back("1.5.0", "2.0.0").unwrap_err().contains("1.0.0, the one before, is older than 1.5.0"));
        // A helper of 1.0.0 altered at its size: sizes pass, the hash does not.
        let helper = root.join("versions").join("1.0.0").join(FILES[1].0);
        fs::write(&helper, b"THE SANDBOX HELPER").unwrap();
        assert!(previous_of(&root).is_some(), "intact by size");
        assert!(back("0", "2.0.0").unwrap_err().contains("no longer matches its sha256"));
        fs::write(&helper, FILES[1].1).unwrap();
        // A file its record does not name, added beside the helper: it would
        // run unchecked.
        let stray = root.join("versions").join("1.0.0").join("codex-resources").join("added.dll");
        fs::write(&stray, b"unchecked").unwrap();
        let why = back("0", "2.0.0").unwrap_err();
        assert!(why.contains("\"codex-resources/added.dll\" is in its folder but not in its record"), "{why}");
        fs::remove_file(&stray).unwrap();
        mark(&root, "1.0.0", "by hand");
        assert!(back("0", "2.0.0").unwrap_err().contains("was turned away too"));
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"), "each refused, nothing moved");
        assert!(!bad_of(&root).contains_key("2.0.0"));

        // A record with no sha256 of its files: nothing to vouch for it by.
        let unhashed = scratch("rollback-unhashed");
        update_in(&unhashed, BIN, pointer("1.0.0"), &mut whole).unwrap();
        update_in(&unhashed, BIN, pointer("2.0.0"), &mut whole).unwrap();
        let path = unhashed.join("versions").join("1.0.0").join(RECORD);
        let mut record: Record = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        record.files.iter_mut().for_each(|f| f.sha256 = None);
        fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
        assert!(roll_back_in(&unhashed, BIN, "0", "2.0.0", "test").unwrap_err().to_string().contains("keeps no sha256"));
        let _ = remove_tree(&root);
        let _ = remove_tree(&unhashed);
    }

    /// Back to goes to the version the record keeps, turns the one left
    /// away as by a person, and a pass with the pointer still on it does not
    /// take it again; only a different release moves on.
    #[test]
    fn a_rollback_by_hand_turns_the_version_away_until_the_pointer_moves() {
        let root = scratch("rollback-hand");
        let by_hand = |root: &Path, from: &str| roll_back_by_hand_in(root, BIN, "0", from);
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut whole).unwrap();
        let shown = versions_in(&root, BIN, "0");
        let open = shown.way_back.unwrap();
        assert_eq!((open.version.as_str(), open.refusal), ("1.0.0", None));
        assert!(
            shown.versions.iter().any(|r| r.current && r.version == "2.0.0")
                && shown.versions.iter().any(|r| r.previous && r.dir == open.dir)
        );

        assert_eq!(by_hand(&root, "2.0.0"), Ok(RolledBack { from: "2.0.0".into(), to: "1.0.0".into() }));
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
        let record = state::read_in(&root).unwrap();
        let marked = &record.bad["2.0.0"];
        assert_eq!((marked.why.as_str(), &marked.by, marked.person), ("rolled back by hand", &state::By::Rollback, true));
        assert_eq!(record.previous, None);
        assert!(versions_in(&root, BIN, "0").way_back.is_none(), "nothing kept to go back to now");
        assert!(by_hand(&root, "1.0.0").unwrap_err().contains("no version before it is kept"));
        assert!(by_hand(&root, "2.0.0").unwrap_err().contains("look again"), "a second click on the old screen");

        let written: serde_json::Value = serde_json::from_slice(&fs::read(root.join("state.json")).unwrap()).unwrap();
        assert_eq!(written["bad"]["2.0.0"], serde_json::json!({"why": "rolled back by hand", "by": "rollback", "person": true}));

        // The pointer still on 2.0.0: not fetched, not taken again.
        let stayed = passed(&root, BIN, "0", Ok("2.0.0"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched")).unwrap();
        assert!(stayed.unwrap().contains("was turned away (rolled back by hand"));
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
        // A different release is taken, and the mark forgotten.
        assert_eq!(pass_at(&root, "0", "3.0.0"), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("3.0.0"));
        assert!(bad_of(&root).is_empty());
        let _ = remove_tree(&root);
    }

    /// Each refusal leaves the tree as it was, with no mark, and Settings'
    /// way back already says what it can see of it.
    #[test]
    fn a_rollback_by_hand_is_refused_where_the_automatic_one_would_be() {
        let root = scratch("rollback-hand-refused");
        let from = |floor: &str, from: &str| roll_back_by_hand_in(&root, BIN, floor, from).unwrap_err();
        assert!(from("0", "1.0.0").contains("nothing is current"), "nothing installed");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        assert!(from("0", "1.0.0").contains("no version before it is kept"));
        assert!(versions_in(&root, BIN, "0").way_back.is_none());
        update_in(&root, BIN, pointer("2.0.0"), &mut whole).unwrap();
        let by_hand = |floor: &str| from(floor, "2.0.0");
        let refusal = |floor: &str| versions_in(&root, BIN, floor).way_back.unwrap().refusal;

        // A click on what a pass has moved on from: not what the person saw.
        assert!(from("0", "1.0.0").contains("the current version changed (it is 2.0.0 now); look again"));
        assert!(from("0", "9.9.9").contains("look again"));

        assert!(by_hand("1.5.0").contains("1.0.0, the one before, is older than 1.5.0"));
        assert!(refusal("1.5.0").unwrap().contains("older than 1.5.0"));

        let helper = root.join("versions").join("1.0.0").join(FILES[1].0);
        fs::write(&helper, b"THE SANDBOX HELPER").unwrap();
        assert!(by_hand("0").contains("no longer matches its sha256"), "sizes pass, the hash does not");
        assert_eq!(refusal("0"), None, "only the hashing sees it");
        fs::write(&helper, FILES[1].1).unwrap();

        let path = root.join("versions").join("1.0.0").join(RECORD);
        let mut kept: Record = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let hashes: Vec<_> = kept.files.iter().map(|f| f.sha256.clone()).collect();
        kept.files.iter_mut().for_each(|f| f.sha256 = None);
        fs::write(&path, serde_json::to_vec(&kept).unwrap()).unwrap();
        assert!(by_hand("0").contains("keeps no sha256"));
        assert!(refusal("0").unwrap().contains("keeps no sha256"));
        kept.files.iter_mut().zip(hashes).for_each(|(f, h)| f.sha256 = h);
        fs::write(&path, serde_json::to_vec(&kept).unwrap()).unwrap();

        mark(&root, "1.0.0", "failed the offline probe");
        assert!(by_hand("0").contains("1.0.0, the one before, was turned away too"));
        assert!(refusal("0").unwrap().contains("was turned away"));

        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"), "each refused, nothing moved");
        assert_eq!(previous_of(&root).as_deref(), Some("1.0.0"));
        assert!(!bad_of(&root).contains_key("2.0.0"));
        let _ = remove_tree(&root);
    }

    /// The version rolled away from while a session held it is swept by a
    /// later pass once the hold is let go, though the pointer still names it
    /// and so the pass installs nothing.
    #[test]
    fn a_version_held_when_rolled_away_from_is_swept_by_a_later_pass() {
        let root = scratch("rollback-held");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut whole).unwrap();
        let session = in_use::hold(&root, "2.0.0").unwrap();
        roll_back_by_hand_in(&root, BIN, "0", "2.0.0").unwrap();
        assert_eq!(dirs(&root), ["1.0.0", "2.0.0"], "held: spared");
        let stay = |root: &Path| passed(root, BIN, "0", Ok("2.0.0"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched"));
        assert!(stay(&root).unwrap().is_some());
        assert_eq!(dirs(&root), ["1.0.0", "2.0.0"], "still held");
        drop(session);
        assert!(stay(&root).unwrap().is_some());
        assert_eq!(dirs(&root), ["1.0.0"], "swept with the pointer unchanged");
        // A pass that could not read the pointer sweeps too.
        update_in(&root, BIN, pointer("3.0.0"), &mut whole).unwrap();
        let session = in_use::hold(&root, "3.0.0").unwrap();
        roll_back_by_hand_in(&root, BIN, "0", "3.0.0").unwrap();
        assert_eq!(dirs(&root), ["1.0.0", "3.0.0"]);
        drop(session);
        let _ = passed(&root, BIN, "0", Err("offline"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched"));
        assert_eq!(dirs(&root), ["1.0.0"]);
        let _ = remove_tree(&root);
    }

    /// The person's rollback got there before the canary's: the canary's
    /// finds the version no longer current, notes nothing and tells nobody
    /// that it failed or will be retried.
    #[test]
    fn a_rollback_by_hand_ahead_of_the_canarys_leaves_nothing_to_announce() {
        let root = scratch("rollback-hand-canary");
        update_in(&root, BIN, pointer("7.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("8.0.0"), &mut hashed).unwrap();
        trip(&root);
        roll_back_by_hand_in(&root, BIN, "0", "8.0.0").unwrap();
        let late = roll_back_in(&root, BIN, "0", "8.0.0", "rolled back: late");
        assert!(matches!(late, Err(NoRollback::Moved(_))), "{late:?}");
        canary::settle_rollback(Provider::Codex, &root, "8.0.0", "seen", late);
        let told = crate::emit::sent_for_test("ui://notify");
        assert!(!told.iter().any(|n| n["title"].as_str().is_some_and(|t| t.contains("8.0.0"))), "{told:?}");
        let record = state::read_in(&root).unwrap();
        assert_eq!(record.canary.as_ref().map(|c| (c.version.as_str(), c.outcome.clone())), Some(("7.0.0", None)));
        assert_eq!(resume_in(Provider::Codex, &root, BIN, "0").map(|(_, _, r)| r), None, "nothing due for 7.0.0's fresh canary");
        assert_eq!(current_version_in(&root).as_deref(), Some("7.0.0"));
        let _ = remove_tree(&root);
    }

    /// Codex's release vouches for its tarball, not the files in it: each
    /// file's sha256 as unpacked goes into the record, for a rollback to hold
    /// the version to again.
    #[test]
    fn every_file_is_recorded_with_its_sha256() {
        let root = scratch("hashes");
        update_in(&root, BIN, pointer("1.0.0"), &mut whole).unwrap();
        let record = read_record(&root.join("versions").join("1.0.0")).unwrap();
        for (f, (_, bytes)) in record.files.iter().zip(FILES) {
            assert_eq!(f.sha256.as_deref(), Some(format!("{:x}", Sha256::digest(bytes)).as_str()), "{}", f.path);
        }
        let _ = remove_tree(&root);
    }

    /// A new version gets a canary of its own; Settings shows it while that
    /// version is current, and a rollback watches the one gone back to.
    #[test]
    fn each_flip_to_another_version_starts_its_canary() {
        let root = scratch("canary");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        canary::session_started(Provider::Codex, &root, "2.0.0", "canary-flip-a");
        session_ended("canary-flip-a", true, || LastWords::of_screen(String::new()));
        let shown = versions_in(&root, BIN, "0").canary.unwrap();
        assert_eq!((shown.version.as_str(), shown.failures.len()), ("2.0.0", 1));
        // The same version again (nothing flipped): the count stands.
        update_in(&root, BIN, pointer("2.0.0"), &mut |_: &Path| panic!("fetched")).unwrap();
        assert_eq!(versions_in(&root, BIN, "0").canary.unwrap().failures.len(), 1);
        // Rolled back: the old version is watched afresh.
        roll_back_in(&root, BIN, "0", "2.0.0", "test").unwrap();
        let shown = versions_in(&root, BIN, "0").canary.unwrap();
        assert_eq!((shown.version.as_str(), shown.watched, shown.warned), ("1.0.0", 0, false));
        let _ = remove_tree(&root);
    }

    /// F11: the pass holds off in an elevated window rather than probe, and
    /// says why.
    #[test]
    fn an_elevated_window_holds_the_update_pass() {
        // As the OS has it (the Linux check runs as root), then refused here.
        assert_eq!(held_for_elevation().is_some(), crate::elevation::refusal().is_some());
        crate::elevation::refuse_here(Some("runs as administrator"));
        let (held, why) = (held_for_elevation(), crate::elevation::refusal().unwrap());
        crate::elevation::refuse_here(None);
        assert!(held.is_some_and(|w| w.contains("as administrator") && w.contains(why)));
    }

    /// A flip that dies before the record's write leaves the record as it
    /// was; one that dies between the write and the sweep leaves it as it was
    /// to be, the old folders still on disk. Either way what runs is whole,
    /// its way back is on disk, and the next pass ends where an uncut one
    /// would have.
    #[test]
    fn a_flip_cut_short_leaves_one_of_its_two_states_and_the_next_pass_converges() {
        for at in ["state", "sweep"] {
            let root = scratch(&format!("flip-cut-{at}"));
            update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
            update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
            let before = state::read_in(&root).unwrap();
            let cut = cut_at(at, || update_in(&root, BIN, pointer("3.0.0"), &mut hashed));
            assert!(cut.unwrap_err().contains(&format!("stopped before {at}")), "{at}");
            let after = state::read_in(&root).unwrap();
            let names = |s: &state::State| (s.current.clone().unwrap().dir, s.previous.clone().map(|p| p.dir));
            match at {
                "state" => assert_eq!(after, before, "nothing written"),
                _ => assert_eq!(names(&after), ("3.0.0".into(), Some("2.0.0".into())), "written whole"),
            }
            assert!(after.named().iter().all(|d| root.join("versions").join(d).join(BIN).is_file()), "{at}: all it names is there");
            assert!(launch_in(&root, BIN, "0").is_ok(), "{at}");
            update_in(&root, BIN, pointer("3.0.0"), &mut hashed).unwrap();
            assert_eq!(names(&state::read_in(&root).unwrap()), ("3.0.0".into(), Some("2.0.0".into())), "{at}");
            assert_eq!(dirs(&root), ["2.0.0", "3.0.0"], "{at}: swept");
            let _ = remove_tree(&root);
        }
    }

    /// A rollback that dies before its write leaves the trip recorded and
    /// nothing else, which the next core takes up (`resume_in`); one that
    /// dies between the write and the sweep leaves it done. Either way the
    /// failed version ends turned away and the one before current.
    #[test]
    fn a_rollback_cut_short_is_finished_or_done_and_the_next_core_converges() {
        for at in ["state", "sweep"] {
            let root = scratch(&format!("rollback-cut-{at}"));
            update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
            update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
            trip(&root);
            let cut = cut_at(at, || roll_back_in(&root, BIN, "0", "2.0.0", "rolled back: test").map_err(|e| e.to_string()));
            assert!(cut.unwrap_err().contains(&format!("stopped before {at}")), "{at}");
            let resumed = resume_in(Provider::Codex, &root, BIN, "0");
            match at {
                "state" => assert_eq!(resumed.map(|(v, _, r)| (v, r)), Some(("2.0.0".into(), Ok("1.0.0".into())))),
                _ => assert!(resumed.is_none(), "done already"),
            }
            assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"), "{at}");
            assert!(bad_of(&root).contains_key("2.0.0") && previous_of(&root).is_none(), "{at}");
            assert!(resume_in(Provider::Codex, &root, BIN, "0").is_none(), "{at}: finished");
            prune(&root);
            assert_eq!(dirs(&root), ["1.0.0"], "{at}");
            let _ = remove_tree(&root);
        }
    }

    /// A flip away from a version whose canary tripped (its rollback still
    /// to come) keeps the one before it to go back to: the failed version is
    /// never made the way back.
    #[test]
    fn a_flip_away_from_a_tripped_version_keeps_the_one_before_it() {
        let root = scratch("flip-from-tripped");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        trip(&root);
        update_in(&root, BIN, pointer("3.0.0"), &mut hashed).unwrap();
        assert_eq!(previous_of(&root).as_deref(), Some("1.0.0"));
        assert!(resume_in(Provider::Codex, &root, BIN, "0").is_none(), "nothing left to roll back from");
        assert_eq!(dirs(&root), ["1.0.0", "3.0.0"], "2.0.0 swept");
        let _ = remove_tree(&root);
    }

    /// The window's pass flipping to 3.0.0 and the core rolling back from a
    /// tripped 2.0.0 at once, on two threads, each under the record's lock:
    /// whichever goes first, the record ends with 3.0.0 current, 1.0.0 to go
    /// back to, and every folder it names on disk.
    #[test]
    fn a_pass_and_a_rollback_at_once_end_in_one_record() {
        for round in 0..8 {
            let root = scratch(&format!("race-{round}"));
            update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
            update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
            trip(&root);
            let (a, b) = (root.clone(), root.clone());
            let pass = std::thread::spawn(move || pass_at(&a, "0", "3.0.0"));
            let back = std::thread::spawn(move || roll_back_in(&b, BIN, "0", "2.0.0", "rolled back: race"));
            let (passed, _rolled) = (pass.join().unwrap(), back.join().unwrap());

            assert_eq!(passed, Ok(None), "round {round}");
            let record = state::read_in(&root).unwrap();
            assert_eq!(record.current.as_ref().map(|c| c.dir.as_str()), Some("3.0.0"), "round {round}");
            assert_eq!(record.previous.as_ref().map(|p| p.dir.as_str()), Some("1.0.0"), "round {round}");
            assert!(record.named().iter().all(|d| root.join("versions").join(d).join(BIN).is_file()), "round {round}");
            assert!(resume_in(Provider::Codex, &root, BIN, "0").is_none(), "round {round}");
            let _ = remove_tree(&root);
        }
    }

    /// The probe not run to its end (out of time, its scratch home not to
    /// be had) says nothing of the version: nothing turned away, and the
    /// next pass takes up the same install without fetching it again.
    #[test]
    fn a_probe_that_could_not_ask_turns_nothing_away() {
        let root = scratch("probe-unasked");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let late = |_: &Path, _: &str| -> Result<(), probe::Failed> {
            Err(probe::Failed::Unasked("codex --version did not finish within 30s".into()))
        };
        let e = passed(&root, BIN, "0", Ok("2.0.0"), &late, &mut |_: &Permit, dir: &Path| hashed(dir)).unwrap_err();
        assert!(e.contains("2.0.0 could not be probed") && e.contains("the next pass tries again"), "{e}");
        assert!(bad_of(&root).is_empty());
        assert_eq!(passed(&root, BIN, "0", Ok("2.0.0"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched again")), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        let _ = remove_tree(&root);
    }

    /// An install a pass left between its promotion and its flip is held to
    /// its record's sha256 before it is made current, and fetched afresh
    /// beside it where a file no longer matches.
    #[test]
    fn a_promoted_install_is_held_to_its_hashes_before_it_is_made_current() {
        let root = scratch("promoted");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        drop(install_in(&root, BIN, "2.0.0", &mut hashed).unwrap());
        let (dir, _) = update_in(&root, BIN, pointer("2.0.0"), &mut |_: &Path| panic!("fetched again")).unwrap();
        assert_eq!(dir, "2.0.0", "whole: taken as it is");

        let altered = scratch("promoted-altered");
        update_in(&altered, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        drop(install_in(&altered, BIN, "2.0.0", &mut hashed).unwrap());
        fs::write(altered.join("versions").join("2.0.0").join(FILES[1].0), b"THE SANDBOX HELPER").unwrap();
        let fetched = Cell::new(0);
        let (dir, _) = update_in(&altered, BIN, pointer("2.0.0"), &mut |d: &Path| {
            fetched.set(fetched.get() + 1);
            hashed(d)
        })
        .unwrap();
        assert_eq!((dir.as_str(), fetched.get()), ("2.0.0~1", 1), "altered at its size: fetched afresh beside it");

        // A file its record does not name: the same.
        let added = scratch("promoted-added");
        update_in(&added, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        drop(install_in(&added, BIN, "2.0.0", &mut hashed).unwrap());
        fs::write(added.join("versions").join("2.0.0").join("added.dll"), b"unchecked").unwrap();
        let (dir, _) = update_in(&added, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        assert_eq!(dir, "2.0.0~1", "a stray file: fetched afresh beside it");
        let _ = remove_tree(&root);
        let _ = remove_tree(&altered);
        let _ = remove_tree(&added);
    }

    /// The core's rollback, and its sweep, while the window's pass probes a
    /// new version: the version being probed is held, so the sweep leaves it
    /// and the probe finds it whole.
    #[test]
    fn a_sweep_meanwhile_leaves_the_version_being_probed() {
        let root = scratch("probed-swept");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        let probe = |exe: &Path, _: &str| -> Result<(), probe::Failed> {
            roll_back_in(&root, BIN, "0", "2.0.0", "rolled back: in the core").unwrap();
            match exe.is_file() {
                true => Ok(()),
                false => Err(probe::Failed::Unasked("gone from under the probe".into())),
            }
        };
        assert_eq!(passed(&root, BIN, "0", Ok("3.0.0"), &probe, &mut |_: &Permit, dir: &Path| hashed(dir)), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("3.0.0"));
        assert_eq!(previous_of(&root).as_deref(), Some("1.0.0"), "back to what the rollback left current");
        assert_eq!(bad_of(&root).keys().collect::<Vec<_>>(), ["2.0.0"], "until the next pointer read names another");
        assert!(versions_in(&root, BIN, "0").bad.is_empty(), "older than what runs, it is not skipped");
        let _ = remove_tree(&root);
    }

    /// The core turns away the very version the pass is about to make
    /// current, after the pass chose it: the flip, a change of the record
    /// under its lock, sees it and refuses.
    #[test]
    fn a_version_turned_away_meanwhile_is_not_made_current() {
        let root = scratch("meanwhile");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let probe = |_: &Path, version: &str| -> Result<(), probe::Failed> {
            mark(&root, version, "rolled back in the core");
            Ok(())
        };
        let e = passed(&root, BIN, "0", Ok("2.0.0"), &probe, &mut |_: &Permit, dir: &Path| hashed(dir)).unwrap_err();
        assert!(e.contains("2.0.0 was turned away meanwhile (rolled back in the core)"), "{e}");
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
        assert_eq!(dirs(&root), ["1.0.0"], "and swept");
        let _ = remove_tree(&root);
    }

    /// What a newer Tonarius wrote on a folder's slot stays when that folder is
    /// made current again, and is not another's.
    #[test]
    fn a_flip_keeps_the_slot_the_record_has_of_the_folder() {
        let root = scratch("flip-slot");
        let slot = |version: &str, wren: i32| -> state::Slot {
            serde_json::from_value(serde_json::json!({ "dir": version, "version": version, "wren": wren })).unwrap()
        };
        let (one, two) = (slot("1.0.0", 1), slot("2.0.0", 2));
        state::change(&root, |s| (s.current, s.previous) = (Some(two.clone()), Some(one.clone()))).unwrap();
        let named = || state::read_in(&root).map(|s| (s.current, s.previous)).unwrap();
        flip_in(&root, "2.0.0", "2.0.0").unwrap();
        assert_eq!(named(), (Some(two.clone()), Some(one.clone())), "the current one again");
        flip_in(&root, "1.0.0", "1.0.0").unwrap();
        assert_eq!(named(), (Some(one.clone()), Some(two)), "the one to go back to");
        flip_in(&root, "3.0.0", "3.0.0").unwrap();
        let (current, previous) = named();
        assert!(current.is_some_and(|s| s.version == "3.0.0" && s.extra.is_empty()));
        assert_eq!(previous, Some(one));
        let _ = remove_tree(&root);
    }

    /// The sweep rechecks the record while holding the version: the core's
    /// sweep after a rollback has read it, the window then promotes 3.0.0, flips to it and lets go of its
    /// hold, all before the sweep reaches that folder. The sweep judges the
    /// folder by the record read once it holds it, and spares it.
    #[test]
    fn a_sweep_spares_a_folder_a_flip_named_after_it_began() {
        let root = scratch("sweep-recheck");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        drop(install_in(&root, BIN, "3.0.0", &mut hashed).unwrap());
        let flipper = root.clone();
        BEFORE_SWEEP.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move |name: &str| {
                if name == "3.0.0" {
                    flip_in(&flipper, "3.0.0", "3.0.0").unwrap();
                }
            }))
        });
        prune(&root);
        BEFORE_SWEEP.with(|hook| *hook.borrow_mut() = None);
        assert_eq!(current_version_in(&root).as_deref(), Some("3.0.0"));
        assert_eq!(dirs(&root), ["1.0.0", "3.0.0"], "the folder now current was spared");
        assert!(launch_in(&root, BIN, "0").is_ok_and(|(_, v, _)| v == "3.0.0"));
        let _ = remove_tree(&root);
    }

    /// A record lost or garbled strands no install: the newest version on
    /// disk at or above the floor whose files still match their sha256 is
    /// made current again, the next one the way back, and nothing is swept
    /// while there is no record to go by. Marks go with the record.
    #[test]
    fn a_lost_or_garbled_record_is_rebuilt_from_the_versions_on_disk() {
        for garbled in [false, true] {
            let root = scratch(&format!("rebuild-{garbled}"));
            update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
            update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
            mark(&root, "2.5.0", "rolled back");
            match garbled {
                true => fs::write(root.join("state.json"), "{not json").unwrap(),
                false => fs::remove_file(root.join("state.json")).unwrap(),
            }
            prune(&root);
            assert_eq!(dirs(&root), ["1.0.0", "2.0.0"], "nothing swept without a record");
            // A launch rebuilds it, offline as it may be.
            assert!(launch_in(&root, BIN, "0").is_ok_and(|(_, v, _)| v == "2.0.0"), "{garbled}");
            assert_eq!(previous_of(&root).as_deref(), Some("1.0.0"));
            assert!(bad_of(&root).is_empty(), "marks are lost with the record");
            let _ = remove_tree(&root);
        }

        // A version whose files no longer match is not taken back; below the
        // floor neither.
        let root = scratch("rebuild-unverified");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        fs::remove_file(root.join("state.json")).unwrap();
        fs::write(root.join("versions").join("2.0.0").join(FILES[1].0), b"THE SANDBOX HELPER").unwrap();
        assert!(recover_in(&root, BIN, "0"));
        assert_eq!((current_version_in(&root).as_deref(), previous_of(&root)), (Some("1.0.0"), None));
        fs::remove_file(root.join("state.json")).unwrap();
        assert!(!recover_in(&root, BIN, "1.5.0"), "nothing at or above the floor verifies");
        assert!(!root.join("state.json").exists(), "and nothing is written");
        // Offline, nothing written either; online, the pass installs afresh.
        let offline = passed(&root, BIN, "1.5.0", Err("offline"), &passes_any, &mut |_: &Permit, _: &Path| panic!("fetched"));
        assert_eq!(offline, Err("offline".into()));
        assert!(!root.join("state.json").exists());
        assert_eq!(pass_at(&root, "1.5.0", "3.0.0"), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("3.0.0"));
        let _ = remove_tree(&root);
    }

    /// The version the rollback is to go back to, turned away by the window
    /// while the core hashed it: the rollback's write sees it and refuses,
    /// nothing changed. A rollback whose write fails is not noted, and the
    /// next core's start makes it.
    #[test]
    fn a_rollback_holds_to_the_record_in_its_write_and_a_failed_write_is_tried_again() {
        let root = scratch("rollback-recheck");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        trip(&root);
        let marker = root.clone();
        let refused = {
            // Between the hash and the write: the window turns 1.0.0 away.
            BEFORE_ROLLBACK_WRITE
                .with(|hook| *hook.borrow_mut() = Some(Box::new(move || mark(&marker, "1.0.0", "failed the offline probe"))));
            let out = roll_back_in(&root, BIN, "0", "2.0.0", "rolled back: test");
            BEFORE_ROLLBACK_WRITE.with(|hook| *hook.borrow_mut() = None);
            out
        };
        assert!(matches!(refused, Err(NoRollback::Refused(ref why)) if why.contains("turned away meanwhile")), "{refused:?}");
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        let _ = remove_tree(&root);

        let root = scratch("rollback-retry");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        trip(&root);
        let failed = cut_at("state", || roll_back_in(&root, BIN, "0", "2.0.0", "rolled back: test"));
        assert!(matches!(failed, Err(NoRollback::Failed(_))), "{failed:?}");
        canary::settle_rollback(Provider::Codex, &root, "2.0.0", "seen", failed);
        assert_eq!(state::read_in(&root).unwrap().canary.unwrap().outcome, None, "not noted");
        assert_eq!(resume_in(Provider::Codex, &root, BIN, "0").map(|(_, _, r)| r), Some(Ok("1.0.0".into())));
        let _ = remove_tree(&root);
    }

    #[test]
    fn stale_staging_is_swept_without_following_links() {
        let root = scratch("stale");
        let outside = scratch("stale-outside");
        fs::write(outside.join("keep.txt"), "not Tonarius's").unwrap();
        // A stale staged copy with a junction out inside it, and one that is
        // a junction itself.
        let dead = root.join("staging").join("1.0.0-dead");
        write_files(&dead, &FILES[..1]);
        link_dir(&dead.join("out"), &outside);
        link_dir(&root.join("staging").join("1.0.0-link"), &outside);
        clean_staging(&root).unwrap();
        assert_eq!(entries(&root.join("staging")), 0);
        assert!(outside.join("keep.txt").is_file(), "the junctions were not gone into");

        // The staging directory itself a junction out.
        remove_tree(&root.join("staging")).unwrap();
        link_dir(&root.join("staging"), &outside);
        let staging = clean_staging(&root).unwrap();
        assert!(fs::symlink_metadata(&staging).is_ok_and(|m| m.is_dir() && !is_link(&m)));
        assert!(outside.join("keep.txt").is_file());
        let _ = remove_tree(&root);
        let _ = remove_tree(&outside);
    }

    /// `await_in` over a stand-in install: `installs_at` the look on which the
    /// copy is there (None: never), `ends_at` the look from which none is on
    /// its way (None: it goes on), `stops_at` the look on which `go_on` says
    /// the start is off. Returns what it came to and the looks.
    fn awaited(installs_at: Option<u32>, ends_at: Option<u32>, stops_at: Option<u32>) -> (Result<(), String>, u32) {
        let looks = Cell::new(0u32);
        let reached = |at: Option<u32>| at.is_some_and(|at| looks.get() >= at);
        let missing = || {
            looks.set(looks.get() + 1);
            !reached(installs_at)
        };
        let coming = || !reached(ends_at);
        let why_not = || not_installed("Codex", None, false, Some("download: connection reset".into()));
        let progress = || "45% of 120 MB".to_string();
        let go_on = || if reached(stops_at) { Err("it was stopped before it started".to_string()) } else { Ok(()) };
        let waits = Waits {
            missing: &missing,
            coming: &coming,
            why_not: &why_not,
            progress: &progress,
            go_on: &go_on,
            at_most: Duration::from_millis(300),
            every: Duration::from_millis(1),
        };
        let got = await_in("Codex", waits);
        (got, looks.get())
    }

    #[test]
    fn a_helper_waits_only_for_an_install_that_was_agreed_to() {
        assert_eq!(awaited(Some(1), None, None), (Ok(()), 1), "installed already");
        assert_eq!(awaited(Some(5), None, None), (Ok(()), 5), "on its way: waited for");
        assert_eq!(awaited(Some(4), Some(3), None).0, Ok(()), "in by the time it ended");
        // None on its way: refused at once, saying whose word is missing.
        let (got, looks) = awaited(None, Some(0), None);
        let why = got.unwrap_err();
        assert!(why.starts_with("not started: Codex is not installed on this PC"), "{why}");
        assert!(why.contains("Only the person") && why.contains("no tool does it") && why.contains("connection reset"), "{why}");
        assert_eq!(looks, 2, "no wait");
        assert!(not_installed("Codex", None, true, None).contains("in this environment"));
    }

    #[test]
    fn an_install_that_ends_or_drags_on_is_said_and_a_stop_ends_the_wait() {
        assert!(awaited(None, Some(4), None).0.unwrap_err().contains("connection reset"));
        // Still downloading past the wait: how far it has got.
        let why = awaited(None, None, None).0.unwrap_err();
        assert!(why.contains("still installing Codex") && why.contains("45% of 120 MB"), "{why}");
        // Stopped, or the gate closed, meanwhile: that, at once.
        assert_eq!(awaited(None, None, Some(3)), (Err("it was stopped before it started".into()), 3));
    }

    /// Whatever of them comes first makes the CLI's folder: the record's lock,
    /// a download, a version put in place, a session holding one.
    #[test]
    fn a_clis_folder_is_private_from_the_moment_it_is_made() {
        let data = crate::secret::open_dir_for_test("clis");
        let first: [(&str, fn(&Path)); 4] = [
            ("claude-cli", |root| drop(state::lock_in(root).unwrap())),
            ("codex-cli", |root| drop(clean_staging(root).unwrap())),
            ("codex-cli-held", |root| drop(in_use::hold(root, "1.0.0").unwrap())),
            ("claude-cli-placed", |root| {
                let staged = root.with_extension("staged");
                write_files(&staged, &FILES);
                drop(promote(root, &staged, "1.0.0").unwrap());
            }),
        ];
        for (name, make) in first {
            let root = data.join(name);
            make(&root);
            assert!(crate::secret::is_private_for_test(&root), "{name}");
        }
        fs::remove_dir_all(data).unwrap();
    }

    /// What nobody gave a word for.
    fn asks(_: &str) -> Result<Permit, Option<String>> {
        Err(None)
    }

    fn no_probe(_: &Path, _: &str) -> Result<(), probe::Failed> {
        panic!("run")
    }

    /// The offer as the window would be told it, by the tree as it is.
    fn offered(root: &Path, floor: &str, latest: &str) -> Option<(String, OfferWhy)> {
        let bad = bad_of(root);
        offer_of(current_version_in(root).as_deref(), floor, &bad, latest).map(|o| (o.version, o.why))
    }

    /// With no yes and no Automatic a pass looks, and that is all: on a fresh
    /// machine, with an older version here and with one below the floor.
    #[test]
    fn without_a_word_a_pass_fetches_runs_and_switches_nothing() {
        let root = scratch("asks");
        let look = |floor: &str, latest: &str| {
            pass_in(&root, BIN, floor, Ok(latest), &asks, &no_probe, &mut |_: &Permit, _: &Path| panic!("fetched"))
        };
        assert_eq!(look("1.0.0", "1.5.0"), Ok(None));
        assert!(current_version_in(&root).is_none());
        assert_eq!(entries(&root.join("versions")) + entries(&root.join("staging")), 0);
        assert_eq!(offered(&root, "1.0.0", "1.5.0"), Some(("1.5.0".into(), OfferWhy::Missing)));

        update_in(&root, BIN, pointer("1.2.0"), &mut hashed).unwrap();
        let before = snapshot(&root.join("versions"));
        assert_eq!(look("1.0.0", "1.5.0"), Ok(None));
        assert_eq!(snapshot(&root.join("versions")), before);
        assert_eq!(offered(&root, "1.0.0", "1.5.0"), Some(("1.5.0".into(), OfferWhy::Newer)));
        // A Tonarius whose floor rose above it is no yes either.
        assert_eq!(look("1.3.0", "1.5.0"), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("1.2.0"));
        assert!(launch_in(&root, BIN, "1.3.0").is_err());
        assert_eq!(offered(&root, "1.3.0", "1.5.0"), Some(("1.5.0".into(), OfferWhy::Required)));
        // What runs already, and what would not be taken, is not on offer.
        assert_eq!(offered(&root, "1.0.0", "1.2.0"), None);
        assert_eq!(offered(&root, "1.0.0", "1.1.0"), None);
        mark(&root, "1.5.0", "rolled back: x");
        assert_eq!(offered(&root, "1.0.0", "1.5.0"), None);
        let _ = remove_tree(&root);
    }

    /// One a pass left whole in `versions/` before it was made current is not
    /// taken up without a word, though nothing is left to download.
    #[test]
    fn a_version_left_by_a_restart_in_the_middle_waits_for_a_yes_again() {
        let root = scratch("asks-left");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        // Promoted, then gone before its flip.
        drop(install_in(&root, BIN, "2.0.0", &mut hashed).unwrap());
        assert_eq!(pass_in(&root, BIN, "0", Ok("2.0.0"), &asks, &no_probe, &mut |_: &Permit, _: &Path| panic!("fetched")), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
        assert_eq!(offered(&root, "0", "2.0.0"), Some(("2.0.0".into(), OfferWhy::Newer)));
        let _ = remove_tree(&root);
    }

    fn yes(root: &Path, floor: &str, version: &str, fetch: Fetches) -> Result<Option<String>, String> {
        take_in(root, BIN, floor, &Permit::of_person(version), &passes_any, fetch)
    }

    /// The yes installs the version it names, once, and never one the floor,
    /// a mark or what runs here stands against.
    #[test]
    fn a_yes_installs_that_version_and_no_other() {
        let root = scratch("yes");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let fetched = std::cell::RefCell::new(Vec::new());
        let mut fetch = |permit: &Permit, dir: &Path| {
            fetched.borrow_mut().push(permit.version().to_string());
            hashed(dir)
        };
        // 1.2.0 is out by then; the yes was to 1.1.0.
        assert_eq!(yes(&root, "0", "1.1.0", &mut fetch), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("1.1.0"));
        assert_eq!(offered(&root, "0", "1.2.0"), Some(("1.2.0".into(), OfferWhy::Newer)));
        // The second of two at once finds it done.
        assert_eq!(yes(&root, "0", "1.1.0", &mut fetch), Ok(None));
        assert_eq!(*fetched.borrow(), ["1.1.0"]);

        mark(&root, "1.3.0", "failed the offline probe");
        for (floor, version, says) in
            [("0", "1.3.0", "turned away"), ("0", "1.0.5", "newer than 1.0.5"), ("2.0.0", "1.4.0", "older than 2.0.0")]
        {
            let why = yes(&root, floor, version, &mut |_: &Permit, _: &Path| panic!("fetched")).unwrap_err();
            assert!(why.contains(says), "{why}");
        }
        assert_eq!(current_version_in(&root).as_deref(), Some("1.1.0"));
        let _ = remove_tree(&root);
    }

    /// The release gone, or no network: the yes fails, and nothing is
    /// installed in its place.
    #[test]
    fn a_yes_for_a_version_that_cannot_be_had_changes_nothing() {
        let root = scratch("yes-gone");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        for why in ["download: HTTP 404", "download: offline"] {
            assert_eq!(yes(&root, "0", "1.1.0", &mut |_: &Permit, _: &Path| Err(why.into())), Err(why.into()));
            assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
            assert_eq!((entries(&root.join("versions")), entries(&root.join("staging"))), (1, 0));
        }
        let _ = remove_tree(&root);
    }

    /// Turned from Automatic to Ask while a version is on its way: it stops
    /// where it is, in the download and after it, and is on offer. One the
    /// person said yes to goes on.
    #[test]
    fn a_setting_changed_on_the_way_stops_what_it_alone_permitted() {
        const AUTOMATIC: &str = r#"{"cliUpdates":"automatic"}"#;
        const ASK: &str = r#"{"cliUpdates":"ask"}"#;
        let own = crate::settings::OwnSettings::new("cli-changed", Some(AUTOMATIC));
        let root = scratch("changed");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let says = |got: Result<Option<String>, String>| assert!(got.clone().unwrap().unwrap().contains("wait for a yes"), "{got:?}");
        let unchanged = || {
            assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
            assert_eq!((entries(&root.join("versions")), entries(&root.join("staging"))), (1, 0), "what was fetched is gone");
        };
        // In the download: its next word on how far it is ends it.
        says(pass_in(&root, BIN, "0", Ok("2.0.0"), &consent::by_setting, &no_probe, &mut |permit: &Permit, dir: &Path| {
            write_files(dir, &FILES[..1]);
            own.write(ASK);
            permit.stands()?;
            panic!("went on")
        }));
        unchanged();
        // Just after it: not run.
        own.write(AUTOMATIC);
        says(pass_in(&root, BIN, "0", Ok("2.0.0"), &consent::by_setting, &no_probe, &mut |_: &Permit, dir: &Path| {
            own.write(ASK);
            hashed(dir)
        }));
        unchanged();
        // In the probe: not made current.
        own.write(AUTOMATIC);
        let probe = |_: &Path, _: &str| {
            own.write(ASK);
            Ok(())
        };
        says(pass_in(&root, BIN, "0", Ok("2.0.0"), &consent::by_setting, &probe, &mut |_: &Permit, dir: &Path| hashed(dir)));
        unchanged();
        assert_eq!(offered(&root, "0", "2.0.0"), Some(("2.0.0".into(), OfferWhy::Newer)));
        assert_eq!(yes(&root, "0", "2.0.0", &mut |_: &Permit, dir: &Path| hashed(dir)), Ok(None));
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        let _ = remove_tree(&root);
    }

    /// On a tree with nothing installed there is no `state.json` until the first
    /// version is made current, and a lost one is rebuilt from `versions/`, where
    /// that version waits for its probe meanwhile. Nothing takes it from there: not
    /// the next core, a helper's or a chat's start, or a pass without a word.
    #[test]
    fn a_first_install_is_taken_up_by_nothing_before_it_has_passed_its_probe() {
        let untouched = |root: &Path| {
            assert_eq!(installed_all(root, BIN).len(), 1, "it is there, whole");
            assert!(!recover_in(root, BIN, "0"));
            assert!(launch_in(root, BIN, "0").unwrap_err().contains("not installed this CLI"));
            assert_eq!(lacks_in(root, BIN, "0"), Some(Lacks::Copy));
            assert_eq!(pass_in(root, BIN, "0", Ok("2.0.0"), &asks, &no_probe, &mut |_: &Permit, _: &Path| panic!("fetched")), Ok(None));
            assert!(current_version_in(root).is_none());
        };
        let root = scratch("first-probe");
        let probe = |_: &Path, _: &str| {
            untouched(&root);
            Err(probe::Failed::Unasked("it took too long".into()))
        };
        let person = Permit::of_person("2.0.0");
        let late = take_in(&root, BIN, "0", &person, &probe, &mut |_: &Permit, dir: &Path| hashed(dir));
        assert!(late.unwrap_err().contains("could not be probed"));
        untouched(&root);
        assert_eq!(offered(&root, "0", "2.0.0"), Some(("2.0.0".into(), OfferWhy::Missing)));
        // A core that went just before the write of the record.
        let cut = cut_at("state", || yes(&root, "0", "2.0.0", &mut |_: &Permit, _: &Path| panic!("fetched again")));
        assert!(cut.is_err());
        untouched(&root);
        // A proof given for another install of it is none for this one.
        let folder = root.join("versions").join("2.0.0");
        fs::write(folder.join(PROOF), r#"{"record":"00"}"#).unwrap();
        untouched(&root);
        fs::remove_file(folder.join(PROOF)).unwrap();
        // The probe passed and the word there, it is made current, and a record
        // lost from then on is rebuilt.
        assert_eq!(yes(&root, "0", "2.0.0", &mut |_: &Permit, _: &Path| panic!("fetched again")), Ok(None));
        fs::remove_file(root.join("state.json")).unwrap();
        assert!(recover_in(&root, BIN, "0"));
        assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        let _ = remove_tree(&root);

        // Turned from Automatic to Ask in the probe.
        let own = crate::settings::OwnSettings::new("cli-first-changed", Some(r#"{"cliUpdates":"automatic"}"#));
        let root = scratch("first-changed");
        let probe = |_: &Path, _: &str| {
            own.write(r#"{"cliUpdates":"ask"}"#);
            Ok(())
        };
        let got = pass_in(&root, BIN, "0", Ok("2.0.0"), &consent::by_setting, &probe, &mut |_: &Permit, dir: &Path| hashed(dir));
        assert!(got.unwrap().unwrap().contains("wait for a yes"));
        untouched(&root);
        let _ = remove_tree(&root);
    }

    /// The same with a version here already, its record lost in the probe of the
    /// next: the one that passed is taken back, and one turned away is not.
    #[test]
    fn a_record_lost_in_a_probe_brings_back_the_version_that_passed() {
        let root = scratch("lost-in-probe");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let probe = |_: &Path, _: &str| {
            fs::remove_file(root.join("state.json")).unwrap();
            assert!(launch_in(&root, BIN, "0").is_ok_and(|(_, v, _)| v == "1.0.0"));
            fs::remove_file(root.join("state.json")).unwrap();
            Err(probe::Failed::Unasked("the core went".into()))
        };
        take_in(&root, BIN, "0", &Permit::of_person("2.0.0"), &probe, &mut |_: &Permit, dir: &Path| hashed(dir)).unwrap_err();
        assert!(recover_in(&root, BIN, "0"));
        assert_eq!((current_version_in(&root).as_deref(), previous_of(&root)), (Some("1.0.0"), None));

        assert_eq!(yes(&root, "0", "2.0.0", &mut |_: &Permit, _: &Path| panic!("fetched again")), Ok(None));
        let _running = in_use::hold(&root, "2.0.0").unwrap();
        roll_back_in(&root, BIN, "0", "2.0.0", "its first sessions failed").unwrap();
        assert_eq!(dirs(&root), ["1.0.0", "2.0.0"], "a session still runs it");
        fs::remove_file(root.join("state.json")).unwrap();
        assert!(recover_in(&root, BIN, "0"));
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"), "its mark is lost, and so is its proof");
        let _ = remove_tree(&root);
    }

    /// A change of the record under way keeps the flip waiting for its lock; the
    /// setting turns to Ask meanwhile.
    #[test]
    fn a_setting_changed_while_the_flip_waits_for_its_lock_stops_it() {
        const ASK: &str = r#"{"cliUpdates":"ask"}"#;
        let own = crate::settings::OwnSettings::new("cli-locked", Some(r#"{"cliUpdates":"automatic"}"#));
        let root = scratch("locked");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let (tree, settings) = (root.clone(), own.path());
        BEFORE_LOCK.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                let held = state::lock_in(&tree).unwrap();
                let settings = settings.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(100));
                    crate::secret::write_private(&settings, ASK.as_bytes()).unwrap();
                    drop(held);
                });
            }))
        });
        let passes = |_: &Path, _: &str| Ok(());
        let got = pass_in(&root, BIN, "0", Ok("2.0.0"), &consent::by_setting, &passes, &mut |_: &Permit, dir: &Path| hashed(dir));
        BEFORE_LOCK.with(|hook| *hook.borrow_mut() = None);
        assert!(got.unwrap().unwrap().contains("wait for a yes"));
        assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"));
        assert_eq!(dirs(&root), ["1.0.0"]);
        let _ = remove_tree(&root);
    }

    /// A rebuild of a lost record chose a version by its proof and waits for the
    /// lock, which an activation holds that takes this proof back: it goes by what
    /// is there then.
    #[test]
    fn a_proof_taken_back_while_a_rebuild_waits_for_the_lock_is_none() {
        let root = scratch("overtaken");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        for (taken_back, left) in [("2.0.0", Some("1.0.0")), ("1.0.0", None)] {
            fs::remove_file(root.join("state.json")).unwrap();
            let tree = root.clone();
            BEFORE_LOCK.with(|hook| {
                *hook.borrow_mut() = Some(Box::new(move || {
                    let held = state::lock_in(&tree).unwrap();
                    let folder = tree.join("versions").join(taken_back);
                    assert!(proven(&folder));
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(100));
                        unprove(&folder);
                        drop(held);
                    });
                }))
            });
            let rebuilt = recover_in(&root, BIN, "0");
            BEFORE_LOCK.with(|hook| *hook.borrow_mut() = None);
            assert_eq!(rebuilt, left.is_some());
            assert_eq!((current_version_in(&root).as_deref(), previous_of(&root)), (left, None));
        }
        let _ = remove_tree(&root);
    }

    /// In an environment the last link to This PC goes in the download, after
    /// it, in the probe or before the flip: nothing goes on by the setting.
    #[test]
    fn an_environments_install_ends_with_its_last_link() {
        let root = scratch("unlinked");
        let guest = scratch("unlinked-volume");
        crate::core_volume::as_guest(&guest, || {
            consent::told_by_this_pc(CliUpdates::Automatic);
            update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
            for stage in ["download", "downloaded", "probe", "flip"] {
                let link = Cell::new(Some(consent::linked()));
                let at = |now: &str| drop((now == stage).then(|| link.take()));
                let probe = |_: &Path, _: &str| {
                    at("probe");
                    Ok(())
                };
                let mut fetch = |permit: &Permit, dir: &Path| {
                    at("download");
                    permit.stands()?;
                    at("downloaded");
                    hashed(dir)
                };
                if stage == "flip" {
                    let mut last = link.take();
                    BEFORE_LOCK.with(|hook| *hook.borrow_mut() = Some(Box::new(move || drop(last.take()))));
                }
                let got = pass_in(&root, BIN, "0", Ok("2.0.0"), &consent::by_setting, &probe, &mut fetch);
                BEFORE_LOCK.with(|hook| *hook.borrow_mut() = None);
                assert!(got.unwrap().unwrap().contains("connected to This PC again"), "{stage}");
                assert_eq!(current_version_in(&root).as_deref(), Some("1.0.0"), "{stage}");
            }
            let _link = consent::linked();
            let passes = |_: &Path, _: &str| Ok(());
            let got = pass_in(&root, BIN, "0", Ok("2.0.0"), &consent::by_setting, &passes, &mut |_: &Permit, dir: &Path| hashed(dir));
            assert_eq!(got, Ok(None));
            assert_eq!(current_version_in(&root).as_deref(), Some("2.0.0"));
        });
        let _ = remove_tree(&root);
        let _ = remove_tree(&guest);
    }

    // The command and the pass themselves, over a source and a probe that stand
    // in for Claude Code's (`stand_in`), with the setting at Ask.

    const PROVIDER: Provider = Provider::Claude;

    static STAND_IN: Source = Source {
        root_name: "stand-in",
        bin_rel: BIN,
        latest: |_| {
            let steps = stand_in::get().unwrap().steps;
            steps.at("look", "");
            Ok(steps.latest())
        },
        fetch: |_, permit, dir, progress| {
            stand_in::get().unwrap().steps.at("fetch", permit.version());
            progress(1, Some(2))?;
            hashed(dir)
        },
    };

    /// One at a time: a provider's pass, yes and status are the process's.
    struct Stand {
        root: PathBuf,
        steps: std::sync::Arc<stand_in::Steps>,
        _own: crate::settings::OwnSettings,
        _alone: std::sync::MutexGuard<'static, ()>,
    }

    impl Stand {
        /// Its release names 9.1.0, and a pass has looked.
        fn new(name: &str) -> Stand {
            static ALONE: Mutex<()> = Mutex::new(());
            let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
            let _own = crate::settings::OwnSettings::new(&format!("stand-{name}"), None);
            let (root, steps) = (scratch(&format!("stand-{name}")), std::sync::Arc::new(stand_in::Steps::default()));
            steps.names("9.1.0");
            stand_in::set(Some(stand_in::StandIn { root: root.clone(), source: &STAND_IN, steps: steps.clone() }));
            Stand { root, steps, _own, _alone }
        }

        fn looks(&self) {
            cli_update_now(PROVIDER);
            self.settles();
        }

        /// Every pass started from here has ended.
        fn settles(&self) {
            // This one's, and the one its thread has.
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while std::sync::Arc::strong_count(&self.steps) > 2 {
                assert!(std::time::Instant::now() < until, "{:?}", self.steps.taken());
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!consent::yes_waits(PROVIDER));
        }

        /// What was fetched and probed.
        fn work(&self) -> Vec<String> {
            self.steps.taken().into_iter().filter(|step| step != "look").collect()
        }
    }

    impl Drop for Stand {
        fn drop(&mut self) {
            stand_in::set(None);
            publish(PROVIDER, |s| *s = CliStatus { provider: Some(PROVIDER), phase: "idle".into(), ..Default::default() });
            let _ = remove_tree(&self.root);
        }
    }

    #[test]
    fn two_yeses_on_two_threads_are_one_install() {
        let stand = Stand::new("two");
        stand.looks();
        assert_eq!(stand.steps.taken(), ["look"], "a look, and nothing else");
        assert_eq!(cli_status(PROVIDER).offer, Some(Offer { version: "9.1.0".into(), why: OfferWhy::Missing }));
        stand.steps.hold(Some("fetch"));
        let here = stand_in::get();
        let both = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            for _ in 0..2 {
                s.spawn(|| {
                    stand_in::set(here.clone());
                    both.wait();
                    cli_install(PROVIDER, "9.1.0".into()).unwrap();
                });
            }
        });
        drop(here);
        stand.steps.wait_for(2);
        // A third, with the download under way.
        cli_install(PROVIDER, "9.1.0".into()).unwrap();
        stand.steps.hold(None);
        stand.settles();
        assert_eq!(stand.work(), ["fetch 9.1.0", "probe 9.1.0", "lists 9.1.0"], "the model lists hear of it once");
        let status = cli_status(PROVIDER);
        assert_eq!((status.version.as_deref(), status.offer, status.error), (Some("9.1.0"), None, None));
    }

    #[test]
    fn a_yes_while_a_pass_runs_is_carried_out_after_it() {
        let stand = Stand::new("meanwhile");
        stand.looks();
        stand.steps.hold(Some("look"));
        cli_update_now(PROVIDER);
        stand.steps.wait_for(2);
        stand.steps.names("9.2.0");
        cli_install(PROVIDER, "9.1.0".into()).unwrap();
        assert!(coming(PROVIDER), "a helper waits for it");
        stand.steps.hold(None);
        stand.settles();
        assert_eq!(stand.work(), ["fetch 9.1.0", "probe 9.1.0", "lists 9.1.0"], "the one the yes named");
        let status = cli_status(PROVIDER);
        assert_eq!(status.version.as_deref(), Some("9.1.0"));
        assert_eq!(status.offer, Some(Offer { version: "9.2.0".into(), why: OfferWhy::Newer }));
        assert!(!coming(PROVIDER));
    }

    /// A yes behind a pass is told as one that waits, and not as an install
    /// before its own pass has it.
    #[test]
    fn a_yes_that_waits_is_told_until_its_pass_has_it() {
        let stand = Stand::new("agreed");
        stand.looks();
        let said = || {
            let status = cli_status(PROVIDER);
            (status.phase, status.agreed, status.target)
        };
        let nine = || Some("9.1.0".to_owned());
        assert_eq!(said(), ("idle".into(), None, None));
        stand.steps.hold(Some("look"));
        cli_update_now(PROVIDER);
        stand.steps.wait_for(2);
        cli_install(PROVIDER, "9.1.0".into()).unwrap();
        assert_eq!(state().lock().unwrap()[&PROVIDER].agreed, nine(), "published, not only read");
        assert_eq!(said(), ("checking".into(), nine(), None));
        stand.steps.hold(Some("fetch"));
        stand.steps.wait_for(3);
        assert_eq!(said(), ("downloading".into(), None, nine()));
        stand.steps.hold(None);
        stand.settles();
        assert_eq!(said(), ("idle".into(), None, None));
    }

    /// A status read while a pass finds a newer version and drops the mark of the
    /// one it turned away does not put that one back on offer.
    #[test]
    fn a_status_read_beside_a_pass_offers_nothing_turned_away() {
        let stand = Stand::new("reader");
        stand.looks();
        mark(&stand.root, "9.1.0", "failed the offline probe");
        stand.steps.names("9.2.0");
        let pass = std::rc::Rc::new(std::cell::RefCell::new(None));
        let (here, kept) = (stand_in::get(), pass.clone());
        BEFORE_REREAD.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                let pass = std::thread::spawn(move || {
                    stand_in::set(here);
                    update(PROVIDER);
                });
                // All the time it needs, where the reader lets it.
                let until = std::time::Instant::now() + Duration::from_secs(1);
                while !pass.is_finished() && std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                *kept.borrow_mut() = Some(pass);
            }));
        });
        let read = cli_status(PROVIDER);
        pass.take().expect("the pass ran beside the reader").join().unwrap();
        assert!(read.offer.is_none_or(|offer| offer.version != "9.1.0"));
        assert!(cli_install(PROVIDER, "9.1.0".into()).unwrap_err().contains("not on offer"));
        assert_eq!(cli_status(PROVIDER).offer.map(|offer| offer.version).as_deref(), Some("9.2.0"));
        stand.settles();
    }

    /// The first is held up before its event, and the second is published
    /// meanwhile: a window ends on the second.
    #[test]
    fn a_status_published_later_is_told_later() {
        let _stand = Stand::new("order");
        let says = |note: &'static str| move |s: &mut CliStatus| s.note = Some(note.into());
        let later = std::rc::Rc::new(std::cell::RefCell::new(None));
        let kept = later.clone();
        BEFORE_EMIT.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                let later = std::thread::spawn(move || publish(PROVIDER, says("order: second")));
                // All the time it needs, where the first lets it.
                let until = std::time::Instant::now() + Duration::from_secs(1);
                while !later.is_finished() && std::time::Instant::now() < until {
                    std::thread::sleep(Duration::from_millis(5));
                }
                *kept.borrow_mut() = Some(later);
            }));
        });
        publish(PROVIDER, says("order: first"));
        later.take().expect("the second came beside the first").join().unwrap();
        let told = crate::emit::sent_for_test(EVENT);
        let mut told: Vec<_> = told.iter().filter_map(|s| s["note"].as_str()).filter(|note| note.starts_with("order: ")).collect();
        // Another test may have the same status told again in between.
        told.dedup();
        assert_eq!(told, ["order: first", "order: second"]);
    }

    #[test]
    fn a_yes_for_a_version_turned_away_meanwhile_is_withdrawn() {
        let stand = Stand::new("withdrawn");
        stand.looks();
        stand.steps.hold(Some("look"));
        cli_update_now(PROVIDER);
        stand.steps.wait_for(2);
        mark(&stand.root, "9.1.0", "failed the offline probe");
        cli_install(PROVIDER, "9.1.0".into()).unwrap();
        stand.steps.hold(None);
        stand.settles();
        assert!(stand.work().is_empty(), "{:?}", stand.work());
        let status = cli_status(PROVIDER);
        assert!(status.error.as_deref().is_some_and(|why| why.contains("turned away")), "{:?}", status.error);
        assert_eq!((status.version, status.offer), (None, None));
        assert!(cli_install(PROVIDER, "9.1.0".into()).unwrap_err().contains("not on offer"));
    }

    /// One below the floor runs nothing, so a helper waits for an install the
    /// person agreed to as one without any copy does, and is refused without.
    #[test]
    fn a_helper_below_the_floor_waits_for_an_agreed_install_too() {
        let stand = Stand::new("below");
        let waits = || await_install(PROVIDER, Duration::from_secs(20), &|| Ok(()));
        stand.looks();
        assert!(waits().unwrap_err().contains("is not installed"));
        update_in(&stand.root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        let why = waits().unwrap_err();
        assert!(why.contains("older than") && why.contains("Only the person"), "{why}");
        stand.looks();
        assert_eq!(cli_status(PROVIDER).offer.map(|offer| offer.why), Some(OfferWhy::Required));
        stand.steps.hold(Some("fetch"));
        cli_install(PROVIDER, "9.1.0".into()).unwrap();
        stand.steps.wait_for(3);
        let here = stand_in::get();
        std::thread::scope(|s| {
            let helper = s.spawn(|| {
                stand_in::set(here.clone());
                waits()
            });
            std::thread::sleep(Duration::from_millis(300));
            assert!(!helper.is_finished(), "it waits");
            stand.steps.hold(None);
            assert_eq!(helper.join().unwrap(), Ok(()));
        });
        drop(here);
        stand.settles();
        assert_eq!(current_version_in(&stand.root).as_deref(), Some("9.1.0"));
    }

    /// New chat and the prefetch ask a CLI for its models: without one, or with one
    /// below the floor, nothing is started or fetched, and the list, one kept from
    /// before too, comes with the reason.
    #[test]
    fn a_model_list_that_could_not_be_asked_for_says_which_cli_it_lacks() {
        let stand = Stand::new("lists");
        let account = scratch("lists-account");
        let path = account.to_str().unwrap();
        let lists = || {
            let claude = crate::claude::models::models_for(path);
            let codex = crate::codex::models::models_for(path);
            assert!(codex.models.is_empty());
            (claude.models.len(), claude.lacks, codex.lacks)
        };
        assert_eq!(lists(), (0, Some(CliLacks::Missing), Some(CliLacks::Missing)));
        update_in(&stand.root, BIN, pointer("0.0.1"), &mut hashed).unwrap();
        assert_eq!(runnable_version(PROVIDER), None);
        assert_eq!(lists(), (0, Some(CliLacks::BelowFloor), Some(CliLacks::BelowFloor)));
        // A catalog that is out of date is given all the same.
        let cache = account.join("cache").join("model-catalog");
        fs::create_dir_all(&cache).unwrap();
        let mut catalog: serde_json::Value = serde_json::from_str(include_str!("claude/testdata/model-catalog-2.1.354.json")).unwrap();
        catalog["staleAt"] = 1.into();
        fs::write(cache.join("sample-cc.json"), catalog.to_string()).unwrap();
        let (listed, claude, _) = lists();
        assert!(listed > 0);
        assert_eq!(claude, Some(CliLacks::BelowFloor));
        // One that is current was not to be asked for.
        catalog["staleAt"] = u64::MAX.into();
        fs::write(cache.join("sample-cc.json"), catalog.to_string()).unwrap();
        assert_eq!(lists().1, None);
        assert!(stand.steps.taken().is_empty(), "{:?}", stand.steps.taken());
        let _ = remove_tree(&account);
    }

    /// Going back is no update: it asks nobody, with Ask too.
    #[test]
    fn a_rollback_needs_no_word() {
        let _own = crate::settings::OwnSettings::new("cli-back", Some(r#"{"cliUpdates":"ask"}"#));
        let root = scratch("back-asks");
        update_in(&root, BIN, pointer("1.0.0"), &mut hashed).unwrap();
        update_in(&root, BIN, pointer("2.0.0"), &mut hashed).unwrap();
        assert_eq!(roll_back_in(&root, BIN, "0", "2.0.0", "its first sessions failed"), Ok("1.0.0".into()));
        assert_eq!(offered(&root, "0", "2.0.0"), None, "nor is the one it left on offer");
        let _ = remove_tree(&root);
    }

    /// A yes reaches `cli_install` by its exact text, and only for what was
    /// shown.
    #[test]
    fn the_command_takes_no_version_that_was_not_on_offer() {
        assert!(cli_install(Provider::Codex, "99.0.0".into()).unwrap_err().contains("not on offer"));
        for version in ["latest", "../1.0.0", ""] {
            assert!(cli_install(Provider::Codex, version.into()).unwrap_err().contains("unexpected version text"), "{version:?}");
        }
        assert!(!consent::yes_waits(Provider::Codex));
    }

    #[test]
    fn a_download_ends_when_its_word_does() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let _ = std::io::Read::read(&mut conn, &mut [0u8; 4096]);
            let _ = conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\nsome");
        });
        let part = scratch("ended").join("x.part");
        let got = download_to(&http().unwrap(), &url, &part, &mut |_, _| Err("CLI updates wait for a yes now".into()));
        assert_eq!(got, Err("CLI updates wait for a yes now".into()));
        server.join().unwrap();
    }
}
