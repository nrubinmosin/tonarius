//! The native window's chat list on disk: `<data>/window/chats.json`, the
//! only copy of the person's chats, boards and sidebar. Everything that can
//! lose it is answered here:
//!
//! - It has a file of its own, which nothing else writes: the window's
//!   place is `<data>/window-state.json` (desktop/window_state.rs), and
//!   neither is ever read as the other.
//! - A file that is there and cannot be read (shared, denied) is no list:
//!   the window is told (`readError`), writes nothing over it, and asks
//!   again for Retry or on the next start.
//! - If the JSON or list shape is invalid, an environment catalog stays
//!   in place for Retry. This PC sets its list aside under a name of its
//!   own (`chats.unreadable-<stamp>.json`) before starting empty.
//!   One that reads but not all of it (another
//!   version, a chat of a CLI this build does not know; tonarius_window's
//!   `WindowState::read`) is copied as it was (`chats.kept-<stamp>.json`)
//!   before the window, which reads what it can, writes over it.
//! - It is written synced (`secret::write_private_synced`): a power cut
//!   leaves the old file or the new one whole, never the name on a zeroed
//!   file; the data dir is synced once per run before the first write is
//!   acknowledged, whoever made the window's folder in it (`sync_parent_once`:
//!   on Unix the single instance's lock makes it at start, so the writer
//!   often finds it there and would never have synced its entry).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tonarius_window::state::{Lost, WindowState};

/// The window's folder in the data dir (paths.rs `OWN_NAMES`): the chat
/// list and the copies kept of it.
pub(crate) const DIR: &str = "window";
const FILE: &str = "chats.json";
const LOSS: &str = "chats.loss.json";
/// The largest chat list read, and so the largest written: far past any real
/// one, short of a file that is not one being read whole.
const MAX: u64 = 64 << 20;

/// Whether a file in `DIR` is of Tonarius's making, by its name: the list, or what
/// `fresh_name` gives.
pub(crate) fn is_own(name: &str) -> bool {
    name == FILE || name == LOSS || ["kept", "unreadable"].iter().any(|what| is_copy(name, what))
}

fn is_copy(name: &str, what: &str) -> bool {
    use crate::uninstall::{digits, hex};
    let stamp = name.strip_prefix("chats.").and_then(|name| name.strip_prefix(what)?.strip_prefix('-')?.strip_suffix(".json"));
    stamp.and_then(|stamp| stamp.split_once('-')).is_some_and(|(secs, id)| digits(secs) && hex(id, 6))
}

/// The chat list's file in the data dir `data`.
pub(super) fn file(data: &Path) -> PathBuf {
    data.join(DIR).join(FILE)
}

/// Whether `v` is a chat list: an object with folders or boards.
fn is_chat_list(v: &Value) -> bool {
    v.as_object().is_some_and(|o| o.contains_key("folders") || o.contains_key("boards"))
}

/// A file's bytes; None where there is none.
fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MAX + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX {
        return Err(io::Error::other(format!("over {MAX} bytes")));
    }
    Ok(Some(bytes))
}

/// Read the durable launch records without the repair side effects of the
/// window's initial load.
pub(crate) fn saved_launches(data: &Path) -> Result<WindowState, String> {
    saved(&file(data)).map(|(state, _)| state)
}

fn saved(file: &Path) -> Result<(WindowState, Lost), String> {
    let Some(bytes) = read(file).map_err(|why| why.to_string())? else { return Ok(Default::default()) };
    let value = serde_json::from_slice(&bytes).map_err(|why| format!("The saved chat list is unreadable: {why}"))?;
    WindowState::read(&value).ok_or_else(|| "The saved chat list is unreadable".into())
}

/// `saved_launches` for one that must miss no folder (src/uninstall.rs): an
/// error where anything in the list did not read, and where a copy put aside
/// beside it may name a folder that the list lost.
pub(crate) fn all_launches(data: &Path) -> Result<WindowState, String> {
    let (state, lost) = saved(&file(data))?;
    if lost.any() {
        return Err(format!("The saved chat list did not all read: {}", lost.words()));
    }
    let entries = match std::fs::read_dir(data.join(DIR)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(state),
        entries => entries.map_err(|e| e.to_string())?,
    };
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let whole = || saved(&entry.path()).is_ok_and(|(_, lost)| lost.folders + lost.chats + lost.twice == 0);
        if is_copy(&name, "unreadable") || (is_copy(&name, "kept") && !whole()) {
            return Err(format!("{name} was put aside, as it did not all read"));
        }
    }
    Ok(state)
}

