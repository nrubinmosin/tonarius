//! Disk space: what Tonarius's own takes up, by place, to be looked at and cleared.
//! The folders it made for chats (temp_folders.rs) whose chat is gone are here; it
//! deletes none of them by itself and reminds nobody of them. The page reads them as
//! it is shown, and how big they are one after another: each is gone through for it.

use super::Page;
use super::parts::{Draw, card_of, plural};
use super::view::{Ask, Place, SettingsPanel, sentence};
use crate::dialogs::cmd;
use crate::environments::Environment;
use crate::host::Attachment;
use crate::kit::{self as ui, Confirm, Tipped, Tone};
use crate::models::Models;
use crate::panels::ask;
use crate::scale::u;
use crate::selector::Selector;
use crate::temp_folders::{self, TempFolder, TempFolderSize, TempFolders};
use gpui::{AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, Subscription, Window, div};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// What the page has read, by place.
#[derive(Default)]
pub(super) struct Disk {
    places: HashMap<Place, Folders>,
}

struct Folders {
    scope: Attachment,
    /// The read these are of: what an older one brings is dropped.
    read: u64,
    /// Those without a chat; None until they are read.
    left: Option<Result<Vec<TempFolder>, String>>,
    /// Why they cannot be told from those with one now (`Workspace::folders_wait`).
    waits: Option<String>,
    /// How big each is, by its id.
    sizes: HashMap<String, Result<TempFolderSize, String>>,
    going: HashSet<String>,
    /// Reads them anew once the place's chat list is there, or takes no changes.
    _list: Subscription,
}

/// A folder the person is asked about, as they were shown it.
#[derive(Clone)]
pub(super) struct Doomed {
    place: Place,
    scope: Attachment,
    id: String,
    name: String,
    path: String,
    /// Why the last try failed.
    why: Option<String>,
}

impl Doomed {
    fn of(place: &Place, of: &Folders, folder: &TempFolder) -> Doomed {
        Doomed {
            place: place.clone(),
            scope: of.scope.clone(),
            id: folder.id.clone(),
            name: folder.name().to_owned(),
            path: folder.path.clone(),
            why: None,
        }
    }
}

impl Folders {
    fn total(&self) -> Option<u64> {
        let left = self.left.as_ref()?.as_ref().ok()?;
        let sizes = left.iter().map(|folder| self.sizes.get(&folder.id)?.as_ref().ok().map(|size| size.bytes));
        sizes.sum::<Option<u64>>()
    }
}

fn size(bytes: u64) -> String {
    crate::dialogs::file::size(bytes)
}

impl SettingsPanel {
    fn disk_models(&self, place: &Place, cx: &App) -> Option<Models> {
        match place {
            None => Some(self.models.clone()),
            Some(id) => self.guest(self.environments.read(cx).row(id)?, cx).ok(),
        }
    }

    /// Reads the folders of each place that runs: `again` those read before too. An
    /// environment that does not run is not started for it.
    pub(super) fn read_disk(&mut self, again: bool, cx: &mut Context<Self>) {
        if self.page() != Page::Disk {
            return;
        }
        let guests: Vec<_> = self.environments.read(cx).rows().iter().map(|row| Some(row.id.clone())).collect();
        let places: Vec<_> = std::iter::once(None).chain(guests).filter_map(|place| Some((self.disk_models(&place, cx)?, place))).collect();
        self.disk.places.retain(|place, _| places.iter().any(|(_, up)| up == place));
        for (models, place) in places {
            let scope = Attachment::capture(&models.host);
            if scope.ensure_current().is_ok() && (again || !self.disk.places.get(&place).is_some_and(|read| read.scope.same(&scope))) {
                self.read_folders(models, place, scope, cx);
            }
        }
    }

