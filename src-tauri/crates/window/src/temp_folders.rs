//! What the window and a core say to each other of the folders Tonarius made for
//! chats that were to have one of their own (src-tauri/src/temp_folders.rs).

use serde::{Deserialize, Serialize};

/// Where new ones go, and those that are there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TempFolders {
    /// The folder a new one is made in; None where that cannot be told.
    pub place: Option<String>,
    /// The folder nearest above a new one that is there already: what a CLI makes
    /// of a folder that is not there yet is told by it.
    pub near: Option<String>,
    /// Why none can be made now.
    pub refusal: Option<String>,
    /// The newest first.
    pub folders: Vec<TempFolder>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TempFolder {
    /// Its identity on its drive, by which it is asked for.
    pub id: String,
    pub path: String,
    pub made_ms: u64,
    /// It was to be deleted, and some of it is still there.
    pub unfinished: bool,
    /// Of the chats the window named, those that work in it.
    pub chats: Vec<String>,
    /// What else of Tonarius's works in it, as a sentence.
    pub used: Option<String>,
    /// A helper does.
    pub helpers: bool,
}

impl TempFolder {
    pub fn name(&self) -> &str {
        self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path)
    }
}

/// The folders a chat of the window's works in: its own and its worktree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatFolders {
    pub id: String,
    pub paths: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TempFolderSize {
    /// The sizes of its files on this drive, together.
    pub bytes: u64,
    /// More of its files are only in the cloud.
    pub in_cloud: bool,
    /// A folder in it could not be looked into.
    pub unread: bool,
}

/// The chats a core is told of with a question about these folders. `whole`: they are
/// all there are; without it the core says of no folder that it has no chat, and
/// deletes none.
pub(crate) fn args(chats: &Result<Vec<ChatFolders>, String>) -> serde_json::Value {
    serde_json::json!({ "chats": chats.as_deref().unwrap_or_default(), "whole": chats.is_ok() })
}

impl crate::workspace::Workspace {
    /// Why nothing is offered of the folders without a chat now: `chat_folders` cannot
    /// tell, or the list takes no changes, so that a person could do nothing with them.
    pub(crate) fn folders_wait(&self) -> Option<String> {
        let frozen = self.unfrozen().err();
        let frozen = frozen.map(|why| if why == crate::workspace::FROZEN { "An update is being installed.".into() } else { why });
        frozen.or_else(|| self.chats_unsure())
    }

    fn chats_unsure(&self) -> Option<String> {
        self.list_wait().or_else(|| self.list_lost())
    }

    /// `chat_folders` but for as long as `folders_wait`.
    pub(crate) fn settled_chat_folders(&self) -> Result<Vec<ChatFolders>, String> {
        self.folders_wait().map_or_else(|| self.chat_folders(), Err)
    }

    /// Where each chat of this place works: what the core goes by, beside its own
    /// sessions and helpers, to tell which of the folders are left without one. Or why
    /// that cannot be told: a list not read yet, or not all of it, has no say over them.
    pub(crate) fn chat_folders(&self) -> Result<Vec<ChatFolders>, String> {
        if let Some(why) = self.chats_unsure() {
            return Err(why);
        }
        let of = |folder: &crate::state::Folder| {
            let path = folder.path.clone();
            let chats = folder.chats.iter().map(move |chat| ChatFolders {
                id: chat.id.clone(),
                paths: std::iter::once(path.clone()).chain(chat.worktree_path.clone()).filter(|path| !path.is_empty()).collect(),
            });
            chats.collect::<Vec<_>>()
        };
        Ok(self.state.folders.iter().flat_map(of).collect())
    }
}

/// What a guest says of these folders is its claim: shown to a person before a
/// deletion, a path has to be one, and a text no longer than is read.
impl TempFolder {
    pub(crate) fn plain(&self) -> bool {
        let id = !self.id.is_empty() && self.id.len() <= 128 && self.id.chars().all(|c| c.is_ascii_hexdigit() || c == ':');
        id && crate::guest_folders::absolute(&self.path)
            && self.chats.iter().all(|chat| chat.len() <= 256)
            && self.used.as_ref().is_none_or(|used| used.len() <= 4096)
    }
}

impl TempFolders {
    pub(crate) fn plain(&self) -> bool {
        [&self.place, &self.near].into_iter().flatten().all(|path| crate::guest_folders::absolute(path))
            && self.refusal.as_ref().is_none_or(|why| why.len() <= 4096)
            && self.folders.iter().all(TempFolder::plain)
    }
}

#[cfg(test)]
mod tests {
    use crate::guest_wire::valid_reply;
    use serde_json::{Value, json};

    #[test]
    fn a_guests_folders_have_plain_paths() {
        let folder = |path: &str| json!({ "id": "1f:2", "path": path, "madeMs": 1, "unfinished": false, "chats": [], "used": null, "helpers": false });
        let all = |path: &str| {
            json!({
                "place": "/home/agent/projects/tonarius-temp", "near": "/home/agent/projects", "refusal": null, "folders": [folder(path)]
            })
        };
        let good = "/home/agent/projects/tonarius-temp/chat-2027-01-02-0a1b2c";
        assert!(valid_reply("temporary_folders", &all(good)) && valid_reply("temporary_folder_make", &folder(good)));
        for bad in ["projects/x", "/home/agent/../root", "/home/agent/x\ny", "C:\\work"] {
            assert!(!valid_reply("temporary_folders", &all(bad)) && !valid_reply("temporary_folder_make", &folder(bad)), "{bad}");
        }
        assert!(valid_reply("temporary_folder_size", &json!({ "bytes": 5, "inCloud": false, "unread": false })));
        assert!(!valid_reply("temporary_folder_size", &json!({ "bytes": -5, "inCloud": false, "unread": false })));
        assert!(valid_reply("temporary_folder_delete", &Value::Null));
        assert!(!valid_reply("temporary_folder_delete", &json!("gone")));
    }
}
