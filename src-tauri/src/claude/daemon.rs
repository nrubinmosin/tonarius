//! Claude Code's background daemon, as far as a chat meets it: Left on an empty
//! composer hands the chat's conversation to a session there
//! (session/registry.rs), which outlives the chat's terminal, and Tonarius.

use crate::provider::Provider;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long `claude stop` may take. It came back in a twentieth of a second on
/// 2.1.358, and a chat's start waits for it.
const STOP_FOR: Duration = Duration::from_secs(10);
/// How long the session's entry may stay after it: seconds, on 2.1.358.
const GONE_FOR: Duration = Duration::from_secs(8);

/// How long a terminal a chat's start has just ended may still read as running.
const LEFT_FOR: Duration = Duration::from_secs(1);

/// Why a chat that is about to resume the conversation `session` cannot, in
/// words for its person: it goes on in the background with an answer under way,
/// which taking it back would cut off, or in another terminal. None where it
/// can, `take_back` first.
pub(crate) fn goes_on_elsewhere(chat: &str, account_path: &str, session: &str) -> Option<&'static str> {
    let why = goes_on_elsewhere_in(account_path, session, LEFT_FOR);
    let held = why.and_then(|_| crate::claude::session::run_in_background(session, account_path));
    let mut left = LEFT_AT_WORK.lock().unwrap_or_else(|e| e.into_inner());
    left.retain(|(of, ..)| of != chat);
    left.extend(held.filter(|held| held.at_work && !held.parked).map(|held| (chat.into(), account_path.into(), held.job)));
    why
}

/// The chats last refused a start for an answer under way in the background,
/// each with its account and the background session's job.
static LEFT_AT_WORK: Mutex<Vec<(String, String, String)>> = Mutex::new(Vec::new());

/// How many of those answers are still under way: their chats do not run, so no
/// session of Tonarius's holds the PC for them (power/targets.rs `add_open`).
pub(crate) fn answers_left() -> usize {
    let left = LEFT_AT_WORK.lock().unwrap_or_else(|e| e.into_inner());
    let left = left.iter();
    // Those of its own fixtures alone.
    #[cfg(test)]
    let left = left.filter(|(chat, ..)| crate::agents::sweep_includes(chat));
    left.filter(|(_, account, job)| crate::claude::session::job_at_work(job, account)).count()
}