    fn read_folders(&mut self, models: Models, place: Place, scope: Attachment, cx: &mut Context<Self>) {
        let same = self.disk.places.remove(&place).filter(|read| read.scope.same(&scope));
        // What is shown stays until the answer.
        let mut of = same.unwrap_or_else(|| {
            let at = place.clone();
            let list = cx.observe(&models.workspace, move |v, workspace, cx| {
                let waits = workspace.read(cx).folders_wait();
                let read = v.disk.places.get(&at).filter(|of| v.page() == Page::Disk && of.waits != waits).map(|of| of.scope.clone());
                if let Some((scope, models)) = read.zip(v.disk_models(&at, cx)) {
                    v.read_folders(models, at.clone(), scope, cx);
                }
            });
            let (sizes, going) = Default::default();
            Folders { scope: scope.clone(), read: 0, left: None, waits: None, sizes, going, _list: list }
        });
        of.read += 1;
        let read = of.read;
        let chats = models.workspace.read(cx).settled_chat_folders();
        of.waits = chats.as_ref().err().cloned();
        if of.waits.is_some() {
            of.left = None;
            of.sizes.clear();
        }
        self.disk.places.insert(place.clone(), of);
        cx.notify();
        if chats.is_err() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let said = ask::<TempFolders>(&scope, cmd::TEMPORARY_FOLDERS, temp_folders::args(&chats)).await;
            let left = said.map(|said| said.folders.into_iter().filter(|folder| folder.chats.is_empty()).collect::<Vec<_>>());
            let ids: Vec<_> = left.iter().flatten().map(|folder| folder.id.clone()).collect();
            // None: the page has read anew, or goes by another connection.
            let take = |cx: &mut gpui::AsyncApp, change: Box<dyn FnOnce(&mut Folders)>| {
                this.update(cx, |v, cx| {
                    let of = v.disk.places.get_mut(&place).filter(|of| of.read == read && of.scope.same(&scope))?;
                    change(of);
                    cx.notify();
                    Some(())
                })
                .ok()
                .flatten()
            };
            if take(cx, Box::new(move |of| of.left = Some(left))).is_none() {
                return;
            }
            for id in ids {
                let size = ask::<TempFolderSize>(&scope, cmd::TEMPORARY_FOLDER_SIZE, json!({ "id": id })).await;
                if take(cx, Box::new(move |of| _ = of.sizes.insert(id, size))).is_none() {
                    return;
                }
            }
        })
        .detach();
    }

    pub(super) fn disk_line(&self) -> String {
        let n: usize = self.disk.places.values().filter_map(|of| of.left.as_ref()?.as_ref().ok()).map(Vec::len).sum();
        if n == 0 { "temporary folders".into() } else { format!("{} without a chat", plural(n, "folder")) }
    }

    pub(super) fn disk_page(&self, d: &Draw<'_>, cx: &Context<Self>) -> Vec<AnyElement> {
        let environments = self.environments.read(cx).rows();
        let say = "Tonarius deletes no temporary folder by itself. Those whose chat is gone stay until you delete them here.";
        let mut parts = vec![sentence(d.p, d.narrow, say).into_any_element()];
        parts.push(self.folders_card(&None, if environments.is_empty() { None } else { Some("This PC") }, d, cx));
        parts.extend(environments.iter().map(|row| match self.guest(row, cx) {
            Ok(_) => self.folders_card(&Some(row.id.clone()), Some(&row.name), d, cx),
            Err(why) => Self::shut_card(row, why, d),
        }));
        parts
    }

    fn shut_card(row: &Environment, why: String, d: &Draw<'_>) -> AnyElement {
        let id = format!("settings-disk-shut-{}", row.id);
        let about = "Its temporary folders show while it runs.";
        card_of(d.p, row.name.clone()).child(ui::setting_row(&id, d.p, d.tips, why, about, div())).into_any_element()
    }

    fn folders_card(&self, place: &Place, name: Option<&str>, d: &Draw<'_>, cx: &Context<Self>) -> AnyElement {
        let p = d.p;
        let on = name.map(|name| format!(" · {name}")).unwrap_or_default();
        let note = |text: String| ui::note(p, text).px(u(10.)).pb(u(4.));
        let none = place.is_none().then_some("settings-disk-none");
        let Some(of) = self.disk.places.get(place) else {
            return card_of(p, format!("Folders without a chat{on}")).child(note(self.not_known(cx))).into_any_element();
        };
        if let Some(why) = &of.waits {
            let text = format!("Tonarius cannot tell now which folders have no chat. {why}");
            let id = place.as_ref().map_or_else(|| "settings-disk-waits".into(), |id| format!("settings-disk-waits-{id}"));
            return card_of(p, format!("Folders without a chat{on}")).child(note(text).selector(move || id)).into_any_element();
        }
        let left = match &of.left {
            None => return card_of(p, format!("Folders without a chat{on}")).child(note("Looking…".into())).into_any_element(),
            Some(Err(why)) => {
                let alert = ui::alert(p, Tone::Trouble, format!("Tonarius could not list them: {why}")).mx(u(10.));
                return card_of(p, format!("Folders without a chat{on}")).child(alert).into_any_element();
            }
            Some(Ok(left)) => left,
        };
        let title = format!("{} without a chat{on}", plural(left.len(), "folder"));
        let under = match of.total() {
            _ if left.is_empty() => "There are no temporary folders to clear.".to_owned(),
            Some(bytes) => format!("{} in temporary folders. Open one here or start a chat in it from New chat.", size(bytes)),
            None => "Open one here or start a chat in it from New chat.".to_owned(),
        };
        let key = place.as_ref().map(|id| format!("-{id}")).unwrap_or_default();
        let under = match none.filter(|_| left.is_empty()) {
            Some(none) => note(under).selector(|| none.into()),
            None => note(under),
        };
        let mut card = card_of(p, title).id(SharedString::from(format!("settings-disk{key}"))).child(under);
        for (i, folder) in left.iter().enumerate() {
            card = card.child(self.folder_row(place, of, folder, &format!("{key}-{i}"), d, cx));
        }
        card.into_any_element()
    }

    fn folder_row(
        &self,
        place: &Place,
        of: &Folders,
        folder: &TempFolder,
        key: &str,
        d: &Draw<'_>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let p = d.p;
        let paths = of.scope.session_paths();
        let whole = paths.full_display(&folder.path).into_owned();
        let path = ui::target_path(p, paths, &folder.path).id(SharedString::from(format!("settings-disk-path{key}")));
        let measured = of.sizes.get(&folder.id);
        let going = of.going.contains(&folder.id);
        let (cloud, unread) = match measured {
            Some(Ok(size)) => (size.in_cloud, size.unread),
            _ => (false, false),
        };
        let says = [
            folder.unfinished.then(|| "Not fully deleted: some of it is still there.".to_owned()),
            folder.used.clone(),
            cloud.then(|| "More of its files are only in the cloud.".to_owned()),
            unread.then(|| "Tonarius could not look into all of it.".to_owned()),
        ];
        let about = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(path.tip(d.tips, p, vec![whole.into()]))
            .children(says.into_iter().flatten().map(|line| div().child(line)));
        let measured = match measured {
            _ if going => "Deleting…".to_owned(),
            None => "…".to_owned(),
            Some(Ok(known)) => size(known.bytes),
            Some(Err(_)) => "size not known".to_owned(),
        };
        let (from, at, scope) = (place.clone(), folder.path.clone(), of.scope.clone());
        let open = self.act(cx, move |v, window, cx| v.open_folder(&from, &scope, at.clone(), window, cx));
        let open = self.stop(ui::button(&format!("settings-disk-open{key}"), p, "Open", !going, open), !going);
        let doomed = Doomed::of(place, of, folder);
        let delete = self.act(cx, move |v, window, cx| v.question_up(Ask::Folder(Box::new(doomed.clone())), window, cx));
        let delete =
            ui::Button::new(format!("settings-disk-delete{key}"), "Delete…").danger_outline().enabled(!going).on_click_rc(delete).render(p);
        let controls = div().flex().items_center().gap(u(6.)).child(ui::note(p, measured)).child(open).child(self.stop(delete, !going));
        ui::next_setting_row(&format!("settings-disk-row{key}"), p, d.tips, folder.name().to_owned(), about, controls)
    }

    /// `settings-ask folder`: Delete… of the first of This PC.
    #[cfg(any(test, tonarius_test, feature = "shots"))]
    pub(super) fn drive_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let first = self.disk.places.get(&None).and_then(|of| Some(Doomed::of(&None, of, of.left.as_ref()?.as_ref().ok()?.first()?)));
        let Some(doomed) = first else { return false };
        self.question_up(Ask::Folder(Box::new(doomed)), window, cx);
        true
    }

    /// In the file manager; one of an environment in Tonarius's own viewer.
    fn open_folder(&mut self, place: &Place, scope: &Attachment, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if place.is_some() {
            let Some(models) = self.disk_models(place, cx).filter(|models| Attachment::capture(&models.host).same(scope)) else { return };
            self.close(cx);
            return models.viewer.update(cx, |viewer, cx| viewer.open_link(path, None, true, window, cx));
        }
        let answer = scope.call(crate::cmd::OPEN_SESSION_FOLDER, json!({ "path": path }));
        cx.spawn(async move |this, cx| {
            if let Err(why) = answer.await {
                let _ = this.update(cx, |v, cx| {
                    v.error = Some((Page::Disk, format!("Tonarius could not open {path}: {why}")));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(super) fn folder_question(&self, doomed: &Doomed, cx: &Context<Self>) -> Confirm {
        let Doomed { scope, name, path, why, .. } = doomed;
        let paths = scope.session_paths();
        let path = paths.full_display(path);
        let (title, text, yes) = match why {
            None => (format!("Delete “{name}”?"), "The folder and all of its files will be deleted.".into(), "Delete folder"),
            Some(why) => ("Could not delete the folder".into(), paths.display_message(why).into_owned(), "Try again"),
        };
        Confirm {
            title: title.into(),
            // Whole: in a folder a cloud keeps in step, its files go there too.
            body: format!("{path}\n\n{text}").into(),
            yes: yes.into(),
            danger: true,
            on_yes: Some(self.act(cx, |v, window, cx| v.yes(window, cx))),
            on_no: self.no(cx),
        }
    }

    /// The person's yes. The core looks again at all of it: by whom the folder is
    /// used, and that it is the one shown.
    pub(super) fn delete_folder(&mut self, doomed: Doomed, cx: &mut Context<Self>) {
        let Some(models) = self.disk_models(&doomed.place, cx) else {
            return self.not_deleted(doomed, "Its environment is not connected now. Nothing was deleted.".into(), cx);
        };
        let chats = models.workspace.read(cx).settled_chat_folders();
        if let Err(why) = &chats {
            let why = format!("Nothing was deleted: Tonarius cannot tell now whether a chat uses it. {why}");
            return self.not_deleted(doomed, why, cx);
        }
        let Some(of) = self.disk.places.get_mut(&doomed.place).filter(|of| of.scope.same(&doomed.scope)) else {
            return self.not_deleted(doomed, "Tonarius has connected anew since it asked you this. Nothing was deleted.".into(), cx);
        };
        if !of.going.insert(doomed.id.clone()) {
            return;
        }
        let mut args = temp_folders::args(&chats);
        (args["id"], args["path"]) = (json!(doomed.id), json!(doomed.path));
        let answer = ask::<Value>(&doomed.scope, cmd::TEMPORARY_FOLDER_DELETE, args);
        cx.spawn(async move |this, cx| {
            let gone = answer.await;
            if gone.is_ok() {
                // The window offers it no longer, whether or not Settings is still open.
                cx.update(|cx| models.workspace.update(cx, |w, cx| _ = w.forget_folder(&doomed.path, cx)));
            }
            let _ = this.update(cx, |v, cx| {
                if let Some(of) = v.disk.places.get_mut(&doomed.place).filter(|of| of.scope.same(&doomed.scope)) {
                    of.going.remove(&doomed.id);
                }
                if let Err(why) = gone {
                    v.not_deleted(doomed, why, cx);
                }
                v.read_disk(true, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn not_deleted(&mut self, doomed: Doomed, why: String, cx: &mut Context<Self>) {
        // Another question may be up by now.
        if self.ask.is_none() && self.page() == Page::Disk {
            self.ask = Some(Ask::Folder(Box::new(Doomed { why: Some(why), ..doomed })));
        } else {
            self.error = Some((Page::Disk, format!("{} was not deleted: {why}", doomed.path)));
        }
        cx.notify();
    }
}
