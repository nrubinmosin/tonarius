# ADR-0056: Temporary folders are known by record and deleted only on the person's yes

- **Status:** Accepted
- **Date:** 2027-01-02

## Context

A chat needs a folder, and some chats belong to no project. A person made an empty
folder for each by hand, and nobody cleared them away. If Tonarius makes them, it also
comes to delete folders that hold a person's files, which it did nowhere before:
it removes no worktree ([ADR-0030](0030-scope-of-the-native-window.md)).

The options were to clear them after a time or with the chat, to remind the person of
them, or to leave them until asked; and to know them by name or place, by a mark file in
each, or by a record of Tonarius's own.

## Decision

Tonarius makes an empty folder for a chat that asks for one, outside its own data folder,
and deletes one only on a person's click that showed its whole path. It clears none
by itself and sends no reminder. Deleting the chat keeps the folder unless the person
chooses to delete both, and an uninstall leaves them all.

A folder is Tonarius's to list or delete only by a record in the data folder: the folder
it was made in and its identity on its drive (`temp_folders.rs`). A name proves
nothing, and a mark file would travel with a copy. So none is made on a drive that
gives no lasting identity. On Unix that identity is the inode with the time of birth, and not
the device's number, which a restart can change. A chat in such a folder is an ordinary chat, with the same
tools and the same reach.

## Consequences

- A person's folder is never taken for one of these, whatever it is called, and one
  moved away is theirs alone.
- The folders pile up until somebody looks at Settings, Disk space.
- Where the record is lost, as with an uninstall that takes the settings, Tonarius no
  longer knows the folders made before: they stay, as folders like any other.
- Each record names the folder's parent, so the place can change, or become a setting,
  without losing those made before.
- So with a copy, and with an environment's volume restored from a backup: the folders
  have other identities, and nothing of them is ever deleted by Tonarius.
- FAT, exFAT and network drives have no temporary folders, nor has a Linux file system
  that keeps no time of birth.
- What is owed: each way to a wrong deletion has a test on each system that has it
  (`temp_folders/tests.rs`, `held.rs`). An inode given out again is Linux's alone. A
  mount inside is held on Linux by the look over a tree that has one; on Windows a drive
  mounted in a folder is a link, and goes as one.
