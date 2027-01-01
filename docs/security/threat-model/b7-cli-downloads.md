# B7. Core to vendor CLI releases (managed CLI downloads)

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

Automatic CLI refresh starts once in the process holding the core lock.
Manual refresh and rollback accept a provider, not a URL, executable path
or download destination. They use the same verification and version floor
as automatic refresh.

Tonarius downloads and runs its own copy of each CLI (`cli.rs`): Claude Code from
`downloads.claude.ai` (`claude/cli.rs`), Codex from `github.com/openai/codex`
releases (`codex/cli.rs`), both over HTTPS, certificates checked against the
system's trust store (`http.rs`). On Linux a client reads the store once, when
it is made, and is kept until Tonarius exits: a CA removed from the store is still
trusted for these downloads until the next start.

**What is verified.**

- Claude Code: `manifest.json` against its detached OpenPGP signature
  (`manifest.json.sig`), checked against Anthropic's release key pinned in
  the app (`claude/manifest_sig.rs`: RSA 4096, fingerprint
  `31DD DE24 DDFA B679 F42D 7BD2 BAA9 29FF 1A7E CACE`, as the
  [setup docs](https://code.claude.com/docs/en/setup#verify-the-manifest-signature)
  give it; a test derives the fingerprint from the pinned modulus). Only a v4
  RSA/SHA-512 document signature, one packet, armored as served or binary, is
  accepted. Its hashed subpackets are held to: a creation time is required,
  not before the key's and not ahead of the clock by more than a day; a
  signature or key expiration it gives is honored; an unknown critical one is
  refused. Unhashed subpackets and the digest's two-byte prefix are unsigned
  and skipped unread. The manifest must name the version it was fetched for,
  and that version must not be below the floor (`cli.rs` `floor`, compiled
  into the release per provider). Then the exe's sha256 and size from that
  manifest.
- Codex: the package tarball's sha256 from the release's
  `codex-package_SHA256SUMS`, the same origin as the tarball. Then two passes
  over it through a cap on the decompressed stream (`codex/cli.rs`,
  `unpack_capped`): the first reads the headers raw and refuses a metadata
  record (PAX, GNU long name) past 64 KiB before the tar reader would take it
  into memory, a PAX `size` override, a link, device, pipe or sparse entry,
  and more than `MAX_ENTRIES` entries or `MAX_BYTES` bytes; the second
  unpacks, budgeting each entry's size as the reader writes it, and refuses,
  before an entry is written, any path that is not plain and relative (a
  root or a drive, which the tar reader would strip and write anyway, `..`,
  a `:` or `\`, a Windows device name such as `NUL` or `COM1.dll`), one
  spelled in two cases, or a second entry for a file. Each unpacked file is
  then held to its size, and its sha256 as unpacked goes into the install
  record.
- Both: the staged folder must hold nothing but the files the package lists
  (`cli.rs` `validate`, `unlisted`), links included, before it is promoted
  whole: a file the list leaves out would be installed with no check of its
  size, hash or signature. A version already on disk that is rolled back
  to, reused by an update pass or taken back after a lost record is held
  again to every sha256 its record kept and to the same rule, its record
  the one file more (`reverify`); one that fails is not used: a rollback is
  refused saying which file, a reuse fetches the version afresh, and a lost
  record's rebuild leaves it out.
- Both: the version taken is what the unsigned release pointer names
  ([ADR-0030](../../adr/0030-scope-of-the-native-window.md), `cli/choice.rs` `plan`), never
  below the floor compiled into the Tonarius release (`cli.rs` `floor`, raised
  only by a release), never older than the version current here (no step
  down), never one turned away (rolled back from, or failed by the probe,
  while the pointer names it). Nothing below the floor is installed, made
  current, rolled back to or started: a launch refuses a current version
  below it, with no fall back to PATH (`launch_in`). Before a
  version becomes current, the offline probe runs it (`cli/probe.rs`:
  `--version`, each command's `--help`, Codex's `features list` with Tonarius's
  overrides) in a scratch home under `staging/`, with the CLI's own variables
  pointed there and the session variables stripped (`pty::clean_env`), never
  in an elevated process (the pass runs in the window, which may be: there
  it holds off, F11), each run bounded to 30 s and 1 MiB of output per
  stream, everything it started ended after (on Windows a kill-on-close Job
  Object of the probe's own, the CLI created suspended and never run outside
  it, every member terminated, windowed ones included; on Unix its own
  process group); one whose answers are wrong is turned away while the
  pointer names it and swept, while one that could not be asked (not run,
  out of time, output unread or past its cap) is not turned away, and is
  asked again. The only ways back to an older version are the canary's
  rollback, in the core, and the person's Back to (`cli_roll_back`, a
  command of the `main` window), both `cli.rs` `roll_back_by`, to the folder
  the record keeps to go back to, not below the floor, once every file matches the
  sha256 its record kept (a record without one per file is refused).

**The installation protocol** (`cli.rs`, `install_in`; detail in
[providers.md](../../architecture/providers.md#cli-binaries)): fetched into
`<root>/staging/`, held to what the source vouched for (`validate`), every
file and the completion record `tonarius-install.json` flushed to disk, held in
use and renamed into `versions/` under a name no folder has, probed, then
made current in one write of the tree's record, `<root>/state.json`
(`cli/state.rs`), which holds what is current, the one to go back to, the
versions turned away and the canary, every change of it one write (temp
file, flush, rename over the old) under `state.lock`, by the window's pass
and the core's canary and rollback alike. The rename replaces the file
atomically where it is let happen; on Windows a program holding the file
without delete sharing can refuse it (the change fails whole, and is made
again), and Windows cannot flush the folder, so a power cut there may undo
the latest change: no power-loss durability is claimed beyond "the old
record or the new". An install found already in `versions/` is
held to every recorded sha256 before it is taken up. A version runs only with
its completion record intact; a folder without one is not run. Cleanup and the
sweep check every component below the CLI root for a link before deleting
(`link_free_below`), and the sweep takes no folder an in-use lock covers
(`cli/in_use.rs`: a shared lock per running process, and per promotion from
before its rename to its flip, on `in-use/<dir>`, made private and never
through a link, and never removed, so a start waiting through a sweep holds
the same file every later sweep locks) nor one the record names when read
afresh, under its lock, once the sweep holds the folder (a flip may have
named it since the sweep began). The record is written private. One lost or not parsing is rebuilt from the versions on disk
whose every file matches its recorded sha256, the newest at or above
the floor current (`cli.rs` `recover_in`); nothing is written where nothing
verifies, and nothing is swept while there is no record. Its marks are lost
with it: a release turned away may be tried once more, under the same probe
and canary.

**What an origin compromise gets.** The bucket or its CDN alone: no new code
runs. A replaced exe fails the signed checksum, a replaced manifest the
signature, a signed manifest of another release served under this one's URLs
its version check, and an older signed release pointed to by the unsigned
`latest` the floor, or the version already current. It can withhold updates,
and hold a fresh install at any signed release from the floor up to the
newest (there is no list of checked versions to keep it to).
Anthropic's
release key: everything, as for any user of the official installer. The
`openai/codex` releases (a maintainer account or the release workflow):
binary and checksum replaced together, installed and run off Windows; on
Windows the program files must also pass the publisher check, the unsigned
bundled `rg.exe` held to the package checksum alone (F10).

| STRIDE | Threat | Status |
| --- | --- | --- |
| T, S | Claude Code's bucket or CDN serves a forged exe or manifest | mitigated: the manifest is verified against the pinned release key before its checksum is used (`claude/manifest_sig.rs`), must name the requested version, and must not be below the floor (`cli.rs` `floor`, compiled into the release) |
| T | A release pointer names an older version | mitigated: one below the floor is refused, installed or not; one below the version current here is not taken (no step down); nothing below the floor runs (`cli.rs` `floor`, `launch_in`, `cli/choice.rs` `plan`). Residual: on a fresh install the pointer picks any release from the floor up, as there is no list of checked versions (ADR-0030) |
| T, D | A same-user process writes `state.json`, or makes a new version's first sessions fail, to keep Tonarius off newer versions | accepted with R3: it can only turn versions away (while the pointer names them) or roll back to the version kept before, never below the floor, never to a folder whose files no longer match their recorded sha256 (`cli.rs` `roll_back_by`, `reverify`); a caller of `cli_roll_back` (one of the window's commands, B2) gets no more than that (one step to the kept version, by the same checks, taking only the provider and the version it rolls back from, which must still be current); a newer release is still taken |
| T, E | A version rolled back to was altered on disk since it ran | mitigated: the rollback holds every file to its recorded sha256 first, and refuses a record without one per file (`cli.rs` `reverify`) |
| D | A new version breaks every session started on it | mitigated: an offline probe before it becomes current (`cli/probe.rs`), a canary over its first sessions (`cli/canary.rs`) that rolls back on its own to the previous version, always kept, and turns the failed one away while the pointer names it (ADR-0030); a trip a core went away before rolling back from is rolled back by the next core before any session (`cli.rs` `finish_rollbacks`). Exits whose failure (a helper's error, a pane's last line) says a sign-in, a usage limit, the network or the API, in the CLI's own words, do not count (`canary::cause_outside`); a spawn that failed is not counted, a signal's death is a failure. Residual: early failures of another cause that is not the version's roll back too, until the pointer names a newer release; the version gone back to then stays even if its own sessions fail |
| T, D | The window's update pass and the core's rollback change the tree at once (a flip over a rollback, a sweep taking the version being probed or rolled back to, a crash between two writes) | mitigated: what changes together is one record (`cli/state.rs`), each change one atomic write under `state.lock`, so a crash leaves the old state or the new one. [B7-S1, with a residual](#b7-s1-one-record-for-changes-at-the-same-time) |
| D, E | The sweep deletes a version folder under a running session (Unix: a Codex session's helpers) | mitigated: a shared lock per running process, the sweep only under the exclusive one (`cli/in_use.rs`); a launch whose lock cannot be had is refused, never started unheld (`cli.rs` `launch_in`) |
| E | The update pass, in a window started as administrator, runs a new CLI for its probe elevated | mitigated: `probe` refuses through `elevation::guard`, and an elevated window's pass fetches, probes and marks nothing (`cli.rs` `held_for_elevation`) |
| D | A probed CLI hangs, writes without end, or leaves a process holding its output | mitigated: one deadline over the run and its output, 1 MiB kept per stream, its whole tree ended (`cli/probe.rs` `run_within`; on Windows a mandatory `procs::KillJob`, terminated whole, the CLI created suspended and taken down unrun if it will not resume in it) |
| T | A Tonarius release raises the floor, and the version current is below it | mitigated: no launch of it, no PATH stand-in, and the next pass takes the pointer's version at or above the floor whatever ran before (`cli.rs` `launch_in`, `pass_in`, `cli/choice.rs`) |
| T, D | Codex's tarball, matching its checksum, unpacks without bound (a gzip bomb, a PAX size override, a huge metadata record) | mitigated: the stream, each metadata record, the entries and their bytes are capped, a PAX size override refused (`codex/cli.rs`, `unpack_capped`) |
| T, S | Codex release origin compromised: binary and checksum replaced together | mostly mitigated on Windows (F10): every program file of the package (`.exe`, `.dll` and the like, or any file opening with `MZ`) must carry a valid Authenticode signature, chaining to a root the machine trusts, whose certificate's subject has one CN, plain text with no NUL in it, and it is "OpenAI OpCo, LLC" (a subject with no CN or several is refused). [B7-S2, with a residual](#b7-s2-the-publisher-check-on-codexs-files) |
| T | Local replacement of the managed binary or its version record (`state.json`) | same user: accepted (R3); another OS user: the data dir's mode on Unix, its protected DACL on Windows (F4) |
| T, E | Archive extraction writes outside the version folder, or fills the disk | mitigated: a Codex entry whose path is not plain and relative (rooted, drive-prefixed, `..`), spelled in two cases or repeated is refused before it is written, links are refused, entries and bytes are capped (`codex/cli.rs`, `unpack_capped`); Claude Code is a single file renamed after the hash check; for both, a staged folder holding any file the package does not list is refused before promotion (`cli.rs` `validate`) |
| T, D | A crash or power cut mid-install leaves a version that runs incomplete | mitigated: only a recorded version runs; files and record are flushed before the rename that publishes them (`cli.rs`, `persist`) |
| T, E | A link or junction planted below the CLI root turns a cleanup into a delete outside it | mitigated: `link_free_below` on every path deleted, `remove_tree` removes a link as itself (`cli.rs`). Check-then-use remains (R6) |
| T, E | Before the first download completes, or with its managed copy damaged, a session runs the bare name from `PATH`, which no signature, checksum, probe or floor has checked, and which a lookup may find in the session's working directory | fixed: only the managed copy `current` names is started (`cli.rs` `launch_in`); nothing installed yet and a damaged copy (`current` unreadable or naming no version directory, files missing from its record, no record) are each refused with what they are, never replaced by the CLI on `PATH`. Tested: `cli.rs` `nothing_installed_or_a_damaged_copy_starts_nothing`. The live suite's test executables take the CLI its script resolves, by its full path (`live_cli`, `#[cfg(test)]` only) |
| T, E | A release that changes only the CLI policy (a floor) keeps the core's fingerprint, so its window attaches to the old core still running (`corelink.rs` `verdict`), which goes on allowing the old minimum | fixed: the fingerprint hashes every file compiled into the core, the policy included (`src/`, where the floors are, and `fingerprint.rs` `INPUTS`, run by `build.rs`, which reruns on each). Tested: `fingerprint.rs` `a_policy_only_change_is_a_new_core`, and `every_file_the_core_compiles_in_is_fingerprinted` holds each `include_str!`/`include_bytes!` outside a test to `INPUTS` |

The managed CLI sweep skips names ending in a generated quarantine
suffix (F4). The startup privacy pass checks the actual inherited grants
on provider storage and warns with the repair link if it remains exposed.
The repair requires a protected, inheritable private data root and moves
the affected provider tree intact to a dated backup. The next download
creates a fresh root, private from its creation (`secret::own_dir`), and
staging, versions, and in-use directories that inherit its ACL (`cli.rs`
`make_in`). Existing executable and state-file ACLs
and owners stay as they were in the backup. Residual: until this repair
is run, such an installation keeps downloading into exposed storage. The warning does not block downloads.

## Evidence

Each text goes on where its table row stops.

### B7-S1. One record for changes at the same time

The rollback re-checks the record in its write and the flip refuses a version
turned away since the pass chose it; a version is held in use from before its
promotion's rename to its flip, and the sweep judges each folder by the record
read afresh under its lock once it holds that folder, so a flip that named the
folder after the sweep began is seen; a probe that could not run turns nothing
away.

Tested: a flip and a rollback cut before and after their write, the sweep's
re-read with a hook between its listing and its hold, a rollback target turned
away between its hash and its write (`cli.rs` tests).

Residual: on Windows a power cut may undo the latest change of the record (the
folder cannot be flushed), and a program holding the file can refuse a change,
which is then made again later

### B7-S2. The publisher check on Codex's files

A bundled runtime DLL may be Microsoft's;
`codex-resources/voice/bin/vcruntime140.dll` alone, by its exact path as
shipped, may also carry "Microsoft Windows Software Compatibility Publisher",
as 0.169.0 and 0.171.0 ship it: Microsoft signs third-party submissions with
that certificate, so it is taken on no other file, and the package's sha256
against `codex-package_SHA256SUMS` still holds first. The signature is checked
with `WinVerifyTrust` before the version is made current
(`cli/authenticode.rs`); the attacker needs the publisher's signing key, or a
code-signing certificate issued under that CN by a CA the machine trusts (the
name is compared, not a pinned certificate or issuer).

Residual: ripgrep's `codex-path/rg.exe` ships unsigned, is the one name
excused, and is held only to the checksum beside the package, so whoever
controls both the archive and its checksum can swap that one file; no
revocation lookup; nothing is checked off Windows
