# B4. Core to CLI child processes: how they start

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. What a CLI process
is started with, and what of it stays in files and logs. The other part of B4:
[helpers and approvals](b4-helpers-and-approvals.md).

A provisioned Linux guest sets the Docker environment identity on core
startup. The core refuses to start with only part of an environment's setup:
its identity, its volumes and the filtered socket come together or not at all
(`environments/mod.rs` `check_core_setup`, tested by
`a_core_in_a_badly_set_up_environment_refuses_to_start`). It strips the
startup markers before launching a CLI and adds no Docker hook for either
provider.

Model lookups requested over the endpoint use the same managed binaries and
validated account paths as the window's launch flow. Sign-in still starts
through the PTY, with the account path and the identity of a newly created
account checked by the core.

The layout 3 image places system commands before home-volume bin directories
on PATH. Mise shims and home bin directories precede the bundled languages.
The guest core gets that order directly from Docker and passes it to Claude
Code and Codex chats and helpers. Debian's login profile restores the same
default for tool shells. The core uses the image's absolute Git and hook
curl paths, and CLI launches use held managed executables. The image test puts writable copies of Git, curl and
Docker in every home bin directory and checks that the image copies still
resolve.

The native core launcher removes both guest startup markers. On Windows,
where no guest core starts, the desktop shell token path removes
the guest volume marker from the merged profile environment.
Only the process that holds the core singleton lock starts CLI refresh and
account settings sync. Relaying or reattaching cannot start another pass.

The Codex preflight uses a fixed image command to check namespace availability.
Where namespaces are denied it refuses known sandboxed modes. Unknown
Codex-owned modes proceed with the original launch arguments. The window's
explicit retry changes the saved chat through the existing start path.

Guest core startup from `relay.rs` uses the running executable and fixed
arguments, with no shell or privilege change. It strips inherited session
variables and separates the core process group. A seeded launch uses
a private socket on stdin to exchange the envelope and acknowledgment
(B10). Probe stdin and all core stdout and stderr go to the null device.
The relay does not hold a session job, transfer
CLI credentials, or change either provider's launch rules. Losing the relay
does not stop the core or its sessions.

For a provisioned container, B8 fixes the user, group and capabilities.
The relay passes the driver identity marker to its core, and both
providers' CLI launches strip it. It is not a token or an IPC credential.

The test flavor alone accepts `tonarius-test-fake-cli.json` under the executable's
own accounts tree, provisioned explicitly by `tonarius-test-fake-root`. A
different core data directory, any custom accounts root, or a linked
ancestor cannot be used for fake selection. Parent and child derive the
same root from the executable's location. A Windows core copy must be
under the launcher's exact `core/<copy key>` directory. With environments
enabled the key includes the release version. A different build directory
is refused (`mismatched_core_data_dir_cannot_nominate_a_fake_root`).
The harness must create the
account directory and record its filesystem identity outside the account
tree. It refuses to adopt existing folders and refuses both providers'
credential filenames without reading their content. The marker names a
fixed provider and scenario, never an executable or arguments. The fake
retains the normal launcher, elevation check, environment and arguments.
Interactive launches, helpers and
model probes use the same test-only selector. The child checks the account
again before opening its transcript or registry (B5), and refuses linked
account roots, provider folders, accounts and transcript directories. The
marker and those checks are for disposable test data, not protection against
a concurrent same-user replacement of the tree. On Unix the recorded
identity is the device and inode, which a filesystem may reuse after a
deletion: a recreated directory holding a copied marker and no credential
file could then qualify. That is accepted, since such a directory holds no
credentials. Release binaries contain neither the selector nor the fake
entry point.

The fake's status hook and MCP call use only the session's configured Tonarius
loopback endpoints and existing session credentials (B3). It does not execute
project hook commands, log credentials or grant any new MCP reach. The smoke
checks the authenticated caller, rejects another live chat's token despite
that token's visibility into the requested listing, and checks HTTP 401
for an unknown token. It observes hook delivery after the hub authenticates
the chat and checks refusal of a corrupted secret. The status hook's
fail-open continuation is not evidence that the hub received it.
An explicit offline request stops managed downloads even if the provision
fails validation. Such a failure refuses launch visibly instead of trying an
installed provider CLI. This behavior is test-flavor only (B7).

