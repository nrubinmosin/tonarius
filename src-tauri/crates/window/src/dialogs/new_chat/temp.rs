//! A folder Tonarius makes for the chat, which is in none of the person's: the
//! first row of the folders, and under them those left without a chat, each to
//! be opened again. It is made as the chat is started and not before, so that a
//! dialog closed leaves nothing behind; until then the dialog goes by the folder
//! it would stand in. Tonarius deletes none of them by itself.

use super::{FolderRow, NewChat};
use crate::dialogs::cmd;
use crate::dialogs::create::{self, FolderTrust, Make};
use crate::dto::ClaudeTrust;
use crate::host::Attachment;
use crate::panels::ask;
use crate::temp_folders::{self, TempFolder, TempFolders};
use crate::term::paste::Provider;
use gpui::{App, Context};
use serde_json::json;

#[derive(Default)]
pub(super) struct Temp {
    /// What the core says of them; None until it has.
    said: Option<TempFolders>,
    /// The chat is to have a new one. `NewChat::folder` is then a path in their
    /// place that no folder has: nothing is asked of it as of a folder that is there.
    pub fresh: bool,
    /// The last one could not be made.
    pub failed: bool,
    /// Why those without a chat were not asked for (`Workspace::folders_wait`).
    waits: Option<String>,
    /// How often the core was asked: an older answer is dropped.
    asked: u64,
}