/// The window's folder, made private where it is not there yet, and then
/// synced into its parent: a file synced into a folder whose own entry is
/// not could still be lost with the folder after a power cut (Unix; see
/// `secret::sync_dir`). A folder that is there is synced into its parent too,
/// once per run (`sync_parent_once`): the single instance made it at start
/// (desktop/single.rs) and synced nothing, and a run that finds it there
/// could not tell that from one that was synced.
fn make_dir(dir: &Path) -> io::Result<()> {
    if !dir.is_dir() {
        crate::secret::private_dir(dir)?;
    }
    sync_parent_once(dir)
}

/// The parents already synced this run.
static SYNCED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Syncs the folder `dir` is in, the first time this run it is asked of that
/// folder and until it succeeds: its entry for `dir` is what a power cut
/// could take with the chat list inside. Windows has no call for a folder
/// (`secret::sync_dir`): NTFS journals the creation of a folder, so it is
/// whole or absent after a crash, and nothing is left to do here.
fn sync_parent_once(dir: &Path) -> io::Result<()> {
    let Some(parent) = dir.parent() else { return Ok(()) };
    let mut synced = SYNCED.lock().unwrap_or_else(|e| e.into_inner());
    if synced.iter().any(|p| p == parent) {
        return Ok(());
    }
    crate::secret::sync_dir(parent)?;
    synced.push(parent.to_owned());
    Ok(())
}

/// A name in `dir` for `what` (`kept`, `unreadable`) no file has yet.
fn fresh_name(dir: &Path, what: &str) -> PathBuf {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    dir.join(format!("chats.{what}-{secs}-{}.json", crate::secret::random_hex(3)))
}

#[derive(Default, Deserialize, Serialize)]
struct Loss {
    /// Also the identity of this notice. Empty if the marker itself did not read.
    copy: String,
    /// Why a list that read in part was copied, or None if it was put aside whole.
    what: Option<String>,
    acknowledged: bool,
}

impl Loss {
    fn read(dir: &Path) -> Option<Self> {
        match crate::secret::read_private(&dir.join(LOSS), 128 << 10) {
            Ok(None) => None,
            Ok(Some(bytes)) => Some(serde_json::from_slice(&bytes).unwrap_or_default()),
            Err(_) => Some(Self::default()),
        }
    }

    fn write(&self, dir: &Path) -> io::Result<()> {
        sync_parent_once(dir)?;
        crate::secret::write_private_synced(&dir.join(LOSS), &serde_json::to_vec(self)?)
    }

    fn show(&self, answer: &mut Value) {
        if self.acknowledged {
            answer["lossAcknowledged"] = json!(true);
            return;
        }
        answer["lossMark"] = json!(self.copy);
        if let Some(what) = &self.what {
            answer["kept"] = json!(self.copy);
            answer["keptReason"] = json!(what);
        } else if !self.copy.is_empty() {
            answer["aside"] = json!(self.copy);
        }
    }
}

/// Reads and acknowledgments share a lock. An OK for one notice cannot clear a
/// newer notice, and a repair cannot replace the list before its loss is recorded.
pub(super) fn call(data: &Path, guest: bool, args: &Value) -> Result<Value, String> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(copy) = args.get("acknowledgeLoss").and_then(Value::as_str) {
        let dir = data.join(DIR);
        if let Some(mut loss) = Loss::read(&dir) {
            if loss.copy != copy {
                return Err("The notice has changed. Read the chat list again.".into());
            }
            if !loss.acknowledged {
                loss.acknowledged = true;
                loss.write(&dir).map_err(|e| e.to_string())?;
            }
        }
        return Ok(Value::Null);
    }
    Ok(if guest { load_guest(data) } else { load(data) })
}

