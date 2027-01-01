# Working in this repo

Rules for anyone (person or agent) changing Tonarius.

## Nothing private
- This repository and everything on its GitHub is public for good: files,
  pictures, commit messages, branch names, issues, pull requests, comments,
  release notes. Nothing real of a person goes there: no name of an account,
  project, chat, environment, computer or person, no email address or profile
  path, no transcript, log or screenshot of a Tonarius in use. The PC you run on is
  full of them: do not take an example from it.
- Write what behavior is needed and why, never where the task came from: not
  the project, chat or report it arose in, nor whose work it was for. A report
  or a log of a session goes to no issue, comment or file here; the steps that
  show the fault, told with invented names, do.
- Examples, demo scenes, fixtures and mockups use invented names. A CLI is
  recorded on a throwaway account and folder, or the recording is cleaned
  before it is committed.
- Every review reads the diff and looks at its pictures for this.
- `scripts/check-private.sh` runs in the git hooks, before your `gh` commands
  and in CI. It finds only what it has a pattern for, and nothing in a picture:
  a name no list has, and a real folder's path, get by.
  Refused for a name: use an invented one. Refused for text it cannot read:
  write the text to a file in one call, and post it in the next with
  `--body-file`. Never go around it.
- Found something already published? Tell the owner at once; do not quietly edit
  it away. Public on purpose: the owner's GitHub login, git's author field, the
  repository's address. The rest is in CONTRIBUTING.md, "Nothing private".

## Plan first
- A clear task is its own yes: an agent does it, checks included, and reports.
- It lays out a plan first, and waits until the operator has agreed, where the
  work is large, can be read more than one way, changes what a user sees in a
  way the task does not name, or cannot be undone. The plan says what it found
  and what it would do: which files, what changes, what it leaves alone and why.
- Publishing always waits for the operator's yes: a merge into master, a
  release, a tag, an image. So does anything that cannot be undone. A task or
  an agreed plan that names that very step is the yes for it.
- A finding met along the way that calls for more than the task or the agreed
  plan goes back to the operator, not straight into the code.
- What a script or a tool can do, the agent does; the operator is asked for
  decisions, not for hands.

## Where things go
- The repo holds only what is in use. No scratch files, experiments or one-off
  scripts get committed; delete what a change made obsolete (icons, CSS,
  commands, assets) in the same change.
- Never create folders next to the repo or elsewhere on disk for testing
  (no `E:\Codebase\tonarius-test` and the like). Temporary files go in
  your scratchpad or in `test-build/`.

## Where Tonarius keeps things
- Tonarius is to live on one drive: whatever it keeps of its own — settings,
  state, logs, downloads, caches — goes in its data folder, `paths::data_dir`,
  which is the exe's folder wherever that is writable (never inside a macOS
  app bundle, which an update replaces whole; the test build stays beside its
  exe everywhere). Nothing goes under the
  user's profile, `%LOCALAPPDATA%` or the system's temp unless the OS or a
  dependency leaves no clean way around it; say why in a comment where it
  happens. The CLIs' own account folders are theirs, not Tonarius's.

## Building and testing
- **No heavy build on the PC you run on.** Tests, checks and pictures run on
  GitHub: `quick.ps1` while editing, `ci.yml` as the gate. An agent runs here
  only what GitHub cannot or what is light: `fmt.ps1`, `check-text.ps1`,
  `gate.ps1 -Group scripts`, the test build and what drives it, the environment
  tests (Docker Desktop on Windows) and the live suite (signed-in accounts
  never go to GitHub). The other scripts still work locally, for a person.
- **The gate a change passes is `ci.yml` on GitHub**, on each branch push. A CI
  run is long and billed: while a slice is being worked on, check it with
  `quick.ps1 ... -Push`, which pushes to a `quick/*` branch that starts no CI,
  and push the slice branch when the slice is done. Do not write `[skip ci]`: it
  skips the check for private names too. An agent commits with a proper message,
  pushes its own `slice/*` or `iteration/*` branch where its task, the agreed
  plan or its brief has it push (`git push -u origin <branch>`; never `--force`
  onto a shared branch), and reads the result with `./scripts/ci-wait.ps1`; it
  never reruns or cancels a run. On a slice branch a newer push stops the older
  run, and the newer one decides. It never pushes to master, which changes only
  through a PR merged on the operator's yes.
