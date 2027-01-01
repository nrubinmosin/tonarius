//! The live registry at `<config>/sessions/<pid>.json` — name, status, cwd,
//! session id — and what a live session is found and described by through it.
//!
//! Left on an empty composer moves the conversation into a session of the
//! CLI's background daemon, and the terminal's process shows that one, the
//! agents view, or another session opened there (docs/cli-compatibility.md).
//! The entry of the terminal's process then names the chat's background
//! session (`parkedJobId`) and stands still: the chat is read from the
//! background session's own entry (`gone_on`).

use super::*;

/// A registry entry, read again only once the file has changed: the records'
/// reads and every look at the chat ask for it every few seconds.
fn parse_session_file(path: &Path) -> Option<serde_json::Value> {
    static SEEN: std::sync::LazyLock<crate::stamped::ByStamp<Option<serde_json::Value>>> =
        std::sync::LazyLock::new(|| crate::stamped::ByStamp::new(CACHE_CAP));
    // A read that failed keeps nothing; one that read, whatever it parsed to, is kept.
    SEEN.get(path, |path| std::fs::read_to_string(path).ok().map(|text| serde_json::from_str(&text).ok())).flatten()
}

/// Name, status, cwd, session id, context, title and opening prompt of a live
/// session, off the registry entry the CLI writes a moment after the pty
/// starts — so a missing entry is a normal early answer, not a failure.
pub fn meta(pid: Option<u32>, resume: Option<&str>, cwd: &str, spawned_at_ms: u128, account_path: &str) -> Option<SessionMeta> {
    let dir = Path::new(account_path).join("sessions");
    let v = registry_entry(&dir, pid, resume, cwd, spawned_at_ms)?;
    let mut m = SessionMeta {
        name: v["name"].as_str().and_then(sane_title),
        status: v["status"].as_str().map(str::to_owned),
        cwd: v["cwd"].as_str().map(str::to_owned),
        session_id: v["sessionId"].as_str().map(str::to_owned),
        name_source: v["nameSource"].as_str().map(str::to_owned),
        ..Default::default()
    };
    if let (Some(scwd), Some(sid)) = (m.cwd.clone(), m.session_id.clone()) {
        let path = located_transcript(account_path, &scwd, &sid);
        let end = ending(&path);
        if let Some(c) = end.context {
            m.context_tokens = Some(c.tokens);
            m.context_window = Some(c.window);
            m.context = Some((c.tokens / c.window).min(1.0));
            m.context_model = c.model;
            m.fresh_context_tokens = c.fresh_tokens;
        }
        (m.model, m.effort) = end.answer.map_or((None, None), |answer| (Some(answer.model), answer.effort));
        let titles = titles_of(&sid, &path);
        // The registry name is the cwd folder when `derived` — a worktree's
        // random codename — and a kebab-case handle when `auto`, neither of
        // them a title; a rename there is as good as one in the transcript.
        let renamed = titles.custom.or_else(|| m.name.clone().filter(|_| m.name_source.as_deref() == Some("user")));
        m.title_renamed = renamed.is_some();
        m.title = renamed.or(titles.ai);
        m.first_prompt = cached_first_prompt(account_path, &scwd, &sid);
    }
    Some(m)
}

/// Just the registry's status word for a live session — one small file, no
/// transcript — for its lifecycle record, read every few seconds; with when
/// the CLI last set it (`statusUpdatedAt`, ms), where it says, and how many
/// background shells run: its status is `shell`, in place of `idle`, while any
/// does between turns (seen on 2.1.352), with no count, so that is one.
pub fn status(
    pid: Option<u32>,
    resume: Option<&str>,
    cwd: &str,
    spawned_at_ms: u128,
    account_path: &str,
) -> Option<(String, Option<u64>, u32)> {
    let dir = Path::new(account_path).join("sessions");
    status_of(&registry_entry(&dir, pid, resume, cwd, spawned_at_ms)?)
}

fn status_of(entry: &serde_json::Value) -> Option<(String, Option<u64>, u32)> {
    let status = entry["status"].as_str()?.to_owned();
    let shells = u32::from(status == "shell");
    Some((status, entry["statusUpdatedAt"].as_u64(), shells))
}

/// The cwd the CLI reports for a live pty session — under `--worktree` that
/// is the worktree, not the folder the session was spawned in.
pub fn session_cwd(pid: Option<u32>, resume: Option<&str>, cwd: &str, spawned_at_ms: u128, account_path: &str) -> Option<String> {
    let dir = Path::new(account_path).join("sessions");
    let v = registry_entry(&dir, pid, resume, cwd, spawned_at_ms)?;
    v["cwd"].as_str().map(str::to_owned)
}