/// `window_state`'s answer (tonarius_window's `cmd::WINDOW_STATE`) for the data
/// dir `data`.
pub(super) fn load(data: &Path) -> Value {
    load_for(data, false)
}

/// A guest catalog also owns the evidence for pruning the shared board.
/// Leave unreadable input in place so every retry, including after a
/// restart, fails closed until the catalog has been restored.
pub(super) fn load_guest(data: &Path) -> Value {
    load_for(data, true)
}

fn load_for(data: &Path, guest: bool) -> Value {
    let dir = data.join(DIR);
    let file = dir.join(FILE);
    let mut loss = Loss::read(&dir);
    let shown = |loss: Option<Loss>, saved: Value| {
        let mut answer = json!({ "saved": saved });
        if let Some(loss) = loss {
            loss.show(&mut answer);
        }
        answer
    };
    let bytes = match read(&file) {
        Ok(Some(bytes)) => bytes,
        Ok(None) => return shown(loss, Value::Null),
        Err(e) => return json!({ "readError": format!("{}: {e}", file.display()) }),
    };
    let value = match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) if is_chat_list(&v) => v,
        read => {
            let why = read.map_or_else(|e| e.to_string(), |_| "it holds no chat list".into());
            if guest {
                return json!({ "readError": format!("{} does not read ({why}). Restore the file and retry.", file.display()) });
            }
            let aside = fresh_name(&dir, "unreadable");
            let loss = Loss { copy: aside.display().to_string(), ..Loss::default() };
            if let Err(e) = loss.write(&dir) {
                return json!({ "readError": format!("{} does not read ({why}) and its loss could not be recorded: {e}", file.display()) });
            }
            return match std::fs::rename(&file, &aside) {
                Ok(()) => {
                    crate::log::warn("window", &format!("the chat list does not read ({why}), put aside as {}", aside.display()));
                    shown(Some(loss), Value::Null)
                }
                Err(e) => json!({ "readError": format!("{} does not read ({why}) and could not be put aside: {e}", file.display()) }),
            };
        }
    };
    let Some((_, lost)) = WindowState::read(&value) else {
        return json!({ "readError": format!("{} holds no chat list", file.display()) });
    };
    if lost.any() {
        match keep(&dir, &bytes) {
            Ok(kept) => {
                crate::log::warn("window", &format!("the chat list did not all read ({}), kept as {}", lost.words(), kept.display()));
                let copy = kept.display().to_string();
                if guest && lost.catalog_incomplete() {
                    // The guest window refuses this catalog and keeps its source intact.
                    return json!({ "saved": value, "kept": copy });
                }
                if loss.as_ref().is_none_or(|old| old.copy != copy) {
                    let new = Loss { copy, what: Some(lost.words()), acknowledged: false };
                    if let Err(e) = new.write(&dir) {
                        return json!({ "readError": format!("{} did not all read and its loss could not be recorded: {e}", file.display()) });
                    }
                    loss = Some(new);
                }
            }
            // Not to be written over unseen: the window waits for a read.
            Err(e) => return json!({ "readError": format!("{} did not all read and could not be copied aside: {e}", file.display()) }),
        }
    }
    shown(loss, value)
}

/// A copy of `bytes` kept in `dir`, where it stays; one kept before with
/// the same bytes is that copy.
fn keep(dir: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let same = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).find(|p| {
        p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("chats.kept-") && n.ends_with(".json"))
            && std::fs::read(p).is_ok_and(|b| b == bytes)
    });
    if let Some(path) = same {
        return Ok(path);
    }
    let path = fresh_name(dir, "kept");
    sync_parent_once(dir)?;
    crate::secret::write_private_synced(&path, bytes)?;
    Ok(path)
}

/// Writes the chat list, synced. A list `read` would refuse is not written:
/// the last good one stays, and the window says the list is not being saved.
pub(super) fn write(data: &Path, text: &str) -> io::Result<()> {
    if text.len() as u64 > MAX {
        return Err(io::Error::other(format!(
            "it has grown past the {} MB Tonarius can load again, so the last list saved is kept: delete chats or folders you no longer need",
            MAX >> 20
        )));
    }
    make_dir(&data.join(DIR))?;
    crate::secret::write_private_synced(&file(data), text.as_bytes())
}