/// What the list of folders holds, in its order: a row by what it chooses.
pub(super) enum Entry {
    New,
    Heading(&'static str),
    NoneYet,
    Recent(usize, FolderRow),
    /// A temporary folder without a chat.
    Left(usize, FolderRow),
    /// Why those cannot be told now.
    Waits(String),
}

impl Entry {
    /// The row's id, for what the keyboard can come to.
    pub fn id(&self) -> Option<String> {
        match self {
            Entry::New => Some("newchat-temporary".to_owned()),
            Entry::Recent(i, _) => Some(format!("newchat-folder-{i}")),
            Entry::Left(i, _) => Some(format!("newchat-left-{i}")),
            Entry::Heading(_) | Entry::NoneYet | Entry::Waits(_) => None,
        }
    }
}

impl NewChat {
    pub(super) fn ask_temp(&mut self, cx: &mut Context<Self>) {
        let host = self.origin.clone();
        let chats = self.models.workspace.read(cx).settled_chat_folders();
        self.temp.waits = chats.as_ref().err().cloned();
        self.temp.asked += 1;
        let nth = self.temp.asked;
        let asked = ask::<TempFolders>(&host, cmd::TEMPORARY_FOLDERS, temp_folders::args(&chats));
        cx.spawn(async move |this, cx| {
            let said = asked.await.unwrap_or_else(|why| TempFolders { refusal: Some(why), ..TempFolders::default() });
            let _ = this.update(cx, |v, cx| {
                if host.ensure_current().is_err() || v.temp.asked != nth {
                    return;
                }
                v.temp.said = Some(said);
                if v.temp.fresh && !v.creating {
                    v.choose_new(cx);
                } else if !v.temp.fresh {
                    // Its row may have gone to the other group.
                    v.show_folder = super::SHOW_FOLDER;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The chat list came, or takes no changes now: those without a chat go by it.
    pub(super) fn follow_list(&mut self, cx: &mut Context<Self>) {
        if self.models.workspace.read(cx).folders_wait() != self.temp.waits {
            self.ask_temp(cx);
        }
    }

    /// The row "Temporary folder".
    pub fn choose_new(&mut self, cx: &mut Context<Self>) {
        let path = self.temp_place().map(|place| {
            let separator = if self.models.host.session_paths().is_guest() || !place.contains('\\') { '/' } else { '\\' };
            format!("{}{separator}new", place.trim_end_matches(separator))
        });
        self.folder_picked = false;
        self.set_folder(&path.unwrap_or_default(), true, cx);
    }

    /// Where a new one goes.
    pub(super) fn temp_place(&self) -> Option<&str> {
        self.temp.said.as_ref()?.place.as_deref()
    }

    /// Why none can be made, once the core has said how it stands.
    pub(super) fn temp_refusal(&self) -> Option<Option<String>> {
        self.temp.said.as_ref().map(|said| said.refusal.clone())
    }

    /// The folder an account's trust is asked of. Claude Code trusts a new folder
    /// through one above it, and the nearest that is there tells which.
    pub(super) fn asks_trust_of(&self, provider: Provider) -> String {
        let near = self.temp.said.as_ref().and_then(|said| said.near.clone());
        near.filter(|_| self.temp.fresh && provider == Provider::Claude).unwrap_or_else(|| self.folder.clone())
    }

    /// The answer for that folder, as it holds for the new one in it.
    pub(super) fn trust_in_new(&self, said: FolderTrust) -> FolderTrust {
        match said {
            FolderTrust::Claude(ClaudeTrust::Own) if self.temp.fresh => {
                FolderTrust::Claude(ClaudeTrust::Through(self.asks_trust_of(Provider::Claude)))
            }
            said => said,
        }
    }

    /// The folders without a chat, the newest first. One half deleted is no place
    /// to work in: Settings has it.
    pub(super) fn left(&self, cx: &App) -> Vec<&TempFolder> {
        let workspace = self.models.workspace.read(cx);
        if workspace.folders_wait().is_some() {
            return Vec::new();
        }
        let state = &workspace.state;
        let empty = |folder: &&TempFolder| {
            !folder.unfinished && folder.chats.is_empty() && state.folder_at(&folder.path).is_none_or(|f| f.chats.is_empty())
        };
        self.temp.said.iter().flat_map(|said| &said.folders).filter(empty).collect()
    }

    /// The chosen folder is one of those.
    pub(super) fn on_left(&self, cx: &App) -> bool {
        let paths = self.models.host.session_paths();
        !self.temp.fresh && self.left(cx).iter().any(|folder| paths.same(&folder.path, &self.folder))
    }

    pub(super) fn entries(&self, cx: &App) -> Vec<Entry> {
        let paths = self.models.host.session_paths();
        let recent = self.folder_rows(cx);
        let left = self.left(cx).into_iter().map(|folder| FolderRow {
            name: paths.full_display(folder.name()).into_owned(),
            place: String::new(),
            path: folder.path.clone(),
            chats: 0,
        });
        let left: Vec<_> = left.enumerate().map(|(i, row)| Entry::Left(i, row)).collect();
        let mut entries = vec![Entry::New, Entry::Heading("Recent folders")];
        if recent.is_empty() {
            entries.push(Entry::NoneYet);
        }
        entries.extend(recent.into_iter().enumerate().map(|(i, row)| Entry::Recent(i, row)));
        // Of a list that is not there yet the dialog says so by itself.
        let waits = self.temp.waits.clone().filter(|_| self.list_wait.is_none());
        if !left.is_empty() || waits.is_some() {
            entries.push(Entry::Heading("Temporary folders without a chat"));
        }
        entries.extend(waits.map(Entry::Waits));
        entries.extend(left);
        entries
    }

    /// Where the chosen row stands among the entries.
    pub(super) fn chosen_entry(&self, entries: &[Entry]) -> Option<usize> {
        let paths = self.models.host.session_paths();
        entries.iter().position(|entry| match entry {
            Entry::New => self.temp.fresh,
            Entry::Recent(_, row) | Entry::Left(_, row) => !self.temp.fresh && paths.same(&row.path, &self.folder),
            Entry::Heading(_) | Entry::NoneYet | Entry::Waits(_) => false,
        })
    }

    /// The chat was not made, and its folder was: another try is for that one.
    pub(super) fn keep_made(&mut self, made: TempFolder, cx: &mut Context<Self>) {
        let path = made.path.clone();
        if let Some(said) = &mut self.temp.said {
            said.folders.insert(0, made);
        }
        self.set_folder(&path, false, cx);
    }
}

/// Makes the folder of the chat `make` describes. `trusted`: the box for it was
/// ticked. Codex's consent is for one folder by its identity, which this one has
/// only now; a project that is another folder's was not what was shown.
pub(super) async fn make_folder(host: &Attachment, make: &mut Make, trusted: bool) -> Result<TempFolder, String> {
    let made: TempFolder = ask(host, cmd::TEMPORARY_FOLDER_MAKE, json!({})).await?;
    make.folder = made.path.clone();
    if trusted && make.account.provider == Provider::Codex {
        let trust = create::folder_trust(host, Provider::Codex, &make.account.path, &made.path).await;
        let project = trust.ok().and_then(|trust| trust.project().cloned());
        make.codex_trust = project.filter(|project| host.session_paths().same(&project.key, &made.path));
    }
    Ok(made)
}