/// The live conversation ID from the registry, without reading its transcript.
pub(crate) fn conversation_id(
    pid: Option<u32>,
    resume: Option<&str>,
    cwd: &str,
    spawned_at_ms: u128,
    account_path: &str,
) -> Option<String> {
    let dir = Path::new(account_path).join("sessions");
    let v = registry_entry(&dir, pid, resume, cwd, spawned_at_ms)?;
    v["sessionId"].as_str().map(str::to_owned)
}

/// Finds the CLI's registry entry for a pty session: by pid when that matches;
/// else, for a resumed one, by the session it was told to resume; else by cwd +
/// start time. Launcher shims give the pty a different pid than the CLI process
/// that writes the registry, and the entry comes a moment after the pty. Going
/// by those last two, anything of Claude Code's in the folder would look like
/// this chat: only a terminal session counts, as `entrypoint` says. `claude -p`,
/// a background helper, says `sdk-cli` (its `kind` is "interactive" all the
/// same); the SDKs `sdk-ts` and `sdk-py`, an editor's its own.
fn registry_entry(dir: &Path, pid: Option<u32>, resume: Option<&str>, cwd: &str, spawned_at_ms: u128) -> Option<serde_json::Value> {
    if let Some(v) = named_entry(dir, pid, resume) {
        return Some(v);
    }
    // The folder itself or one under it (a `--worktree` session reports its
    // worktree), not a sibling that shares the prefix: `tonarius` is not `tonarius-site`.
    // Only an entry whose process still runs, and only if it is the one such:
    // with two chats in a folder, another's entry would lend this one its
    // status, and an idle one read for a chat at work could end its turn in
    // its record. With none or several, nothing is known.
    let want = norm_path(cwd);
    let under = format!("{want}{}", crate::paths::KEY_SEP);
    let mut found = entries(dir).into_iter().filter(|v| {
        let scwd = norm_path(v["cwd"].as_str().unwrap_or(""));
        let started = v["startedAt"].as_u64().unwrap_or(0);
        live_chat(v) && (scwd == want || scwd.starts_with(&under)) && (started as u128) + 5000 >= spawned_at_ms
    });
    let one = found.next()?;
    found.next().is_none().then(|| gone_on(dir, one))
}

fn entries(dir: &Path) -> Vec<serde_json::Value> {
    std::fs::read_dir(dir).map(|d| d.flatten().filter_map(|entry| parse_session_file(&entry.path())).collect()).unwrap_or_default()
}

/// A terminal session's entry whose process is still there: a run that is over
/// leaves its own behind. The daemon's sessions say `cli` too, and are no
/// terminal's.
fn live_chat(v: &serde_json::Value) -> bool {
    v["entrypoint"] == "cli" && !in_background(v) && runs(v)
}

fn runs(v: &serde_json::Value) -> bool {
    v["pid"].as_u64().is_some_and(|pid| crate::procs::alive(pid as u32) && !pid_passed_on(pid as u32, &v["procStart"]))
}

/// Whether the pid is another process's by now, as after a reboot: the entry
/// says when its own was created, on Windows as a `FILETIME` (`procStart`,
/// 2.1.358). What does not read so, as on Linux, says nothing.
fn pid_passed_on(pid: u32, written: &serde_json::Value) -> bool {
    /// 1601 to 1970, in the `FILETIME`'s 100 ns.
    const TO_UNIX: u64 = 116_444_736_000_000_000;
    let written = written.as_str().and_then(|at| at.parse::<u64>().ok()).and_then(|at| at.checked_sub(TO_UNIX));
    written.zip(crate::procs::created_ms(pid)).is_some_and(|(at, created)| at / 10_000 != created)
}

/// Whether the entry is a session of the CLI's background daemon.
fn in_background(v: &serde_json::Value) -> bool {
    v["kind"] == "bg"
}

/// `registry_entry` by the pid or the session resumed alone, which are surely
/// this chat's.
fn named_entry(dir: &Path, pid: Option<u32>, resume: Option<&str>) -> Option<serde_json::Value> {
    own_entry(dir, pid, resume).map(|v| gone_on(dir, v))
}