- **A slice's green CI proves that slice alone.** Where slices touch the same
  code or lean on each other, merging without a conflict is no proof: in a
  wave, bring the slice up to date with the iteration branch, let CI run on it
  before it lands, and read the iteration branch's CI after each landing.
- A single change goes as one slice, one PR, squash-merged: the PR's title and
  description become its commit on master (CONTRIBUTING.md, "Pull requests").
  A wave lands through an `iteration/<name>` branch, each slice squashed into
  it, and gets one PR into master, merged with a merge commit, as a
  `release/*` PR is (docs/development.md, "Waves of slices").
- A change to Windows-specific code (paths and file identity, junctions and
  links, ACLs, file locking and renames, the installer) runs its touched tests
  by `quick.ps1 windows-tests` before the review: Linux CI does not run that
  code.
- Run `docker` from pwsh, not from Git Bash: MSYS rewrites a bind mount there
  into one that leaves a stray `<folder>;C` beside the project. If it has to be
  Git Bash, put `MSYS_NO_PATHCONV=1` first and give the host path with its
  drive letter (`-v E:/Codebase/x:/app`).
- Scripts (PowerShell 7.4+; docs/development.md, "Scripts", has them all with
  options and exit codes):
  - `./scripts/quick.ps1 windows-tests|linux-tests -Filter <name> -Package
    <crate>`, `windows-check`, `lint` (clippy), `shots -Scenes <name>` — on
    GitHub, of the pushed HEAD, or with `-Push` of HEAD as it is (the `ui-check`
    skill has the pictures).
  - `./scripts/ci-wait.ps1` — waits for CI on HEAD. Exit 0: passed, 1: failed,
    2: timeout, 3: it could not tell, 4: passed, but a check of pushed commits did
    not. Read the code itself: a pipe hides it.
  - `./scripts/fmt.ps1`, `pwsh -File scripts/check-text.ps1` and
    `./scripts/gate.ps1 -Group scripts` — rustfmt, US English, script checks.
  - `./scripts/test-build.ps1 -FromGitHub`, `./scripts/live-tests.ps1 -FromGitHub`
    — the test build and the live tests, built on GitHub.
  - `./scripts/land-slice.ps1 <slice> <message-file>` — squashes a tested slice
    into the iteration branch and **pushes** it: for whoever leads the wave.
- Test only on the test build, never on the Tonarius in use. It keeps its log,
  settings and downloaded CLIs in `test-build/` (ignored by git) and runs
  beside the real one. `-Run -DevCaller ...` also registers a scripted MCP
  caller for exercising Tonarius tools.
- An agent runs it with `-Background` (implied by `-DevCaller` unless
  `-Foreground` is given, which an agent never passes): its window stays off
  screen, unfocused and off the taskbar. Drive it only by targeted means aimed
  at its own window: its `TONARIUS_TEST_DRIVE` file or messages to its window
  handles. Never use anything that activates a window.
- The owner's desktop is off limits: no global input (SendInput, keybd_event,
  mouse_event, SendKeys, cursor moves), no SetForegroundWindow, nothing aimed
  at a window that is not the test build's. **Console windows count too:**
  `tonarius-test.exe` and the test executables are console programs, and a plain
  `Start-Process` opens a terminal window for each. Start them through the
  repo's scripts, as `scripts/test-build.ps1` does (`CreateNoWindow`), or at
  least with `-WindowStyle Hidden` or `-NoNewWindow`.
- What writes into account folders (settings, sync, helpers run end to end) is
  tried on throwaway accounts under `test-build/accounts`, not on real ones,
  and never through a junction or symlink to one: `test-build.ps1 -Run` refuses
  links there, and a `-DevAccount` outside it. The test build's default
  accounts root is that folder.
- Before stopping a Tonarius core or the PC (a restart test, a kill), check
  `tonarius_session_list` for work in progress. A stopped session loses its turn.

## Code
- Match the surrounding code: its comment density (comments say why), naming
  and idioms. Comments describe what is there now, not what used to be.
- Windows comes first. The core also builds for Linux, for the Docker
  environments. New desktop code may be for Windows alone, gated so that
  macOS still compiles. macOS is experimental: it is built and tested on
  GitHub before a release (`gpui.yml`), and only what stops it from building
  or starting, or what a user reports, is mended. The Linux desktop is not
  supported. Code the environments use is still kept apart from Windows-only
  behavior and defaults (e.g. `defaultShell: powershell`)
  ([ADR-0052](docs/adr/0052-windows-first-macos-experimental.md)).
