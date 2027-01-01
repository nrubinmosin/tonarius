//! What agents have spawned, kept past the rows: a helper deleted when its
//! work was done leaves nothing in `tonarius_session_list`, and the next run that
//! means to repeat it — same model, account, prompt — has nothing to go by.
//! One JSON line per spawn and one per end in `<data>/agents.jsonl`, read
//! back by `tonarius_run_list`. An agent's call waits for its line, so nothing
//! here is flushed to disk under the lock: a power cut takes the last lines
//! at most, and the cut to the newest half is flushed beside it (`trim`).

use serde::Serialize;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Past this many lines the file is cut to its newest half (`trim`).
const MAX_LINES: usize = 2000;
/// How much of an opening prompt is kept: enough to tell runs apart and to
/// see what a slash command was given.
const PROMPT_CHARS: usize = 300;
/// How much of a gone session's last message is kept.
const LAST_CHARS: usize = 3000;
fn file() -> PathBuf {
    crate::paths::data_dir().join("agents.jsonl")
}

fn lock() -> &'static Mutex<()> {
    static L: Mutex<()> = Mutex::new(());
    &L
}

/// A spawn as it is written down.
pub struct Spawn<'a> {
    pub id: &'a str,
    pub parent: &'a str,
    pub parent_name: Option<String>,
    pub folder: &'a str,
    pub provider: &'a str,
    pub account: &'a str,
    pub settings: &'a Value,
    pub name: Option<String>,
    pub prompt: &'a str,
    pub auto_delete: bool,
    /// Runs with no terminal and no row (background/).
    pub background: bool,
}

pub fn spawned(s: &Spawn) {
    let prompt: String = s.prompt.chars().take(PROMPT_CHARS).collect();
    append(
        &file(),
        json!({
            "at": now(),
            "event": "spawn",
            "id": s.id,
            "parent": s.parent,
            "parentName": s.parent_name,
            "folder": s.folder,
            "provider": s.provider,
            "account": s.account,
            "settings": s.settings,
            "name": s.name,
            "prompt": prompt,
            "autoDelete": s.auto_delete,
            "background": s.background,
        }),
    );
}

/// What a spawned session leaves behind as it goes: its transcript, which
/// holds the whole opening prompt, and its last word, cut to LAST_CHARS.
pub fn left(id: &str, transcript: Option<&str>, last: Option<&str>) {
    let last: Option<String> = last.map(|t| t.chars().take(LAST_CHARS).collect());
    append(&file(), json!({ "at": now(), "event": "left", "id": id, "transcript": transcript, "last": last }));
}

/// How a run the person took over as their own chat ended (agents/handover.rs):
/// the line a history's lineage stops at, as its spawner's claim on it did, for
/// as long as the log keeps it.
pub const TAKEN_OVER: &str = "taken over by the person";

/// A spawned session's row is gone: `deleted` (by its agent or by hand),
/// `auto-deleted`, or `TAKEN_OVER`.
pub fn ended(id: &str, how: &str) {
    append(&file(), json!({ "at": now(), "event": "end", "id": id, "how": how }));
}

