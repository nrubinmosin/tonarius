# B2. Window to core: the endpoint

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. Who may connect to
the core's endpoint and which commands it takes. The other parts of B2:
[environment links](b2-environment-links.md), [the window's own
commands](b2-window-commands.md).

Incident timing uses the admitted `write_session` send and its session's
output stream. Matching builds can correlate the numeric send ID with
optional, bounded timing metadata. A malformed timing value is discarded
while valid output bytes still reach the pane. The existing guest event
allowlist and frame bounds apply. New `DIAG` lines use fixed activity and
error kinds, counters and durations. Key text, output, error text,
attachment paths and names, and settings keys stay outside the new
incident records.

Account, Library and CLI management, including settings reads and writes, are
available to admitted same-user peers. They use the Call lane only. Requests
are bounded by the endpoint frame limit and deserialized in `corecmd.rs`.
The endpoint has no unbound `library_write` or `delete_account` command.
Settings editor text has a separate decoded 4 MiB limit. Account arguments
are checked against the receiving core's listed accounts or bound to the
named account and its held identity by the operation. Desktop launchers and
the private window drafts are not endpoint commands. MCP reaches none of
these commands. A person's chat on This PC reads Tonarius's own settings through
`tonarius_settings_get` (B3, section 5), never an account's settings file, a hook
or a sign-in, and changes a few of them through `tonarius_setting_set`, never so
that a session gains by it without the person's click. The lane, malformed argument and path refusal
tests cover both the old and new names.

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, E | Any local process opens the core's endpoint and drives it | mitigated ([ADR-0021](../../adr/0021-core-endpoint-by-os-identity.md)): no secret; the endpoint lets in only this user's unconfined processes. [B2-S1](#b2-s1-who-the-endpoint-lets-in) |
| S | A process takes the endpoint's name first, or serves it as well, and a window talks to it | mitigated: a fresh random name per core; on Windows the first instance is made with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so a name already held is refused, and every later instance must read back the first one's DACL and label, so the core never joins a pipe of someone else's (`endpoint/win.rs` `Listener`); on Unix `bind` refuses a name with anything at it. [B2-S2](#b2-s2-the-endpoints-name-and-its-server) |
| E, T | The window passes on a command the core does not take from it (the protocol's `shutdown`, a keystroke command as an answered call), or a path of a caller's making reaches a command | mitigated: the window's commands are calls inside the window process, made by its own code alone (`native.rs` `dispatch`): there is no page, IPC or script to make one. [B2-S3, with a residual (R3)](#b2-s3-commands-and-their-lanes) |
| T | A peer has the core lift the freeze an update's stop of every session put on the chats' ties (`update_called_off`), so a save writes down what the stopping did: the turns it interrupted recorded as ended, which the next core then does not take up | mitigated: never takes effect while the sessions are still being stopped for the update: said then, it is kept and lifts the freeze only as `stop_all_sessions` returns (`agents/persist.rs` `call_off_update`, `UpdateStopping`). [B2-S4, with a residual (R3)](#b2-s4-calling-off-an-updates-stop) |
| I | `core.json` readable by another OS user | fixed (F4); it holds no credential anyway (pid, creation time, protocol, endpoint name; `ipc.rs` `Discovery`, test `discovery_carries_no_credential`) |
| S, E | A CLI session confined by its sandbox opens the core's endpoint and drives it | fixed (F3, ADR-0021). Windows: Codex's unelevated sandbox (0.167.0, `read-only` and `workspace-write`) is refused the pipe's open by its DACL, measured live. [B2-S5, with a residual](#b2-s5-confined-processes-at-the-endpoint) |
| S, E | A deputy: a plain process connects for a confined one | mitigated in part: the endpoint is no TCP port, so a loopback proxy or forwarder that happens to run reaches nothing. Residual: a relay written to open the pipe or the socket for someone else, run unconfined; COM, WMI and the task scheduler as brokers are untried |
| D | Connection floods, slow-loris hello, large first frame | fixed (H2): 32 connections at once before their hello, hello within 5 s and 4 KiB against one deadline, on the endpoint's own overlapped deadlines on Windows (`coreproc.rs` `STRANGERS`, `HELLO_DEADLINE`, `HELLO_MAX`; `admit.rs` `Deadline`); the rest are closed unread. macOS refuses to set the deadline on a socket closed both ways: such a peer is read without one, only once the socket itself says it has hung up, when no read or write can wait (`endpoint/unix.rs` `limited`); any other refusal ends the connection. Tests: `endpoint/unix.rs` `a_limit_refused_while_the_peer_is_there_stands`, `macos_refuses_a_limit_once_both_ways_are_closed` (the kernel's own behavior; it runs only in the macOS workflow, which is started by hand), `coreproc.rs` `a_silent_or_trickling_stranger_is_let_go_at_the_deadline`, `an_oversized_or_truncated_hello_is_refused`, `admit.rs` `a_trickling_peer_on_the_endpoint_is_cut_off_at_the_deadline` |

## Evidence

Each text goes on where its table row stops.

### B2-S1. Who the endpoint lets in

Windows: a named pipe whose protected DACL names the user and SYSTEM (and
Administrators, below), with a medium no-read-up, no-write-up label, remote
clients rejected (`endpoint/win.rs` `pipe_sddl`, `Listener::instance`). Unix:
a socket in `core/` (`0700`), itself `0600` (`endpoint/unix.rs`). Before
anything is read the core reads who connected (`peer/`, `coreproc.rs` `serve`)
and refuses, fail closed, another user, and on Windows a token below the
core's integrity; the refusal says nothing back and is logged with the pid,
image and reason. Dispatch is an explicit allowlist (`corecmd::COMMANDS`).

Tests: `peer/mod.rs`
`another_user_is_refused_and_an_administrator_may_only_stop_it`, `peer/win.rs`
`a_low_integrity_client_cannot_open_the_pipe`,
`an_anonymous_client_is_refused`

### B2-S2. The endpoint's name and its server

The window checks that the endpoint's server is the pid `core.json` names
before it sends a byte (`corelink.rs` `hello`), and opens the pipe at
identification level, so a server that is not the core can act as nobody.
Codex's Windows sandbox could not make an instance of the name (0.167.0,
measured).

Tests: `a_squatted_name_is_refused` (both),
`an_endpoint_served_by_another_process_hears_nothing`,
`names_are_fresh_and_nothing_else_is_opened` (a remote pipe or a path out of
`core/` is never opened)

### B2-S3. Commands and their lanes

Of them, only the commands of `corecmd::COMMANDS` go to the core, each on its
lane (`corelink.rs` `passes`); the core holds each frame to the same table:
its endpoint takes a command only on its lane of `COMMANDS` (the protocol's
`info` and `shutdown` as calls), so a call sent as a SEND frame is dropped
with a log line, never run on the connection's reader thread, and a send-lane
command or a name `COMMANDS` does not list sent as a request is answered with
an error (`coreproc.rs` `off_lane`, in `requests` before anything but a
stop-only peer's refusal, which comes first so such a peer learns nothing of
the commands); a frame of a kind no client sends (`RES`, `EVENT`, any other)
ends the connection unanswered (`frame_lane`); the log line names a command
the core has, never a peer's other text; and `dispatch` refuses a name
`COMMANDS` does not list.

A peer gains no command by the lanes; the window's own run by name from `OWN`
and `OWN_SENT` (`native.rs`, `native/panels.rs`, `native/dialogs.rs`), none of
them a name of the core's. Every account path argument is an `AccountPath` and
every folder path an `AbsPath` (`boundary.rs`: absolute, no `.` or `..` part,
no device or verbatim prefix, no stream suffix), checked as the arguments are
read, in the window's own commands as in the core's.

`report_questions` requires the window role and uses the Call lane. It has
no MCP entry. Its arguments identify a chat, a displayed badge and a heading.
The core gets the location only from that chat's badge record, checks the
exact key before and after the read, and rejects helpers and deleted chats.
It resolves each core-recorded path so a linked account or projects folder
can reach its transcript. It opens the resolved regular local file through
held directories and checks the selected record's text against its saved
digest. It reads up to two recorded spans of at most 4 MiB each, with one
disk worker per core and a two-second read deadline for callers.
Each badge snapshot allows a
30-millisecond wait for its locks, with both released between attempts.
Contention, an occupied worker slot and a read timeout return `busy`.
A stalled read holds that one slot until the filesystem returns. A stale
badge key or an unreadable report returns `unavailable`. The reply carries
bounded text and an opaque conversation identity. The call adds no report
content or transcript path to the logs. The admitted same-user peer residual
(R3) applies to the window role.

`report_questions` on an environment requires its admitted guest UI
connection. The window sends the chat and badge key on their selected
attachment, with the window's heading preference. The guest reads its own
transcript and returns typed text with bounded sizes, opaque identity and a
byte cursor. The host checks the reply shape and the original attachment.
The guest's report text and identity remain claims of that environment.
The call carries no transcript path and can grant no desktop action.

`submission` puts a text into a chat of the person's as their own message, which
none of an agent's tools can (`agents/submit.rs`). It requires the window role, uses the Call
lane and has no MCP entry. An admitted same-user peer can say it is a window, and can type into a
chat with `write_session` already (R3). The text is held to what can
only be read as a message (`submission.rs` `inert`: no control character but a
line feed, no command's first character, nothing a composer completes, at most
128 KiB), whatever the window made. The ids are 32 and 64 hex digits, a chat waits for
at most four, and the log has the chat and the outcome, never a word of it. It goes only to a
person's chat, and only to the conversation whose opaque identity the window had
from `report_questions`, checked again once the record of the try is on disk, before
the typing begins. Nothing is said to be taken back or refused before the disk has it so,
and an id taken back before the core had it never goes in: what the window was told
does not go, no later core types. The text is in
the private `chat-ties.json` only until it is typed, refused or taken back; what stays
is its digest and, of one that could not be told, its first words. A send for an
environment's chat goes over that environment's admitted link and stays in its core,
whose word on what became of it is that environment's claim.

Tests: `an_answer_goes_in_once_as_the_persons_own_message`,
`no_dialog_is_answered_by_it`, `a_draft_is_not_sent_along_with_it`,
`it_goes_to_the_conversation_the_report_is_from_or_nowhere`,
`a_deleted_chat_gets_nothing_and_leaves_nothing`,
`nothing_is_typed_before_the_record_of_it_is_written`,
`the_next_core_goes_on_from_each_step`,
`it_looks_again_once_the_record_is_written`,
`it_is_over_only_once_the_disk_has_it`,
`one_taken_back_before_it_came_never_goes_in`,
`what_is_over_holds_whichever_file_says_it`,
`an_empty_prompt_alone_is_no_proof`,
`only_a_message_is_taken_and_only_so_many`,
`whatever_is_written_goes_in_as_a_message_alone`

`question_page_kept` tells the core what became of a question page it gave a window
(`questions/handover.rs`). It requires the window role, uses the Call lane and is taken only
for a hand-over that waits, by the id the core made for it and once. Its words go to the chat whose page it is and nowhere else. An admitted same-user peer that says it is a window can
claim a page was kept that was not (R3). Test `word_of_a_question_page_requires_a_window`.

`guest_question_page` uses the Call lane and requires the admitted guest UI
socket the offer was sent to. The native core refuses it. Its three operations
take a piece, check that the call still stands, and return the host's outcome.
See [B2-S21](b2-question-page-offers.md).

An `AccountPath` (the commands that write account config, use credentials, set
trust or may run a CLI on the account, such as `codex_models`,
`codex_defaults`, `claude_models`, `claude_defaults`; and `saved_title`,
read-only but read under the folder named, as `OrEmpty<AccountPath>`: an empty
path answers no title, reading nothing) is a folder directly in a provider's
folder under the accounts root, a valid account name, no trailing separator,
neither it nor the provider's folder a link, junction or mount point, and
resolving (`canonicalize`, handle-based on Windows) to that folder under the
resolved root by the very name given, so `name.`, `name `, 8.3 and case
spellings are refused. `sessions_meta` takes a list of chats and holds each
entry's account path to the same check inside the function (`pty/probe.rs`,
`AccountPath::try_from`, once a path a call), before anything under it is
read: an entry refused answers no meta, nothing under its path read, and does
not fail the others.

