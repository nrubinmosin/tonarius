# Development

The Windows and Linux build scripts use Docker and the pinned Rust toolchain
([ADR-0004](adr/0004-docker-only-toolchain.md)). They need PowerShell 7.4+
(`pwsh`). Windows test executables run on a Windows host, and GitHub builds
and tests the experimental macOS build on Apple silicon. See
[Testing](testing.md) and [Releasing](releasing.md).

## Toolchains

| Tool | Pinned in |
| --- | --- |
| Rust | `src-tauri/rust-toolchain.toml`, the images' `FROM rust:<version>` and `rust-version` in `src-tauri/Cargo.toml` and `src-tauri/crates/window/Cargo.toml`; the gate fails when the toolchain file, the app's manifest and the images disagree |
| cargo-xwin, NSIS | `docker/windows-build.Dockerfile` |
| Rust nightly, cargo-fuzz (fuzzing only) | `docker/fuzz.Dockerfile` and `src-tauri/fuzz/rust-toolchain.toml`; `scripts/fuzz.ps1` fails when the two disagree |

The gate fails when the Rust pins disagree. Each base image has a tag and
digest. Build images are tagged by a hash of their Dockerfile.
`scripts/lib.ps1` also provides the build lock, build stamp and shared
container arguments. A test that runs a build script against a fake `docker`
names a lock of its own (`$TonariusBuildLockName`), so it waits for no build.

A container that compiles, and the build of a toolchain image, gets half of
Docker's processors (at least one), so that a build leaves room for other work
on the PC; cargo starts as many jobs. `TONARIUS_BUILD_CPUS` sets another number, or
`none` for no limit. GitHub's runners have none. An image build is limited only
where `docker build` has `--resource`.

On a PC the builds for tests (`windows-tests.ps1`, `test-build.ps1` and the
test exe of `fake-cli-tests.ps1`) use the `quick` profile of
`src-tauri/Cargo.toml`: the release without its link-time optimization,
`debug_assertions` off as there, built in a fraction of the time, so the build
lock is held that much less. CI's runners and every release build use
`release`, and `-Full` on `windows-tests.ps1` and `test-build.ps1` does too,
for measuring speed or load (`lib.ps1` `Get-TestProfile`). The screenshot
harness and the test Linux core are `quick` everywhere, and so is a
[quick run](#quick-runs) (`-Quick`), which also optimizes Tonarius's own crates
less for its Windows tests. In a private repository CI builds the Windows tests
so too: its runner has half the memory of a public one's, too little for the
release's link.

Tests built in cargo's `test` profile (the gate's and `linux-check.ps1`'s Linux
tests, `gpui-shots.ps1 -Fit`, the macOS workflow) have their dependencies
optimized (`[profile.test.package."*"]`, with debug information for backtraces
alone), since the window's layout tests spend their time in GPUI. Tonarius's own
crates are built as in any dev build, with `debug_assertions` and overflow checks
on everywhere. The first such run in a target folder, and the first after a
dependency moves, compiles longer for it; `cargo build` and clippy are not
affected.

## First clone

```powershell
git config core.hooksPath .githooks   # pre-commit, commit-msg and pre-push hooks
```

- In Docker Desktop, add the main checkout's folder once under Settings >
  Resources > File sharing. It covers the worktrees in `.claude/worktrees`;
  without it Docker Desktop asks about each worktree a script mounts. Share no
  folder that will be removed (a worktree, a temporary folder): a shared folder
  that is gone stops Docker Desktop at its next start with "Shared folder
  invalid" until it is taken off the list.

- The pre-commit hook refuses a commit on `master`, which changes only
  through pull requests (a commit there is usually a session outside its
  worktree; `--no-verify` when it is meant), and anything under
  `.claude/skills/` that is not a symlink. Skills live in
  `.agents/skills/<name>/`, with `.claude/skills/<name>` a symlink to it; on
  Windows that needs Developer Mode and `git config --global core.symlinks true`.
