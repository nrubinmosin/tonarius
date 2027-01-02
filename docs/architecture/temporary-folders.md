# Temporary folders

A chat can have a folder of its own that Tonarius makes for it
([user guide](../user-guide/chats.md#a-chat-in-a-temporary-folder)). The decision
behind it is [ADR-0056](../adr/0056-temporary-folders-go-on-the-persons-yes.md); what
guards the deletion is in the threat model, [B5-S9](../security/threat-model/b5-account-and-project-folders.md#b5-s9-temporary-folders).

| Part | Where |
| --- | --- |
| Where they go, the record, the deletion | `temp_folders.rs` (core, This PC's and an environment's alike) |
| A folder held by its handle, looked over and removed | `held.rs` (`check_removable`, `remove_tree`, `survey`) |
| What goes over the link, and the chats the window knows | `crates/window/src/temp_folders.rs` |
| New chat's row and groups | `crates/window/src/dialogs/new_chat/temp.rs` |
| The two buttons of a chat's deletion | `crates/window/src/dialogs/delete.rs` |
| Settings, Disk space | `crates/window/src/settings/disk.rs` |
| The uninstaller's last page | `uninstall.rs` (`temp_folders::places_in`, `any_in`) |

The core has four commands: `temporary_folders`, `temporary_folder_make`,
`temporary_folder_size` and `temporary_folder_delete`. No MCP tool reaches them.

## Where they go

`temp_folders::place` alone says where new ones go: beside the accounts folder, or
`~/projects/tonarius-temp` in an environment. There is no setting for it. A place in
the data folder, the accounts folder or the Library is refused
(`agents::inside_tonarius`), before anything is made there and again for the folder it
really leads to. So no helper is refused in a temporary folder
([admission](agents-and-tools.md)), and the chat in it is an ordinary chat to the
rest of Tonarius: nothing else in the core asks whether a folder is temporary, but a
session's start, which waits for no deletion to end and is refused in a folder that is
being deleted.

## What tells one from any other folder

`temporary-folders.json` in the data folder has a record of each: its identity on its
drive (`Dir::lasting_id`), the folder it was made in with every link followed, and its
name there, with those it had before. A folder is listed or deleted only where the one
at that place has that identity:

- on Windows the volume's serial number and the 128-bit file id, where the volume gives
  no id out twice (`Volume::stable_ids`);
- elsewhere the inode and the time the folder was made, as an inode is given out again.
  The device's number is not in it, since it can be another after a restart of Docker or
  of the PC: the folder found has to be on the device of the one it was made in.

| What happened | What Tonarius does |
| --- | --- |
| Another folder has such a name, or came from elsewhere | It is not on record, so it is never listed or deleted |
| One was renamed where it is | Found by its identity, and listed by its new name. A chat's former path counts only while nothing is at that path |
| One was moved elsewhere, or its drive is away | Not listed, and not deleted; listed again once it is back |
| Something else was put at its path, or the look at it fails | Not listed, and not deleted; its record stays. Only a path with nothing at it is taken for gone |
| It was copied, or came back from a backup, as with an environment's volume restored from one | The copy has another identity: it is not known, listed or deleted, and stays as a folder like any other |
| The drive gives no lasting identity (FAT, exFAT, a share; on Linux a file system that keeps no time of birth) | None is made there, with the reason |
| The record names a share | It is passed over before anything is asked of that host (`Record::sound`): none is made on one |
| The drive is full | The folder or its record cannot be written: the empty folder is removed again, and New chat says why |
| Two chats are made at once | Each name has a random end and is made only where none is |
| The record does not read | Nothing is listed, made or deleted, with the reason; the file is never written over |

Names are never used twice, as a CLI keeps its trust and its memory of a folder by
its path.

## Deletion

Only a person's click asks for one. The window sends the folder's id, the path it
showed, the folders of its chats, and the word that these are all its chats (`whole`),
without which the core deletes nothing; the core then

1. finds the folder by its record and refuses where it has another path now;
2. refuses new sessions in it until it is done (`being_deleted`);
3. refuses where a chat, a running session or a helper uses it, or where a folder of
   Tonarius's own is in it as Settings has them now (the data folder, the accounts folder,
   the account of a session, the Library: `agents::own_places`), all compared by
   identity, so that a folder opened by another path is known too;
4. looks for a program that uses it ([below](#programs-that-use-it)). A failed
   check can be retried within two seconds of the first start, as a CLI that just
   ended can take a moment to let go. Each check runs to completion. If all fail,
   deletion is refused with the last error;
5. refuses where a worktree outside it belongs to a repository in it;
6. notes in the record that the deletion has begun, and how many entries are in the
   folder;
7. removes the tree by handles, a link as a link;
8. drops the record.

Up to 6 a refusal removes nothing. On Linux the look can give the owner access
back to subfolders, including when listing a folder after a deletion that stopped.
What a run that ends leaves:

| It ended | What is there then |
| --- | --- |
| after the folder was made, before its record was written | an empty folder that Tonarius does not know and never offers or deletes |
| after the record, before the chat started | a folder without a chat |
| between 6 and 7 | the whole folder: the next look counts as many entries as were noted, and it is a folder without a chat again |
| in the middle of 7 | the rest of it, listed on Disk space as not fully deleted, to be deleted again; New chat does not offer it |
| between 7 and 8 | a record of nothing, dropped with the next look |

Something the look does not see, or that comes after it, can still stop the removal in 7.
If nothing went on any attempt, the folder is whole. If part of it went, the
removal says "Only a part of … was deleted", and the folder stays listed as not
fully deleted, even if a retry removes nothing. After an interrupted removal,
the entry counts alone distinguish what is left. A file removed and another
added can leave the count the same.

### Programs that use it

| System | What stops a deletion | What does not |
| --- | --- | --- |
| Windows | whatever would stop the removal, which is asked for of each entry beforehand (`check_removable`): a working folder in it, a file open without sharing its deletion. Also a program that runs from it or a library loaded from it: Windows refuses to delete those only at the last moment, so each file is asked to be opened for writing, which fails at once for them. Nothing is written | a file that its program lets others delete; a running program whose file is read-only: that one stops the removal half way |
| Linux | `/proc`: a process whose working folder, own program file or an open file is in it | a library that is loaded and no longer open; processes of another user, which `/proc` does not show |

On Windows the look asks each file for two things, and none of a file that is only in
the cloud but the first, so that it is not fetched.

### The chats the window knows

A list that is not there is not an empty one. While the window's chat list loads, could
not be read, takes no changes (an update is being installed) or lacks chats that did not
read and the person has not yet put the notice away, `Workspace::folders_wait` says why,
and Disk space and New chat offer no folder as one without a chat. Each place goes by its
own list, so an environment whose link is up before its list waits alone. They read anew
once that is over. The core holds to it too: without `whole` it lists none and deletes
none.

A loss notice is recorded beside that place's chat list before the list can be
replaced. After a restart, the notice still needs OK, even if the current list
reads cleanly. An unreadable notice record also needs OK.

The window knows only its own chats. A chat that ended and is on the list of another
window on the same core is not seen in step 3; one that runs is.

## Sizes

They are counted for the page alone, one folder after another, by handles, without
opening a file: what is only in the cloud is not fetched. The folder counted is opened so
that others may delete it, and the count ends as its deletion begins.