/// UTC, as `tonarius_session_list` gives its times (background/types.rs `iso`).
fn now() -> String {
    jiff::Timestamp::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A moment as the history gives it: UTC, a line written with an offset of its
/// own too; as written, should it not read.
fn utc(at: &str) -> String {
    at.parse::<jiff::Timestamp>().map(|t| t.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()).unwrap_or_else(|_| at.to_string())
}

fn append(path: &Path, line: Value) {
    let full = {
        let _held = lock().lock().unwrap_or_else(|e| e.into_inner());
        let written = crate::secret::append_private(path).and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = written {
            crate::log::warn("agents", &format!("could not write {}: {e}", path.display()));
        }
        std::fs::read(path).is_ok_and(|text| lines_of(&text) > MAX_LINES)
    };
    // One at a time; a file still too long is cut after a later line.
    if full && !TRIMMING.swap(true, Ordering::AcqRel) {
        let path = path.to_path_buf();
        let started = std::thread::Builder::new().name("run-history".into()).spawn(move || {
            if let Err(e) = trim(&path) {
                crate::log::warn("agents", &format!("could not trim {}: {e}", path.display()));
            }
            TRIMMING.store(false, Ordering::Release);
        });
        if started.is_err() {
            TRIMMING.store(false, Ordering::Release);
        }
    }
}

static TRIMMING: AtomicBool = AtomicBool::new(false);

fn lines_of(text: &[u8]) -> usize {
    text.iter().filter(|b| **b == b'\n').count()
}

/// Cuts the file at `path` to its newest `MAX_LINES / 2` lines. They are on
/// disk under another name before they take this one, so that a power cut
/// leaves the whole history or its newest half; and a drive can take half a
/// minute over that, so it is done with the lock let go. The lines written
/// meanwhile are added under it.
fn trim(path: &Path) -> std::io::Result<()> {
    let text = {
        let _held = lock().lock().unwrap_or_else(|e| e.into_inner());
        std::fs::read(path)?
    };
    let over = lines_of(&text).saturating_sub(MAX_LINES / 2);
    let start = text.iter().enumerate().filter(|(_, b)| **b == b'\n').nth(over.wrapping_sub(1)).map_or(0, |(at, _)| at + 1);
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = path.with_file_name(format!("{name}.{}.tmp", crate::secret::random_hex(8)));
    let mut file = crate::secret::create_private(&tmp)?;
    let cut = file.write_all(&text[start..]).and_then(|()| crate::secret::flush(&file, path)).and_then(|()| {
        let _held = lock().lock().unwrap_or_else(|e| e.into_inner());
        let now = std::fs::read(path)?;
        // Moved aside meanwhile, or changed by hand: what is there stays.
        let since = now.strip_prefix(text.as_slice()).ok_or_else(|| std::io::Error::other("it changed meanwhile"))?;
        file.write_all(since)?;
        // Closed before the rename, which Windows refuses for a file held open.
        drop(file);
        std::fs::rename(&tmp, path)
    });
    if cut.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    cut
}

/// One past run: the spawn with its end, if it has ended.
#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub id: String,
    pub at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub how: Option<String>,
    pub parent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_name: Option<String>,
    pub folder: String,
    pub provider: String,
    pub account: String,
    pub settings: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub prompt: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_delete: bool,
    /// From `left`: see there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transcript: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<String>,
}

/// Past runs, newest first, those with `q` in their name, folder, account,
/// id, prompt or parent's name.
pub fn runs(q: Option<&str>) -> Vec<Run> {
    let _held = lock().lock().unwrap_or_else(|e| e.into_inner());
    runs_in(&file(), q)
}

