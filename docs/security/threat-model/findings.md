# 7. Findings and their status

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

The Library Review click boundary applies to MCP and guest control.
An unconfined same-user process can claim the window role at the native
endpoint and invoke its Library coordinator operations. This is the
existing B2 and R3 exception.

The Library inbox keeps decisions until their target returns a matching
receipt, then retains 512 recent review decisions for replay. Superseded
returns do not evict review decisions. A much older
replay after confirmation may require fresh review. Each target has up to
2,048 slots for pending and unconfirmed entries, with two slots reserved for
each pending row so a withdrawal can always be recorded. The host enforces
the session cap and encoded metadata share when admitting guest metadata,
and limits each target's staged files to 16 MiB. Unloaded window rows omit
reasons. A full inbox defers new submissions while allowing decisions and
withdrawals. Cleanup after a durable
update prunes only unused staging files and skips an unfinished move.
Archives of replaced, rejected and superseded versions on either side
never expire automatically, nor do the per-batch folders Accept all writes
on This PC. Repeated edits, even from a single guest,
can consume disk space over time. A failed final export keeps the
volume unless the operator ticks "Remove it without saving its Library edits".

Each finding names a threat, the control that answers it and what remains.
The control names its mechanism, verified in code; "residual" names what is
left and why.

| ID | Severity | Threat | Control and what remains |
| --- | --- | --- | --- |
| <a id="f1"></a>F1 | High | A tooled session starts a helper in `bypassPermissions` or `danger-full-access` whatever its own mode | No ranking of the CLIs' modes ([ADR-0046](../../adr/0046-authority-is-one-bit.md)): an unrestricted helper takes an unrestricted caller or the operator; any other spawn takes its named mode or the effective default. No helper in or above Tonarius's data dir (`refuse_tonarius`) |
| <a id="f2"></a>F2 | High | A tooled session approves another chat's permission prompt through `tonarius_session_answer` with `allow` or `keys` | `answer_reach` (`agents/answer.rs:135`) limits `allow` and CLI lists to the caller's descendants (and, by [ADR-0046](../../adr/0046-authority-is-one-bit.md), an `allow` of a permission to a caller that runs unrestricted or to the operator); a background helper is checked against the very ask an answer lands on. Related: `/`- and `!`-led text goes only into the caller's own helpers, also for background helpers and queued text |
| <a id="f3"></a>F3 | Medium; High where a sandboxed session can read `core.json` | A session reads MCP tokens or a core credential from a file: a Claude session's `mcp/<chat>.json`, the core's `core.json` | The file holds `Bearer ${TONARIUS_MCP_TOKEN}`, which Claude Code expands from its environment (verified live on 2.1.319); the token goes in the session's environment, as Codex's `bearer_token_env_var` takes it (`codex/launch.rs:269`, `pty/start.rs:87`), and is removed from what nested sessions inherit. The core has no token. [F3, with residuals, R3 among them](#f3-tokens-in-files-and-the-cores-record) |
| <a id="f4"></a>F4 | High where the prerequisites hold | Token files open to other users: on Windows the data dir (often the install folder) inherits its parent's ACL, an install folder writable by other users, say, down to `core.json`, `agents.jsonl` and `tonarius.exe` | Unix: `core/`, `hooks/`, `mcp/` are `0700` (a link or another user's folder is refused), token files `0600` from creation, `O_EXCL` under a random temp name, renamed into place (`secret.rs` `private_dir`, `claim_private`, `create`, `write_through`). Windows: a protected DACL over the data dir, verified at every start, and set right where needed (`paths.rs`, `protect_data_dir`). [F4, with a residual](#f4-files-open-to-other-users) |
| <a id="f5"></a>F5 | Low-Medium (Unix) | Another user reads the OAuth temp file before its `chmod 0600`, or a fallback write keeps an old file's open permissions | The temp file is created `0600` (`secret::create_private`, random name, `O_EXCL`); the in-place fallback tightens the open file first or fails (`claude/oauth.rs:324-332`) |
| <a id="f6"></a>F6 | Low (hardening; no exploit chain found) | A folder shaped like a Codex worktree anywhere on disk, with a forged `.git`, reaches `remove_dir_all` | Nothing in Tonarius deletes a worktree ([ADR-0030](../../adr/0030-scope-of-the-native-window.md)) |
| <a id="f7"></a>F7 | Low-Medium | A session forges another chat's turn and permission events with a hook secret | Each chat's secret is the first 128 bits of HMAC-SHA256(run key, chat id), checked against the path's chat id in constant time, whether it comes in the path or as a bearer token (`hub.rs` `chat_secret`, `route`; tests `a_posted_hook_reaches_the_tracker`, `a_hook_with_its_secret_in_a_header_reaches_the_tracker`, `a_hooks_bearer_header_is_read_strictly`). No hook URL goes to Codex in a `-c` argument |
| <a id="f8"></a>F8 | Low; Medium in the fallback deployment | A data dir that falls back to a shared, predictable temp folder, where another user plants or reads it | On Unix the fallback is `temp_dir()/tonarius-data-<euid>`, `0700`, used only if a real folder of this uid's, else Tonarius stops (`paths.rs:71`, `last_resort_dir`). Windows keeps `temp_dir()/tonarius-data`: its temp folder is the user's own |
| <a id="f10"></a>F10 | Medium | A managed CLI binary checked only against a sha256 from the same origin (B7) | Claude Code's manifest is verified against Anthropic's release key pinned in the app (`claude/manifest_sig.rs`), so the exe's checksum is the key holder's. [F10, with a residual](#f10-checksums-of-the-managed-clis) |
| <a id="f11"></a>F11 | High | A window started as administrator ("Run as administrator", an elevated terminal) hands its elevated token to the core, and the core to every CLI and helper: an agent's tool commands with the whole machine in reach. Root likewise off Windows | The privilege boundary is the user's ordinary token, and no CLI crosses above it. [F11, with a residual](#f11-an-elevated-window-and-what-it-starts) |
| <a id="f12"></a>F12 | High | `tonarius_session_send` with `interrupt: true` reaches any session: Esc into a person's chat, or for another chat's background helper a kill of its turn that also dismisses the question it waits on | Only the caller's descendants, both providers (`agents/delivery.rs`), every one a background helper; refusal tests for another chat's helper and a person's chat |
| <a id="f13"></a>F13 | Medium | Helpers inherit every MCP server of their account, claude.ai connectors with send and write tools among them, and a Claude Code helper's auto-memory writes into every later session of the account | Both CLIs, Codex's project and plugin servers included: see B4. [F13, with residuals, R11 among them](#f13-servers-and-memory-inherited-by-helpers) |
| <a id="f15"></a>F15 | High | A Codex approval Tonarius does not know, or a `config.toml` it cannot read, is taken for Codex's stock bypass, so a start left to the account's defaults runs with no sandbox and no approval | A helper gets the closed pair, `on-request` and `read-only`, passed; otherwise Codex's configured mode, or `on-request` in `workspace-write` if none is. A chat gets no approval or sandbox the person did not pick; see B4 |
| <a id="f16"></a>F16 | Medium | The settings sync copies the parent Codex account's `hooks.state` into every other account, so hooks trusted there run unreviewed elsewhere | See B5 |
| <a id="f17"></a>F17 | Medium | A helper opened as the person's chat keeps its MCP token: with its parent gone, the registry reads the token's bearer as a person's chat, with a chat's reach, for whatever still holds it (a shell its turns left, a copy of its environment) until the pane registers anew | `handover::change_hands` revokes it in the same hold, both providers, and the hub looks the token up again once a request's body is in (`hub.rs` `mcp_answer`), so one revoked while its body comes runs nothing. [F17](#f17-a-helpers-token-after-its-handover) |
| <a id="f14"></a>F14 | Medium | Tool arguments read field by field with defaults pass over an unknown or mistyped one, so `read_only` spawns a writing helper and `interrupt: "true"` is no interrupt | `arguments_fit` holds each call to its tool's schema before it runs (`mcp/args.rs`) |
| <a id="h1"></a>H1 | — | Tokens and secrets that can be guessed (hashed from time, pid and addresses) or found by timing a comparison | Every token, key and secret from the OS CSPRNG (`secret.rs:15`); the hub's secrets compared with `subtle` (`secret.rs:25`); MCP tokens keyed by SHA-256; the core has no token (F3) |
| <a id="h2"></a>H2 | — | Listeners that read unauthenticated input with no deadline or cap | See B2 and B3 |

## Evidence

Each text goes on where its table row stops.

### F3. Tokens in files and the core's record

There is no core token ([ADR-0021](../../adr/0021-core-endpoint-by-os-identity.md),
which supersedes [ADR-0014](../../adr/0014-core-credential-behind-a-read-deny.md)). `core.json` names the core's pid and endpoint and
nothing that lets anyone in; the endpoint (a named pipe on Windows, a socket
in `core/` elsewhere) admits this user's processes that the OS marks
unconfined, judged before anything is read (B2): on Windows by the token the
pipe was opened with (restricted, AppContainer, lower integrity, another user
refused) behind a DACL and label that already keep Codex's unelevated sandbox
from opening it (measured, 0.167.0, `read-only` and `workspace-write`); on
Linux by `SO_PEERCRED` and `/proc` (another user namespace, `no_new_privs`
where the core has none).

Codex 0.167.0's Linux sandbox is bubblewrap, its commands in a user namespace
of their own with `no_new_privs` set, so a sandboxed peer can be told apart
there. A Windows peer check that judges whoever owns a TCP socket falls to a
plain loopback forwarder.

The read denies stay as a second wall: Claude Code's file tools and the
read-only profiles Tonarius passes for Codex off Windows (a sandbox the session or
its spawn named, or Tonarius's closed one) are kept out of `core/`; a session left
on Codex's own sandbox (`codex`), a permission profile of the person's among
it, gets no flag and no deny of Tonarius's, where the socket is off Windows
(`claude/launch.rs` `claude_settings`, `codex/launch.rs` `denies_core`;
`live.rs` `codex_sandboxes_reach_the_core_folder_as_the_threat_model_says`
still asserts each sandbox's reach of the folder). A Claude Code login session
(its folder the account folder) carries the same deny inline, as `--settings
{"permissions":{"deny":[…]}}` (`pty/start.rs` `claude_login_settings`), not in
a private settings file: it writes no file of Tonarius's, its id
(`login:claude:<name>`) being no name Windows takes; the value is the core
folder's path, no secret.

Residuals: any unconfined same-user process, Claude Code's Bash among them
(R3); a relay written to open the endpoint for a confined process; a sandbox
the OS does not mark (macOS Seatbelt, not tried; on Linux, Landlock alone
under a core that itself runs with `no_new_privs`, see B2). Next step if one of the middle two is found reachable:
core-created windows with inherited channels, reusing this admission for their
rendezvous

### F4. Files open to other users

Windows: those folders get a protected DACL (user, SYSTEM, Administrators;
`secret.rs` `private_sddl`); the installer protects the install folder before
any file goes in (section 7.1); the core verifies the data dir at every start
(`paths.rs` `protect_data_dir`): the whole folder where it is Tonarius's alone,
else Tonarius's own entries only (`paths.rs` `scope`; a file of its own that Tonarius
put aside counts as its own, `put_aside`); everything below is reset
to inherit, untrusted owners are taken over, links are left alone and not gone
into, and the root's DACL is set last, with a second look at what came
meanwhile; what only inherits is private only if what it did inherit admits
nobody else, so what was moved in with an access of its own is set right at
the next start (`secret::sddl_inherits_private`; test
`a_file_that_inherited_a_strangers_access_is_not_private`); the data dir is
opened once, through a link where the person made one of it, and everything is
done below that handle (`paths.rs` `hold`), the marker of a pass that held
with it (`mark`; test `the_marker_stays_in_the_folder_the_pass_was_given`);
the pass is made by the core that holds `core.lock`, before it only where
another user's `core/` or lock file keeps the lock from being taken
(`coreproc.rs` `hold_data_dir`; test
`only_the_core_with_the_lock_goes_over_the_data_folder`); each owner and DACL
is read and set through one handle on the thing itself, opened without
following a link from the handle of the folder it is in, and a folder the pass
is in is held so that it cannot be moved out meanwhile (`secret.rs`
`protect_tree`, `held.rs` `open_itself`; tests
`a_pass_changes_nothing_behind_a_link_put_there_meanwhile`,
`a_folder_the_pass_is_in_cannot_be_moved_out_of_the_tree`,
`a_pass_stays_in_the_folder_it_was_given_whatever_its_path_leads_to`); a token
folder's is set while a handle on it keeps it from being moved or replaced
(`claim`); whether the exe's folder takes a file is tried with a new file of a
random name (`paths.rs` `writable`; test
`the_write_probe_empties_nothing_and_leaves_nothing`); the full walk runs every start, a marker only spares the changing pass,
and the installer deletes any marker.

A failing protection pass is logged in `tonarius.log` (`paths.rs`). On a volume
that keeps no access lists (FAT32, exFAT) nothing can be made private: nothing
is changed or gone into, and the log says so of the folder, not of each file
(`pass_over`; test
`a_volume_without_access_lists_is_left_as_it_is_and_said_once`).

Residuals: files written while the folder was open cannot be checked for
integrity (no reference; the next update reinstalls Tonarius's binaries); a copy
run from a shared folder keeps that folder open: Tonarius's files and folders made
there after the start are private from creation (a protected DACL given by
`CreateFileW` or `CreateDirectoryW`, `secret::create_private`,
`secret::own_dir`, which what is put in the folder takes over: the library,
its backups and conflicts, `agents`, the managed CLIs' `claude-cli` and
`codex-cli` with the binaries they download, `tied-jobs`, `unread-records`,
`question-pages` and `question-browser` (neither is used at all where it is open to others, B2-S20, B12-S4),
`environment-cores`,
`nvidia-profile.lock`; settings, logs, `agents.jsonl`, `helpers.json`,
`chat-ties.json` and the `.since.json` beside each, notes, the library with its blobs and backups, the native
window's unsaved library text `library-draft.json`, which is read back only as
a private plain file of Tonarius's of at most 8 MB, never through a link
(`secret::read_private`; `native/panels.rs`
`a_draft_file_not_tonarius_alone_is_not_offered`), the native window's private
account settings draft `account-settings-draft.json` and its kept answers to reports
`question-answers.json` (B2), the managed CLI's
`state.json`), each replaced through a random temp name, and one written in
place (logs, locks) is used only if its handle shows a plain file of one name,
owned by the user, Administrators, SYSTEM or TrustedInstaller, that nobody
else may open (`secret::open_private`; Unix: `O_NOFOLLOW`, owner and mode by
`fstat`); one the user owns but others may open is
made private through the same handle and kept, a handle someone opened before
that staying theirs; anything else is moved aside to
`<name>.untrusted-<random>` and a new one made; a
folder or link of one of Tonarius's names (`claude-cli`, `codex-cli`, `library`,
`agents` and the like) that another OS user of the PC puts there after the
core started and before Tonarius first makes it is taken as Tonarius's
(`secret::own_dir` looks at neither owner nor access) and keeps their access
until the next start, which takes a folder over and refuses a link; until then
they could replace what Tonarius puts in it: the CLI binaries and their
`state.json`, which then run as this user, the Library's skills, instructions
and hooks, and the notes for sessions; a Library folder the person chose keeps
the access they gave it; ancestor checks catch links, not renames under an
ancestor writable by others; the DACL keeps other users out, not Codex's
Windows sandbox, whose write-restricted token reads what the user can
(0.167.0); `core.json` holds no credential (F3)

**F4 repair on Windows.** Each failed protection pass logs the object it
could not protect and links to the
[ordinary-user repair](../../user-guide/settings.md#repairing-windows-data-folder-permissions).
The repair refuses an elevated token and leaves quarantined root locks
and all their streams in place. It copies regular note contents into a
new private `agents` directory and keeps the entire original in a dated backup.
An interrupted swap leaves its staging directory and stops a rerun with
recovery instructions. The protection pass leaves the repair backups and
archived log alone under an already private data root. The repair neither
takes ownership nor rewrites existing ACLs. Original contents might have changed while the directory
was exposed. `secret::set_aside` refuses to rename a file whose name ends in
the generated quarantine suffix, including one at the end of a chain.

### F10. Checksums of the managed CLIs

**Codex, on Windows**: each program file of the package is also
held to the publisher's Authenticode signature (`cli/authenticode.rs`, B7),
Claude Code's exe too; **residual**: `codex-path/rg.exe` is published unsigned
and stays checked only against the checksum.

**Residual elsewhere**: off Windows Codex is still checked only against
`codex-package_SHA256SUMS` from the same release; it publishes Sigstore
bundles for its Linux packages only (`*.tar.gz.sigstore`, seen on
rust-v0.167.0), none for Windows or macOS, and verifying them would take a
Sigstore client and a pinned workflow identity. Claude Code's `latest` pointer
is unsigned: an older signed release is refused below the floor, and
below the version current here, but a fresh install can still be held anywhere
from the floor up (there is no list of checked versions, ADR-0030),
and a release Anthropic pulls back is not followed down until a newer one
comes. A new Anthropic key stops Claude Code updates until a Tonarius release pins
it

### F11. An elevated window and what it starts

An elevated window (`TokenIsElevated`, or integrity High or above) starts the
core with the desktop shell's token: this user's and not elevated, checked on
the token actually duplicated, then `CreateProcessWithTokenW` suspended until
the new process's token reads ordinary (`elevation.rs` `plan`,
`spawn_as_shell`); no shell, another user's shell (over-the-shoulder
credentials: never started as either user) or an elevated one (no limited
token) starts no core. The core and the window check their own token:
elevated, the core starts no hub, helper or session and answers only `info`
and `shutdown` (`coreproc.rs` `requests`), and `elevation::guard` refuses at
every CLI start (`pty/spawn.rs` `spawn`, `background/run.rs` `spawn_turn`,
`codex/models.rs` and `claude/models.rs` `from_cli`), whatever asked. A
running core whose token reads elevated, or cannot be read at all (fail
closed; off Windows its effective uid), is never attached (`corelink.rs`
`verdict`, `counts_as_elevated`).

The de-elevated core's environment is the user's profile's
(`CreateEnvironmentBlock`) plus the window's `TONARIUS_*` alone. The tests read
the OS's answer too: the live suite, run from an elevated terminal, is refused
(`live.rs`, `scripts/live-tests.ps1`); a test may add a refusal, never lift
one. Unix: euid 0 refused the same way.

Residuals: the window itself stays elevated (the native window, the folders it
opens, its dialogs); de-elevation needs the Secondary Logon service, so where
hardening disables it Tonarius refuses rather than falls back;
`CreateProcessWithTokenW` from an elevated window was not exercised live (no
elevation without a UAC click), only the decision with a stand-in OS and the
token, profile-environment and job reads on a medium-integrity token, so
whether the core lands outside the window's job is logged at each such start
rather than known; an elevated core of this build lets an ordinary window in
below its integrity to stop it and nothing else (B2's peer check, `StopOnly`);
one that still cannot be reached (another user's) ends only by an elevated
`tonarius --stop-core`, signing out, or its idle exit ten minutes after its last
window

### F13. Servers and memory inherited by helpers

Chats pass the URL, bearer-token variable, tool timeout, and default approval,
with a spawn approval override when needed. Helpers also reset `enabled`,
`required`, `disabled_tools`, `environment_id`, `omit_tools_from`,
`startup_readiness`, and `supports_parallel_tool_calls` in their thread
config. The settings Tonarius supplies take precedence over ordinary account and
trusted project entries for `tonarius`. Codex merges the other keys from the
layers it loads. A connectors-off helper's thread sets `http_headers_helper =
"echo {}"`, which replaces an inherited header command, so that command never
runs there. With Tonarius's `required=false`, the helper continues without Tonarius's
tools if the shell or the server fails to start.

Tonarius writes redacted startup stderr to the helper's log and records a reported
Tonarius MCP startup failure there and in its applied diagnostics
(`codex/launch.rs` `INERT_HEADERS_HELPER`; tests
`golden_headless_codex_helper_with_tools_gets_tonarius_mcp`,
`golden_headless_codex_helper_turns_off_the_servers_and_plugins_of_its_run`).
It costs one shell start per MCP setup, one more if Tonarius's server answers 401
or 403, and no tokens. Chats and connectors-on helpers keep an inherited
header command, as their project's servers may start commands anyway. Every
launch still inherits `http_headers`, `env_http_headers`, `auth` (EMA auth
included, which can bypass the bearer-token startup), `oauth`,
`oauth_resource`, `scopes`, `enabled_tools`, `tools` (except keys Tonarius
explicitly sets), `startup_timeout_sec`, `startup_timeout_ms`, and
`tool_input_schema_max_bytes`. A surviving `command`, `args`, `env`,
`env_vars`, `cwd`, or literal `bearer_token` conflicts with HTTP and Codex
reports the error.

A managed layer can replace the endpoint. See section 6 and R11

### F17. A helper's token after its handover

A hand-over landing after that look, before the call decides its rights,
leaves the call none: the hub holds the token on the call's thread
(`registry::presenting`, carried into the threads a `wait` on several starts),
and `persons_chat_in` and `is_descendant` give the caller nothing once its
token no longer names it, asked under the same registry lock as the right, as
do a spawn's read of its caller's depth and constraints (`spawn_through`) and a
response's taking of an answer owed (`owed::hand_over_of`); a cancel
notification finds only the calls that came with its token (`mcp::call_key`),
not those of the chat the helper became; what a caller may see of itself (its
own row, its runs: `registry::is_self`, `own_or_self`) goes by the same check,
and a keyed call's kept result is kept by its caller and how many times that
session has changed hands (`dispatch::key_owner`, `registry::key_generation`,
counted in `change_hands`): kept across a CLI started again with a new token,
never replayed across a hand-over, and none kept or replayed for a token that
no longer stands; negative tests
`a_helpers_token_is_refused_once_it_is_the_persons`,
`a_token_revoked_while_the_body_comes_runs_nothing`,
`a_hand_over_after_the_lookup_leaves_the_call_no_rights`,
`a_cancel_reaches_only_calls_with_its_own_token`,
`a_call_on_a_token_handed_over_takes_no_debt`,
`a_kept_result_outlives_a_restart_and_not_a_hand_over`
