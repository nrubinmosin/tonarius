//! The last unsaved CLI settings edit, kept privately beside Tonarius's other state.

use super::kept::Kept;
use super::{answer, args, Writer};
use crate::boundary::SETTINGS_MAX;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(super) const FILE: &str = "account-settings-draft.json";
// JSON can escape a byte of the settings text to six bytes.
const MAX: u64 = 6 * SETTINGS_MAX + 64 * 1024;

#[derive(Clone, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Draft {
    account_id: String,
    text: String,
    revision: Option<String>,
}

impl Draft {
    fn validate(&self) -> Result<(), String> {
        if self.text.len() as u64 > SETTINGS_MAX {
            return Err("The account settings draft is larger than 4 MiB".into());
        }
        if self.account_id.len() > 8192 || self.revision.as_ref().is_some_and(|s| s.len() > 256) {
            return Err("Invalid account settings draft identity or revision".into());
        }
        Ok(())
    }

    fn token(&self) -> Result<String, String> {
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }
}

fn read_at(path: &Path) -> Result<Option<Draft>, String> {
    let bytes = crate::secret::read_private(path, MAX).map_err(|e| format!("Cannot read the account settings draft: {e}"))?;
    let Some(bytes) = bytes else { return Ok(None) };
    let draft: Draft = serde_json::from_slice(&bytes).map_err(|_| "Cannot read the stored account settings draft")?;
    draft.validate()?;
    Ok(Some(draft))
}

type Stored = Result<Option<Draft>, String>;

pub(super) struct AccountDraft {
    state: Kept<Stored>,
    writer: Arc<Writer<Option<Draft>>>,
}

impl AccountDraft {
    pub(super) fn new(path: PathBuf) -> Self {
        let file = path.clone();
        Self { state: Kept::new(move || read_at(&path)), writer: Writer::new("account settings draft", move |draft| write(&file, draft)) }
    }

    pub(super) fn get(&self, a: Value) -> Result<Value, String> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Args {
            account_id: String,
        }
        let Args { account_id } = args(a)?;
        answer(self.state.with(|kept| matching(kept, &account_id).map(|draft| draft.cloned()))?)
    }

    pub(super) fn review(&self) -> Result<Value, String> {
        // The window's next keystroke waits for this lock: the token of a text
        // of megabytes is made outside it.
        match self.state.with(|kept| kept.clone())? {
            Some(draft) => Ok(serde_json::json!({ "text": draft.text, "token": draft.token()? })),
            None => Ok(Value::Null),
        }
    }

    pub(super) fn discard(&self, token: String) -> Result<(), String> {
        self.discard_seeing(&token, || ())
    }

    /// `discard`, calling `checked` once the draft is known to be the one
    /// reviewed, its token made outside the lock as `review` has it.
    fn discard_seeing(&self, token: &str, checked: impl FnOnce()) -> Result<(), String> {
        let Some(seen) = self.state.with(|kept| kept.clone())? else { return Ok(()) };
        if seen.token()? != token {
            return Err(CHANGED.into());
        }
        checked();
        self.state.with(|kept| {
            discard_seen(kept, &seen)?;
            self.writer.put(None);
            Ok(())
        })
    }

    /// Sent on the window's thread, so it waits for no file (kept.rs). A
    /// draft of one account is refused while another's is kept; one that comes
    /// before the file is read is refused once it is, in the log, and the next
    /// keystroke's to the window.
    pub(super) fn set(&self, a: Value) -> Result<Value, String> {
        #[derive(Deserialize)]
        struct Args {
            draft: Option<Draft>,
            forget: Option<String>,
        }
        let Args { draft, forget } = args(a)?;
        if let Some(draft) = draft {
            draft.validate()?;
            let writer = Arc::clone(&self.writer);
            let kept = self.state.change(move |kept| {
                may_keep(kept, &draft.account_id).inspect_err(|e| {
                    crate::log::info("window", &format!("the account settings draft is not kept: {e}"));
                })?;
                *kept = Ok(Some(draft.clone()));
                writer.put(Some(draft));
                Ok::<_, String>(())
            });
            kept.unwrap_or(Ok(()))?;
        } else if let Some(id) = forget {
            self.forget_key(id);
        }
        Ok(Value::Null)
    }

    fn forget_key(&self, id: String) {
        let writer = Arc::clone(&self.writer);
        self.state.change(move |kept| {
            if forget_from(kept, &id) {
                writer.put(None);
            }
        });
    }

    pub(super) fn forget_account(&self, provider: crate::provider::Provider, path: &str, id: &str) {
        self.forget_key(account_key(provider, path, id));
    }

    pub(super) fn clear(&self) {
        let writer = Arc::clone(&self.writer);
        self.state.change(move |kept| {
            *kept = Ok(None);
            writer.put(None);
        });
    }

    pub(super) fn flush(&self, timeout: std::time::Duration) -> Result<(), String> {
        if !self.state.settled(timeout) {
            return Err("the account settings draft is still being read".into());
        }
        self.writer.flush(timeout)
    }

    pub(super) fn retire(&self) {
        self.writer.retire();
    }
}