Model discovery also runs in the core at startup, after CLI installation and
after a sign-in. It checks paths from the account list against the same
boundary. Sign-in completion checks the folder identity held by the login
session and the sign-in file's metadata. An explicit dialog read can query
the CLI without proof of a subscription. The `models://refresh` event asks
the window to repeat its existing read. It carries a provider, an optional
bounded account path and whether a list is there, also from an environment's
core: only a dialog on the sending attachment heeds it, and asks again for
its own account, so the event picks no path to probe.

**Residual**, what any same-user process the endpoint admits can do (section
6, R3): every command of `COMMANDS`, each on its lane, among them start a chat
in any folder in any mode (`ensure_claude_session`, `ensure_codex_session`),
type into any running session (`write_session`), stop, kill (`kill_session`;
`kill_orphan`, held to the session's start: its generation and the core's
random mark) or delete sessions and helpers, arm or disarm the PC's power-off
(`arm_power_off`) and keep it awake, mark a folder trusted for a Claude Code
account, or start a Codex chat with a `trustFolder`; say `role: "ui"` in its
hello and be sent every event the core sends a window, every session's
terminal output (`pty://output`) among them (`coreproc.rs` `serve`,
`broadcast`); and ask the protocol's `shutdown`, refused only while an
update's stop holds the core for another window (`agents::admit_shutdown`),
which stops every session the core runs (`leave`, `wind_down`).

