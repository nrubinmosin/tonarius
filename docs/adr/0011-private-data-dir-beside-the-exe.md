# ADR-0011: Tonarius's data lives in one private folder beside the exe

- **Status:** Superseded in part by [ADR-0030](0030-scope-of-the-native-window.md)
- **Date:** 2026-08-23 (the CLI copies under "Tonarius's own data dir"); made
  private at creation and verified at every start on 2026-11-07 (finding F4)

> **Note.** The native NSIS installer keeps the private data folder, and the native window stores its chat list there.

## Context

Tonarius keeps settings, logs, attachments, downloaded CLIs, the core's token,
hook settings files and agent records. Scattering them over the user profile,
`%LOCALAPPDATA%` and the system temp makes a portable install impossible and
leaves secrets in folders other users or processes may read. The operator
wants Tonarius to live on one drive.

## Decision

Everything Tonarius keeps goes in `paths::data_dir`: the exe's folder wherever it is
writable, else `%LOCALAPPDATA%\tonarius-data` (on Unix a `tonarius-data-<uid>` folder at mode
0700, refused if it belongs to someone else). The test build keeps everything
in `test-build/` ([ADR-0006](0006-isolated-test-flavor.md)).

- On Windows the folder is verified private at every core start
  (`protect_data_dir`): a protected DACL where it is Tonarius's alone; the
  installer hook (`src-tauri/windows/hooks.nsh`) prepares the install folder.
- Folders holding secrets (`core/`, `hooks/`, `mcp/`) are 0700 and token files
  0600 from creation; a secret folder that is a link or another user's is
  refused. The other folders Tonarius makes for itself in the data folder are
  private from creation too (`secret::own_dir`): the folder may be one others
  can write to, and the next core start may be days away.
- Only where an OS or dependency leaves no clean way around it does anything go
  elsewhere, with a comment saying why. The CLIs' own account folders are
  theirs, not Tonarius's.

## Consequences

- Install anywhere, on any drive; everything of Tonarius's is in one folder you can
  find and remove.
- The folder holds the program, what it can make again, and what is the
  person's, side by side, so uninstalling goes by name
  (`src-tauri/windows/uninstall.nsh`, one entry for each of `OWN_NAMES`). Once
  the core has stopped, what can be downloaded or made again always goes: the
  CLIs, the cores, updates, hook, MCP, skill and role files, locks, temporary
  files. Settings, the chat list, logs, the agents' records and the question pages with
  the person's answers go only where the person ticks a box. The Library with its ledger, backups and hooks, the record of
  Docker environments and any name that is not Tonarius's stay, and with them the
  folder. So does a folder of Tonarius's own in which accounts, the Library, a project or a
  worktree were put, and in any other, what Tonarius did not make itself
  (`src-tauri/src/uninstall/own.rs`). A silent uninstall removes the program and `core/` alone. Account
  folders and the worktrees the CLIs made are not Tonarius's and are never touched.
- The updater must install into the folder Tonarius runs from, so no bare exe is
  released ([development](../development.md#releases)).
- Agents are kept out of this folder: no helper is rooted in or above it
  ([ADR-0007](0007-least-privilege-for-agent-tools.md)).