const CHANGED: &str = "The kept draft changed. Review it again before discarding it.";

fn discard_seen(kept: &mut Stored, seen: &Draft) -> Result<(), String> {
    let Some(draft) = kept.as_ref().map_err(Clone::clone)? else { return Ok(()) };
    if draft != seen {
        return Err(CHANGED.into());
    }
    *kept = Ok(None);
    Ok(())
}

fn matching<'a>(kept: &'a Stored, id: &str) -> Result<Option<&'a Draft>, String> {
    Ok(kept.as_ref().map_err(Clone::clone)?.as_ref().filter(|draft| draft.account_id == id))
}

fn may_keep(kept: &Stored, id: &str) -> Result<(), String> {
    if kept.as_ref().map_err(Clone::clone)?.as_ref().is_some_and(|draft| draft.account_id != id) {
        return Err(
            "Another account has an unsaved draft. Review that draft to copy or discard it. Your edits are still in this editor.".into()
        );
    }
    Ok(())
}

fn forget_from(kept: &mut Stored, id: &str) -> bool {
    let forgotten = matching(kept, id).map_or(true, |draft| draft.is_some());
    if forgotten {
        *kept = Ok(None);
    }
    forgotten
}

fn account_key(provider: crate::provider::Provider, path: &str, id: &str) -> String {
    format!("{}:{id}:{path}", provider.as_str())
}