/// The daemon's name for the session the chat's conversation went on in, off
/// the entry of its terminal's process.
fn parked_job(own: &serde_json::Value) -> Option<&str> {
    own["parkedJobId"].as_str().filter(|job| !job.is_empty())
}

/// The live entry of the daemon's session `job`. One whose process was ended
/// may leave its entry beside that of the process that took it up.
fn background_entry(dir: &Path, job: &str) -> Option<serde_json::Value> {
    let its = |v: &serde_json::Value| in_background(v) && v["jobId"] == job && runs(v);
    entries(dir).into_iter().filter(its).max_by_key(|v| v["startedAt"].as_u64())
}

/// What the daemon keeps of its session `job`: `sessionId` is the conversation it
/// began with, `resumeSessionId` the one it would take up now.
fn job_record(dir: &Path, job: &str) -> Option<serde_json::Value> {
    let plain = job.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    parse_session_file(&dir.parent().filter(|_| plain)?.join("jobs").join(job).join("state.json"))
}

/// How long a copy may take to be whole (`copy_to_come`). On 2.1.358 its file
/// came a tenth of a second before the conversation in it.
const COPY_COMES: std::time::Duration = std::time::Duration::from_secs(10);

/// Whether the daemon's session `job`, on `session` now, has yet to write the
/// conversation it began with, `before`, into a transcript of its own. The CLI
/// does with the first prompt there: a file with a few settings first, then the
/// whole conversation in one write (2.1.358). Until then nothing is to be read
/// or resumed by its id, and a place in it would be none.
fn copy_to_come(dir: &Path, job: &str, cwd: &str, session: &str, before: &str) -> bool {
    let Some(account) = dir.parent().map(|config| config.to_string_lossy()) else { return false };
    let copy = located_transcript(&account, cwd, session);
    let made = std::fs::metadata(&copy).ok().map(|m| m.created().or_else(|_| m.modified()));
    // Not for good, should a line of the old one never come to be in it.
    if made.as_ref().is_some_and(|at| at.as_ref().is_ok_and(|at| at.elapsed().is_ok_and(|ago| ago > COPY_COMES))) {
        return false;
    }
    // One begun there since, by `/clear`, is no copy.
    if job_record(dir, job).is_none_or(|record| record["sessionId"] != session) {
        return false;
    }
    made.is_none() || !holds_the_end_of(&copy, &located_transcript(&account, cwd, before))
}

/// The entry the chat's conversation is described by now: `own`, that of its
/// terminal's process, or that of the background session it went on in, on
/// the conversation before for as long as that has none of its own
/// (`copy_to_come`). The daemon ends an idle one, and its job's record then says
/// which conversation it would take up; with neither to read, `own`, which
/// names the one before.
fn gone_on(dir: &Path, own: serde_json::Value) -> serde_json::Value {
    let Some(job) = parked_job(&own).map(str::to_owned) else { return own };
    let before = own["sessionId"].as_str().map(str::to_owned);
    let mut entry = match background_entry(dir, &job) {
        Some(entry) => entry,
        None => {
            let Some(record) = job_record(dir, &job) else { return own };
            let ids = [&record["resumeSessionId"], &record["sessionId"]];
            let Some(on) = ids.into_iter().find(|id| id.as_str().is_some_and(valid_thread)) else { return own };
            let mut entry = own;
            entry["sessionId"] = on.clone();
            entry
        }
    };
    let (cwd, on) = (entry["cwd"].as_str().unwrap_or_default(), entry["sessionId"].as_str().unwrap_or_default());
    if let Some(before) = before.filter(|before| copy_to_come(dir, &job, cwd, on, before)) {
        entry["sessionId"] = before.into();
    }
    entry
}

/// Whether the chat's terminal shows what is not the chat: the list of the
/// CLI's sessions, or another of them opened from it. An entry in the
/// background says `unwatched` while no terminal shows it, so the chat's own
/// saying it, or having none while others have, is another in its place. It is
/// written as the person leaves, before the list is drawn (2.1.358). Versions
/// that write no such word (2.1.325) hold nothing by it. A terminal elsewhere
/// that attached to the chat's session hides that: nothing on disk says which
/// terminal watches.
pub(crate) fn another_in_view(pid: Option<u32>, resume: Option<&str>, account_path: &str) -> bool {
    let dir = Path::new(account_path).join("sessions");
    let Some(own) = own_entry(&dir, pid, resume) else { return false };
    let Some(job) = parked_job(&own) else { return false };
    match background_entry(&dir, job) {
        Some(its) => its["unwatched"] == true,
        None => entries(&dir).iter().any(|v| in_background(v) && v["jobId"].is_string() && runs(v)),
    }
}