The window's own commands (`OWN`, `OWN_SENT`) run in the window process and
are not reachable through the endpoint.

Tests: `corelink.rs` `the_window_passes_on_nothing_the_core_does_not_list`,
`coreproc.rs` `each_command_is_taken_on_its_own_lane_alone`,
`a_frame_on_the_wrong_lane_is_dropped_or_answered_with_why`,
`a_frame_of_a_kind_no_client_sends_ends_the_connection`, `native.rs`
`every_command_the_window_names_is_dispatched`, `corecmd.rs`
`bad_paths_are_refused_before_anything_runs`,
`every_listed_command_is_answered_and_nothing_else_is`, `boundary.rs`,
`pty/probe.rs` `a_saved_title_is_not_looked_for_outside_tonarius_accounts`,
`a_chat_on_a_refused_account_is_not_looked_at_and_each_account_is_checked_once`.

### B2-S4. Calling off an update's stop

The window's own call comes only after that, as its install fails, or as it
lets go of a stop it waited on (Call off, `STOP_LIMIT`): a call off read after
a stop's request but run before that stop freezes (each request runs on a
thread of its own) is counted, and the stop, stamped with the count as its
request was read (coreproc.rs `requests`), is refused as it would freeze, so
no freeze is left over an update the window let go (`freeze_for_update`).
Nothing lifts it by the clock; besides the call-off, only a panic in the stop
and a `ui` hello naming the core's own build (`Hello.fingerprint`) once the
window process that asked for the stop is gone (`window_came`) lift it, never
the freeze of the core's leaving or of a PC shutdown. Lifting it opens the
start gate too (`starts.rs`), so helper turns and panes may start again.