Provider account admission uses structured Claude Code evidence from the
bound session's transcript or assistant stream. A hook alone cannot change
account admission. An OAuth hold is recorded only after matching the account
folder and credentials against those used for the refresh request.
The stored reason is an allowlisted code and timestamp
keyed to the launch's account folder identity. The window and MCP receive a
fixed reason and time through existing account listings. Transcript text,
verification URLs and organization identifiers are excluded. An actor who
can write a CLI's transcript can affect admission on that account, within the
account-folder trust boundary (B5).

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, I | A sign-in pane uses another target's account or sends the user to a callback on the wrong host | **Mitigated.** The selected link owns the login PTY and account directory. [B4-S1](#b4-s1-sign-in-panes-and-their-target) |
| D | The power-off barrier fires after the notifier claims an eligible place refusal but before its write enters power admission | mitigated: the outstanding refusal remains pending through the typing claim (`agents/notifier/mod.rs` `places_pending`), and admission counts the write itself (`power/admission.rs`). Test: `an_unread_answer_allows_countdown_but_a_place_refusal_holds_it` |
| T, E | Shell or argument injection through spawn parameters | mitigated: children start from an argv vector, never a shell (`pty/spawn.rs:196`); modes and sandboxes are checked against fixed lists, spelled exactly, models against the account's catalog, and with no catalog a model is passed as its own argument; an effort is held to no list, only to one word of ASCII letters, digits, `-` and `_`, at most 32 long and not opening with `-`, so it is no option and cannot leave its quotes in Codex's `-c` (`agents/spawn/background.rs` `background_spec`, `effort_word`); text Tonarius types is refused if it holds control characters (`agents/admission.rs` `plain_text`); the background session a chat's start ends with `claude stop` is named by a file in the account's folder, and only a name of ASCII letters and digits goes on that command line (`claude/daemon.rs`) |
| I | The record of what a start applied holds a session's token, a hub secret or sensitive launch arguments | mitigated. The core retains a display record derived from final argv at spawn (`applied/properties.rs`), with fixed CLI names and an allowlist of public argument spellings. [B4-S2](#b4-s2-the-record-of-what-a-start-applied) |
| E, T | A project obtains Codex hook trust through Tonarius | By default Tonarius refreshes project hook grants at every launch in folders trusted by the Codex account or under Settings roots. [B4-S3, with a residual](#b4-s3-codex-trust-for-project-hooks) |
| E | Tonarius writes settings into an account's files for its own features, changing what the CLI does there for every session, Tonarius's or not | mitigated by there being no such write: what a CLI needs inside Tonarius (`tui: fullscreen`, `CLAUDE_CODE_NO_FLICKER`, Codex's update check, notifications and copy-on-select as Settings has it) is passed at each start (`claude/launch.rs`, `codex/launch.rs` `TUI_NOTIFICATIONS`, `copy_on_select_override`: a fixed `-c` per value), never written. [B4-S4, with a residual](#b4-s4-settings-written-into-an-accounts-files) |
| T, E | Tonarius's theme file (`claude/theme.rs`, ADR-0030's amendment of 2026-12-24) is written through a link, over a file of the person's, or carries something of a caller's into the account | mitigated: only under Windows, only in an account whose own `theme` is `auto` or exactly `custom:tonarius`, which names this very file, only for a chat's start on that account or while one of its CLIs runs. [B4-S5, with a residual](#b4-s5-tonariuss-theme-file-for-claude-code) |
| E, T | A command nobody approved runs as one of the Library's hooks, in Codex without its own review | mitigated ([ADR-0049](../../adr/0049-shared-hooks-run-only-what-the-person-approved.md)): the grant is made for one process, from the account's files read after the Library's pass, and only for a hook that is ticked there, whose entry is found once with just the approved values (or, while a newer version waits to be written, those of the yes before it), whose script and `hook.json`, read through held handles without following links, still give the approved digest, in a file Codex loads, not switched off, with **Trust hooks** on. [B4-S6, with residuals, R3 among them](#b4-s6-codex-grants-for-the-librarys-hooks) |
| T, E | A Codex trust grant reaches another project or chat, or becomes account-wide | mitigated: the window saves the approved project key, resolved path and filesystem identity where available. [B4-S7, with a residual](#b4-s7-codex-folder-trust-for-one-chat) |
| I | `tonarius.log` keeps a hub secret: a helper turn's line gives its CLI's arguments, and a start that passed its chat's hook URL, secret and all, in a `-c` override would put it there | fixed: the line puts the chat's hook URL as `<hook-url>` (`background/run.rs` `args_for_log`, test `the_log_gets_no_hub_secret`; a Codex helper's role layers go in its `thread/start` request, not its arguments, and a Claude Code one's in a file, so neither reaches the line) |
| I | `tonarius.log`'s line for a helper's failed turn (`background/run.rs` `log_failed_end`) keeps what its CLI said, which can repeat the conversation or hold a secret | fixed: it has the kind of failure (a `result`'s subtype, the API's status, `codexErrorInfo`), the exit code, Tonarius's own words and the number of lines on stderr; the CLI's words stay in the helper's record in the core's memory, read by whoever may read the helper (test: `a_failed_turns_log_line_has_none_of_the_clis_words`). [B4-S8, with a residual](#b4-s8-the-log-line-of-a-failed-turn) |
| I | `tonarius.log` keeps what a person or a session wrote for a session: a helper's `constraints`, a spawn's prompt or a title made from one, what a lost subagent was for | mitigated: these lines say how many or where, not what. [B4-S9, with a residual](#b4-s9-constraints-and-prompts-in-the-log) |
| I | A session inherits Tonarius's or a parent session's identity variables | mitigated: inherited CLI session variables are removed (`pty/spawn.rs:206`, `pty/spawn.rs:506`) |
| T, E | A session's role layers (ADR-0026) — a role text the person overrides, a library entry, a calling agent's `constraints` — reach the CLI's argument parsing or config, or another session | mitigated: Claude Code gets them as a file, `hooks/<id>/CLAUDE.md`, written owner-only (`secret::write_private`) in the private `hooks/` at every start and turn (`pty/start.rs` `claude_instructions_dir`), a helper's or lead's turn refused where it will not write (`a_claude_turn_whose_role_layers_will_not_write_is_refused`), a chat started without them and saying so. [B4-S10, with a residual (an accepted risk)](#b4-s10-role-layers-on-their-way-to-a-cli) |
| D | The model ask's Claude Code (`claude/models.rs` `from_cli`, run by the window on an account) outlives Tonarius: it is let go behind its answer and given 10 s to exit by itself, since a kill could cut the save of a renewed token, so its Job Object is untied (`procs::KillJob::untied`, not ended by Tonarius's death) and on Unix it leads a process group of its own; a managed hook it starts (safe mode leaves those on) could run on, and the account's `.claude.json` lock and the CLI version's lock go with Tonarius | mitigated: created suspended and let run only once in its job, taken down and the ask refused if the job cannot be had or it will not resume (`Asked::spawn`, test `a_cli_not_held_in_its_job_never_runs`). [B4-S11, with a residual (an accepted risk)](#b4-s11-the-claude-code-of-the-model-ask) |
| E | Tonarius started as administrator (or root) hands its elevated token to the core and so to every CLI | fixed (F11): see [F11, with a residual](findings.md#f11-an-elevated-window-and-what-it-starts) |
| D | A chat's CLI exits while processes in its job run on, and cleanup could affect another launch | the Windows regression `a_chat_cli_exit_ends_the_child_it_left_in_its_job` checks that the live leftover is ended, another job survives, and the CLI's exit code is kept. The Unix PTY regression `a_pty_exit_is_swept_before_the_first_waiter_reaps_it` checks that the group child is ended before reap, a detached process and its unmarked descendant are ended, and the new launch's marked process and a detached display process survive. `an_account_sign_in_pty_leaves_its_child_on_both_providers` exercises both provider entry points and their sign-in exemption. See R15 for the limits of Unix membership and signaling |

**Residual risk.** A hook an agent writes in a trusted folder can run
outside Codex's sandbox in the next session without a question. Even the
next turn of the same helper or a resumed chat can run it. The default-on
switch in Settings → Trusted folders (`trustCodexHooks`) controls this. With it
off, Tonarius grants only under Settings roots and limits each chat or helper
to its original eligible hashes across resumes and restarts. A new session
under such a root can still trust a changed declaration.

## Windows helper job handoff

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, T | A stale receipt names a reused pid or a file planted outside Tonarius's data | Mitigated. The successor reads a bounded, owner-only receipt from the private `kept-jobs/` folder, refuses a linked receipt folder and reads the file without following a reparse point. It checks the Windows boot and logon-session identifiers and the exact creation time on the pinned process. It verifies the duplicated job before signaling the anonymous event. The core needs no process termination access. Tests cover a boot change, a logon change with the same boot, a reused pid, a missing receipt, and installed-folder classification. |
| I, E | A keeper receives unrelated core configuration, credentials, or a launch path supplied by a helper | Mitigated. The keeper runs the core's executable with its normal Windows token, a cleared environment except for `SystemRoot`, and that directory as its working directory. Its input is two unnamed handle values on stdin and a release event. Its only output is the inherited receipt file. It opens no listener. |
| D | Overlapping exits start multiple keepers, a crash leaves a stale tie claim, or a slow keeper delays startup | Mitigated. A single shutdown claim covers the idle exit and requests. The core saves an untied record before it clears the kernel tie. The successor can list a reopened job immediately and retains every outstanding keeper receipt across successive handoffs. It records the tie only once all known keepers have exited. A new turn attempts to arm the tie before it starts, including while keepers are still releasing. Windows ends a tied job on the last handle close, which can be later than the core's death if another handle remains. |
| T, D | A process running as the same Windows user, including the helper's own CLI, interferes with a keeper | Residual (R3). With `PROCESS_DUP_HANDLE` it can take or close the keeper's handles or signal the release event. A handoff that loses the job handle without a verified empty receipt or a boot or logon change falls back to unknown activity. The core can retry while the recorded keeper process is still alive. A same-user copy can delay kill-on-close, and the successor cannot prove it is the only remaining handle owner. |

## Evidence

Each text goes on where its table row stops.

### B4-S1. Sign-in panes and their target

Cleanup keys include the target and session ID. Switching or losing the target
closes the login view. The guest core tags login PTYs with the admitting UI
socket. Disconnect stops its logins, including starts racing registration. A
stale connection cannot kill a login on a replacement reader.

Tested by `guest_ui_disconnect_ends_only_its_logins_and_refuses_a_late_start`,
`guest_ui_disconnect_stops_a_device_login_pty` and
`switching_or_losing_accounts_cancels_the_login_on_its_own_link`. Guest Codex
uses `login --device-auth` and guest Claude Code keeps code paste. Native
login stays local. Neither requires relaying credentials between cores.

### B4-S2. The record of what a start applied

Config paths, inline overrides, prompts and other argument values default to
redacted. Raw environments do not enter the record. The applied ledger names
secrets by purpose, and its export also removes known secret environment
values and the hook secret. Free-form constraints and helper prompts are
omitted from the launch ledger. Every launch golden checks that the ledger
carries neither a token nor a hub URL. Negative tests exercise argv, marked
env values and hook secrets. No launch record is written to disk

### B4-S3. Codex trust for project hooks

A helper's per-run folder trust alone cannot qualify it. A linked worktree
uses the registered main checkout's declarations (B5). A relative command can
select a different script there. A grant pins the Codex key and the hash of
the normalized declaration in one argv table alongside any Tonarius status hooks.
Codex reads trust state from the user and session-flags layers. Tonarius issues no
global bypass and persists no grant in the account. An edit that changes the
normalized declaration cannot match the earlier hash. Codex leaves a field it
does not know out of that hash and runs the hook, so Tonarius grants no hook with
a field it does not know, on the handler or its group, and names the field.
Codex owns configuration reload and execution. It can keep a previously loaded
handler and the declaration hash covers its command string, so referenced
scripts and other runtime inputs can change independently.

Tests: `a_field_tonarius_does_not_know_is_never_granted_and_is_named`,
`the_fields_that_change_what_a_hook_does_are_in_its_hash`,
`a_hook_edit_needs_a_new_hash_and_keeps_the_account_file_untouched`,
`only_a_saved_isolated_worktree_can_reuse_the_trusted_main_checkout_pin_outside_the_roots`,
`golden_codex_worktree_starts_with_the_main_checkouts_hook_hash`,
`a_new_worktree_needs_a_main_checkout_and_a_resume_needs_the_same_folder`,
`the_linked_checkout_uses_the_main_checkout_hook_key`,
`every_hook_is_given_and_trusted_by_one_table`.

### B4-S4. Settings written into an account's files

The writes there are, are Claude Code's trust mark for a folder the person ticked, the
library's copies (its own ledger), the settings sync the person asked for, and
Claude Code's `copyOnSelect`, which no start can reach (ADR-0030's note of
2026-11-23): as the person set it in Settings (`copyOnSelect`, off unless
changed, `account` writing nothing), before each chat's start, that key alone
and only where it differs, under the same locks as the trust mark, Claude
Code's own `.claude.json.lock` among them, never into a missing file, never
over one that is not a plain JSON object within 32 MiB, not through a link or
junction found at `.claude.json` when it looks, just before the read (one
swapped in after that look is not caught: a same-user race, which the account
folders' precondition in B5 already leaves to their writer), through a temp
file of a new name made with `create_new` (no link followed) and given the old
file's mode on Unix (`claude/config.rs` `edit`, `read_for_write`, `replace`;
tests `copy_on_select_*` there, among them
`copy_on_select_does_not_write_through_a_link` and
`copy_on_select_stands_aside_for_the_clis_own_lock`, and `account_settings`
`no_shared_lock_means_nothing_is_written`); a settings.json that does not read
writes nothing, and a failed write starts the chat all the same.

On Windows one file more, Tonarius's own: `themes/tonarius.json` ([B4-S5](#b4-s5-tonariuss-theme-file-for-claude-code))

### B4-S5. Tonarius's theme file for Claude Code

The name is fixed and the content one of two constants; the window's
`follow_theme` carries one Boolean and names no account, so another admitted
peer can at most turn the running chats' colors. The account folder, `themes`
and the file are opened as themselves and held (`held.rs`), a link, junction
or anything not plain refused, and the write is a new temp file renamed inside
the held folder, so a link swapped in meanwhile is not followed. A file that
is not one of the two contents, or over 4 KiB, is left alone and the theme not
named. An account folder that is gone is not made again. A failure is logged
and the chat starts without the theme, as it does where the folder has not
answered within 2 s or its settings do not read; a refused change is tried
again for about 15 s, on a thread of its own. A temp file Tonarius left there is
removed once 5 minutes old, by its exact form of name, as a plain file with
one link.

Tests in `claude/theme.rs`: `a_linked_themes_folder_is_not_written_through`,
`a_link_or_a_folder_at_the_files_name_is_refused`,
`a_file_that_is_not_tonarius_is_left_alone_and_not_named`,
`a_failed_write_leaves_everything_as_it_was`,
`only_an_account_at_auto_or_tonarius_theme_gets_the_file`,
`an_old_temp_file_goes_with_the_next_write`,
`a_start_does_not_wait_for_a_folder_that_does_not_answer`; for a sign-in and a
helper `a_login_start_writes_no_file_of_its_own` (`pty/start.rs`) and
`a_claude_turn_gets_no_theme_of_tonarius` (`background/command.rs`).

Residual: the file outlives the account's choice and Tonarius itself, inert unless
a session or the account names it

### B4-S6. Codex grants for the Library's hooks

It is the entry's key and the hash of its declaration, so a neighbor or an
entry changed later is not covered. Nothing is written into the account, and
nothing is pinned: each start grants what holds then. The Library's grants
come first in the 8192 bytes; the project's pin and `tui.resume_cwd` are
worked out without them. What does not run is named in the session's settings
(`skippedLibraryHooks`).

Residual: a script or an interpreter changed between the check and the run
(R3), and an interpreter that a confined session can write, which the view
shows by its path.

Tests: `codex_is_told_to_run_just_what_was_approved_and_is_there`,
`the_librarys_hooks_go_first_and_a_pin_does_not_know_of_them`,
`a_version_is_only_the_files_that_were_approved`

### B4-S7. Codex folder trust for one chat

The existing window-to-core start accepts that record as `trustFolder` and
resolves its own key from the checked launch folder. It compares the resolved
path and available identity without opening paths from the grant. A mismatch
drops the grant and records it in What Tonarius applied. Null starts carry no chat
grant; the core only uses its copy in `SavedChat` for the chat's own launch
snapshot, and chat deletion clears both records. A boolean in the key's place confers no
grant. Tonarius sends the resolved key as a TOML table in a separate argv element,
with no Codex account write. Linked worktrees inherit the main repository's
key only after bounded reads and checked paths verify the Git registration
(`checkout.rs` `registered_repo_of_linked`). Registration requires Git's
literal admin directory layout, checks each path from the root down for links
and reparse points, and opens the marker files without following links or
waiting on pipes. Tonarius's chat config readers use the launch key.

The helper's app-server reads config with its run-scoped trust override.

Tests: `an_approved_project_cannot_widen_or_be_replaced`,
`linked_registration_refuses_unrelated_markers_and_a_linked_gitdir`,
`projects_toml_round_trips_punctuation_and_separators_in_the_key`,
`trust_in_tonarius_survives_a_core_restart_for_that_chat_only`,
`golden_codex_trust_in_tonarius_goes_to_start_and_resume_without_writing_the_account`.
With no stable filesystem identity the grant uses the resolved path. On Unix
the identity is the directory's device and inode, which a filesystem may give
to a new directory made at the same path after the old one is deleted: such a
replacement keeps the grant, which matters little, as whoever can replace the
folder can write into it. Codex's per-hook approval and the precedence of its
account and managed trust decisions are its own

### B4-S8. The log line of a failed turn

The end of its stderr that the canary reads, and what a Codex server says
before its thread is open, have what may be a secret taken out before anything
is cut (`redact_lines`; tests
`a_clis_words_are_kept_without_what_may_be_a_secret`,
`a_turns_stderr_is_redacted_before_it_is_cut`); no Tonarius secret is on a
helper's command line or in what Tonarius gives it to print (its MCP token by
environment, F3; a Claude Code helper has no hook URL).

Residual: a helper's later stderr is in its record as the CLI wrote it, for
its caller too

### B4-S9. Constraints and prompts in the log

A helper taken over is logged with the number of its constraints
(`agents/handover.rs` `taken_over_line`), a spawn that never completed with
its request's number and the path of the private file that holds its prompt
(`agents/spawn/settle.rs` `never_completed`), subagents lost with a turn by
their count (`background/mod.rs` `keep_unrecorded_ends`).

Tests: `a_codex_helper_taken_over_is_said_to_carry_what_it_was_started_with`,
`a_spawns_prompt_stays_out_of_the_log`. A session is named by its id, with its
name only where a person or a caller gave it, not one that Tonarius or a CLI made
of what was asked (`agents::label`, `Registry::given`; `agents::for_log` for a
text that has names in it; test
`a_name_made_of_a_prompt_stays_out_of_the_log`).

Residual: a caller can give a name that says as much

### B4-S10. Role layers on their way to a CLI

A Codex chat gets them as one argv element, `developer_instructions=` and the
value encoded as a TOML string (`toml_edit`, `library/role.rs`
`codex_developer_args`), the argument held to 24,576 characters of the command
line as Windows gets it, TOML escapes and quoting counted
(`command_line_units`): over that, the layers go whole into a file in the
private `<data>/role-layers/` (`write_spill`, owner-only, a link refused) and
the value names the file, with the constraints again where they fit; nothing
is cut, and only where the config's own value leaves no room even for that is
the chat started without them, saying so (`codex_developer_instructions`; test
`codex_gets_the_stack_s_value_first_and_a_file_for_what_a_command_line_cannot_hold`).
A Codex helper gets them whole as its thread's `developerInstructions`, a JSON
value on its own channel (`background/command.rs`; test
`a_codex_turns_role_layers_go_whole_however_long`).

Constraints are plain text, capped, and go only to the sessions under the
spawn that set them (`constraints_are_plain_text_within_their_caps`); the
person's chat carries none, and one taken over passes none on to the helpers
it starts
(`a_callers_constraints_reach_its_helper_and_the_person_taking_it_over_drops_them`).
A Claude Code one taken over is told a chat's layers from its next start; a
Codex one is not: `codex resume` keeps the developer message its thread
started with, so its role and constraints as a helper stay in that
conversation until a compaction. Tonarius does not claim otherwise: the pane
resuming that thread says so (`role.layers-kept`, `agents/handover.rs`
`carried_into`; test
`a_codex_helper_taken_over_is_said_to_carry_what_it_was_started_with`), and a
new chat drops them.

Residual, accepted: until then the person's chat keeps its former callers'
constraints and the helper role's text (that its task comes from an agent);
the person is told, and a new chat is the way out. Rebuilding take-over on a
fresh thread is not done. The note after a task is one line without brackets
(`check_override`), so it cannot close its own and fake what follows; the
readers take off only a note Tonarius served (`without_note`,
`<data>/notes-served.json` written owner-only)

### B4-S11. The Claude Code of the model ask

The core prefetches on signed-in accounts. It uses the managed version current
there, never one below the floor or one not agreed to, and existing argv; it
downloads nothing ([B7-S3](b7-cli-downloads.md#b7-s3-the-permit)). Both providers share a probe slot, held for
Claude Code through its exit and account-config lock. Both recheck sign-in
at the background prefetch entry. Codex's process tree and output read
have a shared deadline, including where a descendant inherits stdout.

Stdin closed at the answer or after 20 s, its tree swept 10 s after that
(`let_go`: the job ended; on Unix `kill_tree` from the CLI and `killpg`);
every way out of the window (the event loop's end, an update's install,
Restart Manager) starts no more asks, has one waiting for its answer take its
grace at once, and waits up to 12 s for every sweep (`wait_for_asks`; test
`tonarius_exit_has_an_unanswered_ask_take_its_grace_now_and_waits_for_its_sweep`),
the install's wait refusing asks only while it lasts, so one that the install
never follows leaves none refused (`wait_for_asks_before_install`; tests
`the_wait_before_an_install_lets_asks_start_again_once_it_returns`,
`an_exit_during_the_wait_before_an_install_stays`).

Residuals, accepted: an ask started between that wait's end and the install's
end of the process is not waited for; a Tonarius killed outright (a crash, Task
Manager) leaves the CLI and its job's members running, the CLI itself leaving
once it reads the end of its stdin; on Unix a descendant that made a session
of its own and was orphaned before the sweep escapes it, as from any session's
cleanup; a shutdown or sign-out does not wait and the OS ends the CLI, which
may cut a save