/// Whether a session of the daemon other than the chat's has a turn going on, or
/// may, once the chat's terminal has been at the list it is opened from. The
/// registry does not say who opened it, so one sent there from elsewhere on
/// the account counts as well; one another terminal has parked is that one's,
/// and one kept ready (`spare`) nobody's. Only its own `idle` says its turn is
/// over.
pub(crate) fn others_at_work(pid: Option<u32>, resume: Option<&str>, account_path: &str) -> bool {
    let dir = Path::new(account_path).join("sessions");
    let Some(own) = own_entry(&dir, pid, resume) else { return false };
    let Some(job) = parked_job(&own) else { return false };
    let all = entries(&dir);
    all.iter().any(|v| {
        in_background(v) && v["spare"] != true && v["status"] != "idle" && v["jobId"] != job && runs(v) && !parked_in(&all, &v["jobId"])
    })
}

/// Whether the daemon's session `job` is there and has not said that its turn is
/// over, as `others_at_work` has it.
pub(crate) fn job_at_work(job: &str, account_path: &str) -> bool {
    background_entry(&Path::new(account_path).join("sessions"), job).is_some_and(|v| v["status"] != "idle")
}

/// Whether the terminal of a live entry among `all` has the session `job` parked.
fn parked_in(all: &[serde_json::Value], job: &serde_json::Value) -> bool {
    all.iter().any(|v| !in_background(v) && parked_job(v).is_some_and(|its| *job == its) && runs(v))
}

/// The background session the chat's conversation went on in, as the daemon
/// names it; None for a chat its terminal's process runs itself.
pub(crate) fn background_job(pid: Option<u32>, resume: Option<&str>, account_path: &str) -> Option<String> {
    let own = own_entry(&Path::new(account_path).join("sessions"), pid, resume)?;
    parked_job(&own).map(str::to_owned)
}

/// A session of the daemon that holds a conversation.
#[derive(Debug, PartialEq)]
pub(crate) struct Held {
    /// The daemon's name for it.
    pub(crate) job: String,
    /// A turn runs there, or its entry does not say.
    pub(crate) at_work: bool,
    /// A terminal that runs now went there: it is that one's.
    pub(crate) parked: bool,
}

/// The background session that runs the conversation `session` now: the CLI
/// refuses to resume it elsewhere meanwhile. One that came from it and has
/// written nothing yet counts too: a chat resumed on `session` would leave it
/// behind for good.
pub(crate) fn run_in_background(session: &str, account_path: &str) -> Option<Held> {
    let dir = Path::new(account_path).join("sessions");
    let all = entries(&dir);
    let came_from_it = |v: &serde_json::Value, job: &str, on: &str| {
        !located_transcript(account_path, v["cwd"].as_str().unwrap_or_default(), on).is_file()
            && job_record(&dir, job).is_some_and(|record| record["sessionId"] == on && record["movedFromSessionId"] == session)
    };
    all.iter().filter(|v| in_background(v) && runs(v)).find_map(|v| {
        let (job, on) = (v["jobId"].as_str()?, v["sessionId"].as_str()?);
        (on == session || came_from_it(v, job, on)).then(|| Held {
            job: job.to_owned(),
            at_work: v["status"].as_str().is_none_or(|word| crate::activity::turn_of(word) == crate::activity::Turn::Busy),
            parked: parked_in(&all, &v["jobId"]),
        })
    })
}

/// The entry of the chat's terminal's process, or, behind a launcher shim, of
/// the one that resumed its session.
fn own_entry(dir: &Path, pid: Option<u32>, resume: Option<&str>) -> Option<serde_json::Value> {
    if let Some(v) = pid.and_then(|pid| parse_session_file(&dir.join(format!("{pid}.json")))) {
        return Some(v);
    }
    let sid = resume?;
    entries(dir).into_iter().find(|v| v["sessionId"] == sid && live_chat(v))
}

/// The API error the last turn of a live session ended on — a usage limit, a
/// lost login — when the conversation's last word is such an error. That is
/// how a session is seen to have stopped on one when no `StopFailure` hook
/// was heard: one that has sat on the limit dialog since before Tonarius started.
pub fn last_api_error(pid: Option<u32>, resume: Option<&str>, cwd: &str, spawned_at_ms: u128, account_path: &str) -> Option<&'static str> {
    let path = transcript_of(pid, resume, cwd, spawned_at_ms, account_path)?;
    let v = ending(&path).api_error?;
    Some(crate::activity::api_error_kind(v["error"].as_str().unwrap_or("")))
}