fn write(path: &Path, draft: &Option<Draft>) -> Result<(), String> {
    let result = if let Some(draft) = draft {
        let bytes = serde_json::to_vec(draft).map_err(|e| e.to_string())?;
        crate::secret::write_private_synced(path, &bytes)
    } else {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            result => result,
        }
    };
    result.map_err(|e| format!("Cannot keep the account settings draft: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;

    fn draft(id: String) -> Draft {
        Draft { account_id: id, text: "{}".into(), revision: Some("revision".into()) }
    }

    #[test]
    fn config_draft_bounds_apply_to_text_identity_and_revision() {
        let valid = draft("a".into());
        assert!(valid.validate().is_ok());
        assert!(Draft { text: "x".repeat(SETTINGS_MAX as usize + 1), ..valid.clone() }.validate().is_err());
        assert!(draft("x".repeat(8193)).validate().is_err());
        assert!(Draft { revision: Some("x".repeat(257)), ..valid }.validate().is_err());
    }

    #[test]
    fn config_draft_stays_with_its_account_across_other_account_changes() {
        let kept = account_key(Provider::Claude, "accounts/anthropic/work", "01");
        let mut stored = Ok(Some(draft(kept.clone())));
        // The key supplied by a successful rename or delete, even when
        // someone made a new folder at the draft's old name.
        for other in
            [account_key(Provider::Claude, "accounts/anthropic/home", "02"), account_key(Provider::Claude, "accounts/anthropic/work", "03")]
        {
            assert!(matching(&stored, &other).unwrap().is_none());
            assert!(may_keep(&stored, &other).is_err());
            assert!(!forget_from(&mut stored, &other));
            assert_eq!(matching(&stored, &kept).unwrap().unwrap().text, "{}");
        }
        assert!(may_keep(&stored, &kept).is_ok());
        assert!(forget_from(&mut stored, &kept));
        assert!(matching(&stored, &kept).unwrap().is_none());
        let mut unreadable = Err("unreadable".into());
        assert!(forget_from(&mut unreadable, &kept));
        assert!(may_keep(&unreadable, &kept).is_ok());
    }

    /// The first change comes before the file is read: it is taken at once,
    /// and still does not write over the draft another account has there.
    #[test]
    fn a_draft_sent_before_the_file_is_read_leaves_another_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        write(&path, &Some(draft("theirs".into()))).unwrap();
        let drafts = AccountDraft::new(path.clone());
        let mine = || drafts.set(serde_json::json!({ "draft": { "accountId": "mine", "text": "{}" } }));
        assert!(mine().is_ok(), "not known yet");
        assert_eq!(drafts.get(serde_json::json!({ "accountId": "theirs" })).unwrap()["text"], "{}");
        assert!(mine().unwrap_err().contains("Another account"), "said from here on");
        assert_eq!(read_at(&path).unwrap().unwrap().account_id, "theirs");
        drafts.set(serde_json::json!({ "draft": null, "forget": "theirs" })).unwrap();
        mine().unwrap();
        drafts.flush(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(read_at(&path).unwrap().unwrap().account_id, "mine");
    }

    #[test]
    fn config_draft_discard_requires_the_reviewed_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        write(&path, &Some(draft("moved".into()))).unwrap();
        let drafts = Arc::new(AccountDraft::new(path.clone()));
        let token = || drafts.review().unwrap()["token"].as_str().unwrap().to_owned();
        let typed = |text: &str| serde_json::json!({ "draft": { "accountId": "moved", "text": text } });
        let reviewed = token();
        drafts.set(typed("{\"changed\":true}")).unwrap();
        assert!(drafts.discard(reviewed).unwrap_err().contains("changed"));
        // A key typed while the token is worked out waits for nothing, and is
        // not discarded with what was reviewed.
        let refused = drafts.discard_seeing(&token(), || {
            let (window, key) = (Arc::clone(&drafts), typed("{\"typed\":true}"));
            let (done, came) = std::sync::mpsc::channel();
            std::thread::spawn(move || done.send(window.set(key).is_ok()));
            assert_eq!(came.recv_timeout(std::time::Duration::from_secs(10)), Ok(true));
        });
        assert!(refused.unwrap_err().contains("changed"));
        assert_eq!(drafts.review().unwrap()["text"], "{\"typed\":true}");
        drafts.discard(token()).unwrap();
        assert!(drafts.review().unwrap().is_null());
        drafts.flush(std::time::Duration::from_secs(10)).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn config_draft_refuses_nonprivate_links_and_oversized_files() {
        let dir = std::env::temp_dir().join(format!("tonarius-config-draft-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        let bytes = serde_json::to_vec(&draft("a".into())).unwrap();
        crate::secret::write_private(&path, &bytes).unwrap();
        assert!(read_at(&path).unwrap().is_some());

        let link = dir.join("other-name.json");
        std::fs::hard_link(&path, &link).unwrap();
        assert!(read_at(&path).is_err());
        std::fs::remove_file(link).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        #[cfg(windows)]
        assert!(std::process::Command::new("icacls")
            .arg(&path)
            .args(["/grant", "*S-1-1-0:(R)"])
            .output()
            .is_ok_and(|o| o.status.success()));
        assert!(read_at(&path).is_err());
        let big = serde_json::to_vec(&Draft { text: "x".repeat(SETTINGS_MAX as usize + 1), ..draft("a".into()) }).unwrap();
        crate::secret::write_private(&path, &big).unwrap();
        assert!(read_at(&path).err().unwrap().contains("larger than"));
        crate::secret::write_private(&path, &vec![b'x'; MAX as usize + 1]).unwrap();
        assert!(read_at(&path).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