fn runs_in(path: &Path, q: Option<&str>) -> Vec<Run> {
    // A power cut can leave its last line cut anywhere, within a character too.
    let text = std::fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let mut runs: Vec<Run> = Vec::new();
    for v in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
        let opt = |k: &str| v[k].as_str().map(str::to_owned);
        match v["event"].as_str() {
            Some("spawn") => runs.push(Run {
                id: s("id"),
                at: utc(&s("at")),
                ended: None,
                how: None,
                parent: s("parent"),
                parent_name: opt("parentName"),
                folder: s("folder"),
                provider: s("provider"),
                account: s("account"),
                settings: v["settings"].clone(),
                name: opt("name"),
                prompt: s("prompt"),
                auto_delete: v["autoDelete"].as_bool().unwrap_or(false),
                transcript: None,
                last: None,
            }),
            Some("left") => {
                let id = s("id");
                if let Some(run) = runs.iter_mut().rev().find(|r| r.id == id && r.ended.is_none()) {
                    run.transcript = opt("transcript");
                    run.last = opt("last");
                }
            }
            Some("end") => {
                let id = s("id");
                if let Some(run) = runs.iter_mut().rev().find(|r| r.id == id && r.ended.is_none()) {
                    run.ended = opt("at").map(|at| utc(&at));
                    run.how = opt("how");
                }
            }
            _ => {}
        }
    }
    let q = q.map(str::trim).filter(|q| !q.is_empty()).map(str::to_lowercase);
    if let Some(q) = q {
        runs.retain(|r| {
            r.name
                .iter()
                .chain(r.parent_name.iter())
                .chain([&r.folder, &r.account, &r.id, &r.prompt])
                .any(|f| f.to_lowercase().contains(&q))
        });
    }
    // All of them, newest first: whose each is, and how many a caller gets, are
    // the caller's to settle (mcp/dispatch.rs `run_list`), and a run cut here
    // would cut the lineage that tells whose the later ones are. The file
    // itself is kept to MAX_LINES.
    runs.reverse();
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_is_given_in_utc_whatever_offset_it_was_written_with() {
        assert_eq!(utc("2026-11-04T18:05:02+07:00"), "2026-11-04T11:05:02Z");
        assert_eq!(utc("2026-11-04T11:05:02Z"), "2026-11-04T11:05:02Z");
        assert_eq!(utc("t"), "t", "as written, should it not read");
        assert!(now().ends_with('Z'));
    }

    #[test]
    fn runs_fold_their_ends_and_come_newest_first() {
        let path = std::env::temp_dir().join(format!("tonarius-agentlog-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let settings = json!({ "model": "sonnet" });
        for (id, folder, prompt) in [("a1", "C:\\work\\hh", "/hh-process"), ("a2", "C:\\work\\tonarius", "fix the build")] {
            append(
                &path,
                json!({ "at": "t", "event": "spawn", "id": id, "parent": "p", "folder": folder,
                "provider": "claude", "account": "team", "settings": settings, "prompt": prompt }),
            );
        }
        append(&path, json!({ "at": "t2", "event": "left", "id": "a1", "transcript": "t.jsonl", "last": "done" }));
        append(&path, json!({ "at": "t2", "event": "end", "id": "a1", "how": "deleted" }));
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"not json\n").unwrap();

        let all = runs_in(&path, None);
        assert_eq!(all.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a2", "a1"]);
        assert_eq!(all[1].how.as_deref(), Some("deleted"));
        assert_eq!((all[1].transcript.as_deref(), all[1].last.as_deref()), (Some("t.jsonl"), Some("done")));
        assert_eq!(all[0].ended, None);
        let hh = runs_in(&path, Some("HH-"));
        assert_eq!(hh.len(), 1, "the prompt and the folder are searched, any case");
        assert_eq!(hh[0].settings["model"], "sonnet");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_lookup_gives_every_run_for_the_caller_to_filter_and_limit() {
        let path = std::env::temp_dir().join(format!("tonarius-agentlog-all-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        for i in 0..45 {
            append(&path, json!({ "event": "spawn", "id": format!("r{i}"), "at": "2026-11-09T10:00:00Z", "parent": "p", "prompt": "go" }));
        }
        let runs = runs_in(&path, None);
        assert_eq!(runs.len(), 45, "none cut before whose they are is known");
        assert_eq!(runs[0].id, "r44", "newest first");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_full_file_keeps_its_newest_half() {
        let path = std::env::temp_dir().join(format!("tonarius-agentlog-trim-{}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let lines: String = (0..MAX_LINES).map(|i| format!("{}\n", json!({ "n": i }))).collect();
        crate::secret::write_private(&path, lines.as_bytes()).unwrap();
        let slow = crate::secret::flushes::hold(&path);
        append(&path, json!({ "n": "full" }));
        slow.wait();
        // The drive takes its time over the half kept: the next line does not
        // wait for it, and is not lost to it.
        append(&path, json!({ "n": "meanwhile" }));
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), MAX_LINES + 2, "whole until the half is on disk");
        drop(slow);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while TRIMMING.load(Ordering::Acquire) && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        let kept: Vec<Value> = text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap()["n"].clone()).collect();
        assert_eq!(kept.len(), MAX_LINES / 2 + 1);
        assert_eq!(kept[0], json!(MAX_LINES / 2 + 1));
        assert_eq!(kept[MAX_LINES / 2 - 1..], [json!("full"), json!("meanwhile")]);
        let _ = std::fs::remove_file(&path);
    }

    /// A line a power cut left half written, within a character, costs that
    /// line alone.
    #[test]
    fn a_line_cut_within_a_character_leaves_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.jsonl");
        append(&path, json!({ "event": "spawn", "id": "a", "at": "t", "prompt": "go" }));
        let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
        file.write_all(&"{\"event\":\"spawn\",\"prompt\":\"é".as_bytes()[..28]).unwrap();
        assert_eq!(runs_in(&path, None).len(), 1);
    }
}
