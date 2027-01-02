# B7. Core to vendor CLI releases (managed CLI downloads)

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

The core looks up each CLI's newest version as it starts and every six hours. It
fetches, runs and makes current a version only on a permit for that version
(`cli/consent.rs`, [ADR-0054](../../adr/0054-a-cli-is-installed-on-the-persons-yes.md)):
the person's yes in the window, or the setting `automatic`. The commands for a
look, an install and a rollback accept a provider and a version at most, not a
URL, executable path or download destination. All use the same verification and
version floor.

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
  and its proof the only files more (`reverify`); one that fails is not used: a rollback is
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
that have their proof and whose every file matches its recorded sha256, the newest at
or above the floor current (`cli.rs` `recover_in`); nothing is written where nothing
verifies, and nothing is swept while there is no record. The proof
(`tonarius-passed.json`) is written at the flip, after the probe and on the permit, and
taken back when the version is turned away: a folder still waiting for either is not
made current or started without the record. Its marks are lost
with it: a release turned away is on offer once more, under the same probe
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
| T | A Tonarius release raises the floor, and the version current is below it | mitigated: no launch of it and no PATH stand-in; what is on offer then is the pointer's version at or above the floor, whatever ran before (`cli.rs` `launch_in`, `offer_of`, `cli/choice.rs`). The release is no yes to it: nothing is installed until the person's, or by `automatic` |
| T, E | A program of the vendor's is downloaded, run or made current that the person did not agree to: at the first start, by the regular look, by a chat, helper, sign-in or model list without its CLI, or a newer one than they said yes to | mitigated: `Source::fetch` and `update_in` take a `Permit`, which `cli/consent.rs` alone makes, for one exact version. [B7-S3](#b7-s3-the-permit) |
| E | A session says yes in the person's place, or turns `automatic` on | mitigated at Tonarius's tools: none gives a yes or changes `cliUpdates` or `appUpdates` (`mcp/settings/set.rs` refuses both), and `cli_install`, `set_cli_updates` and `set_app_updates` are refused on a connection that is no window's (`corecmd.rs` `by_the_person`). Residual, accepted with R3: a process of the same user can write `settings.json`, or stand in for the window. It gets the vendor's newest release, through every check here, and no version or source of its choosing |
| T, E | A session in an environment writes the environment's `settings.json` to have CLIs installed there | mitigated: the core there reads the setting from no file. It is what This PC delivered, in memory, `ask` before that, and permits an install only while a control link that has brought it is open, asked again at every step (`consent.rs` `Pc`, `environments/control.rs`). What a guest says of its versions stays its claim, and only what reads as a version reaches a button (`guest_wire.rs` `cli_status`). Residual, by its name "a guest's own `automatic`": any process of the guest's user can open the control endpoint (B10-S1) and deliver `automatic` over a link of its own. [B7-S3](#b7-s3-the-permit). It can replace the guest's CLIs as well (B10) |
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

### B7-S3. The permit

A permit holds one version. The person's comes from `cli_install`, which takes
only a version this core has shown on offer since it started, and is used once.
The setting's is asked again all through the download, after it, before the
probe and before the flip, the last time with the record's lock held, so turning to
`ask` ends what is under way. What it leaves, at most, is a folder without a proof:
swept with the next pass, or before the first install, where nothing is swept, kept
until a version is in, and started by nothing. In an environment it ends
with the last link to This PC in the same way. A yes is in memory alone: a restart in the middle forgets it, and
a version already in `versions/` waits for another. A version turned away takes its
offer along, and the floor, the marks and the version here are held against the yes
again as it is carried out (`cli/choice.rs` `refusal`).

A version is taken from `versions/` without the record (lost, or not to be read) only
with its proof, which the flip writes; a rebuild asks for it again with the record's
lock held, so it does not overtake a flip that took its proof back. So one fetched and not yet probed, or probed
and no longer permitted, is made current by no restart, helper's start or lost record.

The setting is read from the file each time. One that does not read, a word it does
not know included, counts as `ask` on this PC at once, whatever it said before. A connected environment
hears of that, as of any change of the setting, within seconds and not in the same
instant: an install by `automatic` that is at its end there can still be made current
in between. The variable by which the test build's
scripts permit everything is compiled into the test flavor alone.

Tested: `cli.rs` `without_a_word_a_pass_fetches_runs_and_switches_nothing`,
`a_yes_installs_that_version_and_no_other`,
`a_yes_for_a_version_that_cannot_be_had_changes_nothing`,
`a_setting_changed_on_the_way_stops_what_it_alone_permitted`,
`a_version_left_by_a_restart_in_the_middle_waits_for_a_yes_again`,
`a_first_install_is_taken_up_by_nothing_before_it_has_passed_its_probe`,
`a_record_lost_in_a_probe_brings_back_the_version_that_passed`,
`a_setting_changed_while_the_flip_waits_for_its_lock_stops_it`,
`a_proof_taken_back_while_a_rebuild_waits_for_the_lock_is_none`,
`an_environments_install_ends_with_its_last_link`, and through the command and the
pass `two_yeses_on_two_threads_are_one_install`,
`a_yes_while_a_pass_runs_is_carried_out_after_it`,
`a_yes_for_a_version_turned_away_meanwhile_is_withdrawn`; `cli/consent.rs`
`a_setting_that_does_not_read_any_more_is_ask`,
`an_environments_permit_ends_with_its_last_link`; `monitor.rs`
`settings_that_do_not_read_take_automatic_back_from_an_environment`; for the model
lists `cli.rs` `a_model_list_that_could_not_be_asked_for_says_which_cli_it_lacks`;
`corecmd.rs` `what_is_updated_and_when_is_said_by_a_window_alone`; `seed.rs`
`the_cli_updates_setting_goes_to_cores_that_know_it_and_into_no_file`.

Residual: a guest's own `automatic`. The control endpoint in an environment does not
authenticate This PC (B10-S1), so any process of the guest's own user, a session there
included, can connect to it, deliver settings that say `automatic` and keep that link
open. That core then installs the vendor's newest release without the person's
yes, through every check here, in that environment alone; the setting of This PC and of
other environments is untouched. It lasts until This PC delivers its settings over a
newer link: on an older one they are refused as superseded. Accepted:
the same process can replace that environment's CLIs outright.

A process that can write a CLI's tree can write a proof there too, as it can the
record (R3): it is no defense against that user. Nor is it tied to a machine: a data
folder copied whole brings its CLIs along as current, as its `state.json` does, and no
probe is run again.

A person who leaves it at `ask` and says no runs an older CLI for
longer, down to the floor
