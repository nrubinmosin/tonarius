# B6. Window process to update server

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. The installer
itself is in [installer](installer.md).

| STRIDE | Threat | Status |
| --- | --- | --- |
| T, S | On-path attacker or compromised release host serves a malicious build | mitigated: HTTPS endpoint on GitHub Releases and a minisign public key pinned in the app (`src-tauri/updater.json`, compiled into `desktop/updater.rs`, which the release scripts read too); an unsigned setup is refused |
| I | The window tells the release host that Tonarius runs here, though the person chose that it asks for no version (`appUpdates` `never`) | mitigated: a check the person did not ask for reads the setting first, from `settings.json` in the window's own process, and sends nothing with `never`, nor where the file does not read (`native/desktop.rs` `no_look_unasked`). The look for a newer environment image goes by the same (`native/environments.rs` `list_with`): at a start, a reconnect or a mismatch the core is not asked for one. Tested: `a_check_nobody_asked_for_goes_by_the_setting`, `no_image_is_looked_for_unasked_where_the_setting_says_never`, `with_never_only_a_click_looks_for_an_update`. Residual: putting back a lost core in an environment may fetch this version's own Linux core from the release host, which asks for no version |
| T | Signing key theft | reduced: the key is a secret of the `release` environment, handed only to the release workflow's sign job on a `v*` tag after a reviewer approves ([releasing.md](../../releasing.md)); a leak is still accepted (R7) |
| T, E | A dependency's code (a build script, proc-macro or tool in the build, or a crate the signing ran) reads the signing key, or gives it away through what it signs | mitigated: the build job holds no secret and signs nothing (`build-windows.ps1`). [B6-S1, with a residual](#b6-s1-the-updater-key-and-dependency-code) |
| S, T | An asset changes between the job that made it and the draft | mitigated: every job holds what it takes to the checksums the job before gave as a job output, and the attestations of the files a release publishes are made from those checksums. [B6-S8, with a residual](#b6-s8-from-the-signing-to-the-draft) |
| S, T | A release's tag names another commit than the one built | mitigated: the workflow builds the tag's own commit and asks GitHub what the tag names again right before the draft; `release.ps1` tags the commit it checked. [B6-S9, with a residual](#b6-s9-the-tag-and-the-commit-built) |
| S, T | A key rotation's bridge release is checked against the wrong public key | mitigated: the signature is checked against the public key the release embeds unless the releaser gives the old one (`UPDATER_TRUSTED_PUBKEY` in the `release` environment, `-TrustedPubkey` locally), never one taken from the build. The environment always defines the variable (`embedded` otherwise), so its value outranks a repository variable a collaborator could create; an empty value stops the sign step. Residual: with the environment's variable deleted, a repository one is used; a wrong key fails closed, stopping the release |
| T, E | The updater (`desktop/updater.rs`, behind the native window's `update_check`, `update_download` and `update_install`, native/desktop.rs) starts something other than the signed setup: a file named, or typed, by the URL in `latest.json`, which is not signed; a file changed between its check and its start, or reached at its start through a link retargeted since; a release no newer than the one running; a setup staged on, or started from, a share or a drive someone else controls | mitigated: only an `https://` URL is taken (`fetchable`). [B6-S2, with residuals, R3 among them](#b6-s2-the-native-updaters-download-and-start) |
| T, E | The installer (`windows/installer.nsi`) restarts Tonarius after an update elevated, or in the updating Tonarius's environment; or reads the restart's arguments as options of its own, or hands Tonarius some of them cut short | mitigated: Tonarius is started through the desktop shell, `IShellDispatch2::ShellExecute` asked of explorer, so it runs as the shell runs, in the shell's environment (`TonariusRunAsUser`), but only when the shell's own token is not elevated (`TokenElevation` of the desktop window's process, `TonariusElevation`; an administrator's explorer with UAC off is elevated). [B6-S3, with a residual](#b6-s3-the-restart-after-an-update) |
| T | `coreFingerprint` in `latest.json` is not signed: a manifest that names the running core's fingerprint for a release that carries another core makes the window keep the sessions running (`updates::keeps_sessions`), so their stop before the install is skipped and the installer replaces files under live sessions | mitigated: the release's signer writes the core fingerprint into the signature's trusted comment (`core_fingerprint:`, after `version:`; `release-lib.ps1` `New-UpdaterSignature`, from build.rs's `core-fingerprint.txt` through `latest.json`, the `.sig` held to it at signing by `Assert-UpdaterSignatureForm`). [B6-S4, with a residual (an accepted risk)](#b6-s4-the-core-fingerprint-and-which-sessions-stop) |
| T | The native window's installer starts while a core other than the one the sessions were stopped in (or kept in) runs: a restart asked before or during the install, or a core replaced while the writers drain, runs on under the files the installer replaces, its sessions not stopped | mitigated: the window offers no restart while an update holds the core (`Vitals::core_held`) and names the core the stop's answer gives (`desktop::CoreId`: pid, start and build, by process, so the same core found again after a reconnect is still it) in `update_install`. [B6-S5, with a residual](#b6-s5-the-installer-and-the-core-it-was-confirmed-for) |
| T | An older signed release replaces a newer installed Tonarius: the updater compares a release with the Tonarius that runs it, so an older copy run from elsewhere (a portable one) is offered a signed release older than the installed Tonarius, whose setup then replaces it | mitigated: a copy that is not the installed one, by the record the setup goes by, downloads and installs no update (`desktop/registration.rs`, test `only_the_installed_copy_updates_itself`). [B6-S6, with a residual](#b6-s6-downgrades) |

The Windows host checks its own token before it downloads a confirmed
update and again before starting Setup. A refusal at download leaves the
workspace and its sessions alone. An update-mode Setup refusal tells the
person to start Tonarius again where its sessions were already stopped.

The Linux environment executable crosses B6 independently of the Windows
installer and does not change `latest.json` or installer admission. For
local releases its fresh host-created output is a sibling of the Windows
export, not a path inside it that build code can redirect. The output's
whole path is checked for links before Docker mounts it. An anonymous target
volume isolates compiled dependencies from previous releases and test builds.
The Cargo registry still has the shared-cache residual described in [B6-S1](#b6-s1-the-updater-key-and-dependency-code).
The local release writes Linux notices in a separate directory never mounted
by the builders, and zips them from there. It takes only the checked executable from the Linux build
output into the bundle, with links refused even on `-SkipBuild`. Tests in
`release-lib.test.ps1` leave links at both names and check that the host
targets are unchanged.

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, T | Replay a different release, architecture or artifact purpose | The host constructs the GitHub release URL from its compiled version and the only supported target, Linux x86-64. The ELF header, public key, framed digest and exact trusted-comment fields must pass (`environments/artifact.rs`). The signed bytes are a fixed purpose domain followed by SHA-256 of the file, not raw executable bytes. Installer and image-purpose claims cannot authenticate a core, and `latest.json` is never consulted. Tests: `exact_release_only`, `rejects_installer_signature`, `rejects_wrong_target`, `refuses_wrong_key_bad_claims_and_truncated_bodies`, `a_linux_core_signature_is_not_an_installer_signature`. |
| T, I, D | Replace or redirect the cache, race a second download, or make the host read an unbounded asset | Downloaded signature and body are bounded, with connect, read and total deadlines. [B6-S7, with a residual (R3)](#b6-s7-the-cached-linux-core) |
| T, E | Leak the updater key or create an unusable key rotation | The Linux loader check stays in the no-secret build. Only the protected sign job on GitHub checks and signs the bundle with system OpenSSL, without running any artifact. It deterministically signs and verifies both purposes. A bridge signs the installer with the old trusted key and the core with the newly embedded key. Tag dry runs still require the protected sign job, and local dry runs use their configured keys. Branch dry runs use only a throwaway key. The B6 build-code and R7 key-compromise residuals apply to the core too. |

Tonarius reclaims stale Linux cache partials on acquire, even on a cache hit.
It recognizes only the generated partial names and works through held
handles. On Windows deletion cannot open a partial the writer still holds
without delete sharing. On Unix both writing and cleanup use an exclusive
file lock. The verified record is not a partial. The cache is also a known
Tonarius-owned path for whole-install ACL repair.

Environment image maintenance cannot choose the Linux core's version,
source, or signature key. A core refresh uses the same B6 artifact
verification as provisioning, stages by verified hash, and leaves the
previous executable in place. The candidate's B2 relay must return the
matching version, fingerprint, flavor, and environment ID before commit.

## Evidence

Each text goes on where its table row stops.

### B6-S1. The updater key and dependency code

The sign job, on a fresh runner with only the signing files checked out (the
release scripts and `updater.json`) and the bundle held to the build job's
checksums, runs no dependency's code, no build and no container (the runner's `gh`
reads the security checks' runs, in a step before the key's): the key is
handled by the runner image's own OpenSSL (Ubuntu's `/usr/bin/openssl`, a 3.x;
for `release.ps1 -Local` on Windows the one Git for Windows carries, a 3.x or
a 4.x, found under the `InstallPath` its installer registered in
`HKLM\SOFTWARE\GitForWindows`, which only an administrator can change, never
through `PATH` or by running `git`; `Get-OpenSsl -ForKey`,
`Get-GitForWindowsOpenSsl`) and the release scripts' own PowerShell alone
(`release-sign.ps1`, `release-lib.ps1` `Invoke-ReleaseSign`).

OpenSSL derives the scrypt stream that opens the key (libsodium's and
minisign's parameters, a key past what the Tauri CLI and minisign make, p over
64 or N over 2^20, refused on purpose, `Get-MinisignScryptParams`,
`Get-ScryptStream`), makes its public half and signs, Ed25519 as RFC 8032 has
it, deterministic; the scripts check the key's BLAKE2b checksum
(`Get-Blake2b`) and that the public key it carries is OpenSSL's of its seed
(`Read-UpdaterSecretKey`), hold it to the public key the signature is checked
against before anything is signed, compose the trusted comment as the
installer is signed (`New-UpdaterSignature`), and hold each signature's S to
the one RFC 8032 makes for that key and message (`Assert-Rfc8032Signature`).

With OpenSSL's verification under the pinned key that holds R to the RFC's
nonce: a valid Ed25519 signature whose nonce r someone knows gives them the
key (a = (S - r)·k⁻¹ mod L), so a signer that chose its nonces could leak the
key in signatures no verifier refuses, and here none passes; the same bytes
always sign the same. The key reaches OpenSSL on its standard input, or in a
file encrypted under a random password made for the call, that one by the name
of a variable in OpenSSL's own environment (`-passin env:`); the key's own
password goes on OpenSSL's standard input as its UTF-8 bytes (`-pkeyopt_passin
pass:stdin`), the bytes the Tauri CLI and minisign derive the key from, where
Git for Windows' OpenSSL reads an environment variable through the ANSI code
page; one OpenSSL could not take whole that way (a control character, more
than 1023 bytes) is refused.

Neither is ever on a command line, and OpenSSL is the only process the scripts
start while they hold the key, every run with the release environment's key
variables taken out of its environment. Every message is fixed text, with
nothing of the key's or of what OpenSSL printed, whose error output is dropped
unread (`Invoke-OpenSsl`). The `.sig` is then held to its exact form in
printable ASCII, every trusted-comment field to an exact grammar (`timestamp:`
the date signed, `file:` this installer's name, `version:` this version,
`core_fingerprint:` this core) and nothing more
(`Assert-UpdaterSignatureForm`); OpenSSL verifies the Ed25519 signature over
the installer's BLAKE2b-512 and the global signature over that signature and
the trusted comment under the pinned public key, and must refuse the same
check over one changed byte (`Assert-UpdaterSignatureVerifies`); and the
bundle must be file for file, hash for hash, what it was before the signing
(`Get-BundleState`).

Only then does the `.sig` go into the bundle and `latest.json` take it; a
draft is checked the same way, with no build, the installer's signature taken
from `latest.json` (`Assert-ReleaseSignature`). A
rotation's key is made the same way (`New-UpdaterKey`: the key by OpenSSL, the
file in the Tauri CLI's form, readable by its owner alone from its creation:
mode 600 on Unix, on Windows a protected DACL of the user, SYSTEM and
Administrators, as `secret.rs` gives Tonarius's private files, `New-PrivateFile`,
a volume that keeps no permissions, FAT or exFAT, refused,
`Test-PersistentAcls`). `release.ps1 -Local` builds an export of the commit,
never the checkout that signs, runs nothing the build made on the host (the
core fingerprint is the file build.rs writes; artifacts reached through a link
are refused), and signs on the host as above.

Tests: `release-lib.test.ps1`, on real OpenSSL, on CI's Ubuntu runner and, run
by hand, on Windows with Git for Windows' (a key the Tauri CLI wrote with an
empty password opens and signs; two keys in the same form with a password, one
of them past ASCII and any ANSI code page, open too, but the release scripts
made both, so they prove that what `New-UpdaterKeyPair` encrypts
`Read-UpdaterSecretKey` opens, not that another tool's key with a password does;
a wrong password, or another key, refused before anything is signed; the
fixture signature, which these scripts made, made again byte for byte; one by
the same key with random nonces, which OpenSSL finds valid, refused by the
RFC 8032 check; the key and
its password never on a command line, the password only on OpenSSL's input;
the OpenSSL found with nothing on `PATH` and no `git` run; the rotation key's
DACL; each refusal in fixed words); `updater.rs`
`the_release_signings_signature_checks_out_with_its_core`.

Residual: the same build code can still alter this release's installer, which
is then signed and attested (one bad release, not a stolen key). The runner
image, its pwsh and its OpenSSL among it, holds the key while it signs, as it
holds the secret in its environment: it is the one party trusted with it. For
`-Local` on Windows the folder Git for Windows' registry entry names is
trusted as installed: one a user can write to (Git installed outside `Program
Files`) lets whoever writes there replace the OpenSSL that gets the key. A
failed signing still tells one bit, that it failed. Locally, the Docker cache
volumes every build shares carry what one build plants into the next build,
again into an installer, not to the key, which no container sees

### B6-S2. The native updater's download and start

The window's commands take only the release the last check offered and the
setup the last download staged, never a URL or a path from the window: each
offer has a number, a download is kept only while its offer is still the one
on offer and an install takes only the current offer's, one download runs at a
time (released however it ends, a panic included), and an install goes only
while no other way out holds the exit, the tray's Quit and Restart window and
another install doing nothing meanwhile, `lifecycle::leave`, a refused claim
leaving the holder's as it was; from that claim until its setup has started
the offer is held as it is, a check that would change it, a download and a
second install refused, `Updates::begin_install`, and a failed install takes
back only the exit reason its own token names, `lifecycle::Noted`.

The setup is checked before anything is written, signature (with the version
in its trusted comment) and an NSIS setup's layout, an x86 PE stub with NSIS's
first header where its sections end (`check_setup`, `is_nsis_setup`; that what
it installs is AMD64 is held at build time, `build-windows.ps1`), and staged
under the app's own name, `tonarius_<version>_x64-setup.exe` (`file_name`), in
`<data>/updates/`, under a data dir that is no reparse point and belongs to
this user, Administrators, SYSTEM or TrustedInstaller, checked by its path
before the download and again at the install (`check_root`), and on Windows on
a local fixed drive as Windows resolves the data dir through any link above it
(`fixed_drive`, `GetDriveTypeW`; a share, refused before the network is asked,
a mapped network drive or a removable one refused, and said in the log as
`updater: download failed: <data dir> is on a network share: …`).

After the download the data dir is opened as itself (a reparse point at its
name is opened, not followed; on Windows shared for reading and writing, not
deletion) and everything up to the written file's check goes through that
handle and the one on `updates/` (`Stage`), never through the data dir's path
again: the data dir's checks again on its handle (a folder, no reparse point,
the owner, a local fixed drive by the path the handle resolves to); `updates/`
opened, or made, relative to that handle (`NtCreateFile` with `RootDirectory`
and `FILE_OPEN_REPARSE_POINT`; on Unix `mkdirat` and `openat` with
`O_NOFOLLOW`), refused where it is a link, a junction or another reparse
point, not a folder, on another volume than the data dir, or owned by someone
other than this user, Administrators, SYSTEM or TrustedInstaller (on Unix,
this user), then given the private DACL through its handle (0700 on Unix); the
setup written as a new file of a random name made relative to that folder's
handle, private as it is made, then renamed onto its name relative to the same
handle (`NtSetInformationFile`, `FILE_RENAME_INFORMATION` with
`RootDirectory`; `renameat`), which replaces the entry there and writes into
nothing it named; and taken only as a private file of Tonarius's that is the one
at its name in the held folder (on Windows the path its own handle resolves to
is that folder's and its name; on Unix the file reached by name from the
folder's descriptor, by device and inode).

What holds: the setup is written into the `updates/` of the data dir that was
checked, as that folder stood when it was opened, whatever a link or junction
above the data dir is changed to afterwards; on Windows neither folder can be
renamed or deleted while held. What does not: the download keeps the path
`<data dir>/updates/<name>` and `install` opens the setup by it again, so a
link above the data dir changed between the download and the install leads
that open elsewhere, where only a private plain file of Tonarius's whose bytes
check out again is taken (below); nor does the hold keep a process of this
user's from changing the file once it is written, which `install` refuses. A
data dir that is itself a reparse point, a OneDrive folder's (files on demand)
among them, disables self-update: `updater: download failed: <data dir> is not
a plain folder (a link, a junction, another reparse point such as a OneDrive
folder's, or a file is there): no update is staged under it`.

`install` opens it as itself, a link at its name not followed, sharing reads
alone, so nobody may write, rename or delete it while it is open; holds it to
a private plain file of one name (`secret::private_file`); checks the bytes
read through that handle again; and starts it with `ShellExecuteExW`
(`SEE_MASK_NOCLOSEPROCESS`, `SEE_MASK_NOASYNC`) before the handle goes, by the
path Windows resolves that handle to (`final_path`,
`GetFinalPathNameByHandleW`), which passes through no link or junction and
must be on a local fixed drive (`fixed_drive` again); while the file is open
neither it nor a folder on that path can be renamed, so the path the shell
opens names the file checked (`hold`, `launch`). Neither `download` nor
`install` takes a version not newer than the running build (`newer`).

As the window starts, a thread clears what earlier updates staged
(`clear_downloads`) through handles, as the staging writes: the data dir and
`updates/` opened as themselves and checked (a reparse point at either
refused, never followed), the names read from the folder's handle, each file
opened relative to it and deleted through its own handle (on Unix unlinked
from the held folder's descriptor), and only a setup Tonarius staged: a name
`file_name` gives with the record staging writes beside it (`<setup>.staged`,
`Stage::stage_setup`), both private plain files of Tonarius's (a private ACL alone
proves nothing, as a file can inherit one), staged an hour or more ago and
open nowhere else without sharing deletion, its record deleted with it; so
neither a folder swapped in between nor a folder of that name beside a copy of
Tonarius started elsewhere, nor a setup a person keeps there, loses anything.

Tests: `updater.rs` `the_start_clears_only_tonarius_own_setups_staged_long_ago`,
`only_the_names_file_name_gives_are_taken_for_staged_setups`,
`the_staged_installer_stays_what_was_checked_until_it_starts` (a write, rename
and delete refused while held; a changed file refused; a link not followed),
`the_setup_is_started_by_the_path_its_handle_resolves_to` (a junction above
the data dir not on the path; the folders on it not renamed while held),
`nothing_is_staged_under_a_data_dir_that_is_a_link`,
`only_a_local_fixed_drive_takes_an_update`,
`a_staged_file_goes_into_the_held_folder_privately` (private, in place of what
was at its name, no temporary left; the folder not renamed while held),
`a_link_in_place_of_updates_is_refused` (nothing written where it leads),
`a_link_above_the_data_dir_changed_after_the_hold_leads_the_write_nowhere_else`,
native/desktop.rs `the_update_commands_check_and_download_what_was_offered` (a
local server, a test key),
`a_download_counts_only_for_the_offer_still_on_offer`,
`a_download_that_panics_lets_the_next_one_start`, lifecycle.rs
`one_way_out_holds_the_claim_until_it_goes_or_fails`,
`an_update_is_checked_before_anything_is_written_and_staged_privately_under_the_apps_name`,
`only_an_nsis_setup_passes_for_one`, `a_real_nsis_setup_passes_for_one`.

Residual: a redirect from the https URL may lead to plain http (the signature
still holds the bytes); a process of this user's could change the file before
`install` opens it, which the check then refuses (R3); the folders above the
data dir are not checked, only the data dir itself and what is in it, at each
step, so someone who may write one of them can swap the data dir between the
download's steps and the install, but not while a step holds it (`Stage`,
`hold`) and not past the next check (a folder of theirs, a link, a file not
Tonarius's private one); on Unix the held folders can still be renamed, and what
is written still goes into them; a drive Windows calls fixed may still be a
virtual disk someone else can change, which is theirs already

### B6-S3. The restart after an update

Otherwise it is started directly only when the setup's own token is not
elevated; when it is, or either token cannot be read, Tonarius is not started at
all, which the details say: the restart is unelevated wherever it happens, not
"de-elevated" from an elevated setup. An update that is refused starts Tonarius
the same way (`TonariusStartAgain`), only an exe whose version resource reads as
Tonarius's.

The setup's options are read from the command line before the updater's `
/ARGS` only, and the tail after it is handed to Tonarius as it stands
(`SplitCmdLine`); the native updater passes on only arguments without a `"`, a
leading `/` or a control character, which NSIS's own start-up would read
differently from Windows (`updater::survives`, test
`only_arguments_that_reach_tonarius_as_they_are_are_passed_on`), and none at all
when the setup's whole command line would not fit NSIS's 1024-unit string with
a unit to spare, so that the setup never takes a whole line for a cut one
(`parameters_for`, `SETUP_CMDLINE_MAX`, test
`the_restart_arguments_go_only_when_the_whole_command_line_fits`); a command
line that fills that string, 1023 units, restarts Tonarius with none (the setup's
`ArgsCut`), and makensis refuses a smaller one.

Residual: NSIS's start-up reads the whole command line, tail included, for
`/S`, `/NCRC` and `/D=` before the script runs, knowing quotes but not
Windows' backslash escapes; an updater other than Tonarius's that starts
this setup may pass arguments on unfiltered, so one holding a `"` can put the rest
of its tail within reach of that reading (a `/D=` there would choose the
install folder). While no Tonarius is installed, such an updater never gets the
setup past `.onInit`, which refuses an update where no install of Tonarius's
names (its uninstall key, and its exe in the folder) is (7.1). Where one is
installed, the setup cannot tell who started it, and goes on as for an update of
that Tonarius. Whoever started it already runs as this user. Built with makensis
and its warnings as errors.

The restart is asked from the end of the install section, on the install
thread, not from `.onInstSuccess`, where a setup with a window (`/P`, every
update's) may make no COM call to another process
(`RPC_E_CANTCALLOUT_ININPUTSYNCCALL`), so the shell could not be asked and
Tonarius would start as the setup's child, in the updating Tonarius's
environment (seen on Windows in a rehearsal; test
`the_restart_after_an_update_is_asked_of_the_shell_from_the_install_section`,
a text check of the script; the start itself is seen only in a rehearsal)

### B6-S4. The core fingerprint and which sessions stop

The updater takes it only from the downloaded setup's comment once its
signature checked out (`updater::verify` → `Downloaded::core_fingerprint`,
`update_download`'s `coreFingerprint`), in build.rs's form or not at all; the
window decides whether the sessions stop on that one alone
(`Vitals::proceed`), and the host starts an install that kept them
(`update_install`'s `keep`) only where the setup's signature names the
fingerprint of the core they run in (`check_kept`). `latest.json`'s, unsigned,
only words the confirmation beforehand, and what the confirmation said holds.

The install goes only on the confirmation as it was drawn (`Vitals::install`,
`Confirmation`: the core it was worked out against and the sessions the core's
board listed then, by id), so a click on a panel drawn for another core starts
nothing and the panel is drawn again, and a panel that cannot say what runs
(no core up, or its board not heard yet) promises nothing and offers no
install; nothing is stopped beyond what it showed: the stop names its core and
the sessions agreed to (none where it said they keep running or none runs),
the window asks it only where it sees no other core and no session the panel
did not count (else the update fails, the offer kept, and the confirmation is
shown again), the host sends it to that core alone (`CORE_CHANGED` for any
other, corelink.rs `stop_all_sessions`), and the core, its start gate closed
and the launches under way sealed off, refuses it before stopping anything
where it would end a session or a helper's turn not confirmed, or a launch is
still under way past its wait, calling the update off (pty/control.rs
`stopped_for_update`), and then stops only the helpers' turns it listed, by
claim, not one claimed since, which the gate refuses
(`background::stop_for_update`), while with no session running a stop breaks
no word and goes ahead; Retry and Install anyway, after an install that could
not write first, go only in the core the sessions were stopped or kept in
(`Vitals::core_changed`), else the update is called off, the sessions stopped
for it start again, and the confirmation is shown again; and the host refuses
an install that kept the sessions with `CORE_CHANGED` where the core they were
kept in is no longer the one up, so the window lets the offer go.

A signature with no core fingerprint stops the sessions.

Tests: `updater.rs` `the_core_fingerprint_comes_from_the_signed_comment`,
`the_release_signings_signature_checks_out_with_its_core`;
`native/desktop.rs`
`a_download_answers_with_the_signed_core_not_the_manifests`,
`sessions_are_kept_only_over_the_core_the_setup_was_signed_for`;
`status/tests.rs`
`the_signed_core_decides_and_one_latest_json_misstated_is_asked_again`,
`a_promise_to_keep_the_sessions_holds_the_stop_to_nothing_when_the_core_is_gone`,
`the_install_goes_only_on_the_confirmation_as_it_was_drawn`,
`a_panel_that_cannot_tell_what_runs_offers_no_install`,
`a_session_started_during_the_download_is_not_stopped_without_asking`,
`a_core_replaced_during_the_download_has_nothing_stopped`; corelink.rs
`a_stop_goes_to_the_core_it_was_confirmed_for_alone`,
`the_core_is_handed_the_sessions_confirmed`; pty/control.rs
`a_stop_refuses_a_session_its_confirmation_did_not_count`,
`a_pane_launch_that_outlasts_the_update_stops_wait_refuses_the_stop`;
background/control.rs
`a_turn_claimed_after_the_updates_stop_looked_is_left_to_the_gate`;
`with_no_session_running_a_stop_breaks_no_promise`,
`a_retry_looks_again_at_whether_the_sessions_must_stop`,
`a_retry_after_the_stop_stops_nothing_in_another_core`,
`install_anyway_after_the_stop_stops_nothing_in_another_core`,
`install_anyway_keeps_no_promise_made_in_another_core`.

### B6-S5. The installer and the core it was confirmed for

The host holds the core from the install's admission, refusing every
`core_restart` and every way back (`rejoin`) to another core until the setup
has started or the install is off (corelink.rs `hold_for_install`,
`admit_restart`, `make_current`), and last, after the setup's own checks and
right before `ShellExecuteExW`, takes it only if the core it is connected to
is that one and no restart admitted before the hold is under way
(`CoreHold::check`, asked by `updater::install`), else refuses with
`CORE_CHANGED`; that check keeps the hold's lock until the setup has started,
under which every connection is made current, so no core comes between
(`corelink::Checked`); the window names the core the stop answered from
whatever its own lagging view of the link says, the host deciding; the stop
itself goes only to the core the confirmation named (`stop_all_sessions {
core, confirmed }`), a connection to any other, found at once or once a core
still starting is up, refused with `CORE_CHANGED` before anything is asked; a
stop is asked, first or again, only under the lock a call off takes, so none
goes out after one, and one whose connection ended before its answer is asked
again of the same core only (`stop_all_sessions`).

Tests: corelink.rs
`an_install_holds_the_core_against_a_restart_until_it_is_let_go`,
`a_restart_admitted_before_the_hold_is_refused_at_the_installers_start`,
`the_installer_starts_only_under_the_core_held`,
`a_stop_whose_connection_ended_is_asked_again_of_the_same_core_alone`,
`a_stop_called_off_before_it_is_asked_is_never_asked`,
`a_way_back_to_another_core_waits_for_the_install_to_be_off`,
`no_core_comes_between_the_last_check_and_the_installers_start`,
native/desktop.rs `an_installer_starts_only_under_the_core_the_install_names`,
updater.rs
`the_callers_go_ahead_is_asked_last_and_its_refusal_starts_nothing`,
`a_stop_goes_to_the_core_it_was_confirmed_for_alone`, window status/tests.rs
`an_install_is_refused_when_the_core_changed_since_the_stop`,
`a_core_replaced_during_the_download_has_nothing_stopped`,
`the_install_goes_by_the_stops_answer_whatever_the_link_says_after`.

A `shutdown` asked of the core from elsewhere while an update's stop stands
(another window, a restart from it, `tonarius --stop-core`) is mitigated too: the
core refuses it, answering an error the caller reads (the window's Quit or
restart logs it and goes on, not waiting for the core to go, corelink.rs
`stop_as`; a window of another build that meets the refusal leaves the core
alone, `meet`), unless it comes from the asker, the window process whose
`stop_all_sessions` froze the chats (by pid and creation time, on any of its
connections; a stop asked again while the freeze stands, by anyone, does not
change it, `freeze_for_update`), until the stop lifts in any of its ways
(agents/persist.rs `admit_shutdown`, coreproc.rs `requests`). The `shutdown`
and the stop are decided under one lock and exclude each other: one admitted
first has the stop refused, so the window installs nothing over a core that is
leaving.

`--stop-core` refused exits non-zero, and the uninstaller then keeps the
core's folder, `core.json` and lock with it, so the core left running is still
found (windows/hooks.nsh).

Tests: agents/persist.rs
`a_core_held_for_an_update_stops_only_for_the_window_that_froze_it`,
`only_the_stop_that_freezes_names_the_asker`,
`a_shutdown_admitted_first_refuses_the_updates_stop`,
`a_newer_build_is_another_build_of_a_newer_version`, coreproc.rs
`a_shutdown_while_an_update_holds_the_core_is_answered_and_the_core_stays`,
`the_uninstaller_keeps_the_folder_of_a_core_still_running`, corelink.rs
`a_core_that_refuses_a_stop_if_left_only_is_left_running`. An elevated core
never holds an update's stop (it serves no `stop_all_sessions` and restores
none), so its `StopOnly` exception is untouched, and the core's own idle exit
and the PC's shutdown or sign-out are not the command. A compatibility
exception stays: a caller whose hello names another build of a newer version
(`Hello.version`, `newer_build`) is let stop the core, as the window the
update installs replaces it that way; that is the caller's word, not proof the
install came, and a newer dev build says the same.

Residual: a same-user process can still end the core outright, or claim a
newer build in its hello, which the endpoint cannot tell (B2); an uninstall of
the same build during the update leaves the core running, with its folder,
until it leaves by itself ten minutes after its last window; off Windows a
process's creation time is not read (`procs::created_ms`), so a kept asker's
pid given to another process after a core restart passes for the asker (Linux
and macOS are not released platforms); a core that dies between the check and
the setup's start leaves none running, which the setup does not mind

### B6-S6. Downgrades

A copy that does not hold to this could still start one, so in update mode
(`/UPDATE`, the updater's) the installer reads the installed version before it changes
anything, a running Tonarius's stop included, from what the install folder holds
(`TonariusInstalledVersion`, windows/version.nsh): the ProductVersion string of
its `tonarius.exe`, pre-release included, where its numbers are the exe's
numeric version; else the uninstall key's `DisplayVersion` where its
`InstallLocation` is this folder and its numbers are the exe's; else the exe's
numbers alone. It refuses a setup older by SemVer 2.0.0 precedence
(`TonariusSemverCompare`, so rc.1 never replaces rc.2), and where only the numbers
could be told a pre-release of them too; says so and exits with code 2
(`TonariusRefuseDowngrade`, installer.nsi). One setup at a time runs from that
check through the copy and the uninstall key's record (`TonariusOneSetupAtATime`,
a mutex in the session's namespace), so two cannot both pass the check before
either copies.

Tested: the comparison and the reading of an exe's version under Wine (37
cases, SemVer's own order among them), not on Windows.

Residual: a setup run by hand, without `/UPDATE`, installs what it is, a
downgrade a person chose; two setups in different sessions (per-user installs
into one folder by two signed-in users) are not serialized; an exe whose
ProductVersion string is missing or disagrees with its numbers falls back to
the key or the numbers

### B6-S7. The cached Linux core

A held directory rejects links at the data root and cache folder, and names
are opened relative to its handle. A private regular file of one name holds
signature and bytes, replaced as one record after verification. A failed
transfer cannot replace a verified record. Both cache reads and the exact byte
snapshot returned for copying are checked.

Test-only staging accepts a plain, owned file immediately beneath the held
staging folder, and the guest Welcome must match the host version and
fingerprint, which includes test flavor.

Tests: `rechecks_cached_bytes`, `failed_download_preserves_verified_copy`,
`cannot_read_a_hard_link_as_cache` and
`test_override_stays_in_its_staging_directory_and_guest_must_match`. A process
of the same OS identity remains outside this guarantee (R3).

### B6-S8. From the signing to the draft

Every artifact of the release workflow is held to checksums its own job gave
as a job output, which no other job can change: `unsigned` (build to sign),
`assets` (sign to attest), `sbom` (sbom to attest) and the finished release
(attest to publish), each by `Assert-AssetChecksums`: exactly the files listed,
names told apart by case, each a plain file with its hash.

The sbom job builds and runs the SBOM tool, with the job's folder writable to
it. So the names there are not taken from the folder: it has to hold the two
SBOMs and two notices files of the version and nothing else, each a plain file
of 1 KB to 16 MB that opens as what it is (`Assert-ReleaseDocuments`), checked
in that job and again in attest. That job, which holds no secret and no OIDC
token, then zips the four by those names into `tonarius-<version>-licenses.zip`,
the one form they are published in. The zip is the same for the same files, and
attest makes it again from the four and refuses one that differs by a byte, so
it hides nothing.

Attest downloads the two artifacts apart, holds the signed one to its exact
names too, and copies the five files a release publishes by name into a new
folder, never over another (`Join-ReleaseAssets`). The installer's `.sig` is
not one of them: no updater fetches it. It is held to be the signature
`latest.json` carries before it is left behind (`Assert-ManifestSignature`),
and the sign job has verified it by then ([B6-S1](#b6-s1-the-updater-key-and-dependency-code)).
Each of the five gets a provenance attestation, made from the checksums the jobs
gave, in a `SHA256SUMS` that stays in the run. It names the executables whose
SBOMs it attests in full, with no pattern. Its checkout has two release scripts,
and it runs no build.

Tests: `release-lib.test.ps1` (an extra, missing, linked, misnamed, oversized
or changed file in either folder, a zip of other bytes and a `latest.json` with
another signature refused with nothing left to attest; the sign
and attest jobs of `release.yml` step for step, the end of sbom and publish's
check, each breach refused).

The environment image's workflow (B9) has no such meeting: its jobs run in
turn, each artifact is one file read by name, the digest is a job output, and
the descriptor it publishes is signed, which Tonarius checks.

Residual: a person who downloads by hand without checking the attestation has
only GitHub's own digest to compare with, which GitHub or whoever can write the
release could change with the file; a `SHA256SUMS` in the same release gave no more.
What the SBOMs and notices say is the word of the sbom job, whose
tool could write a wrong one in the right form; it reaches no executable and no
signature. The Actions that move the artifacts and attest them are trusted at
their pins, as in [section 9](supply-chain.md).

### B6-S9. The tag and the commit built

The workflow runs on the tag's own commit: verify holds the annotated tag to
it (`release-verify.ps1`), and publish asks GitHub again in the line before it
makes the draft, and stops unless GitHub answers and names `GITHUB_SHA`
(`Assert-GitHubTag`), however long the run waited for its approval and
whichever of its jobs ran again.

`release.ps1` fetches `master`, holds HEAD to it and tags the commit it
checked. `-Local` has GitHub tag that same commit, refuses a tag that is there
already, before the build and again before the upload, and reads the tag back
from `origin`.

Tests: `release-lib.test.ps1` (GitHub's answers, a moved tag and none among
them; the line's place in `release.yml`; both release modes on real
repositories).

Residual: a tag moved after the last look, in the moment before the draft or
between the draft and its publishing, is not seen; the `v*` tag ruleset lets
only the maintainer move one. `-Local` publishes in one step, so there it is
reported once the release is out.