- The commit-msg hook refuses AI attribution (`Co-Authored-By:`, the robot
  emoji, "Generated with ...") on every branch. On a branch whose commits reach
  master as they are — `master`, `iteration/*`, `release/*` — it also checks
  the form in [CONTRIBUTING.md](../CONTRIBUTING.md#commits): a subject of at
  most 72 characters that says what the change does (a capital, a digit or a
  path first; no type prefix, no trailing period), a blank line, a body wrapped
  at 72. Merges, reverts and the release bump `Tonarius X.Y.Z` keep git's own form;
  there a `fixup!`, `squash!` or `amend!` passes the hook and fails CI. Any
  other branch is squashed on its way in, so the form moves to its pull
  request's title and description. CI checks the stored messages of each push
  or pull request the same way, by the branch they are on; off `master` it
  leaves out the commits `origin/master` already holds, and on `master` it asks
  the form of the first-parent line alone: the commits a merged pull request
  brought only need no attribution. A fork's branch counts as none of these,
  whatever its name. By hand:
  `sh scripts/check-commit-msg.sh [--branch NAME] FILE`, `--range A..B` or
  `--message FILE` (a pull request's title and description as one message);
  the check's own tests are `scripts/check-commit-msg.test.sh`, run in
  `gate.ps1 -Group scripts`.

- All three hooks run `scripts/check-private.sh`, which refuses what is real of
  a person ([CONTRIBUTING.md](../CONTRIBUTING.md#nothing-private)): pre-commit
  over the staged lines and new paths, commit-msg over the message and the
  author's and committer's names, and
  pre-push over the commits the remote does not have yet, which is where a
  rebase, a cherry-pick or a `--no-verify` is caught. By hand: `--staged`,
  `--message FILE`, `--range A..B`, `--tree [REV]` for every tracked file, or
  `--text FILE...` (`-` for stdin). The private names come from
  `info/private-names` in the shared git folder, `--list FILE`,
  `$PRIVATE_NAMES_FILE`, or the base64 in `$PRIVATE_NAMES`. It exits 1 on a find
  and 2 when it could not check: a list it cannot read, that is not UTF-8 text
  or has no expression in it, or, with `--need-list` or in a clone with
  `git config tonarius.private-names required` (in any file git reads), none at
  all. A hook refuses on either.
  What it does not see: text in the pixels or a compressed part of a picture or
  an archive, a name split over two lines or spelled another way, and names no
  list has. A Windows path outside a user's folder passes unless the list has it.
  The hooks and CI run the scripts of the revision that is checked out, so a
  branch from before a rule goes without it.
- `scripts/private-names.sh` says what the list lacks, for whoever keeps one:
  `--names FOLDER` where each folder is named after something private (the
  accounts, the projects), `--paths FOLDER` where a folder's whole path is but its
  name is an ordinary word (`--paths D:/`). It tries each the ways it is written,
  by `check-private.sh` itself and against the list the hooks would use, and
  prints what gets by with an expression that would catch it and the number of
  tracked files that one would refuse. `--add` writes the expressions into the
  list, but leaves out one that refuses files unless its name is given:
  `--add NAME...`. `--ok NAME...` says once that a name is not private, kept beside
  the list in a file with `-ok` after its name. Else it writes nothing, and never
  inside a worktree of a repository. The folders can stand in the clone's settings:

  ```sh
  git config --local --add tonarius.private-names-in E:/studio/clients
  git config --local --add tonarius.private-paths-in E:/
  sh scripts/private-names.sh          # exit 1: something is missing
  ```

  An expression finds the name as a word of its own, in any case, its parts
  joined by another sign or none (`amber-tide`, `Amber Tide`, `ambertide`). Grown
  into a longer word it passes (`AmberTides`, `myAmberTide`): list that form too if
  it is in use. A name of one letter or of signs (`C#`) is said to be passed over.

  It prints private names, so it refuses to run in CI. Run it after making a
  project or an account, and set the secret again after a change ([CI](#ci)).
- The commit-msg and pre-push hooks run `scripts/check-address.sh`, which
  refuses an email address on a commit or a tag that is neither the project's nor
  a GitHub noreply one
  ([CONTRIBUTING.md](../CONTRIBUTING.md#your-address-on-a-commit)). It is in
  commit-msg because git runs no pre-commit hook for a merge. CI runs it beside
  the private names, over the same commits: on a push to this repository
  (`ci.yml`, `pushed.yml`), not in a fork's own CI, and on a pull request from a
  branch of it, not from a fork. There it asks GitHub whose a refused commit is:
  one by another account than the owner's passes. On `master` one by no account
  passes too where a merge brought the commit in, not on the first-parent line.
  An identity that is not a name, one address and a time is refused anywhere.
  Over a range this check and the one for private names read the commits as git
  stores them (`scripts/check-commits.sh`), not as `git log` shows them, and
  refuse one with a header git does not write (`change-id`, which some other
  tools add, is one) or a NUL in it. By hand: `--commit`, `--range A..B`, `--tag OBJECT`; `--no-local` before them
  passes over this clone's `tonarius.address`, for a look at what is about to be
  published. Its tests are `scripts/check-address.test.sh`,
  run in `gate.ps1 -Group scripts`.

- An agent's `gh` command goes through `.agents/hooks/gh-private.sh` first, a
  pre-tool hook of both CLIs. One that posts nothing passes at once. One that
  posts passes only if the hook can read all of it as it stands: words written
  out in full, and files that are there and that no other command on the line
  may change (or change the folder of). A variable, a `$(...)`, a
  here-document, standard input, a pattern, or letters of flags written together
  with `-F` is refused. So is any `gh`, even one that only reads, in what
  another shell on the line is given (`bash`, `sh`, `pwsh`, `cmd`, `eval` and
  the like: its arguments, its here-document, a pipe into it; `gh codespace
  ssh` counts as one). The way that
  always works is to write the text to a file in one call and post it in the
  next with `--body-file FILE`, alone on its line. Some commands publish what
  the hook cannot read however they are written, and are refused: `gh skill
  publish` without `--dry-run` or `--fix` (it pushes and releases), `gh gpg-key
  add` and `gh ssh-key add --type signing` (anyone can read the title, and a
  GPG key's email addresses), `gh copilot` given anything but `--help` or
  `--remove` (an agent that can post), and a command that posts and is not one
  the hook knows. `--help` and `-h` pass where gh takes them for its help flag
  and so runs nothing. What `secret`, `variable` and the like keep with the
  account or the repository passes. A file a command sends is read however it
  is given: by `--body-file` and its like, or as a word (`release upload`,
  `gist create`, `issue artifact create`, `repo deploy-key add`). Codex runs a
  project's hooks
  only once they are trusted
  ([cli-compatibility.md](cli-compatibility.md#the-hook-before-a-gh-command)).

  The hook guards against a slip, not against someone set on getting past it.
  It does not see a `gh` run by a script, an alias, a function's or a
  variable's value (`$G issue create`), a name put together from pieces, a
  program that is no shell (Python, `ssh`, `Start-Process`, `source <(...)`),
  another program that posts (`curl`), or a web page. One more way to hide a
  `gh` from it belongs in this list, not in the hook: what gets by is caught by
  `posts.yml` and `commit-comments.yml` after the fact.
- The tests are `scripts/check-private.test.sh`, `scripts/private-names.test.sh`,
  `scripts/check-private-event.test.sh` (which needs `jq`; without it the gate's
  summary shows it as SKIPPED, and in CI it fails) and `.agents/hooks/gh-private.test.sh`, run in
  `gate.ps1 -Group scripts`, which also checks every tracked file.

## Scripts

The gate a change passes is [CI](#ci) on GitHub, not a run of the scripts
below. `ci.yml` runs on each branch push. An agent commits with a proper
message, pushes its branch ([CI](#ci)) and reads the result with
`./scripts/ci-wait.ps1` (or `gh run list` and `gh run view`). ci-wait's exit
code is how the run ended, which a pipe hides (`... | tail` exits 0); read it
before piping, or look for the failed jobs in what it prints. While editing, an
agent has tests, checks and pictures run on GitHub too, with
`./scripts/quick.ps1` ([Quick runs](#quick-runs)): no heavy build on the PC it
works on. Of the scripts below it runs there only what GitHub cannot, or what
is light: `fmt.ps1`, `check-text.ps1`, `gate.ps1 -Group scripts`, the test build
and what drives it, the environment tests (Docker Desktop on Windows) and the
live suite (signed-in accounts never go to GitHub). The others still work for a
person who wants them; every Docker build on one PC holds a machine-wide lock
(`Use-BuildLock`), so they run there one after another. A script refuses a switch
it does not know before it does anything (`[CmdletBinding()]` on its `param`,
which `scripts/lib.test.ps1` holds each one with parameters to).

| Command | What it does |
| --- | --- |
| `./scripts/ci-wait.ps1` | waits for the `ci.yml` run of a commit (`-Sha`, HEAD by default; a prefix that fits runs of several commits is refused, naming them) on a branch (`-Branch`, the current one by default; with `-Sha` alone, the commit's run on any branch, a prefix being completed from the checkout) in the origin repository (`-Repo`), first for it to appear (GitHub may lag behind the push), then to finish; `-TimeoutMinutes` (120). Read-only: it reruns and cancels nothing. Each poll (`-PollSeconds`, 60) is one `gh run view` call, which answers for the run's status, conclusion, attempt and jobs together, so a rerun cannot pair one attempt's conclusion with another's jobs; a new attempt is followed. A commit can have several runs (one for the push, one for the pull request), and each counts: each poll also lists them, as does the check before a finished run counts, and follows one that failed before one still going; a newer one still going is followed before an older one. Exit 0 takes all of them that were not stopped to have succeeded, so a run that failed makes the exit 1 even where another of the commit passed, and one stopped beside a passed one says nothing. It **fails fast**: as soon as a job has failed it prints that job with its failing steps and the tail of its log (read from the job log REST endpoint, `gh api repos/{repo}/actions/jobs/{id}/logs`, because `gh run view` refuses logs while the run goes; if that fails it says the log comes when the run ends), lists the jobs still running and exits 1, leaving the run going. A job that was canceled while the run goes on counts as a failure too, but only when seen on two polls in a row, which gives the run's own canceled conclusion (a newer push taking it down) the chance to end the wait first; that exits 1 saying "canceled". On a `slice/*` branch it also reads the [checks of pushed commits](#ci) of the whole branch: it waits for them to end, and where the run passed and one of them did not, it says both and exits 4. There, where [CI](#ci) stops a run for a newer push, a run stopped so is neither passed nor failed: it exits 3 naming the newer run, which decides. `-WaitAll` waits for the whole run instead, then reads its failed logs with `gh run view --log-failed`, or, where that gives none, as it may right after a run's end, from the failed jobs' own. On success it prints the run's id, url and each job's conclusion. The last `-LogLines` (40) lines of a failed log are shown, a job's log ending at its last `##[error]` line, not at the cleanup after it, and above them the errors those lines do not reach: rustc's and clippy's error blocks, a failed test's name and panic, `FAIL` and `HUNG` lines, each once and 60 lines at the most. The last pause before `-TimeoutMinutes` is cut to what is left, so the deadline gets a final poll. A GitHub rate limit (HTTP 403 or 429), also on the login check, is waited out, 2, 4, 8 minutes and then 10 at a time, and does not count as a `gh` failure; it still ends at `-TimeoutMinutes`. `gh` output that carries escape codes, literal `^[` characters among them, is cleaned for the log tail, and a call `gh` refuses for its escape sequences is repeated with `--allow-escape-sequences` where this `gh` has that flag. Needs `gh`, logged in. Exits 0 on success, 1 on a failed run or job, 2 on timeout, 4 when the run passed and a check of pushed commits did not, 3 when `gh` is missing or not logged in, the repository, branch or commit cannot be worked out (a failed `git` lookup included), or `gh` fails five times in a row in one kind of call (listing runs, viewing the run; rate limits aside) while it polls, or a newer push replaced the run. Its decisions and its polling loop, with `gh` replaced, are tested on sample JSON by `scripts/ci-wait-lib.test.ps1`, a step of the gate |
| `./scripts/quick.ps1 <what>` | a [quick run](#quick-runs) on GitHub of the pushed HEAD (`-Push` pushes it, to a branch that starts no CI, and needs the [check of pushed commits](#ci) to have passed for it; `-Ref` another pushed branch): `windows-tests`, `linux-tests`, `windows-check`, `lint` (clippy, Linux and Windows, as CI runs it), `shots`, `test-build` or `live-tests` (which only builds, for `live-tests.ps1`), with `-Filter`, `-Package`, `-Scenes`, `-Size` and `-Repeat` as the scripts take them (the first four at most 200 characters each). Waits, prints the end of a failed log, downloads into `test-build/quick/`. Exit codes as `ci-wait.ps1`'s, also under `pwsh -Command` ([exit codes](#exit-codes-under-pwsh--command)). Tested on made-up input by `scripts/quick-lib.test.ps1`, a step of the gate |
| `./scripts/gate.ps1` | US English, PowerShell script tests, toolchain pins (the Rust version, a digest on every base image, and the proxy build test's plugins image being the environment recipe's), Rust formatting and lints, Linux tests and the macOS bundle script tests. Stops at the first failing step, but for clippy: the steps after a failed clippy run all the same, and the gate still fails. Reports a summary. The script checks are one step: their files run side by side, all to the end whatever fails (a processor each on GitHub's runners; on a PC at most a quarter as many files as it has processors, below normal priority and, on Windows, on a quarter of the processors (not where it has more than one processor group), with all they start in turn, so that whoever works there can go on), and the summary gives each file's time. A file still running after 10 minutes (5 on GitHub's runners) is stopped and fails, with what it had written |
| `./scripts/gate.ps1 -Group scripts` | the PowerShell checks and commit-message tests on the host. Alone, it builds nothing and does not wait for the build lock. Other groups are `rust`, `windows`, `release`, and `lint` (both clippies and no more); `-Group scripts,rust` runs several |
| `./scripts/fmt.ps1` | rustfmt of the pinned toolchain over the workspace's crates (`src-tauri/rustfmt.toml`), writing to the tree; `gate.ps1 -Group rust` only checks. It builds no crate and takes no build lock, so it takes seconds. It needs the Linux toolchain image, and makes it first where it is missing. A rewritten file has LF endings, on a CRLF checkout too |
| `./scripts/check-changes.ps1` | validates changelog fragments and requires one for product changes on feature branches |
| `./scripts/check-threat-model.ps1` | holds each file of the [threat model](security/threat-model.md) to a size that can be read whole, and checks that the links in every Markdown file lead somewhere |
| `./scripts/labels.ps1` | creates or updates the issue labels CONTRIBUTING.md lists; `-Prune` deletes every other label, `-DryRun` prints the `gh` calls instead. Needs `gh`, logged in |
| `./scripts/repo-settings.ps1 -Repo <owner/name>` | sets the [repository's settings](#repository-settings) on GitHub, saying each change first; `-Check` only names the differences (exit 1). Exit 2: it could not tell |
| `./scripts/gate.ps1 -Windows` | adds CI's Windows clippy and [release-flavor check](#ci). The test builds below run no clippy, so this is the local check for a lint in Windows-only code. It does not check the tests without what `debug_assertions` gates, as CI builds them (`windows-tests.ps1 -Check` does) |
| `./scripts/windows-tests.ps1 -Build -Run` | the workspace unit tests and the vendored GPUI Windows crate tests cross-built as Windows executables (files named by cargo's JSON messages), copied to a folder of their own and run on this machine. `-Build` and `-Run` also work separately. `-Dir` selects the staging folder, which defaults to `test-build/windows-tests`. `-Build` writes only into a folder directly in `test-build/`. `-Filter checkout::tests,codex::trust::tests` runs tests matching either name fragment. Pass comma-separated fragments with `pwsh -File` or a string array from a PowerShell session. A filtered run fails before any test for a fragment that no test's name contains, and if no tests pass. Tests behind `debug_assertions` (many of the native window's) are in neither profile it builds: a filter that names only those is left out and named while the others run (alone, it is refused); it says at its end which of them a wider one left out, and points to `linux-check.ps1 -Filter`, which runs them, as CI's `rust-linux` does. `-Package tonarius-docker-proxy,tonarius-window` builds the tests of the named crates alone, which holds the build lock for much less time (`gpui_platform_windows` only when named; `-p tonarius` still compiles the window and GPUI it depends on), and stages them into `test-build/windows-tests-package`, leaving the full set's executables; `-Run -Package` runs the named crates' alone, and fails for one with none there. On a PC it builds in the `quick` [profile](#toolchains), and in the release's with `-Full`. `-Check` type-checks those crates' tests with `-Build`'s profile and flags without building them (the integration tests too, which `-Build` leaves out), so a test that uses what only `debug_assertions` builds have fails here rather than in CI. `-Repeat 20` runs what was built that many times over, for a flaky test; `-Run` runs every executable and fails at the end for any that failed, and stops one still running after `-HangSeconds` (900), naming in `HUNG:` lines the tests that did not end. With several `-Package` names `-Build` builds them together; where one does not compile, the errors of all are named, nothing is staged and no test runs; `-Quick` builds a runner's [quick run](#quick-runs). `-Check` takes `-Package` and the build lock: about 2 minutes the first time in a checkout and under a minute after an edit, where CI's `-Build` step takes about 18. The results go to the output stream, so `*> log` keeps them. |
| `./scripts/linux-check.ps1` | the workspace built for Linux and all its unit tests run there, the Unix code (`keeper/`, `procs/unix.rs`, parts of `pty/`) included, which the Windows build leaves out (`gate.ps1 -Group rust` and the macOS workflow compile it too). `-Filter relay,mcp::size` runs the tests whose names contain any of the fragments, all in one build, and fails before any test for a fragment that is in no test's name, or in ignored tests' alone. `-Package tonarius` builds and runs those crates' tests alone (several in one build; no test runs unless all compile, and the errors of every crate that does not are named), a failing test executable does not stop the next, and `-Repeat 20` runs them that many times over. Checkout mounted read-only, on Windows as a copy made before the build ([why](#linux-checks-on-windows)); caches in named volumes |
| `./scripts/docker-proxy-test.ps1` | builds a per-run copy of the Linux sidecar under the build lock and exercises its API and approval socket against Docker Desktop with an environment image it builds from the recipe and Ryuk 0.12.0. Pulls Ryuk if absent; removes the test pull and the image's tag afterward. See [Docker API proxy](architecture/docker-proxy.md). |
| `./scripts/docker-proxy-build-test.ps1` | exercises buildx 0.39.1, Compose 5.8.1, image ownership, notices and refused builds through the standalone proxy. Pulls the pinned Docker CLI image if needed and removes that pull and the labeled test resources afterward. |
| `./scripts/test-build.ps1` | the test build, `test-build/tonarius-test.exe` (below); `-Test` is the Windows tests; `-Run -Notifications` to check its notifications; `-Full` builds it, and `-Test`'s tests, in the release's [profile](#toolchains); `-FromGitHub` builds nothing and takes GitHub's build of the pushed HEAD (`quick.ps1 test-build`, which refuses an exe of another commit), and with `-Push` of a HEAD not pushed yet. `-Run` starts the app with none of the script's handles, so a caller that reads its output is not held until the app exits, and says its process id |
| `./scripts/build-windows.ps1` | the release exe, `src-tauri/target/x86_64-pc-windows-msvc/release/tonarius.exe` (self-contained), built with `cargo xwin build`; `-Source <folder>` builds another tree and writes the same paths there (the local release builds a git export that way) |
| `./scripts/build-windows.ps1 -Installer` | and the unsigned NSIS setup, made by makensis from `src-tauri/windows/installer.nsi`: `…/release/bundle/nsis/tonarius_*_x64-setup.exe` ([below](#installer)) |
| `./scripts/installer-cases.ps1 -Build` | the setup for the [installer cases](#installer-cases), into `test-build/installer-cases`; `-Run` works on a GitHub-hosted Windows runner alone |
| `./scripts/build-linux-core.ps1 -Out <directory>` | the Linux x86-64 release core and its build fingerprint, from the pinned Debian 13 Rust image. Its output path must have no links or junctions. Release builds get a fresh anonymous target volume, removed with the build container. A separate Debian 13 runtime container loads the exe as an unprivileged user with no network or capabilities and checks its fingerprint |
| `sh scripts/macos-app.sh <exe> <version> <out-dir>` | `Tonarius.app` from a macOS build of the exe, with an ad-hoc seal (`codesign -s -`, no identity) where `codesign` is there; on a Mac (`TONARIUS_APP_DRY_RUN=1` elsewhere, as `scripts/macos-app.test.sh` in the gate does). The macOS workflow ([below](#ci)) runs it |
| `./scripts/gpui-shots.ps1` | the native window's demo scenes as PNGs in `test-build/shots/gpui/` ([below](#native-window-shots)); `-Scenes <parts of names>`, `-NoBuild`, `-BuildOnly`; `-Scale 100,125,175` shoots each at those window scales; `-Size 683x400` at those window sizes; `-Cpus 4` holds its containers to that many CPUs instead of half of Docker's, `-Cpus 0` to none; `-Fit` runs the fit check ([below](#fit-on-small-screens)) and shoots each scene at its sizes into `fit/` under the output folder; `-Out` names another output folder |
| `./scripts/fuzz.ps1` | the fuzz targets over the transcript readers and the reader of question pages, built and run in `docker/fuzz.Dockerfile`'s image; `-Seconds`, `-Reproduce <file>`, `-Minimize` (see [testing.md](testing.md#fuzzing)) |
| `./scripts/live-tests.ps1` | the live suite on real CLIs and throwaway accounts (`scripts/test-accounts.ps1`); without a signed-in account, the tests that need none; exits 2 when some were left out (all of them, where no CLI is found); `-Filter` runs those it names; `-FromGitHub` builds nothing and takes GitHub's build of the pushed HEAD (`quick.ps1 live-tests`), with `-Push` of one not pushed yet, and exits 1 without a build; never run by CI, see [testing.md](testing.md). It runs the test build's managed CLIs, found through their `state.json` record, or else the matching `.exe` on `PATH` (`scripts/live-tests-lib.ps1`, which also picks the tests; tested on made-up input by `scripts/live-tests-lib.test.ps1`, a step of the gate) |
| `./scripts/release.ps1` | bump the version and collect changelog fragments, or tag a release for the workflow (see [releasing.md](releasing.md)) |
| `./scripts/land-slice.ps1 <slice> <message-file>` | squash a CI-tested slice that holds the current iteration branch's tip into it, push it, then delete the landed slice. It refuses a slice whose [checks of pushed commits](#ci), those of its quick runs included, did not all pass, or are not over. `-WhatIf` checks the prerequisites and shows the plan; `-AllowBehind` takes a slice that lacks commits which cannot matter to it ([Waves of slices](#waves-of-slices)). Every CI run of the slice's commit that was not stopped has to have succeeded, as for `ci-wait.ps1` |
| `./scripts/clean.ps1` | lists landed slices and old build leftovers ([below](#what-is-kept-where)). `-Apply` deletes the marked entries and waits for a build in progress |
| `./scripts/supply-chain.ps1` | the supply-chain checks: cargo-deny and gitleaks ([below](#supply-chain)) |
| `./scripts/third-party-notices.ps1 -Out <file>` | the license texts and source for each crate linked into the Windows exe, the Rust standard library inventory, and the components listed in `third-party-licenses/components.json`. The installer ships the notices and the release publishes them in its licenses zip. The script fails when a shipped crate has no license text |

In Claude Code on Windows, `.agents/hooks/docker-msys.sh` refuses a Git Bash
`docker` command whose bind mount MSYS would rewrite; run Docker from pwsh.
Where the hook's `awk` is missing or fails, it refuses every command that
mentions Docker, saying so, and lets the rest through. Its tests
(`docker-msys.test.sh`) run in the gate's scripts group.

For a test window provisioning an environment, build the local guest with
`./scripts/build-linux-core.ps1 -Test -Out test-build/environment-test`.
Set `TONARIUS_TEST_LINUX_CORE` for the test window process to the absolute path of
`tonarius-test-linux-x86_64` in that directory. Use the same checkout as the
Windows test build. The guest handshake must report the window's version
and fingerprint, which includes the test flavor. A release build cannot
use this override.

To exercise the internal [Docker environment driver](architecture/docker-environments.md)
on ordinary-token Windows x64 with local Docker Desktop in Linux mode:

```powershell
./scripts/test-build.ps1
./scripts/build-linux-core.ps1 -Test -Out test-build/provision-artifacts
./scripts/environment-tests.ps1 -Case Provision
```

The last command stages the matching test executables in a new directory
under `test-build` and builds the Debian 13 image from `docker/env-tonarius`.
It does not launch a window or sign a CLI in. It provisions the longest
supported test name, checks the real socket, runtime, mounts and guest
accounts for both providers, and checks that the partial tree, executable
and management container survive interrupted checkpoints and restart. It
removes what it made; only a run that fails keeps its logs, in
`test-build/provision-*` ([testing.md](testing.md#what-a-run-leaves)).

### Exit codes under pwsh -Command

`pwsh -File scripts/x.ps1` ends with the script's exit code. `pwsh -Command`
does not: a script's `exit` ends the script alone, and pwsh then exits 1 for
any failure, or 0 where what ran last succeeded, as a command after the script
does, or a redirection around a block holding it
(`pwsh -Command "& { ./scripts/x.ps1 } *> log"`). `quick.ps1` sets the
process's exit code itself, so it is right however it is called. For the other
scripts, call them with `-File`, or end the command with `exit $LASTEXITCODE`.

### What is kept where

Nothing temporary grows without end, and what every check reuses is not thrown
away after each run: it goes by age since it was last used, or past a size.

| What | Kept |
| --- | --- |
| `tonarius-linux-target`, the Docker volume of every Linux check | up to 20 GB. Past that, each run of a check ends by removing the units used longest ago (`scripts/trim-target.sh`), never one used in the last two days; a warm set is some 14 GB. Incremental compilation is off there: every check starts with `cargo clean -p`, which removes what it would read |
| Checkout copies, `tonarius-checkout-*` volumes | until the run ends. A run killed outright leaves its own: `clean.ps1` takes it |
| Local and origin `slice/*` branches | `clean.ps1` lists each tip's date and takes only slices proven to have landed in `origin/master` history. Open pull requests and worktree checkouts keep their branches |
| Build images `tonarius-linuxcheck`, `tonarius-winbuild`, `tonarius-linux-core-runtime`, `tonarius-fuzz` | the one each checkout's Dockerfile names. The next image build removes another's tag once no build used it for 7 days |
| Cargo targets of each worktree: `test-build/target`, `test-build/fake-cli-release-target`, `src-tauri/target`, `src-tauri/fuzz/target` | `clean.ps1` takes one not built for 7 days |
| What a script writes in each worktree's `test-build/`, by its exact name: `*.log`, `provision-*`, `acceptance-artifacts-*`, the staging folders (`windows-tests`, `live-tests`, `notices`, ...), the script tests' folders, and each set under `shots/` holding only pictures as `gpui-shots.ps1` names them (the list is at the top of `scripts/clean-lib.ps1`) | `clean.ps1` takes what was not made or written for 14 days. A `provision-*` is there only of a run that failed or was killed. One whose `acceptance.json` names a volume that still exists stays, and so does one with a `run-ledger.json`: its run left something in Docker ([testing.md](testing.md#what-a-run-leaves)) |
| The Windows tests' temp folder, `tonarius-windows-tests-<id>` in the system's temp (one for each staging folder: many tests need a folder outside any checkout) | gone after a run that passed. A failed one's stays until the next run empties it; `clean.ps1` takes it after 14 days |
| A test's folder in the system's temp, `tonarius-<name>-<process id>`, by the names the sources under `src-tauri/` give | `clean.ps1` takes one not made or written for 14 days with no process under that id, and names a younger one |
| `test-build/accounts` (sign-ins), and everything else: notes, `*.txt` and patches, a git checkout or a folder holding one, any other name | until a person removes it |
| The cargo registry volumes, `tonarius-xwin-cache` and `tonarius-fuzz-target` | until a person removes them: a few GB, which every build reads |

For slices, an ancestor of master proves itself. After a squash, cleanup
compares the slice with its merge base and looks for each changed path's exact
file version and mode in master's history. It matches deletions against the
version removed. A change incorporated into a different version of the same
file can stay on the list for review. The raw history scan uses object IDs
instead of reading and comparing patches for each slice, which takes many
times longer. `-Apply` rechecks master, open pull requests and
worktrees, and deletes only the slice tips it listed.

`clean.ps1` only names what it does not know as ours, so a new script's
scratch waits for its pattern: once nothing in it is newer than 14 days, or at
once past 1 GB. An environment's `tonarius-env-*` volume that no container has is
named too. Ages are the newer of creation and write time, and a file moved in,
or copied with `robocopy`, keeps both: an old log or set of shots brought into
`test-build/` today counts as old. The script judges each thing again right before removing
it, goes through no link, leaves what a running process or container names or a
build holds locked, touches no other volume (an environment's `tonarius-env-*`
included) and never runs `docker prune`. Once a wave has landed, run it, read
the list and run it again with `-Apply`.

### Linux checks on Windows

A bind mount of a Windows folder answers a name Windows cannot hold, such as
`C:\acc`, with "Invalid argument" instead of "not found", and tests that pass in
CI fail. So on Windows `Invoke-LinuxCargo` (gate.ps1, linux-check.ps1,
`gpui-shots.ps1 -Fit`) first copies the checkout, without `.git`, `test-build`,
the target folders and other worktrees, into a volume of the run's own, which
the build mounts read-only at `/app`, as CI mounts its checkout, and which the
run removes. CI and other hosts mount the checkout itself. A run killed outright
may leave its volume, named `tonarius-checkout-*`, which
`clean.ps1` removes.

cargo reports errors on stderr, which `| Select-Object` does not take:
`linux-check.ps1` puts both streams of its run into one for that. A formatting
check needs no build: `gate.ps1 -Group rust` runs `cargo fmt --check` first,
and since the checkout is read-only there, `./scripts/fmt.ps1` does the
formatting itself, in a container that may write to the tree.

Write release notes in `changes/<slug>.md` with a lowercase slug and a
`###` heading such as `### Fixed`, followed by at most four bullets of one line
and 160 characters each. Use `### None` with one line that says why when a
product change needs no note. The scripts group
runs `check-changes.ps1` to validate [the fragment format](../changes/README.md)
and keep `## [Unreleased]` empty. A pull request uses its target branch as
the base. For a push or local check, the checker chooses the closest merge
base with `origin/master` or `origin/iteration/*`, excluding the branch being
checked.
Product changes need a fragment added in the diff or the branch's own
fragment already present in the tree. Name that fragment after the branch
without its prefix. The rule covers the app, native UI, installer, shipped
assets, vendored crates, `Cargo.lock`, and Cargo's product dependency,
feature, and release profile tables. Dedicated test files are exempt. On
`master` and versioned release branches, only the content checks run.

`pwsh -File scripts/check-text.ps1` checks every text file git tracks,
and new ones it does not ignore, for letters outside the Latin script and
British spellings, and that known text types are UTF-8; generated, vendored and license files, binaries and links are passed
over. Pass file paths to check only those files.
A line that must keep its wording carries a `lang-check: allow` comment, either
on that line or alone just above it.

`pwsh -File scripts/check-threat-model.ps1` holds the threat model's files, the
index and everything in `docs/security/`, to 60,000 bytes and 1,500 characters a
line, so that a person or an agent can read any of them whole. Its message says
what to do with a file that grew past that. It also checks every relative link and anchor in
every Markdown file of the repository, and a path into that folder named in code
or a skill.

## The test build

Test only on the test build, never on the Tonarius in use
([ADR-0006](adr/0006-isolated-test-flavor.md)):

```powershell
./scripts/test-build.ps1 -Run                  # build and start it
./scripts/test-build.ps1 -Run -Background      # window off screen, unfocused, off the taskbar
./scripts/test-build.ps1 -Run -DevCaller -DevFolder <project folder> -DevAccount test-build\accounts\<provider>\<name>
                                               # plus a scripted MCP caller (implies -Background unless -Foreground)
./scripts/test-build.ps1 -Run -NoBuild         # start the last build
./scripts/test-build.ps1 -Test                 # the Rust tests, built for Windows, run here
```

- Its own identifier and name (`tonarius.test`, "Tonarius Test":
  `src-tauri/src/identity.rs`, from `TONARIUS_FLAVOR=test`), no updater; log,
  settings and downloaded CLIs live beside its exe in `test-build/`
  (ignored by git), so it runs alongside the real one.
- Started by `test-build.ps1` it installs the newest CLIs by itself, with nobody
  there to say yes: the script sets `TONARIUS_TEST_CLI_UPDATES=automatic`, which
  only the test flavor reads (`cli/consent.rs`), and `environment-tests.ps1` does
  for the case that runs the real CLIs, whose environment is told the same. With
  `-AskForClis` it goes by its settings, which ask. Another copy of a release that
  runs unattended needs `"cliUpdates": "automatic"` in its own `settings.json`.
- Its default accounts root is `test-build/accounts`. Anything that writes into
  account folders is tried on throwaway accounts there, never through a junction
  or symlink to a real one: `-Run` refuses links there, and a `-DevAccount`
  outside it.
- Its temporary folders go beside that, in `test-build/tonarius-temp`, which is in its
  own data folder, where no helper may work (`agents/admission.rs`). So in the
  test build alone a chat in a temporary folder cannot start a helper there: it
  names another folder, or the accounts root is set outside `test-build/`. A release keeps
  temporary folders out of its data folder.
- `scripts/test-accounts.ps1 clone` leaves the source login behind. A person
  gives the throwaway account its own fresh sign-in under
  `test-build/accounts`. See the Claude Code and Codex sign-in steps in
  [Testing](testing.md#accounts).
- `-Notifications` (with `-Run`) makes the "Tonarius Test" Start menu shortcut
  that Windows needs to show the test build's toasts, and a hidden `pwsh`
  removes it once that test build has exited; so does the script itself when
  the start fails or is interrupted. A logoff or a reboot ends that `pwsh` with
  the shortcut left, which the next run of `test-build.ps1`, with any switches,
  removes. Without `-Notifications`, `-Run` writes nothing else outside
  `test-build/`.
- `-DevCaller` sets `TONARIUS_DEV_TOKEN` (+ `TONARIUS_DEV_FOLDER`, `TONARIUS_DEV_ACCOUNT`),
  registering a caller `dev` whose spawns are top-level chats.
- Drive its UI only with the [test driver file](#native-window-shots) or messages
  to its own window handles. No global input and no `SetForegroundWindow`.
- Before stopping a core or the PC, check `tonarius_session_list` for work in progress.

The Docker environment acceptance case builds matching test artifacts with
those same pinned scripts. Run `./scripts/environment-tests.ps1 -Case EndToEnd -Build`
on either Docker Desktop Linux backend. It stages a separate background
window and writes its evidence under `test-build/`. See
[Testing](testing.md#docker-environment-acceptance) for its scope and the
separate operator-driven provider probe.

## Screenshots

The screenshots are the native window's demo scenes, shot as below. Shooting
a running Tonarius would shoot whatever is open in it; the scenes retake every
picture from the same invented chats and accounts. The README's and the user
guide's pictures in `docs/screenshots/` are copied from a run's light and
dark scenes: `panes.png` from `chats-4-light.png`, `dark.png` from
`chats-2-dark.png` and `new-chat.png` from `dialog-new-chat-light.png`.

### Native window shots

`./scripts/gpui-shots.ps1` shoots the native window: it builds
`test-build/tonarius-window-shots.exe` (the window crate's `shots` feature, in the
`quick` [profile](#toolchains)) in the Windows
image and runs it on the machine it was started on. An agent has both done on
GitHub (`./scripts/quick.ps1 shots -Scenes peek`, with `-Size 683x400` at that
window size), where the pictures are drawn
in software with a Windows Server's fonts, so compare them with pictures taken
there, not with a PC's. Each scene of `src-tauri/crates/window/src/demo.rs`, in light
and dark, is opened over a fake host past the right edge of the displays,
never activated, and rendered in the app (`Window::render_to_image`) to
`test-build/shots/gpui/<scene>-<theme>.png`; a frame with nothing drawn
fails the run. It needs gpui's test support, so the app's exe never carries
it. The macOS workflow (`.github/workflows/gpui.yml`) runs the same harness.

`-Fit` runs the fit check ([below](#fit-on-small-screens)) in the Linux
image, then shoots every scene at each of its sizes into
`test-build/shots/gpui/fit/<scene>-<theme>-<w>x<h>.png`, to look at.

Up to four of the harness run at once (`--part N/OF` gives each its share of the
scenes), at about 5 s a shot each. `-Scenes` takes several parts of names
(`-Scenes peek,title`). `-Size 683x400` shoots at a window size of your own, in
logical pixels, and `-Cpus` sets the cap of the build's and the fit check's
containers.

The same exe runs the terminal's burst bench:
`test-build/tonarius-window-shots.exe --bench 60 test-build/bench.json` feeds a
terminal pane 60 s of synthetic bursts through the seam a session's output
takes and writes its frame times, latencies, lock waits and the grid's
checksum against a headless replay (architecture/native-window.md,
"Screenshots").

`test-build/tonarius-window-shots.exe --load 2 test-build/load.json` measures what
the window costs while chats work: idle, one pane, four, chats off the board,
streaming, a flood of output, typing, minimized and on another virtual desktop,
2 s each, three rounds, about three minutes in all. Before them it prints what
a terminal with a full scrollback takes in memory at three sizes, and how fast
it was parsed (`memory`). For each scenario it prints
the frames a second, the window thread's own processor time (which a busy PC
does not change much) and that time a frame by part, and for typing the time
from a key to the present that shows its echo. Names after the file
(`streaming`, `four`, `memory`) pick scenarios.

The test build's board shows the chats of its own `window/chats.json`; their
accounts must be under `test-build/accounts`. For a smoke run that may use
no global input and must not touch the clipboard, `TONARIUS_TEST_DRIVE` names a
file of lines the window acts on (`keys ctrl-c enter`, each key pressed and
let go of, `text words`,
`focus 2`, `row 3`, `show 3`, `put 2 3`, `send 2 3`, `add-pane 3`, `carry 3 2`, `swap 1 2`, `unseat 1`, `toboard`, `dump`,
`close`, one a line, read every 200 ms once its newline is written; `dump`
writes the board's state into Tonarius's log, and `status`, `terms`, `panels` and
`dialogs` the status bar's, the terminals' (with what a copy just made says in
the pane's strip), the panel's and the dialog's; `viewer open <path>` shows a
file, and `viewer editor` and the like press the viewer's buttons; with a hook's page up in
Library, `library-says` writes what that page says of the hook and of each
account; the
status bar, orphan line, notices, dialogs and panels take commands of their
own, all listed in `src-tauri/crates/window/src/drive.rs`) and `TONARIUS_TEST_CLIPBOARD` a JSON file standing in for the
clipboard (`{"text": ...}`, `{"files": [...]}` or `{"image": true}`; an image
or nothing types `[test clipboard: image key]` rather than press the CLI's
key, which would read the real clipboard). They are compiled into the test
build alone (the `tonarius_test` cfg both build scripts set for
`TONARIUS_FLAVOR=test`); a release has none of them.

## The native window

The window crate, `src-tauri/crates/window` (package `tonarius-window`), is a
member of the workspace `src-tauri/Cargo.toml` makes, on its lockfile, and
builds with the app: every script above that builds the exe builds it. Its
pins are exact (`gpui`, `gpui_platform` and `gpui-component`, moved
together), and GPUI's Windows crate and its Direct3D renderer are vendored and patched
(`src-tauri/vendor/`, PATCHES.md says what and why; `cargo fmt` and clippy
leave them alone, and so does the text check). Its nine patches, each marked
`tonarius patch`: shaders compiled at runtime (so a Linux cross-build of a
release builds), unattended windows (the test build's and the shots'
background mode), frames on demand (no redraw on every vsync), frames
through input (a window presents on every vsync for a second after the
person's input, for variable-refresh monitors), an opaque swap chain,
Draw and Present diagnostics, presents that do not wait for the GPU, bounds
on the glyphs a window keeps and on tasks the thread pool refuses, and a
missing monitor logged once. `scripts/windows-tests.ps1` builds the vendored
crates' unit tests explicitly because they sit outside the workspace, and runs
them on Windows locally and in CI. It skips upstream tests that write to the
system clipboard or credential store, and a keyboard mapper test that assumes a
specific host layout.
How the window works:
[architecture/native-window.md](architecture/native-window.md).

### The window's font

Cascadia Mono, the window's one font, is carried in the exe from
`src-tauri/crates/window/assets/fonts/`: the static TrueType Regular and Bold
of Microsoft's release 2407.24 (`ttf/static/` of `CascadiaCode-2407.24.zip`,
https://github.com/microsoft/cascadia-code/releases/tag/v2407.24), with its
SIL Open Font License 1.1 beside them (`OFL.txt`, the repository's `LICENSE`
at that tag) and in `third-party-licenses/installer/cascadia-mono/`.

| File | SHA-256 |
| --- | --- |
| `CascadiaCode-2407.24.zip` | `e67a68ee3386db63f48b9054bd196ea752bc6a4ebb4df35adce6733da50c8474` |
| `CascadiaMono-Regular.ttf` | `06520d032ec274fa5040b22c6f4a1d829081b24ba40b2da56dae89bf10c7b481` |
| `CascadiaMono-Bold.ttf` | `b22cb603ed23cac36e8444846e1841caca21719a5e852780a8d37ae7a49b0a36` |
| `OFL.txt` | `51882cd3cdba4e16f220f44ddb08a635c38c44ea6e0975db2574f4be6f958238` |

A new release of the font replaces both files and the table, and moves the
entry in `third-party-licenses/components.json`.

## Fit on small screens

The window crate's fit test (`src-tauri/crates/window/src/fit_tests.rs`)
opens every light scene of the shots (the dark ones change no size) with its
popover, menu, drop-down, panel or dialog open as the shots open it. It tests
the default size (1280×800), 1000×700, and the minimum (900×600). Laptop
coverage includes 1280×720 and 1024×600 at 100%, 1280×720 at 125% and 150%,
and 1024×600 at 150% (683×400 logical pixels). Every element named with a selector (the crate's `.selector(..)`, `selector.rs`) that is drawn
must be in reach. It fails on a control that is

- past the window's edge, or squeezed to nothing;
- cut off by a frame that clips it (a dialog's or panel's edge, a row's
  `overflow_hidden`) while that frame is on screen: in the crate's tests each
  selector draws a probe that notes the content mask it is painted under,
  which gpui's `debug_bounds` do not give;
- inside a scroller that the wheel does not bring it into view in: the test
  wheels the scroller round a control cut off toward it, as a person scrolls,
  in steps no longer than the room the view has beside it, and fails only if
  that does not show it whole, or makes it go;
- covered: a hit test at its middle does not reach the probe's hitbox, as
  something drawn over it takes the mouse. Under a popup or a modal that
  is meant: in a scene that opens a frame, only what is inside the frame is
  held to this, in one that opens a menu only what the menu must show.

A line of explanation (`ui::note`) fails when it is laid out wider than the room
it is given, as one in a wrapping row that does not shrink: its end is lost.

A scene that opens anything names what it must then show, and the frame
that must fit where it opened with nothing scrolled (`OPENS`), at every size
(the status bar's "..." list only below 800 px, the only place it is) and
still after the check; the test fails on a scene that acts and names
nothing. The title bar's and the status bar's controls must be drawn in every
scene, but for Clear board and Auto-tile below 800 px, where they are rows of
the title bar's Menu, drawn in the scene that opens it. A drop-down whose face is wheeled out of view, even in part, must
close (`SCROLL_AWAY`). What is out of reach today is listed exactly, by
scene, size, selector and how (`KNOWN`), with why: anything else fails the
test, and so does an entry in reach, so the list only shrinks as the window
is fixed. Button labels stay on one line (`whitespace_nowrap` in both button
faces), so a row too narrow for its buttons shows as one past its edge.

The check is sixteen tests, `..._on_small_screens_00` to `_15`, each with a
sixteenth of the scenes, in their order, at every size, so that cargo runs them
side by side. Each wheel event costs a frame, so once one notch of 40 px has
moved a control by all of it and left its view as it was, the rest but the last
go as one event.

Selectors are recorded only in debug builds, so CI's Linux job and the
macOS workflow run it with the crate's other tests (the Windows tests are release builds);
`./scripts/gpui-shots.ps1 -Fit` runs it alone, the crate built anew from the
checkout (the Linux target volume is every checkout's), and shoots the
scenes at its sizes. A screen it cannot reach gets a scene in `demo.rs` and
an `OPENS` entry.

## CI

`.github/workflows/ci.yml` runs on every push to a branch other than `quick/*`
([Quick runs](#quick-runs)), every pull request and by hand, with the same scripts. It is the gate. An agent pushes its own
`slice/*` and `iteration/*` branches (`git push -u origin <branch>`), never with
`--force` onto a shared branch and never to master, which changes only through a
PR merged on the operator's yes. `./scripts/ci-wait.ps1` reads the outcome.

A newer push to a `slice/*` branch, or to a pull request, stops the run of the
one before. A slice branch's run therefore checks the commit messages and the
[private](../CONTRIBUTING.md#nothing-private) finds of every commit master
lacks, not of the push alone. `master`, `iteration/*`, `release/*` and other
branches keep a run for each commit.

A commit that a force-push drops stays readable on GitHub by its sha, so what
one carried still has to be told. `.github/workflows/pushed.yml` runs the two
checks of commits on every push to `slice/*` and `quick/*`, and nothing cancels it.
`ci-wait.ps1` and `land-slice.ps1` read its runs of the whole branch
(`land-slice.ps1` those of the slice's `quick/` branch too): one that
did not pass ends the wait with exit 4 and refuses the landing, though the newest CI run is
green. What it found goes to the owner ([Nothing
private](../CONTRIBUTING.md#nothing-private)); no later push mends it, and once
it is dealt with the slice goes on under a new branch name. The `scripts` job,
which the `master` ruleset asks for, still checks the branch as it is. `[skip ci]`
in a commit message skips this check with the rest: leave it out. The gate reads and writes no cache
(`cache-mode: none`), and neither do the release workflows.

| Job | Runs |
| --- | --- |
| `scripts` | `gate.ps1 -Group scripts` for the US English and changelog fragment checks and PowerShell tests, the tests of the shell checks and `check-private.sh --tree`, then the commit-message check and, on a push, `check-address.sh` and `check-private.sh` over the pushed range and the latter over the branch name |
| `installer` | the [installer cases](#installer-cases), where the branch changes what they check, against `master`; for a pull request only where it comes from a fork, whose pushes run nothing here |
| `rust-linux` | `gate.ps1 -Group rust` in `docker/linux-check.Dockerfile`'s image; the tests run though clippy failed, every crate's though another's did, and the job fails for any |
| `windows-lint` | `gate.ps1 -Group windows,release` |
| `windows-build` | `windows-tests.ps1 -Build` and `third-party-notices.ps1` (as the release makes it on a Linux runner), then uploads the test executables |
| `fake-cli-build` | `fake-cli-tests.ps1 -Platform Windows -Build`, the test executable of the [fake provider smoke](testing.md#fake-provider-smoke), then uploads it |
| `windows-tests` | runs those executables on a `windows-2025` runner, then the fake provider smoke (`-Run`), and fails in a last step when `windows-lint` or `fake-cli-build` did not succeed: the `master` ruleset asks for it and not for those |

CI runs the fake provider smoke on both platforms: on Linux `rust-linux` runs it
as one of the crate's tests (`src-tauri/tests/fake_cli.rs`), and on Windows it is
the two halves above. The script's comparison of the non-test executable stays a
run of `fake-cli-tests.ps1` by hand.

Run `./scripts/gate.ps1 -Group release` to check the app library and binary
and their window crate in the Windows release profile; `-Windows` includes it.
The lints build the test flavor, so this is what finds a warning only the plain
flavor has, such as an import that only the test build uses. The check uses the
release's MSVC target and default features, with `TONARIUS_FLAVOR` unset and
without test targets or the `shots` feature. The gate adds `-D warnings` to the
MSVC target's Rust flags so warnings fail the check. `cargo xwin check` skips
code generation, linking, and installer packaging.

The lints run with `CARGO_BUILD_WARNINGS=deny` and `--cap-lints warn`, not
`-D warnings`: a finding then fails the command at its end and not its crate, so
the crates that use that one are linted too and one run names every finding.

### Quick runs

`.github/workflows/quick.yml` runs one narrow thing on a branch, by hand
(`gh workflow run`, which `./scripts/quick.ps1` does and then waits). It calls
the repo's own scripts (`scripts/quick-lib.ps1` `Get-QuickStep`), so a check
has one definition at home and on GitHub. The builds run on Linux; the Windows
tests and the pictures run on a Windows runner from what was built. Its inputs
reach the scripts through the environment, each checked against a plain
pattern. It can only read the repository and holds no secret. It is no gate.

**What it runs on.** A quick run needs its commit on GitHub, and a push to a
slice branch starts the whole of CI. So while a slice is being worked on,
`-Push` pushes HEAD to a branch of its own, `quick/` and the whole name
(`quick/slice/<name>`), over what is there. `quick/` is the scripts' own: keep
no work on such a branch. `ci.yml` leaves `quick/**` out; `pushed.yml` checks its
commits like a slice's. `quick.ps1` tells the two apart: where the run passed and a
check of this push or an earlier one did not, it says both, brings what the run made
and exits 4. It exits 0 only once the check of its own commit is there and has passed. The
branch is taken away again when the run is over. Several runs of one HEAD may go
side by side: one that finds the branch taken away by another before GitHub has
started it pushes it again. The slice's own branch is
pushed when the slice is done: that push starts CI, on the tip.

A quick run never passes for CI. `ci-wait.ps1` and `land-slice.ps1` look for a
`CI` run of the commit: a tip without one, or whose run was skipped, is not
green (they time out, or fail), and the required checks of a pull request stay
open.

GitHub documents `workflow_dispatch` for a workflow of the default branch. A
workflow it already has a run of is taken on any branch that carries the file.

`-Package` is what makes a run short: cargo builds those crates' tests alone.
`-Filter` picks what runs, not what is built. `-Filter`, `-Package`, `-Scenes` and
`-Size` take at most 200 characters each, commas included: take shorter parts of
the names, or several runs.

A part of `-Filter` that no test's name can hold is refused before anything is
pushed or built (exit 3): `Get-UnknownFilters` reads the names off the sources of
this checkout, where they are HEAD's, and the run reads those of its branch
before it builds. It refuses only what
it is sure of. A test that is there and does not run, as an ignored one or one of
another platform, is known only once the tests are built, and fails the run
then.

**Caches.** A run keeps the dependencies it built (the cargo registry, the
Windows SDK and the target folder without the repo's own crates) under a key
of the kind of run, `Cargo.lock`, the manifests, the toolchain and the
Dockerfiles, and the packages asked for.

- A branch reads what it saved itself (a `quick/*` branch also what an earlier one
  of its name saved) and what `master` saved. A push to
  `master` fills `master`'s for every kind of run where one is missing
  (`live-tests` builds on that of `windows-tests`), so a branch with the same dependencies starts warm and saves nothing.
- A build that failed (tests included) saves nothing: it may have stopped
  short of some dependencies.
- GitHub gives a repository 10 GB of caches, evicts the least recently used
  past that, and drops one unused for 7 days. One kind of run takes about
  0.2 to 0.9 GB, `lint` 1.4 GB, and `master`'s six about 5 GB. `gh cache list`
  shows them.
- A cache is code a later build links. Only a run of this repository's own can
  write one that another run reads: a pull request's runs, a fork's included,
  write under the pull request's own ref, and `quick.yml` does not run for
  pull requests. The gate, the release workflows and `pushed.yml` turn caches
  off (`scripts/workflows.test.ps1` holds them to it).

The toolchain images are built anew in every run (1 to 2 minutes).

`.github/workflows/pr.yml` runs `pr-message` on every pull request when it is
opened, edited or pushed to: its title, with GitHub's ` (#N)`, and its
description, checked as one commit message (`check-commit-msg.sh --message`),
since a squash or a merge makes them the commit on master.
`scripts/check-pr-message.sh` reads both from GitHub as the job runs, with a
token that can only read, and names the title it checked in the log: a push and
a new title made together start two runs, in no sure order, and the newest
result is about the text the pull request has now. Its `private-names` job looks
for anything private in the title, the body, the branch name and the commits, as
they were when its event happened, since what was posted once stays in the edit
log. A pull request's runs of `pr.yml` cancel none: they queue
(`cancel-in-progress: false`, `queue: max`) and take their turns, so a push and
an edit made together both end, and a new run may show as pending meanwhile.

A canceled result of a required check beside a passed one, on the same commit,
can hold the merge: `gh pr merge` says "the base branch policy prohibits the
merge", the state is `BLOCKED` and every check seems green. What decides is
that GitHub evaluates only the latest check suite of each workflow ([its
troubleshooting page for required status
checks](https://docs.github.com/en/pull-requests/collaborating-with-pull-requests/collaborating-on-repositories-with-code-quality-features/troubleshooting-required-status-checks)),
so a canceled result of an older run is probably harmless; the run number after
`runs/` in `details_url` shows which run is the newest, the highest one. To see
the state, list the commit's results and look for a name that stands twice, one `cancelled`: <!-- lang-check: allow -->

```sh
gh api "repos/{owner}/{repo}/commits/$(git rev-parse HEAD)/check-runs?per_page=100" \
  --jq '.check_runs[] | [.name, .conclusion, .details_url] | @tsv'
```

`pr.yml` leaves none unless someone cancels a run by hand. `ci.yml` and
`security.yml` do cancel a pull request's older run, but no edit starts them: a
push moves the older run to a commit that is no longer the one to merge, and
only closing and reopening the pull request starts a second run on the same
commit. The way out needs no rerun: once the runs have ended, start a new one.
For `pr-message`, edit the title or body; for the others, push a commit (an
empty one will do: `git commit --allow-empty`), which starts every check anew.

`.github/workflows/posts.yml` does so for issues, comments, reviews,
discussions, milestones and releases: after the fact, since GitHub cannot refuse
a post, so a red run is the notice. A release counts as the owner's text whoever
its author is: `release.yml` drafts it as GitHub's bot.
A comment on a commit starts no workflow ([GitHub's
list](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows)
has no event for it), so once a day, and by hand (`gh workflow run
commit-comments.yml`), `commit-comments.yml` reads all there are through the API,
page by page; a find turns it red every day until the comment is gone, and so does
a page it cannot read. It is a workflow of its own because GitHub switches one
with a schedule off after 60 days without activity in a public repository, and
with it every other event that starts it; `gh workflow enable commit-comments.yml`
brings it back.

What the owner's account can write on GitHub and no workflow sees:

- text with no event: a comment given with the approval of a release run, a
  security advisory, the description and topics
  (`scripts/repo-settings.ps1` sets those from the tree), a GitHub Project, the
  account's own profile, gists, and anything in another repository;
- labels, whose text stands in `scripts/labels.ps1`, the one place they are changed,
  and the inputs of a run started by hand;
- a tag that starts no release, and its message: the pre-push hook alone checks
  those, and GitHub's page for making one has no hook;
- the files of a release, their names included.

For an agent the hook before a `gh` command checks what of these goes through
`gh`; what is typed on a web page nothing does.

`pr.yml`, `posts.yml` and `commit-comments.yml` run
`scripts/check-private-event.sh`, which reads the text from the event's file (of a
comment on a commit, from the API) and checks the list only against what the owner's account wrote: a
title only if the owner opened the item, a body only if the owner wrote it.
Otherwise a stranger could put a guess at the list in a title and watch the run
turn red. What the owner quotes of a stranger is the owner's text, and is
checked: do not quote what looks like a guess.

The names come from the repository secret `PRIVATE_NAMES`: the list in base64,
on one line. A runner puts `***` for each line of a secret wherever its log
shows that text, so a list in plain lines would mark the names in a public log.
In base64 there is no such line, and the check never prints what it found: a log
gives the place alone, neither the text nor the number of the list's line, which
only a run on your machine shows. After a change to the list, set the secret
again, in Git Bash or another POSIX shell:

```sh
base64 <"$(git rev-parse --git-common-dir)/info/private-names" | tr -d '\r\n' | gh secret set PRIVATE_NAMES
```

A secret that is not base64 of UTF-8 text, or has no expression in it, fails the
check. So does a missing or empty one, on a push and on what the owner wrote.
Only where GitHub gives a run no secrets (a fork's own CI, a pull request from a
fork and the reviews of it, a push by Dependabot) do the general patterns run
alone, and the log says so. After a find in the owner's text the log gives the post's address and the
command that shows the name on a machine with the list.
A run of `ci.yml` by hand checks every tracked file too.

`.github/workflows/scorecard.yml` runs [OpenSSF
Scorecard](https://github.com/ossf/scorecard) on pushes to master and weekly:
its findings land in the Security tab's code scanning and its score is
published for the README badge. Its code review checks stay low by design,
with one maintainer.

`.github/workflows/gpui.yml` is the experimental macOS build, on a `macos-15`
runner (Apple silicon). Nothing starts it but a person
(`gh workflow run gpui.yml --ref <branch>`): once a wave and before a release.
A job that got no runner ("not acquired by Runner", GitHub short of macOS
machines) has run nothing: start the workflow anew.
It checks the dependency graph (none of GPUI's Windows crates, CoreText's
zed-font-kit present), builds the app, packs `Tonarius.app` with
`scripts/macos-app.sh`, checks its seal, version and architecture and has the
exe answer `--core-fingerprint`, which opens no window. Then come the window
crate's tests and the app's unit tests, both required, the names of those that
failed on the run's page, and the window's shots, most of an hour that
`-f skip-shots=true` leaves out. A test that cannot hold on macOS is left out
there in its own code, with the reason beside it. The app and the logs with the
shots are two artifacts. No release
carries the app ([ADR-0052](adr/0052-windows-first-macos-experimental.md)).

`.github/workflows/fuzz.yml` runs each fuzz target for five minutes on Mondays
and by hand, and for one on a push to a branch whose `src-tauri/Cargo.lock`
differs from where it left `master` (on `master`, from before the push;
not a required check), keeping only what one finds as an artifact (see
[testing.md](testing.md#fuzzing)).

`.github/workflows/stale-slices.yml` fails weekly if an origin `slice/*` or
`quick/*` tip (left by a quick run that was stopped) is at least 14 days old and has no open pull request. It lists the branches
without deleting them.

`.github/workflows/security.yml` runs the supply-chain checks and CodeQL on
every pull request, every push to master, weekly and by hand
([Supply chain](#supply-chain)). A release signs only where it passed on the commit
within a day ([releasing.md](releasing.md#the-security-checks)).

`.github/workflows/release.yml` runs only on `v*` tags and by hand
([Releases](#releases)). Actions are pinned by commit and images by tag and digest.
The project updates the Actions, images, crates and toolchains by hand through
the gate ([ADR-0029](adr/0029-dependencies-move-by-hand.md)). Cargo-deny and
Dependabot alerts cover crate advisories. For Actions pinned by SHA and images
pinned by digest, review the release notes for fixes when moving the pin.

## Waves of slices

A single change goes as one slice, one PR into master. Several slices landed
that way move master under each other, so each remaining one is rebased and put
through CI again, possibly more than once. A wave of slices therefore lands
through an integration branch:

1. Cut `iteration/<name>` from `origin/master`.
2. Cut each slice's `slice/*` branch from the iteration branch. Once it has
   passed CI and review, check out the synced iteration branch and run
   `./scripts/land-slice.ps1 slice/<name> <message-file>`. It checks CI on
   the exact slice tip and validates the message, then squashes and pushes.
   After the push it deletes the landed slice from origin and from local Git
   if no worktree holds it. It prints the slice SHA for recovery. Changes on
   master can wait until the end of the wave.

   It refuses a slice that lacks the iteration branch's tip, and names the
   commits it lacks: two slices green apart can merge without a conflict and
   be red together. Merge the iteration branch into the slice, push it and
   land it once CI has passed there. That costs a CI run, so where the missing
   commits cannot matter to the slice, `-AllowBehind` lands it as it is, and
   the output says so and lists them. They cannot matter when nothing that
   either side changes is built, run, read or checked by what the other
   changes: release notes and docs that no test or script reads, say, or two
   parts that share no code, string, setting, file format, script, workflow or
   dependency. No shared file and no conflict is not enough: a slice that
   words a message anew and another whose test holds the old words share
   neither. The script cannot judge this; whoever gives the switch does, and
   where it is in doubt, brings the slice up to date. A conflict has to be
   merged either way.
3. Each push of the iteration branch runs CI on the slices combined so far. A
   slice that fails there is fixed before the PR is opened, by its author: on a
   `slice/<name>-fix` branch cut from the iteration branch and merged back like
   any slice, or, for a mechanical seam between slices, in a commit on the
   iteration branch itself. Either way the fix gets its own CI run.
4. At the end of the wave, if master has moved, merge `origin/master` into the
   iteration branch, once. Then open one PR from it into master: one CI run
   there judges the combined result, with no rebase and rerun for each slice.
   It is merged with a merge commit, so each slice keeps its one commit.

## Repository settings

`scripts/repo-settings.ps1` holds them and is where one is changed: with
`-Check` it names each difference from what GitHub has and exits 1, without it
it says each change and makes it. `-Repo owner/name` is always given, and `gh`
has to be logged in as the owner. It needs a public repository, sets no secret
or variable and ends by naming those that are missing
([releasing.md](releasing.md#one-time-setup)). A ruleset it does not know is named
and left. Its tests (`scripts/repo-settings.test.ps1`) run it against a stand-in
for `gh` and hold the required checks to the workflows' job names.

- **Merging:** squash and merge commits; rebase merging off. A squash takes
  the pull request's title and description, and so does a merge commit. A
  `slice/*` or outside pull request is squashed; `iteration/*` and
  `release/*` ones get a merge commit (CONTRIBUTING.md, "Pull requests"), and
  so does one whose history holds a finding `.gitleaksignore` lists
  ([Supply chain](#supply-chain)). The head branch is deleted on merge; auto-merge is
  allowed.
- **The `master` ruleset:** a pull request, no approvals required; the
  checks `scripts`, `rust-linux`, `windows-build`, `windows-tests`,
  `pr-message`, `private-names`, `supply-chain-tests`, `cargo-deny`, `gitleaks`,
  `codeql (actions)` and `codeql (rust)` pass first, each from GitHub Actions; no
  force push, no deletion, nobody exempt. `installer` is not among them: a
  workflow that `ci.yml` calls, it reports `installer / build` and
  `installer / cases` where it runs and `installer` where it is skipped, so none
  of the names is always there. Read it in the pull request's list.
- **The tags** `v*` and `env-v*` are made, moved and deleted by the maintainer
  alone. **The branch `environment-image-channel`** takes no force push and no
  deletion; its workflow writes it.
- **Actions:** only GitHub's own actions and those of the owners the workflows
  name, each pinned to a full commit; a token that reads, and approves no pull
  request; a run for an outside contributor waits for approval, every time.
- **The environments** `release` and `env-release` hold the signing keys: the
  maintainer reviews, their own run included, administrators have no way around,
  and only the tags of each may use it.
- **Releases are immutable** once published: assets and tag stay as they
  were, and a fix is a new version. The release workflow uploads every asset
  to the draft, before publishing.
- **Security:** private vulnerability reporting, secret scanning with push
  protection, Dependabot alerts. Dependabot opens no pull requests:
  dependencies move by hand ([ADR-0029](adr/0029-dependencies-move-by-hand.md)).
- **What it is described as:** the description and the topics; no wiki.
- **Issues and Discussions:** blank issues closed (`.github/ISSUE_TEMPLATE/`),
  the issue types Bug, Feature and Task, labels from `scripts/labels.ps1`,
  Discussions open for questions.

A fresh clone has neither the hooks nor the list of private names. In each of
the maintainer's, before the first commit there:

```sh
git config core.hooksPath .githooks
git config tonarius.private-names required   # no list, no commit, push or post
```

and copy the list to `info/private-names` in its git folder
([CONTRIBUTING.md](../CONTRIBUTING.md#nothing-private)). Without the second line the
hooks of a clone with no list check the general patterns alone, which is what a
contributor's are to do. All worktrees of a clone share both settings and the
list. A gate there needs the list too, as it runs the check over the tree.

By hand, as nothing in the repository decides it: the secrets and variables, the
labels (`scripts/labels.ps1`), the issue types, and in the maintainer's own account
"Keep my email addresses private" ([CONTRIBUTING.md](../CONTRIBUTING.md#your-address-on-a-commit)).

## Supply chain

`./scripts/supply-chain.ps1` runs these, `deny` and `secrets` in Docker on a pinned tool, `tests` in PowerShell on the host:

| Check | What fails it |
| --- | --- |
| `tests` | the tests of the checks themselves (`scripts/supply-chain-lib.test.ps1`): the ignore rules, `deny.toml` read as TOML, gitleaks' output kept free of secrets |
| `deny` | cargo-deny 0.22.3 (release binary, SHA-256 pinned in the script) with `src-tauri/deny.toml`: a RustSec advisory anywhere in the tree (vulnerable, unmaintained, unsound), a license outside the allowlist, a wildcard requirement, a crate from anywhere but crates.io. Duplicate versions and yanked crates are warnings |
| `secrets` | gitleaks 8.30.1 (image by digest) over the history reachable from `HEAD`, or `-Range <base>..<head>`, passing over the findings `.gitleaksignore` lists, compared field by field. A finding prints its rule, file, line and commit and its fingerprint, never the text it matched: gitleaks' own redaction covers each finding's secret, not the rest of its line |

```powershell
./scripts/supply-chain.ps1                     # all three; exit 1 if any fails
./scripts/supply-chain.ps1 -Check deny,secrets   # some of them
```

They need the network (the advisory databases, the registries), and their answer
changes with no change to the repo, so the gate does not run them and stays
hermetic. In CI, `security.yml` runs each check as a job of its own (`gitleaks`
over a pull request's commits, and else, a push to master included, over the whole
history reachable from the commit) and CodeQL over the workflows and Rust, build-mode
none. CodeQL's analysis jobs hold no write permission, since Rust's extraction
loads the tree through cargo, which can run its build scripts and proc macros; a
separate `codeql-upload` job, which runs no project code, uploads the results to
the Security tab. The runner is Linux, so the Windows-only modules are parsed
without macro expansion or the semantic analysis the rest gets.

A gitleaks finding that is no secret (a made-up token in a test, say) is
listed in `.gitleaksignore` at the repository's root by its exact
fingerprint, `<commit>:<file>:<rule>:<line>` with the commit in full, as the
failed check prints it, under a comment saying why it is no secret. The script
refuses any other form. gitleaks is not handed the file: it reports every
finding, and the script passes over only those whose commit, file, rule and
line each equal an entry's, and fails on the rest. gitleaks' own matching
would not do: it keeps its commit-free fingerprints (`<file>:<rule>:<line>`,
which hold in every commit) in the same table as the full ones, so a later
commit's file named `<listed commit>:<listed file>` would pass under an entry.
An entry covers that one finding in that one commit and nothing a later commit
adds (a second secret the same rule finds on the same line of that commit
passes with it). A plain `gitleaks git` run in the repository by hand still
reads the file the way gitleaks does. A pull request whose history holds such
a finding is merged with a merge commit: a squash or a rebase gives its
commits new ids, and the entries then name nothing.

The file is read from the tree being checked, so in a pull request it is the
pull request's own, and a pull request can add a secret and the entry that
passes it over together; the check cannot tell. A new entry is therefore for
the reviewer to check: its commit, file and line hold no real secret. A real
secret is rotated and taken out of the history instead.

An advisory with no fix to take yet is ignored only with a reason and an
expiry, which the script enforces; it fails once the date has passed:

- a crate: an entry in `deny.toml`'s `[advisories] ignore`,
  `{ id = "RUSTSEC-...", reason = "... Expires YYYY-MM-DD" }`, whose reason
  names who pulls the crate in and why it cannot go. The file is read as TOML,
  so an entry in any form cargo-deny takes (a bare id included) is held to this;
A reason of a few words, or only whitespace, is refused. An ignore goes in through a pull request like any change, with the advisory and
why it does not reach Tonarius in its description; three months is the usual
expiry. Scorecard reads the matching IDs, reasons, and expiry dates from
`src-tauri/osv-scanner.toml`, which the supply-chain tests compare with
`deny.toml`. The licenses `deny.toml` allows are the ones the tree needs, each
unusual one justified there; a new license in the tree is decided there, not
allowed in bulk.

### Moving one crate

An advisory with a fix is taken by moving that crate alone, with cargo in the
Linux check's image, from pwsh at the repository's root:

```powershell
docker build -t tonarius-linuxcheck -f docker/linux-check.Dockerfile docker
docker run --rm -v "${PWD}:/app" -v tonarius-linux-cargo-registry:/usr/local/cargo/registry `
    -w /app/src-tauri tonarius-linuxcheck cargo update -p <crate> --precise <version>
```

Name the crate as `<crate>@<old version>` where the tree holds two. Then read
`git diff src-tauri/Cargo.lock`. Besides what the new release needs, cargo may
re-point crates that accept a range of versions (`windows-sys`, `errno`,
`getrandom`): put those lines back, and have the same `docker run` accept the
result with `cargo metadata --locked --format-version 1` in place of the update.

## Installer

`./scripts/build-windows.ps1 -Installer` builds the setup
([desktop services](architecture/desktop-services.md#installer)) with
makensis, in the Windows build image (NSIS 3.11), over
`src-tauri/windows/installer.nsi`, which includes `hooks.nsh`. The exe is
built with `cargo xwin build`; the setup lands at
  `…/release/bundle/nsis/tonarius_<version>_x64-setup.exe`, where the release
  scripts look for it, carrying the third-party notices generated first into
  `src-tauri/target/THIRD-PARTY-NOTICES.txt`. Before makensis
  runs, the script refuses a `tonarius.exe` whose PE machine is not AMD64 (the
  setup itself is an x86 program, as every NSIS setup is). makensis runs
  with `-WX`: any warning fails the build, and `installer.nsi` refuses a
  makensis whose strings (`NSIS_MAX_STRLEN`) are under 1024 units, which
  the updater sizes the restart's arguments to. It downloads nothing. A
  pre-release version (`x.y.z-pre`) names the setup in full and gives its
  version resource `x.y.z.0`. The script is adapted from Tauri's template,
  which its header credits and `third-party-licenses/` carries the license
  of. The setup uses
  `tonarius` for the uninstall key and the key that keeps the install folder.
  `DEFAULTINSTALLDIR` is the fresh-install default, `%LOCALAPPDATA%\Tonarius`.
  `LOCALDIR` names the separate data fallback, `%LOCALAPPDATA%\tonarius-data`,
  used by the uninstaller when the install folder is unwritable.

It is never run on the development machine: an install writes the
registry and the Start menu. The script is checked by compiling it, by running
it on a throwaway machine ([below](#installer-cases)), and by
reading it against Tauri's template; the setup it makes, by the updater's
own check, which a Windows test exe runs on the file named in
`TONARIUS_CHECK_SETUP`
(`--ignored --exact desktop::updater::tests::the_setup_in_tonarius_check_setup_passes_for_one`).

### Installer cases

`./scripts/installer-cases.ps1` runs the setup and the uninstaller for real:
beside other copies of Tonarius, over data an
uninstall kept, and as an update of an earlier version. `-Build` compiles
`installer.nsi` twice, once as that earlier version (there is no
release yet to update from), around a stand-in for Tonarius's exe, which starts
nothing and notes how it was called, with what no release has
(`TONARIUS_CASES`): `/TOKENTYPE=2`, the uninstaller's token taken for the
elevated half of a split one; and the variable `TONARIUS_CASES_PLACES`, for a drive that does
not tell where its folders are. The stand-in answers `--uninstall-places` with all that is in
the data folder but entries called `stray...` and links as Tonarius's own, and then with what
`TONARIUS_CASES_TOLD` names; it can speak of another folder (`TONARIUS_CASES_ROOT`), play a core that does not stop
(`TONARIUS_CASES_CORE_RUNS`), and run a command between its answer and the first
deletion (`TONARIUS_CASES_MEANWHILE`). Some cases go through the uninstaller's windows, by
messages to its own windows alone, and the run keeps pictures of its first and last
page as the artifact `installer-pictures`. That setup goes by Tonarius's own names, so it
refuses to run anywhere but on a GitHub runner. `-Run` uses Tonarius's own
names and registry keys, so it refuses to start anywhere but on a GitHub-hosted
runner, where it runs the cases as a standard user it makes, since Setup
refuses administrator rights, then that refusal, and the uninstaller with such
rights, as the runner's own. `.github/workflows/installer.yml` does both. CI
calls it as its `installer` job for a branch on which the installer's scripts, the
cases or the build image differ from where it left `master` (on `master`, from
before the push), whichever push changed them, once for a commit: on its push,
or on the pull request of a fork; by hand it runs on its own and
stops no other run. A change to what the setup or the uninstaller touches adds its
case there.

## Releases

The tagged workflow builds the unsigned Windows setup and Linux core, signs them
in a separate job, and stages a draft release of five files: both, the core's
signature, the updater manifest, which carries the installer's, and a zip of the
Cargo SBOMs and the third-party notices.
Each job hands the next one the checksums of its files as a job output, and the
next one takes only what matches. `scripts/release-lib.test.ps1` holds
`release.yml` to that: the sign and attest jobs are listed there step for step,
so a change to either changes the list in the same commit. The updater and the release scripts read the
endpoint and public key from `src-tauri/updater.json`.

See [releasing.md](releasing.md) for version bumps, tagging, signing and
verification.

## Adding a feature end to end

Example: a new core command the UI calls, for both CLIs.

1. **Plan.** Write down what each CLI does today and what changes for each
   (AGENTS.md, "Both providers"). If it depends on a CLI behavior, check the
   binary or its docs and add the observation to
   [cli-compatibility.md](cli-compatibility.md).
2. **Rust.** Put provider-specific logic in `claude/` and `codex/`, shared
   mechanics where they already live ([module map](architecture/overview.md#module-map)).
   Keep launch builders pure; extend the launch golden tests in `pty/start.rs`
   or `background/command.rs` if arguments change.
3. **Expose it.** Add a core command to `corecmd::COMMANDS` on its lane and
   map it in `corecmd.rs`. Add a window-local command to the host dispatch in
   `native.rs`. Events go through `emit.rs`. Async Rust work uses Tonarius's
   tokio runtime (`runtime.rs`).
4. **Window.** Use the `Host` interface in `src-tauri/crates/window/src/host.rs`
   from the owning model or view. Keep DTOs with their domain and extend Rust
   tests beside the code. For a new visible surface, add a demo scene and
   exercise it in the window crate's fit test.
5. **Agents.** If agents should reach it, add or extend a tool in
   `mcp/tools.rs` (its schema) and `mcp/dispatch.rs` (its call), with the
   session's side in `agents/`, keep to Tonarius's own admission (who reaches which
   session; the [trust contract](security/threat-model.md#trust-contract-for-tonariuss-tools)),
   and update `src-tauri/src/tonarius_guide.md` and the
   [authorization matrix](security/threat-model/authorization.md#5-mcp-authorization-matrix).
6. **Check.** CI on the pushed commit (`./scripts/ci-wait.ps1`), its
   `rust-linux` for Unix code, and the test build for anything a
   person sees. Update the user guide and the
   architecture page the change touches, and record a consequential decision as
   an ADR ([template](adr/0000-template.md)).
