---
name: ui-check
description: >-
  Check a Tonarius UI change without touching the desktop in use: the window crate's tests, offscreen pictures of the demo scenes before and after (scripts/quick.ps1 shots, on GitHub), the small-screen fit check, and a background smoke run of the test build. Use it when a change touches the native window (src-tauri/crates/window), its host (native.rs, native/) or the tray, when someone asks to see, screenshot, compare or smoke-test the UI or whether it fits a small screen, or to retake the README's pictures, even if they only say "does the settings page still look ok?".
---

# UI check

The window is native (GPUI, `src-tauri/crates/window`, hosted by
`src-tauri/src/native.rs`). Four levels, cheapest first; stop at the one
that answers the question, and say which you ran.

## 1. Tests and the gate

The window crate's tests (`tests.rs`, `board_tests.rs`, the tests inside
its modules) and the fit test (`fit_tests.rs`) run in the Rust gate, which
CI runs on GitHub on every push of the branch. An agent builds none of it on
the PC it runs on (AGENTS.md, "Building and testing"): while editing, commit,
push and run the narrowest step that answers you on GitHub.

```powershell
./scripts/fmt.ps1                      # rustfmt, writing
pwsh -File scripts/check-text.ps1      # US English
./scripts/quick.ps1 windows-tests -Package tonarius-window -Filter <name>   # of the pushed HEAD
./scripts/quick.ps1 windows-check -Package tonarius-window    # tests type-checked as CI builds them
./scripts/ci-wait.ps1                  # the gate
```

The fit test needs a debug build (selectors are recorded only there), so it
runs on Linux, not in the release-built Windows tests (section 3). A new
behavior of a view or a widget gets its test beside the existing ones.

## 2. Shots, before and after

`scripts/gpui-shots.ps1` opens each scene of the window's demo
(`crates/window/src/demo.rs`, with the panels', dialogs' and status bar's
own `demo::scenes`) over a fake host, off screen and never activated, and
renders it to `<scene>-<light|dark>.png`. It touches no running Tonarius and no
other window, so it is the safe way to see the UI.

- Pick the scenes the change shows up in: `-Scenes` keeps those whose name
  *contains* the string (`dialog-new-chat` also shoots
  `dialog-new-chat-codex`, `-models`, ...), or any of several split by
  commas (`-Scenes peek,title`). Every scene comes in both themes. `-Size
  683x400` shoots at that window size. `-Scenes`, `-Filter`, `-Package` and
  `-Size` take up to 200 characters each, commas included: for more, shorter
  parts of the names or several runs.
- **A new screen or popup gets a scene** in the demo, in the same change: a
  panel or dialog as driver lines in its module's `demo::scenes` (the same
  lines the test build's driver takes, below). A popup (a panel, dialog,
  menu, drop-down) also gets its `OPENS` entry in `fit_tests.rs`: the
  scene, a control it must show, and its frame's selector (`popup(...)`),
  or the fit test fails with "opens something but OPENS names nothing".
- **After** (your HEAD, committed and pushed). The run takes the pictures on
  GitHub and puts them in `test-build/quick/shots-<run>/pictures/`:

  ```powershell
  ./scripts/quick.ps1 shots -Scenes settings
  ```

- **Before**: the same scenes of the branch yours started from, as origin has
  it (not `master` on a branch whose base is another one):

  ```powershell
  ./scripts/quick.ps1 shots -Scenes settings -Ref <base branch>
  ```

  That is the base branch's tip: where it has moved on since you started,
  bring your branch up to date first, or its changes show as yours. A base
  branch without `.github/workflows/quick.yml` cannot be run; say there is
  no before. A scene the change adds has none either; judge it from the diff.
  GitHub's runner has no GPU and has its own fonts, so compare only pictures
  taken there with each other, not with `docs/screenshots/` or a PC's.
- **Compare side by side**: hash each pair to find which changed
  (`Get-FileHash`), then open both images of every changed pair yourself
  and look. Report what differs and whether each difference is the one
  intended; a scene that should have changed and did not is a finding too.
- A person at their own PC runs `scripts/gpui-shots.ps1` instead (`-Out`
  under `test-build/shots/`, where `./scripts/clean.ps1` finds sets left for
  14 days). `docs/screenshots/` changes only when retaking the README's
  pictures is the task (below).

## 3. Fit on small screens