/// Evidence from this process, excluding a resumed transcript's old turns.
pub(crate) fn account_health(p: &crate::pty::ActivityProbe) -> Option<crate::account_blocks::Observation> {
    let bound = p.claude_thread.as_ref()?;
    let exact = p.pid.and_then(|pid| {
        let dir = Path::new(&p.account_path).join("sessions");
        let entry = gone_on(&dir, parse_session_file(&dir.join(format!("{pid}.json")))?);
        let started = entry["startedAt"].as_u64()?;
        let thread = entry["sessionId"].as_str()?;
        (u128::from(started) >= p.spawned_at_ms && valid_thread(thread)).then(|| thread.to_owned())
    });
    let thread = {
        let mut bound = bound.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(thread) = exact {
            *bound = thread;
        }
        bound.clone()
    };
    let health = bound_account_health(&p.account_path, &p.cwd, &thread, p.spawned_at_ms)?;
    (p.account_dir.is_some() && crate::accounts::folder_identity(&p.account_path) == p.account_dir).then_some(health)
}

fn valid_thread(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
}

pub(crate) fn bound_account_health(
    account: &str,
    cwd: &str,
    thread: &str,
    spawned_at_ms: u128,
) -> Option<crate::account_blocks::Observation> {
    if !valid_thread(thread) {
        return None;
    }
    let path = located_transcript(account, cwd, thread);
    transcript_account_health(&path).filter(|o| u128::from(o.at) >= spawned_at_ms)
}

/// The transcript file of a live session, once the registry knows it.
pub fn transcript_of(pid: Option<u32>, resume: Option<&str>, cwd: &str, spawned_at_ms: u128, account_path: &str) -> Option<PathBuf> {
    let dir = Path::new(account_path).join("sessions");
    transcript_in(&registry_entry(&dir, pid, resume, cwd, spawned_at_ms)?, account_path)
}

/// `transcript_of`, but never by the folder: just started, another chat's there
/// may look like this one's until its own entry is written.
pub fn named_transcript(pid: Option<u32>, resume: Option<&str>, account_path: &str) -> Option<PathBuf> {
    transcript_in(&named_entry(&Path::new(account_path).join("sessions"), pid, resume)?, account_path)
}

fn transcript_in(entry: &serde_json::Value, account_path: &str) -> Option<PathBuf> {
    Some(located_transcript(account_path, entry["cwd"].as_str()?, entry["sessionId"].as_str()?))
}