fn goes_on_elsewhere_in(account_path: &str, session: &str, left_for: Duration) -> Option<&'static str> {
    let deadline = Instant::now() + left_for;
    loop {
        let held = crate::claude::session::run_in_background(session, account_path)?;
        if !held.parked {
            return held.at_work.then_some(
                "Claude Code is still at work on this conversation, in a background session. Start the chat again once the answer is \
                 there, or stop that session in Claude Code's list of agents (Left on an empty prompt in another chat of the account).",
            );
        }
        if Instant::now() >= deadline {
            return Some(
                "This conversation is open in another terminal, as one of Claude Code's background sessions. Close it there, then start \
                 the chat again.",
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Ends the background session that still runs the conversation `session`,
/// which a chat's start is about to resume: Claude Code refuses to resume it
/// from under it, and the pane would come up on a dead CLI. Not one that a turn
/// or another terminal has taken up since `goes_on_elsewhere`. Where it does not
/// work the start goes on, and the CLI says itself what is in the way.
pub(crate) fn take_back(account_path: &str, session: &str) {
    take_back_by(account_path, session, GONE_FOR, |job| {
        let (exe, _on_version, prefix) = crate::cli::for_account(Provider::Claude, account_path, None)?;
        let mut cmd = std::process::Command::new(exe);
        cmd.args(prefix).args(["stop", job]).current_dir(account_path);
        cmd.env("CLAUDE_CONFIG_DIR", account_path).env("DISABLE_AUTOUPDATER", "1");
        crate::pty::clean_env(&mut cmd);
        crate::cli::probe::run_within(cmd, "claude stop", STOP_FOR)
    });
}

fn take_back_by(account_path: &str, session: &str, gone_for: Duration, stop: impl Fn(&str) -> Result<(Option<i32>, String), String>) {
    let job = || crate::claude::session::run_in_background(session, account_path);
    let Some(held) = job() else { return };
    if held.at_work || held.parked {
        crate::log::warn("claude", "a background session has just taken up a chat's conversation; it is left at it");
        return;
    }
    let held = held.job;
    // Its name goes on a command line, and comes from a file.
    if held.is_empty() || !held.bytes().all(|c| c.is_ascii_alphanumeric()) {
        crate::log::warn("claude", "a background session holds a chat's conversation, under a name Tonarius does not know");
        return;
    }
    let why = match stop(&held) {
        Ok((Some(0), _)) => {
            let deadline = Instant::now() + gone_for;
            while job().is_some() {
                if Instant::now() >= deadline {
                    crate::log::warn("claude", "a background session was still there after claude stop; the chat starts all the same");
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            crate::log::info("claude", "ended the background session a chat's conversation was in, to resume it");
            return;
        }
        // Not what it printed, which may be the person's.
        Ok((code, _)) => format!("it ended with {code:?}"),
        Err(why) => why,
    };
    crate::log::warn("claude", &format!("claude stop did not end the background session a chat resumes from: {why}"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn a_conversation_the_daemon_runs_is_taken_back_before_it_is_resumed() {
        let account = std::env::temp_dir().join(format!("tonarius-claude-daemon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&account);
        std::fs::create_dir_all(account.join("sessions")).unwrap();
        let session = "a23f5b20-0000-4000-8000-000000000002";
        let file = account.join("sessions/1.json");
        let entry = |kind: &str, job: &str| {
            let v = serde_json::json!({ "pid": std::process::id(), "sessionId": session, "kind": kind, "entrypoint": "cli", "jobId": job, "status": "idle" });
            std::fs::write(&file, v.to_string()).unwrap();
        };
        let path = account.to_str().unwrap();
        let stopped = RefCell::new(Vec::new());
        let ends = |job: &str| {
            stopped.borrow_mut().push(job.to_owned());
            let _ = std::fs::remove_file(&file);
            Ok((Some(0), String::new()))
        };
        take_back_by(path, session, GONE_FOR, ends);
        entry("interactive", "9c89f2bf");
        take_back_by(path, session, GONE_FOR, ends);
        entry("bg", "--help");
        take_back_by(path, session, GONE_FOR, ends);
        assert!(stopped.borrow().is_empty(), "nothing of the daemon's to end, or nothing to name it by");
        entry("bg", "9c89f2bf");
        take_back_by(path, "another", GONE_FOR, ends);
        assert!(stopped.borrow().is_empty(), "another conversation's");
        take_back_by(path, session, GONE_FOR, ends);
        assert_eq!(*stopped.borrow(), ["9c89f2bf"]);
        // At work, or another terminal's: left at it, and the person told.
        let elsewhere = || goes_on_elsewhere_in(path, session, Duration::ZERO);
        entry("bg", "9c89f2bf");
        assert_eq!(elsewhere(), None);
        let mut busy: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let words = [("busy".into(), true), ("waiting".into(), false), ("shell".into(), false), ("idle".into(), false)];
        for (word, at_work) in words.into_iter().chain([(serde_json::Value::Null, true)]) {
            busy["status"] = word.clone();
            std::fs::write(&file, busy.to_string()).unwrap();
            assert_eq!(elsewhere().is_some_and(|why| why.contains("still at work")), at_work, "{word}");
            if at_work {
                take_back_by(path, session, GONE_FOR, ends);
            }
        }
        let theirs = serde_json::json!({ "pid": std::process::id(), "kind": "interactive", "entrypoint": "cli", "sessionId": "x", "parkedJobId": "9c89f2bf" });
        std::fs::write(account.join("sessions/2.json"), theirs.to_string()).unwrap();
        assert!(elsewhere().is_some_and(|why| why.contains("another terminal")));
        take_back_by(path, session, GONE_FOR, ends);
        assert_eq!(stopped.borrow().len(), 1, "neither was stopped");
        std::fs::remove_file(account.join("sessions/2.json")).unwrap();
        // Refused, or never gone: the start goes on.
        entry("bg", "9c89f2bf");
        take_back_by(path, session, Duration::ZERO, |_| Ok((Some(1), String::new())));
        take_back_by(path, session, Duration::ZERO, |_| Ok((Some(0), String::new())));
        take_back_by(path, session, Duration::ZERO, |_| Err("no CLI".into()));
        assert!(file.exists());
        let _ = std::fs::remove_dir_all(&account);
    }
}