A change that sizes, moves or scrolls something (a dialog, panel, popover,
menu, a row's buttons, a long label) runs the fit test:

```powershell
./scripts/quick.ps1 linux-tests -Package tonarius-window -Filter fit_tests
```

It goes through every light scene and the popup it opens, at each of `SIZES`
(down to 1024×600 at 150%, 683×400 logical): every control with a selector must be
on the window, not cut off by a frame round it unless the wheel scrolls it
whole into view, and reached by a hit test. The pictures at those sizes are
not part of a quick run: `./scripts/gpui-shots.ps1 -Fit` takes them after the
test, building on the PC it runs on, so it is a person's; say they were not
looked at.
What is out of reach today is listed exactly in `KNOWN`, and the test fails
on a listed control that is in reach too: **a fix takes its entry off
`KNOWN`** (or the selectors, scenes or size it no longer covers), in the
same change. Never add to `KNOWN` to make a new problem pass; fix it, or
stop and ask.

## 4. Test-build smoke

For what the demo cannot show: a real core, sessions, the tray, the
updater, the window's real state.

```powershell
$env:TONARIUS_TEST_DRIVE = "$PWD/test-build/drive.txt"
./scripts/test-build.ps1 -FromGitHub -Run -Background   # GitHub's build of the pushed HEAD
./scripts/test-build.ps1 -Run -NoBuild -DevCaller -DevFolder <folder> -DevAccount test-build/accounts/<provider>/<name>
```

The test build keeps its own log, settings and CLIs in `test-build/` and runs
beside the Tonarius in use. `-Background` keeps its window off screen, unfocused
and off the taskbar; `-DevCaller` implies it unless `-Foreground` is given.
Never pass `-Foreground`: it puts the window on the desktop in use. The
driver, the test clipboard and the tray hook exist in the test build alone
(the `tonarius_test` cfg).

Someone is using this desktop. Reach the test build only through what is
its own:

- **The driver** (`TONARIUS_TEST_DRIVE`, set in the environment the test build
  is started from; `src-tauri/crates/window/src/drive.rs` lists every line,
  the panels' and dialogs' own in their `drive` functions): append one line
  at a time, newline included, and the window acts on it within 200 ms as
  if it had been clicked or typed into. `keys ctrl-c enter`, `text words`,
  `focus 2`, `row 3`, `put 2 3`, `dialog new-chat`, `newchat folder <path>`,
  `panel library`, `setting sound off`, `close`, `quit`. To see what
  happened, `dump`, `status`, `panels` and `dialogs` write the board's,
  status bar's, panel's and dialog's state into `test-build/tonarius.log`
  (lines starting `drive:`); read them there.
- **The test clipboard**: `TONARIUS_TEST_CLIPBOARD` names a JSON file standing
  in for the clipboard, so a paste never reads the real one
  (docs/development.md, "Native window shots"). It stands in for the window's
  clipboard only: never send a CLI mouse or copy keys on Windows, as the CLI
  writes the person's real one; use a Linux container for that.
- **The tray's test hook** (Windows): `WM_APP + 0x4C` to the test build's own tray
  window, lParam the number in `test-build/test-hook.secret`
  (architecture/native-window.md, "Desktop services").
- **The dev caller** for sessions and Tonarius's tools: the token `-DevCaller`
  prints and the MCP URL in `test-build/tonarius.log`; call the tools over
  HTTP (`tonarius_message_list` with `screen` reads a session's terminal).

Never synthetic input (SendInput, keybd_event, mouse_event, SendKeys, cursor
moves), never SetForegroundWindow, never a window brought on screen,
nothing aimed at a window that is not the test build's, and never the Tonarius
in use. A console window counts: start the test build only through
`scripts/test-build.ps1`, which gives it none (AGENTS.md, "Building and
testing"). How the window looks is the shots' job, not a
screen capture of the test build. If a check cannot be done without
crossing these lines, stop and report what is left unchecked.

Docker mounts only folders inside the worktree: any other puts a question on
that person's screen.

Accounts the test build writes into are throwaway ones under
`test-build/accounts` (the `live-test` skill makes them). When done, stop
the test build's own processes only, matched by path
(`test-build\tonarius-test.exe`), and anything else you started; unset the
variables you set.

## Retaking the README's pictures

Only when that is the task. Shoot the three scenes on GitHub, then copy them
over the pictures (docs/development.md, "Screenshots"); `<run>` is in the
paths the script prints. GitHub draws them in software, so look hard at them
beside the old ones before they replace them.

```powershell
./scripts/quick.ps1 shots -Scenes chats-4,chats-2,dialog-new-chat
Copy-Item test-build/quick/shots-<run>/pictures/chats-4-light.png docs/screenshots/panes.png
Copy-Item test-build/quick/shots-<run>/pictures/chats-2-dark.png docs/screenshots/dark.png
Copy-Item test-build/quick/shots-<run>/pictures/dialog-new-chat-light.png docs/screenshots/new-chat.png
```

Check that the three source files exist first (a renamed scene breaks this
silently), then open the new pictures and the old ones side by side before
committing.

## Report

Which levels ran and their result; per scene: changed or not, intended or
not, with the shot paths under `test-build/quick/`; the fit check's verdict,
and any `KNOWN` or `OPENS` entry added or removed; the smoke's driver lines
and what the log showed; anything left unchecked and why.