/// The list with each copy kept of it, and an environment's, in the data
/// folder `data`, for uninstall/own.rs.
#[cfg(test)]
pub(crate) fn fill_for_test(data: &Path) {
    write(data, "{").unwrap();
    assert!(load(data)["aside"].is_string());
    write(data, r#"{ "version": 1, "folders": [{}] }"#).unwrap();
    assert!(load(data)["kept"].is_string());
    let guest = super::environments::workspace_data(&crate::secret::random_hex(16));
    write(&file(data).with_file_name(guest.file_name().unwrap()), "{}").unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("tonarius-state-file-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn list(chats: usize) -> String {
        let chats: Vec<Value> = (0..chats)
            .map(|i| json!({ "id": format!("c{i}"), "name": "x", "provider": "claude", "account": "work", "effort": "" }))
            .collect();
        let state = json!({ "version": 1, "folders": [{ "id": "f1", "path": "/repo", "open": true, "chats": chats }], "boards": [] });
        let (state, _) = WindowState::read(&state).unwrap();
        state.to_text()
    }

    fn place() -> String {
        json!({ "bounds": { "x": 10.0, "y": 10.0, "width": 800.0, "height": 600.0 }, "maximized": false }).to_string()
    }

    fn chats_of(answer: &Value) -> usize {
        WindowState::read(&answer["saved"]).unwrap().0.chats().count()
    }

    /// A list too large to load again never takes the place of one that can be:
    /// the error is the save's, and the list saved before still loads.
    #[test]
    fn a_list_too_large_to_load_is_refused_before_the_good_one_is_replaced() {
        let data = scratch("large");
        write(&data, &list(2)).unwrap();
        // JSON takes any space after it, so the size alone is at fault.
        let sized = |len: u64| format!("{}{}", list(3), " ".repeat(len as usize - list(3).len()));
        let why = write(&data, &sized(MAX + 1)).unwrap_err().to_string();
        assert!(why.contains("64 MB") && why.contains("delete chats"), "{why}");
        assert_eq!(chats_of(&load(&data)), 2, "the last good list is there");
        assert_eq!(chats_of(&load_guest(&data)), 2);
        write(&data, &sized(MAX)).unwrap();
        assert_eq!(chats_of(&load(&data)), 3, "all that is written loads");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The place's writer and the chat list's never take each other's file,
    /// in either order: the list written, then the place, reads back as the
    /// list; a place's file alone is no list.
    #[test]
    fn the_chat_list_and_the_place_keep_files_of_their_own() {
        let data = scratch("own");
        write(&data, &list(3)).unwrap();
        let place_file = data.join("window-state.json");
        crate::desktop::window_state::save_to(&place_file, &serde_json::from_str(&place()).unwrap()).unwrap();
        assert_eq!(chats_of(&load(&data)), 3);
        assert!(crate::desktop::window_state::load_from(&place_file).is_some());
        // A fresh machine with a place kept and no list.
        let data = scratch("place-only");
        std::fs::write(data.join("window-state.json"), place()).unwrap();
        assert_eq!(load(&data), json!({ "saved": null }));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// The data dir is synced before the first write of a run is
    /// acknowledged, though the window's folder was there already (the
    /// single instance makes it at start on Unix), and once: a parent whose
    /// sync failed is tried again by the next write.
    #[test]
    fn the_data_dir_is_synced_once_before_the_first_write_even_where_the_folder_was_there() {
        let data = scratch("sync");
        std::fs::create_dir_all(data.join(DIR)).unwrap();
        let synced = |data: &Path| SYNCED.lock().unwrap().iter().any(|p| p == data);
        assert!(!synced(&data));
        write(&data, &list(1)).unwrap();
        assert!(synced(&data));
        write(&data, &list(2)).unwrap();
        assert_eq!(SYNCED.lock().unwrap().iter().filter(|p| **p == data).count(), 1);
        // A copy kept before any write syncs it as well.
        let data = scratch("sync-kept");
        std::fs::create_dir_all(data.join(DIR)).unwrap();
        keep(&data.join(DIR), b"{}").unwrap();
        assert!(synced(&data));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A file that is there and cannot be read is no list, and the answer
    /// says why.
    #[test]
    fn a_file_that_cannot_be_read_is_not_an_empty_list() {
        let data = scratch("unread");
        // A folder in the file's place: there, and not readable as a file.
        std::fs::create_dir_all(file(&data)).unwrap();
        let answer = load(&data);
        assert!(answer["readError"].is_string(), "{answer}");
        assert!(answer.get("saved").is_none());
        assert!(file(&data).is_dir(), "left as it was");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn unreadable_guest_catalog_stays_pending_until_restored() {
        let data = scratch("guest-read");
        for text in ["{not json", r#"{"bounds":{"x":0}}"#] {
            write(&data, text).unwrap();
            for _ in 0..2 {
                let answer = load_guest(&data);
                assert!(answer["readError"].is_string() && answer.get("saved").is_none());
                assert_eq!(std::fs::read_to_string(file(&data)).unwrap(), text);
            }
            write(&data, &list(2)).unwrap();
            assert_eq!(chats_of(&load_guest(&data)), 2);
        }
        let _ = std::fs::remove_dir_all(&data);
    }

    /// One that is no JSON, or no chat list, is put aside, never deleted.
    #[test]
    fn a_file_that_does_not_read_is_put_aside() {
        let data = scratch("aside");
        for text in ["{not json", r#"{"bounds":{"x":0}}"#] {
            write(&data, text).unwrap();
            let answer = load(&data);
            let aside = PathBuf::from(answer["aside"].as_str().unwrap());
            assert_eq!(std::fs::read_to_string(&aside).unwrap(), text);
            assert!(answer["saved"].is_null());
            assert!(!file(&data).exists());
        }
        let _ = std::fs::remove_dir_all(&data);
    }

    /// One that reads only in part is copied as it was, once however often
    /// it is read so, and the window gets it to read what it can.
    #[test]
    fn a_file_that_does_not_all_read_is_kept_as_it_was() {
        let data = scratch("kept");
        let mut v: Value = serde_json::from_str(&list(2)).unwrap();
        v["version"] = 9.into();
        v["folders"][0]["chats"][1]["provider"] = "gemini".into();
        let text = v.to_string();
        write(&data, &text).unwrap();
        let answer = load(&data);
        let kept = PathBuf::from(answer["kept"].as_str().unwrap());
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), text);
        assert_eq!(chats_of(&answer), 1);
        assert_eq!(load(&data)["kept"], answer["kept"], "the same copy");
        // A new save cannot acknowledge the notice, even though it reads whole.
        write(&data, &list(2)).unwrap();
        assert_eq!(load(&data)["kept"], answer["kept"]);
        assert!(call(&data, false, &json!({ "acknowledgeLoss": "stale" })).is_err());
        call(&data, false, &json!({ "acknowledgeLoss": answer["lossMark"] })).unwrap();
        assert!(load(&data).get("lossMark").is_none());
        // The same partial list still on disk need not be acknowledged a second time.
        write(&data, &text).unwrap();
        assert!(load(&data).get("lossMark").is_none());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_list_put_aside_stays_lost_until_acknowledged_even_with_a_new_list() {
        let data = scratch("aside-ack");
        write(&data, "{").unwrap();
        let first = load(&data);
        assert_eq!(load(&data)["lossMark"], first["aside"]);
        write(&data, &list(0)).unwrap();
        assert!(first["aside"].is_string());
        assert_eq!(load(&data)["aside"], first["aside"]);
        call(&data, false, &json!({ "acknowledgeLoss": first["lossMark"] })).unwrap();
        assert!(load(&data).get("aside").is_none());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn an_unreadable_loss_marker_is_a_loss_notice_for_its_own_list() {
        let data = scratch("unreadable-loss");
        write(&data, &list(2)).unwrap();
        crate::secret::write_private_synced(&data.join(DIR).join(LOSS), b"{").unwrap();
        assert_eq!(load_guest(&data)["lossMark"], "");
        assert_eq!(chats_of(&load_guest(&data)), 2);
        call(&data, true, &json!({ "acknowledgeLoss": "" })).unwrap();
        assert!(load_guest(&data).get("lossMark").is_none());
        let _ = std::fs::remove_dir_all(&data);
    }
}