/// The registry of the account at `account` with a chat on `session` gone into
/// the background, and its terminal showing it, or `another` in its place.
#[cfg(test)]
pub(crate) fn parked_for_test(account: &Path, session: &str, another: bool) {
    let dir = account.join("sessions");
    std::fs::create_dir_all(&dir).unwrap();
    let entry = |name: &str, more: serde_json::Value| {
        let mut v =
            serde_json::json!({ "pid": std::process::id(), "cwd": "/o/proj", "startedAt": 2000, "entrypoint": "cli", "status": "idle" });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        std::fs::write(dir.join(format!("{name}.json")), v.to_string()).unwrap();
    };
    entry("own", serde_json::json!({ "kind": "interactive", "sessionId": session, "parkedJobId": "9c89f2bf" }));
    let (mut its, mut other) = (
        serde_json::json!({ "kind": "bg", "sessionId": "a23f5b20-0000-4000-8000-000000000002", "jobId": "9c89f2bf" }),
        serde_json::json!({ "kind": "bg", "sessionId": "a0221b94-0000-4000-8000-000000000004", "jobId": "a0221b94" }),
    );
    (if another { &mut its } else { &mut other })["unwatched"] = true.into();
    entry("its", its);
    entry("other", other);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As 2.1.352 writes it: `shell` is idle with a background shell running.
    #[test]
    fn a_shell_status_is_idle_with_a_shell_running() {
        use crate::activity::{turn_of, Turn};
        let read = |status: &str| {
            let (word, at, shells) = status_of(&serde_json::json!({ "status": status, "statusUpdatedAt": 7 })).unwrap();
            (turn_of(&word), at, shells)
        };
        assert_eq!(read("shell"), (Turn::Idle, Some(7), 1));
        assert_eq!(read("idle"), (Turn::Idle, Some(7), 0));
        assert_eq!(read("busy"), (Turn::Busy, Some(7), 0));
        assert_eq!(status_of(&serde_json::json!({ "pid": 1 })), None);
    }

    /// As 2.1.358 writes them on Linux and Windows: Left on an empty composer
    /// parks the chat in a background session, and what the terminal shows is
    /// told by which one says `unwatched`.
    #[test]
    fn a_chat_gone_into_the_background_is_told_from_another_in_its_terminal() {
        let config = std::env::temp_dir().join(format!("tonarius-claude-parked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        let dir = config.join("sessions");
        std::fs::create_dir_all(&dir).unwrap();
        let account = config.to_str().unwrap();
        let (old, new, kept) =
            ("9c89f2bf-0000-4000-8000-000000000001", "a23f5b20-0000-4000-8000-000000000002", "a23f5b20-0000-4000-8000-000000000003");
        let (me, gone) = (std::process::id(), 3_999_999_556);
        let write = |name: &str, v: serde_json::Value| std::fs::write(dir.join(format!("{name}.json")), v.to_string()).unwrap();
        let own = |parked: bool| {
            let mut v = serde_json::json!({ "pid": me, "sessionId": old, "cwd": "/o/proj", "startedAt": 2000, "kind": "interactive", "entrypoint": "cli", "status": "idle" });
            if parked {
                v["parkedJobId"] = "9c89f2bf".into();
            }
            write(&me.to_string(), v);
        };
        // Both named by hand: a test has one live pid to lend.
        let background = |file: &str, pid: u32, job: &str, sid: &str, started: u64, unwatched: bool| {
            let mut v = serde_json::json!({ "pid": pid, "sessionId": sid, "cwd": "/o/proj", "startedAt": started, "kind": "bg", "entrypoint": "cli", "jobId": job, "status": "busy" });
            if unwatched {
                v["unwatched"] = true.into();
            }
            write(file, v);
        };
        let another = || another_in_view(Some(me), None, account);
        let on = || conversation_id(Some(me), None, "/o/proj", 1000, account);
        own(false);
        background("other", me, "a0221b94", "a0221b94-0000-4000-8000-000000000004", 2500, false);
        assert!(!another(), "not parked: the terminal's process is the chat");
        assert_eq!((on().as_deref(), background_job(Some(me), None, account)), (Some(old), None));

        own(true);
        assert!(another(), "its own session is not up yet, and the list is");
        assert_eq!(on().as_deref(), Some(old), "nothing says what it went on in");
        background("its", me, "9c89f2bf", new, 3000, true);
        assert!(another(), "another is watched, its own is not");
        assert_eq!(on().as_deref(), Some(new), "and the chat is read from its own all the same");
        assert_eq!(status(Some(me), None, "/o/proj", 1000, account).unwrap().0, "busy");
        assert_eq!(background_job(Some(me), None, account).as_deref(), Some("9c89f2bf"));
        // Not prompted there yet: no copy is written, and the chat is still on
        // the conversation before, to read as to resume.
        let (record, copy) = (config.join("jobs/9c89f2bf/state.json"), config.join("projects/-o-proj").join(format!("{new}.jsonl")));
        std::fs::create_dir_all(record.parent().unwrap()).unwrap();
        std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
        let moved = serde_json::json!({ "sessionId": new, "resumeSessionId": new, "movedFromSessionId": old });
        std::fs::write(&record, moved.to_string()).unwrap();
        assert_eq!((another(), on().as_deref()), (true, Some(old)));
        assert_eq!(status(Some(me), None, "/o/proj", 1000, account).unwrap().0, "busy", "its state is the background session's");
        let held = |parked| Some(Held { job: "9c89f2bf".into(), at_work: true, parked });
        assert_eq!(run_in_background(old, account), held(true), "to be ended before the chat resumes, but for its terminal");
        // `/clear` before any prompt: on a conversation of its own.
        background("its", me, "9c89f2bf", kept, 3000, true);
        assert_eq!((on().as_deref(), run_in_background(old, account)), (Some(kept), None));
        background("its", me, "9c89f2bf", new, 3000, true);
        // The file comes first, the conversation after it.
        let line = |id: &str| format!("{{\"type\":\"user\",\"uuid\":\"{id}\"}}\n");
        let (one, two) = (line("11111111-0000-4000-8000-000000000001"), line("11111111-0000-4000-8000-000000000002"));
        std::fs::write(copy.with_file_name(format!("{old}.jsonl")), format!("{one}{two}")).unwrap();
        for part in ["{}\n", one.as_str()] {
            std::fs::write(&copy, part).unwrap();
            assert_eq!(on().as_deref(), Some(old), "not whole yet: {part}");
        }
        std::fs::write(&copy, format!("{{}}\n{one}{two}")).unwrap();
        assert_eq!((on().as_deref(), run_in_background(old, account)), (Some(new), None), "the copy is there");
        std::fs::remove_file(&record).unwrap();
        background("its", me, "9c89f2bf", new, 3000, false);
        assert!(!another(), "back in it");
        // `/clear` there: another conversation of the same session.
        background("its", me, "9c89f2bf", kept, 3000, false);
        assert_eq!((another(), on().as_deref()), (false, Some(kept)));
        assert_eq!(run_in_background(kept, account), held(true));
        own(false);
        assert_eq!(run_in_background(kept, account), held(false), "no terminal of now has it parked");
        own(true);
        assert_eq!(run_in_background(old, account), None, "the terminal's own process is no background session");

        // Its process ended and another took it up: the dead one's entry stays.
        background("dead", gone, "9c89f2bf", new, 9000, false);
        assert_eq!(on().as_deref(), Some(kept));
        // Put to rest by the daemon: its record says what it would take up.
        background("its", gone, "9c89f2bf", kept, 3000, false);
        assert!(another());
        std::fs::create_dir_all(config.join("jobs/9c89f2bf")).unwrap();
        let record = serde_json::json!({ "sessionId": old, "resumeSessionId": kept, "cwd": "/o/proj", "state": "idle" });
        std::fs::write(config.join("jobs/9c89f2bf/state.json"), record.to_string()).unwrap();
        assert_eq!(on().as_deref(), Some(kept));
        // The daemon's sessions in the folder are no chat's by the folder alone.
        std::fs::remove_file(dir.join(format!("{me}.json"))).unwrap();
        assert_eq!(conversation_id(Some(999), None, "/o/proj", 1000, account), None);
        let _ = std::fs::remove_dir_all(&config);
    }

    /// What the person opened from the list goes on when the chat is back, and
    /// holds the PC for as long as its turn does.
    #[test]
    fn a_turn_in_another_background_session_is_seen_until_it_says_idle() {
        let config = std::env::temp_dir().join(format!("tonarius-claude-others-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        let own = "9c89f2bf-0000-4000-8000-000000000001";
        let (dir, account) = (config.join("sessions"), config.to_str().unwrap());
        let at_work = || others_at_work(None, Some(own), account);
        let say = |file: &str, key: &str, value: serde_json::Value| {
            let path = dir.join(format!("{file}.json"));
            let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            v[key] = value;
            std::fs::write(path, v.to_string()).unwrap();
        };
        for in_view in [true, false] {
            parked_for_test(&config, own, in_view);
            assert!(!at_work(), "at rest, both");
            say("its", "status", "busy".into());
            assert!(!at_work(), "the chat's own turn is the chat's");
            for word in ["busy", "waiting", "shell"] {
                say("other", "status", word.into());
                assert!(at_work(), "{in_view}: {word}");
            }
            say("other", "status", serde_json::Value::Null);
            assert!(at_work(), "{in_view}: it does not say");
            say("other", "spare", true.into());
            assert!(!at_work(), "kept ready, nobody's");
        }
        // Another terminal's, which counts it itself; and one before any Left.
        parked_for_test(&config, own, false);
        say("other", "status", "busy".into());
        let theirs = serde_json::json!({ "pid": std::process::id(), "kind": "interactive", "entrypoint": "cli", "sessionId": "x", "parkedJobId": "a0221b94" });
        std::fs::write(dir.join("theirs.json"), theirs.to_string()).unwrap();
        assert!(!at_work());
        std::fs::remove_file(dir.join("theirs.json")).unwrap();
        assert!(at_work());
        say("own", "parkedJobId", "".into());
        assert!(!at_work());
        let _ = std::fs::remove_dir_all(&config);
    }

    /// A version that writes no word of what a terminal shows holds nothing, and
    /// an entry a reboot left behind is not taken for a session by its pid.
    #[test]
    fn an_entry_says_no_more_than_it_holds() {
        let config = std::env::temp_dir().join(format!("tonarius-claude-entries-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&config);
        let own = "9c89f2bf-0000-4000-8000-000000000001";
        let another = || another_in_view(None, Some(own), config.to_str().unwrap());
        parked_for_test(&config, own, true);
        assert!(another());
        std::fs::remove_file(config.join("sessions/its.json")).unwrap();
        assert!(another(), "deleted from the list");
        std::fs::remove_file(config.join("sessions/other.json")).unwrap();
        assert!(!another(), "nothing of a daemon's at all");
        let _ = std::fs::remove_dir_all(&config);
        let me = std::process::id();
        let entry = |start: serde_json::Value| runs(&serde_json::json!({ "pid": me, "procStart": start }));
        assert!(entry(serde_json::Value::Null) && entry("12345".into()) && entry("soon".into()));
        if let Some(created) = crate::procs::created_ms(me) {
            let filetime = |ms: u64| (ms * 10_000 + 116_444_736_000_000_000).to_string();
            assert!(entry(filetime(created).into()));
            assert!(!entry(filetime(created - 60_000).into()), "the pid is another's now");
        }
    }

    #[test]
    fn only_a_terminal_sessions_registry_entry_can_be_a_chats() {
        let dir = std::env::temp_dir().join(format!("tonarius-claude-registry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let entry = |pid: u32, sid: &str, entrypoint: Option<&str>, updated: u64| {
            let mut v = serde_json::json!({ "pid": pid, "sessionId": sid, "cwd": "E:\\p", "startedAt": 2000, "updatedAt": updated, "kind": "interactive" });
            if let Some(e) = entrypoint {
                v["entrypoint"] = e.into();
            }
            std::fs::write(dir.join(format!("{pid}.json")), v.to_string()).unwrap();
        };
        let found = |pid: u32, resume: Option<&str>| {
            registry_entry(&dir, Some(pid), resume, "E:\\p", 1000).map(|v| v["sessionId"].as_str().unwrap_or("").to_string())
        };
        // Each newer than any chat's, so each would win going by the time.
        for (pid, entrypoint) in
            [(101, Some("sdk-cli")), (102, Some("sdk-py")), (103, Some("sdk-ts")), (104, Some("claude-vscode")), (105, None)]
        {
            entry(pid, &format!("other-{pid}"), entrypoint, 9000);
        }
        assert_eq!(found(999, None), None, "none of them is this chat, whose entry is yet to come");
        // The shim's case: the one live terminal session in the folder.
        let me = std::process::id();
        entry(me, "a-chat", Some("cli"), 3000);
        assert_eq!(found(999, None).as_deref(), Some("a-chat"), "the shim's case still finds a terminal session's");
        assert_eq!(found(101, None).as_deref(), Some("other-101"), "its own pid is an exact answer");
        // An entry a killed session left behind is nobody's. (Pids no process
        // has: a low one may be a thread of this test binary, which `kill -0`
        // takes.)
        entry(3_999_999_555, "dead-chat", Some("cli"), 8000);
        assert_eq!(found(999, None).as_deref(), Some("a-chat"));

        // A helper opened as a chat, behind a shim: what it resumes is exact,
        // while its process is there and is a terminal session's. A run that
        // is over leaves its entry, and a session of the SDK's has the same id.
        entry(3_999_999_444, "promoted", Some("cli"), 3500);
        assert_eq!(found(999, Some("promoted")).as_deref(), Some("a-chat"), "its run is over: the entry is nobody's");
        assert_eq!(found(999, Some("gone")).as_deref(), Some("a-chat"), "a resume that took another id goes by the rest");
        let mut other = if cfg!(windows) {
            std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap()
        } else {
            std::process::Command::new("sleep").arg("30").spawn().unwrap()
        };
        entry(other.id(), "promoted", Some("sdk-cli"), 3500);
        assert_eq!(found(999, Some("promoted")).as_deref(), Some("a-chat"), "a background helper's is not a chat's");
        entry(other.id(), "promoted", Some("cli"), 3500);
        assert_eq!(found(999, Some("promoted")).as_deref(), Some("promoted"), "live, and a terminal session's: exact");

        // Two live terminal sessions in the folder: neither is surely this
        // chat's, and one's status must not stand for the other's.
        entry(other.id(), "another-chat", Some("cli"), 9500);
        assert_eq!(found(999, None), None, "two candidates: not known");
        assert_eq!(found(me, None).as_deref(), Some("a-chat"), "by its own pid it is still found");
        let _ = other.kill();
        let _ = other.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
