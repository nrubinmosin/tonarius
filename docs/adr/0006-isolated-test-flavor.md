# ADR-0006: A test flavor isolated from the Tonarius in use

- **Status:** Superseded in part by [ADR-0030](0030-scope-of-the-native-window.md)
- **Date:** 2026-10-15 (`scripts/test-build.ps1` and `tauri.test.conf.json`);
  accounts of its own followed, the background window on 2026-11-07

> **Note.** `TONARIUS_FLAVOR=test` selects the native test identity. Its isolation and background testing rules stay.

## Context

A test instance must isolate its sessions, settings, accounts and window from
any existing installation, and an agent testing the UI must not take over a
desktop in use.

## Decision

A separate **test build**, `test-build/tonarius-test.exe`
(`scripts/test-build.ps1`):

- its own app identifier (`src-tauri/tauri.test.conf.json`), no updater, and
  `TONARIUS_FLAVOR=test`, under which `paths::data_dir` keeps its log, settings,
  attachments and downloaded CLIs beside its exe in `test-build/` (ignored by
  git);
- its default accounts root is `test-build/accounts`; `-Run` refuses a junction
  or symlink there, and a `-DevAccount` outside it;
- `-DevCaller` registers a scripted MCP caller (`TONARIUS_DEV_TOKEN`,
  `TONARIUS_DEV_FOLDER`, `TONARIUS_DEV_ACCOUNT`), so Tonarius's tools can be exercised
  without a second Tonarius as the parent;
- `-Background` (implied by `-DevCaller`) keeps its window off screen,
  unfocused and off the taskbar; it is driven only by means aimed at its own
  windows, never by global input;
- the power rule never reaches the OS in the test build or unit tests
  (`power::dry`).

## Consequences

- Real and test instances run side by side; a crash or a bad migration in the
  test build costs nothing.
- Anything that writes into account folders is tried on throwaway accounts.
- The rules are written for agents too (AGENTS.md), since they do most of the
  testing.