Residual: whoever calls it, or says such a hello (the window, or any same-user
peer the endpoint admits), has the first save after the stop returns record
the interrupted turns as ended, so a core the install starts does not resume
them, and may have work start again while the install runs; that gives it
nothing beyond what an admitted peer can do already (R3): every command of
`corecmd::COMMANDS`, `kill_session`, `stop_all_sessions` and starting chats
among them.

Tests: `pty/control.rs`
`an_update_called_off_while_its_sessions_are_stopped_waits_for_the_stop`,
`agents/persist.rs`
`an_update_called_off_during_its_stop_is_called_off_as_it_returns`,
`a_call_off_that_beats_its_stop_to_the_freeze_refuses_that_stop`,
`an_updates_stop_stands_until_a_window_of_this_build_comes_with_the_asker_gone`

### B2-S5. Confined processes at the endpoint

Were a sandbox's token let through, the core reads the token the pipe was
opened with (`ImpersonateNamedPipeClient`, identification level, reverted at
once) and refuses it when it is restricted or an AppContainer (`peer/win.rs`;
test `a_restricted_client_that_passes_the_dacl_is_refused_by_its_token`).
Linux: the core refuses a peer in another user namespace than its own
(bubblewrap, Codex's sandbox), with `no_new_privs` set where the core's is not
(its seccomp filter, Landlock), or under a stricter seccomp state than the
core's (a higher mode, or more filters: a lineage heuristic that catches
filters added on top of the core's own chain, as a sandbox Tonarius launches has,
and proves nothing between launch contexts), read from `SO_PEERCRED` and
`/proc/<pid>`, with a pidfd (`SO_PEERPIDFD`) holding the pid, any failure to
get one refusing but `ENOPROTOOPT` from a kernel before 6.5, where the pid
alone is checked and a recycled pid is a residual (`peer/unix.rs`; tests
`only_a_kernel_without_the_option_goes_on_without_a_pidfd`,
`a_peer_reaped_before_it_is_read_is_refused`,
`a_client_with_no_new_privs_is_refused`,
`a_client_under_a_stricter_seccomp_than_the_cores_is_refused`,
`a_client_in_another_user_namespace_is_refused`).

A core started with `no_new_privs` (Flatpak, systemd's NoNewPrivileges, a
container) cannot refuse for the bit, which a window started in the same
context carries too: it still refuses another namespace or an added seccomp
filter, but a client confined by Landlock alone in its own namespace under its
seccomp state is let in, since the kernel shows no Landlock domain to procfs
or any other process; the core says so once at its start (`peer::note_launch`;
test
`under_a_core_with_no_new_privs_a_namespace_or_seccomp_still_refuses_and_landlock_alone_does_not`).

Live: `live.rs`
`the_core_endpoint_refuses_a_sandboxed_codex_and_welcomes_a_plain_process`,
`the_core_socket_refuses_a_sandboxed_codex_and_lets_a_plain_process_in`. One
exception, for F11: a core run as administrator, which does no work, lets a
plain lower-integrity client (not restricted, not an AppContainer) in to send
`shutdown` and nothing else, so an ordinary window can stop it; an elevated
administrator of another account may do the same; a sandboxed client is refused there too
(`peer/mod.rs` `verdict`, `coreproc.rs` `turned_away`).

Residuals: a deputy (the row "A deputy: a plain process connects for a
confined one"); macOS Seatbelt is not seen at the socket (macOS not tried); on
Linux, a client from another launch context with as many seccomp filters as
the core or fewer is let in whatever its policy, if its user, user namespace
and `no_new_privs` match the core's, and a window from a context with more
filters than the core's (an allow-all filter included) is refused (ADR-0021;
accepted while Linux is not a released platform)