- Everything in the repo is in US English: code, comments, UI strings, docs.
  Enforced by `pwsh -File scripts/check-text.ps1`.

## Docs
The docs live in `docs/` (index: `docs/README.md`) and are kept current with
the code, in the same change.
- Behavior a person sees goes in `docs/user-guide/`; how a part works (its
  modules, invariants, failure modes) in `docs/architecture/`; a decision that
  is costly to reverse in a new ADR in `docs/adr/`, from `0000-template.md`.
- What a CLI was seen to do (a flag, a hook, a file format, a quirk) goes in
  `docs/cli-compatibility.md`, with the version it was seen on.
- The threat model is `docs/security/threat-model.md`, the index, and its parts in
  `docs/security/threat-model/`: read the parts a change touches, whole.
- Toolchains, scripts and CI are in `docs/development.md`. Record notable
  changes in a [fragment under changes/](changes/README.md), which CI asks for
  with a change to the product (`### None` and why, where no one using Tonarius
  would notice), and keep [Unreleased] in `CHANGELOG.md` empty.

## Both providers
Tonarius runs Claude Code and Codex side by side, and what one CLI does to a
session the other usually has its own way of doing.
- A problem found, or an improvement made, for one CLI is checked for the
  other: does it have the same behavior (an exit dialog, a prompt, a cleanup,
  a flag it refuses), and does Tonarius handle it there too? Look at the other
  CLI's actual binary or docs, not at what it is assumed to do.
- What the check finds goes into the plan, or into the report where the task
  needed none (see "Plan first"): what each CLI does, what Tonarius does about
  it, what changes. Where the other CLI needs nothing, it says why.

## Agent setup
The repo works the same for every coding agent; nothing in it is written for
one CLI only.
- This file is the only instructions file. Codex reads `AGENTS.md`, and
  Claude Code does too when there is no `CLAUDE.md` (2.1.277 and later). Do
  not add a `CLAUDE.md` or `CLAUDE.local.md` anywhere in the tree: either one
  makes Claude Code read it instead of this file.
- Skills live once, in `.agents/skills/<name>/SKILL.md`, which Codex reads.
  Claude Code reads only `.claude/skills/`, so each skill also gets
  `.claude/skills/<name>` as a symlink to `../../.agents/skills/<name>`,
  committed with it. macOS and Linux check symlinks out as they are; on
  Windows it takes Developer Mode and `git config --global core.symlinks
  true`, or the link arrives as a text file Claude Code does not see.
- The skills there are the processes too long for a line here (live tests,
  releases, CLI upgrades, security review, UI checks, commit messages); each
  one's description says when it applies.
- Once per clone, `git config core.hooksPath .githooks`: its pre-commit hook
  refuses a commit on `master` and anything under `.claude/skills/` that is
  not a symlink.
- A commit message that reaches master as it is — on `master`, `iteration/*`
  or `release/*`, and a PR's title and description — is a sentence saying
  what the change does, 72 characters at most and no type prefix, then a
  blank line, then why (CONTRIBUTING.md, "Commits"). Commits on a branch that
  is squashed (`slice/*` and the rest) need only the next rule. The
  commit-msg hook and CI refuse what strays.
- No attribution trailers in commits (`Co-Authored-By:`, the robot emoji,
  "Generated with ..."): authorship is git's author field only. Enforced by
  the commit-msg hook and, over every pushed commit, by CI.
- A setting only one CLI understands goes in that CLI's project file:
  `.claude/settings.json` or `.codex/config.toml`. Claude Code's turns off
  its commit and PR attribution and refuses `docker` with a bind mount from
  Git Bash (`.agents/hooks/docker-msys.sh`); Codex needs neither, since it
  adds no trailer here and its shell on Windows is PowerShell. Both run
  `.agents/hooks/gh-private.sh` before a `gh` command.

## Issues
- Search open and closed issues before filing; a comment or a sub-issue on
  an existing one beats a new one.
- An issue starts from a form (`.github/ISSUE_TEMPLATE/`); work an agent
  files is a Task: one outcome, the evidence seen, "Done when" bullets someone
  else can check, what is out of scope, what each CLI does. Filed with
  `gh issue create`, the body carries the form's headings. The issue is the
  spec: whoever takes it works from its text alone.
- Labels are the ones in CONTRIBUTING.md ("Issues"), changed only through
  `scripts/labels.ps1`. A question that blocks the work is a comment on the
  issue; the answer is a comment opening with `Decision:`.
- A PR that finishes an issue says `Fixes #N.` in its description.
