# B4. Core to CLI child processes: helpers and approvals

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. What a helper may
be started to do, who answers its requests, and the channels they come on. The
other part of B4: [how CLI processes start](b4-launch.md).

| STRIDE | Threat | Status |
| --- | --- | --- |
| E | Tonarius pre-approves a tooled session's spawn of a helper in a wider mode | mitigated: Claude Code omits spawn from the allow list and follows permission mode changes live. Codex requests spawn approval unless Tonarius passes `never` and can rule out managed policy changes (`codex/config.rs`). [B4-S12, with a residual](#b4-s12-spawn-approval-and-permission-modes) |
| E | A held session gets unrestricted work done by a helper: it names `bypassPermissions` or the sandbox `danger-full-access`, or leaves the mode to a config that says so | mitigated ([ADR-0046](../../adr/0046-authority-is-one-bit.md)): a mode left out is refused, one left to the config is asked for by `"account"`, and either way the spawn needs a caller that runs unrestricted now (`agents/authority.rs` `of_spawn`, `lets_itself`), an unreadable or unknown setting counting against the spawn, and otherwise goes to the operator. [B4-S13, with a residual (R18)](#b4-s13-unrestricted-work-through-a-helper) |
| E | A held session has a helper ask for what it could not do itself, and allows it | mitigated: an `allow` counts only from a caller that runs unrestricted, at any depth. [B4-S14](#b4-s14-an-allow-from-a-held-session) |
| S, T | The operator allows more than they saw: a request leaves out the directory, an argument or the patch, is cut, holds for longer than the dialog says, or its text or a name in it imitates the dialog's own lines | mitigated: the request carries every field of the CLI's own (`background/ask.rs` `covered`, `background/appserver.rs`), and one past 192 KB, or whose CLI did not say what it covers, is refused unseen (`agents/operator.rs` `too_long`, `Verdict::Unshown`), as is a Codex file change with a `grantRoot`, whose reach Codex leaves open. [B4-S15](#b4-s15-what-a-request-shows-the-operator) |
| S, T | An agent answers the operator's request itself, or its text passes for something else there | mitigated: the answer is a window command (`corecmd.rs` `helper_approval_answer`) no tool offers, by a random id that goes to windows only. [B4-S16, with residuals, R3 among them](#b4-s16-who-answers-the-operators-request) |
| S, E | A yes given after its call has returned is used by a session that no longer has the right, is used twice, or its thread passes as entitled | mitigated: the request stands on a record of the session and its hand-overs, asked under the registry's lock as the thing is done ([ADR-0053](../../adr/0053-a-request-outlives-its-call.md)). [B4-S21](#b4-s21-a-yes-that-comes-after-the-call) |
| D | Requests to the operator pile up, or one nobody answers holds a session | mitigated: 4 open a session and 16 a core, those without their call included (`late.rs` `full`), each Docker environment having a core and so limits of its own. Past them a spawn is refused unseen and a helper's ask waits for room for 120 s at most, then is denied, logged once each time. Each request ends in a no after `OPERATOR_WAIT` (120 s), which stands still only while the person is at its dialog and for 25 minutes in all ([B4-S22](#b4-s22-a-request-that-is-read)), or before the helper's CLI stops waiting for it (`escalate::ends`), waiting on a thread of its own with no lock held (`agents/operator.rs`, `agents/escalate.rs`; tests `one_session_cannot_flood_the_operator`, `an_ask_that_finds_no_room_is_denied_in_the_end`). None runs out unsaid: each waits on the card, in the status bar's list and in a line with its time over a dialog or a panel that is open (`dialogs/requests.rs`), and opens its dialog only at the person's word. One the person put aside is in the list alone. A session can ask again and again: each is in the log |
| E | A config's `auto_review` answers for a person | out of scope since the 2026-11-20 amendment of [ADR-0030](../../adr/0030-scope-of-the-native-window.md): who answers a Codex session's approvals is its CLI's settings. A helper asks by the approval its parent named, or by its config's (`agents/spawn/background.rs` `background_spec`), and its asks reach that parent (`background/appserver.rs`); with `approvalsReviewer: "auto_review"` in the spawn, or a model reviewer set in config, a reviewer model answers instead. Of an unrestricted one the operator's request says which (B4-S15). Tonarius's own default for a helper passes the reviewer `user` |
| S, T, E | A Codex helper's `codex app-server` channel (ADR-0032): something else speaks on it, or what the server sends makes Tonarius act beyond the turn | mitigated: the channel is the child's own stdio pipes, made by Tonarius at the spawn (`--listen stdio://` and Codex's per-process remote-control disable marker). [B4-S17, with residuals, R11 among them](#b4-s17-the-codex-app-server-channel) |
| E, I | A helper inherits its account's MCP servers and connectors (claude.ai's Gmail, Slack, CRM tools that send and write; Codex's apps), so a brief or an injected prompt acts in the person's name outside Tonarius; a helper writes the account's memory (Claude Code's auto-memory, Codex's memories), which every later session reads | fixed (F13) for Claude Code: `--strict-mcp-config`, `disableClaudeAiConnectors` and `autoMemoryEnabled: false` in its settings file, `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` in its environment and that file's `env` (`claude/launch.rs:119`, `background/command.rs:68`; every helper starts there). [B4-S18, with residuals, R11 among them](#b4-s18-connectors-and-memory-kept-from-helpers) |
| E | Tonarius widens a Codex chat or helper through what it reads of the account's and project's approval and sandbox: an approval it does not know (`untrusted`, a `granular` table, a typo) or a `config.toml` that will not read or parse taken as its stock, `never` with `danger-full-access`, so the start became `--dangerously-bypass-approvals-and-sandbox`; the window's own fallback (the core not answering) was the same bypass | **fixed** (F15): Tonarius no longer resolves Codex's approval and sandbox. [B4-S19, with a residual](#b4-s19-codex-approval-and-sandbox-as-configured) |
| S, T | A Claude Code helper's asks and Tonarius's interrupt travel on the turn's own stdout and stdin (`--permission-prompt-tool stdio`, the `interrupt` control request): a process the turn started that inherited its stdout writes a line Tonarius reads as the CLI's, a forged `can_use_tool` putting an ask before the parent that no tool call made | **residual**, bounded to that helper and to the same OS user: the pipes are anonymous and handed only to the turn's process, but any process of the person's account can reach them (`/proc/<pid>/fd` on Linux, `DuplicateHandle` on Windows), as it can every other process of that user (R3). [B4-S20](#b4-s20-forged-lines-on-a-helpers-pipes) |
| T | An answer's text, a parent's note or a question's own words, written into a helper's stdin, becomes a control line of its own (an interrupt, an answer to another ask) | mitigated: each line Tonarius writes there is one `serde_json` value, its strings escaped, ending in one newline (`background/ask.rs` `reply_on`, `control.rs` `ask_to_stop`); Tonarius's interrupt's id is its own (`tonarius-interrupt-<claim>`). Test: `ask.rs` `an_ask_on_its_stdout_is_answered_on_its_stdin` (a note holding a newline and a control line goes as one line) |

## Evidence

Each text goes on where its table row stops.

### B4-S12. Spawn approval and permission modes

Account config alone cannot qualify. Tonarius's default for a helper,
`on-request`, also keeps the prompt. Helpers replay the policy reported by
their thread once its first turn starts. A replacement thread drops the saved
policy and its spawn exception, then reports its own policy. An implicit or
managed `never` can reject a spawn requiring approval without full disk write.

**Residual:** Codex fixes its spawn exception at launch. A chat whose launch
pre-approved spawn keeps that approval after the person switches to Ask for
approval in `/permissions`. The person answers CLI prompts in the pane, and a
helper's ancestor answers using the current ask ID. A spawn its CLI let
through is still held to its caller's authority ([B4-S13](#b4-s13-unrestricted-work-through-a-helper))

### B4-S13. Unrestricted work through a helper

A project's own Claude Code settings cannot make a chat count as unrestricted,
or a helper: Claude Code ignores `bypassPermissions` and `auto` there, and
Tonarius reads them the same way (`claude/defaults.rs` `in_force`). Their yes is
to the spawn as shown, settled again afterwards (`agents/spawn/mod.rs`
`once_allowed`, `Asked`): its account by name and folder, where it runs, the model,
the effort and the mode, for Codex with who answers what it asks. The one account of
a list that was shown is taken, whatever the list would come to by then. A spawn that
is anything else by then is refused with what changed, one that needs no yes any more
too. The settings compared with the yes are the ones the helper is started with and
the answer has: one `Spec` is built and handed on (`spawn_through`,
`spawn_background`; test `the_spawn_result_echoes_the_mode_that_reaches_launch`).
What no flag goes for, the CLI reads itself at its start. Each turn asks again whether the parent the helper has
now still gives that leave, after a restart or a hand-over too, and starts
held where it does not or where Tonarius cannot tell yet (`hold_to_parent`): only
in the second case is its own mode kept, for the first turn that finds the
leave borne out. A config, agent definition or managed policy that says so at
a later turn is caught by what the CLI reports (`background/events.rs`
`runs_in`).

Tests:
`a_named_mode_is_unrestricted_or_held_and_only_an_unrestricted_parent_gives_the_first`,
`a_mode_left_out_counts_as_the_config_has_it`,
`a_projects_own_auto_or_bypass_is_not_in_force`,
`a_config_tonarius_cannot_read_counts_against_the_helper`,
`a_spawn_the_operator_must_let_goes_on_with_their_yes_alone`,
`a_yes_holds_for_what_it_was_shown_with_alone`,
`a_turn_starts_held_once_nothing_lets_it_run_unrestricted`,
`a_restart_holds_helpers_only_until_the_chat_has_said_its_mode`,
`a_restart_holds_helpers_for_good_once_the_chat_is_known_to_be_held`,
`a_resumed_chat_that_goes_by_its_settings_lets_its_helpers_on_without_a_hook`,
`a_resumed_chat_whose_settings_changed_meanwhile_holds_its_helpers_for_good`,
`a_chat_that_was_moved_and_is_yet_to_start_holds_its_helpers_for_now`,
`an_automatic_resume_waits_for_the_parents_mode_but_not_for_long`,
`a_thread_that_opens_unrestricted_without_leave_is_ended_before_its_turn`.

**Residual:** R18

### B4-S14. An allow from a held session

A helper has that say only once its CLI has reported the mode in the turn
running now, never from a mode Tonarius could not read. The say and the token end
with the process, a new turn or a hand-over (`agents/registry.rs` `Standing`,
`revoke`), and the say is read again as the answer lands on the ask
(`agents/answer.rs` `may_allow`). Where no session above that may allow has
been told of the ask, it goes to the operator by itself; one that has been
told holds them off for 30 s while idle and 120 s at most, and one that a notice of
this very ask is going into, for the first 12 s of the ask alone
(`agents/escalate.rs`). It is told as the notice is taken for it, typed or queued,
not as it reads it, which nothing says for sure. So behind a long turn on something
else the operator is asked up to 120 s later; that gives no yes, and the operator
still has their whole time (`last_call`). A session that loses its bit takes the say of what
runs under it on its leave (`agents/authority.rs` `leave_lost`), and a chat
back after a core restart has none until it is started in a mode Tonarius passes,
or, for one left to Claude Code's settings, its transcript says that it comes
back in the mode they name now, or a hook reports it.

Tests: `a_background_answer_is_checked_against_the_ask_it_lands_on`,
`a_held_sessions_allow_is_the_operators_to_settle`,
`a_helpers_say_is_what_its_cli_reports_of_the_turn_running_now`,
`a_launch_that_is_over_or_replaced_allows_nothing`,
`a_held_helpers_permission_reaches_the_operator_by_itself`,
`one_that_was_never_told_does_not_hold_the_operator_off`,
`a_notice_on_its_way_holds_the_operator_off_as_its_turn_begins`,
`a_notice_that_waits_or_fails_does_not_hold_the_operator_off`,
`a_notice_that_goes_in_between_the_reads_of_a_look_is_not_missed`,
`a_notice_queued_behind_another_turn_holds_the_operator_off_for_the_working_time`,
`a_chat_that_is_held_from_now_on_silences_what_runs_under_it`,
`a_chat_back_from_another_core_gives_leave_by_its_launch_or_once_it_has_reported_its_mode`,
`a_resumed_chat_counts_by_its_settings_where_its_transcript_bears_them_out`,
`a_resumed_chat_that_may_be_in_another_mode_has_to_say_which`,
`a_chat_resumed_in_the_same_core_is_judged_the_same`,
`a_resumed_codex_chat_counts_by_the_sandbox_saved_with_its_thread`,
`a_read_that_does_not_end_is_not_waited_for`

### B4-S15. What a request shows the operator

Each says how far a yes goes, by the answer Tonarius gives its CLI
(`background/ask.rs` `reach`), and the button names it: once, for the turn,
leaving plan mode, or the helper. One without a reach the window knows is no
request to it. A helper to be started is shown with its account, folder, mode, model
and effort, what of Tonarius's tools and connectors it gets, an agent's name with that its
definition may set more, and its prompt (`covers`); what Tonarius cannot tell of them is
said to be unknown. The dialog spells out line breaks, control and hidden
characters (`kit::text::unsafe_text`, which Review goes by too), right-to-left
letters, whose drawn order is not always the text's, and long runs of spaces
(`kit::text::show`). Its labels have a column no text reaches; names of
sessions and helpers and the asker's lose their runs of blanks and stand cut
on one line on a ground of their own. Allow opens only after the end of the
request has been in view and 500 ms after the dialog came up, so a double
click does not carry over to the next (`dialogs/approval.rs`).

The chat and its board stand first. The board and the lookup are the window's own:
the chat is found by the session's id among the chats of the target the request came
from (`dialogs/whose.rs`), a name in the request is not taken for it, and an
environment's list and boards are kept on This PC. A session the window does not know
is not called a chat and has no board. Which of its chats asked, a guest can still
get wrong or lie about, within its own environment.

The chat's name can be words of that target. Unless the person named the chat in
Tonarius, it is what the target's core reports: the opening prompt, the title the CLI
made up, or a `/rename` in it (`SAVED_TITLE`, `title_renamed`). What bounds that: a
core names only chats of its own target; a name given in Tonarius is never replaced, a
made-up title is taken once, and past it only a rename counts (`state.rs`
`may_rename`); and the name is drawn as any from outside, spelled out and cut in a
box, beside the board, the environment and the chat's id, which no core sets. So a
guest's chat can bear the name of a chat of This PC, but not without its
environment beside it, whose whole name is in view on the dialog before Allow opens.

A chat's request for a file goes by the same rules of spelling out
(`dialogs/file.rs`). It says what the one yes covers, the name, the type, the size,
the folder and the name there, in the host's words, warns by what opening such a
type does (`warns`), and is refused unseen where it is not whole (`Request::valid`).

Tests: `a_request_is_shown_with_all_its_yes_covers`,
`a_request_of_unknown_reach_is_denied_unseen`,
`what_cannot_be_shown_whole_is_not_shown`, `allow_says_how_far_a_yes_reaches`,
`a_name_stays_on_its_line_and_is_cut`,
`a_requests_chat_and_board_are_the_windows_own`,
`a_helper_above_a_request_is_not_called_a_chat`,
`each_name_of_a_request_says_whose_it_is`,
`a_long_environments_name_is_whole_on_the_dialog`,
`allow_opens_only_once_the_environments_whole_name_was_in_view`,
`a_long_request_is_allowed_only_once_read_to_its_end`

### B4-S16. Who answers the operator's request

No request opens its dialog by itself. A card in the window's corner, a line over
an open panel or dialog and a row of the status bar's list say that it waits, and
each only leads to the dialog: none has a yes or a no. The line is in Tonarius's words
alone, the row but for the name of who asks. The card shows untrusted text: an
agent's command or argument, the tool's name, the mode a spawn asks for, a Docker
request's fields with paths of the guest's, and the names of the chat, of who asks
and of the environment. All of that stands in boxes, on one line each, spelled out as on the
dialog and cut as it is read, and none of Tonarius's words do (`dialogs/card.rs` `cut`,
`dialogs/approval.rs` `chip`). What is cut there is whole on the dialog, where alone
a yes is given.

The card takes no focus. For 500 ms after it came, moved, was moved by the board's
edge or changed to another request it takes no click, nor does the line's **Show
it** after that came, was uncovered or names another request, so one meant for
something else opens nothing. A request put aside with **Later** is answered by
nobody and ends in a no with its time.

The dialog shows who asks by name and id and spells out characters that show
as nothing. The keyboard can allow as the mouse can, under the same half
second and end of the list, and what a person types for a chat as the dialog
opens allows nothing and reads no list (`dialogs/keys.rs`). This is the one
rule for each question whose yes gives something and that can be opened by a
person still typing or has to be read first: a held Docker request (B8), a file
between an environment and This PC ([B2-S8](b2-environment-links.md#b2-s8-what-waits-for-the-person))
and the approval of a shared hook (B5) go by it too. Of a file of This PC the dialog
says first that the copy can leave it, and has its real path whole: the path a chat
wrote can lead elsewhere. What is drawn behind a dialog
while it is up gets neither the focus nor a key (`dialogs/mod.rs`
`keep_keyboard`), so that the keys for one request never answer another under
it. The dialog's keyboard is asleep as each request comes up and wakes only
once no key has gone down for 500 ms; asleep, every key but Esc does nothing
and starts that time again.

Awake, it starts with no button in focus, Tab reaches Deny first and passes
Allow while that is closed, and Allow takes a press only when no key at all,
Tab and the scroll keys included, went down in the 500 ms before it. A press
is a key gone down afresh and let go of on the button in that dialog. A key
that is none of the dialog's, one of the window's own chords included, takes
the focus off the buttons and puts the keyboard to sleep, as do the repeat of
a key that did not go down while it was awake and a window that was left; only
the wheel, the scroll bar and keys pressed awake bring a list to its end. On
Windows the times are those of the presses, from the message in hand
(`diagnostics/keys.rs` `message_age`), so a window that hung is no pause.

Residual: someone who types for a chat without looking, and pauses for 500 ms
before the first and before the last of the very keys that allow (Tab, Tab,
Enter); on Linux and macOS, where GPUI tells no time of a key, a window that
hung for 500 ms counts as such a pause; on X11, which does not tell a repeat
from a press, a key held since before the request can count as pressed where
its first repeat comes 500 ms or more after the request. What a session writes
to its terminal reaches the pane, never the window's keys. The notification
carries no agent's text.

Tests: `an_operators_answer_and_their_reading_require_the_window_role`,
`a_card_that_comes_moves_and_goes_leaves_the_typing_alone`,
`a_click_meant_for_what_was_there_presses_nothing`,
`a_flood_is_one_card_that_holds_still_under_the_pointer`,
`one_put_aside_waits_in_the_list`,
`a_request_shows_what_hides_and_keeps_every_language`,
`a_helpers_request_is_allowed_by_an_explicit_click_alone`,
`a_request_is_answered_from_the_keyboard`,
`a_long_request_is_read_and_allowed_from_the_keyboard`,
`a_chats_mode_switched_and_its_draft_sent_allow_nothing`,
`keys_typed_for_a_chat_read_no_list`,
`a_key_meant_for_something_else_allows_nothing`,
`a_key_that_waited_for_a_hung_window_came_when_it_was_pressed`,
`a_request_drawn_late_sleeps_from_then`,
`a_messages_age_holds_across_the_clocks_wrap`,
`the_ring_goes_with_the_keyboard`,
`a_docker_request_goes_by_the_keys_of_every_request`,
`keys_typed_on_let_no_hook_run_and_read_no_script`,
`a_request_over_the_approval_has_the_keys_alone`,
`an_approval_drawn_under_a_request_takes_no_keys`,
`what_is_behind_a_dialog_takes_no_keyboard`. A same-user process admitted to
the core's endpoint could answer (R3)

### B4-S17. The Codex app-server channel

The 8 MiB frame cap and handshake deadline bound the config exchange. A
configuration exchange failure closes stdin before the thread opens. Both
replies must arrive in order before the deadline. The frame cap lifts after
Tonarius validates the configuration. Resumed thread history can exceed the config
limit.

Test: `the_helper_caps_config_frames_but_keeps_large_thread_replies`. Tonarius
reads only its own requests' answers and the server's notifications into that
helper's record, and of the server's requests holds only approvals and
questions, as that helper's asks, answerable by its parent and the sessions
above it as any helper's (`agents/answer.rs`); a helper whose current process
was launched with Tonarius's server can hold a form elicitation for a registered
Tonarius tool with Codex's `mcp_tool_call` marker as permission, bounded by the
existing detail, count and time limits. The fallback spawn question is matched
to its open MCP item and held as permission, with a one-shot Allow or Cancel
reply. The relay recognizes Codex's server and tool names. A managed layer can
change the endpoint named `tonarius` (R11). The URL and bearer-token variable in
Tonarius's request take precedence over ordinary account and project values. Other
keys can merge into the registration (F13).

Other elicitations are declined and any other request (a dynamic tool call, a
token refresh, an attestation) refused (`appserver.rs` `server_request`); an
answer is the reply to that request alone, built from the ask's own params,
never text the server sent run or written anywhere; a `serverRequest/resolved`
received before Tonarius sends a reply removes the pending request and discards
any answer still held for it. A reply already sent into the stdio channel can
cross a server resolution in transit. The approval and sandbox a helper's
parent named go typed in its thread's request, and a thread that answers with
others does not run its turn (`appserver.rs` `settings_differ`), so a thread's
saved settings cannot override them. Tonarius supplies its MCP server in the
thread request after the config read, with its token in `TONARIUS_MCP_TOKEN`
(`background/command.rs`; test
`golden_headless_codex_helper_with_tools_gets_tonarius_mcp`).

Residual: the protocol is experimental, so a changed shape breaks the turn
rather than widening anything (the live suite on each new Codex)

### B4-S18. Connectors and memory kept from helpers

A Codex helper reads the app-server's active layers before it opens a thread.
By default Tonarius sends `features.apps=false`, sets each loaded server off by
name, and disables non-library plugins with `plugins._default` off for
unlisted plugins. A legacy managed source above the thread overrides that sets
MCP, plugins or apps refuses the turn. Tonarius passes the three memory-disable
switches with either connector choice. Legacy managed config can override
those switches. `connectors: true` retains the account's connectors. Tonarius
starts the helper app-server with `features.plugins=false` to suppress startup
plugin maintenance, then restores the configured feature choice in the thread
request. Legacy managed settings can override the startup switch. Codex
applies feature requirements separately from the returned layers. A required
`plugins=true` can allow startup plugin maintenance and a required `apps=true`
can leave ChatGPT apps available in a connectors-off thread (R11).

Tests: `a_turn_waits_for_config_before_start_resume_or_replacement`,
`the_conflicting_trust_spellings_follow_the_layers_codex_actually_loaded`,
`suppression_uses_loaded_layers_and_policy_above_overrides_refuses_it`.

Residual: F13 and section 6

### B4-S19. Codex approval and sandbox as configured

**A chat** is passed only what the person picked for it
([ADR-0048](../../adr/0048-chats-run-on-the-clis-own-settings.md)): what Tonarius
reads is only shown, a file it cannot read is named, and no reading of Tonarius's
can widen the start. `pty/start.rs` takes what the window asks through
`chat_modes`: empty is none, and an approval that is no Codex setting closes
both, `on-request` and `read-only`. **A helper** whose spawn
leaves the mode to the account (`"account"`, in so many words: a mode left out is
refused, [M-S1](authorization.md#m-s1-what-a-spawn-may-name)) uses Codex's own if a config layer, including a managed layer or
a project layer Codex may distrust, selects one (`modeFrom: "cli"`), else
`on-request` in `workspace-write` (`modeFrom: "tonarius"`).

Where any layer Codex might read, trusted or not, will not read or parse or
names an approval, a sandbox or a permission profile Tonarius does not know
(`untrusted` among them), it gets `on-request` and `read-only` (`modeFrom:
"closed"`), passed explicitly, on Windows too. A spawn that names a part of the
mode has the other parts from Codex's config, and its answer says each and where
it came from (`agents/spawn/taken.rs`). A config whose `untrusted`
Codex surely reads refuses the chat by the key and the file
(`refuses_untrusted`), and where a project layer might go over it the chat
starts.

Tests: `what_the_config_sets_is_shown_as_it_is_written`,
`what_tonarius_cannot_read_closes_a_helper_and_is_said_to_a_chat`,
`every_project_layer_counts_for_closing_and_trusted_ones_for_what_is_shown`,
`a_chat_starts_in_what_was_named_or_closed`,
`an_untrusted_approval_is_refused_only_where_codex_surely_reads_it`,
`codex_helper_modes_follow_the_spawn_then_config_then_tonarius`,
`a_mode_left_out_is_refused_with_what_to_write`,
`a_part_of_a_codex_mode_left_out_is_said`,
`words_that_are_no_codex_setting_are_refused_with_what_to_pass`,
`golden_headless_turns_whose_spawn_named_no_mode`,
`golden_codex_approval_and_sandbox_pairs`,
`golden_codex_chat_with_nothing_named_passes_no_setting`,
`golden_codex_chat_passes_only_the_settings_named`; the window's:
`a_config_tonarius_cannot_read_is_said_and_nothing_passed_for_it`
(`dialogs/tests.rs`). A failed config read ends the helper turn.

Residual: what Codex's own config lets through is Codex's (scope), for a chat
also where Tonarius could not read it: Codex 0.179.0 refuses a file that does not
parse and a value it does not know

### B4-S20. Forged lines on a helper's pipes

What a forged line can do is what the stream's other events already could (a
`result` read early): an ask shown to its own parent, answered through
`tonarius_session_answer` under the same reach as any (`answer_reach`,
`write_reach`), the answer written to the turn's stdin under an id its CLI
never issued. Bounded: an ask is held only while its turn's stdin is open and
only for that turn (`take_ask` under the registry's lock), one naming a tool
call only about a call that turn's stream showed before it (an order check:
the forger can write that line too; an ask naming none, and the sandbox's
network ask, are held as they come), eight at a time at most, one the CLI
withdraws gone at once, the rest denied at once, with no thread per ask; a
request id held already is passed over. What Claude Code does with an answer
to an id it never issued was not seen

### B4-S21. A yes that comes after the call

A tool's request goes on in a thread of its own once its call has returned
(`agents/late.rs`). A helper's token ends with its turn, so the thread
presents the request's record in its place (`registry.rs` `By::Request`), and
every check of the caller goes by it (`stands`, `late::fallen`): the same
session, with Tonarius's tools, handed over as often as when it asked, not stopped
since, by a session above it or by the person. A stop looks for its requests
before the kill and after it (`teardown.rs` `halt`), and a turn that has been
stopped can make none (`background::turn_stopped`, asked in the hold that makes the
record), so none outlives the stop. A request is taken only from a thread whose token names the caller
(`proven`); one that presents nothing asks for nobody. `Ticket::act` looks once
more in the hold that marks the request as begun, and a second time finds it
begun. What the thing comes to is then weighed anew against what was shown: a
spawn's mode, model, account and folder, the very ask an `allow` is for, the list of
settings under their lock. An `allow` is passed on in the hold of the registry
that asks once more whether the session stands and the helper is under it
(`escalate.rs` `pass_on`). Whether the session runs unrestricted is asked anew
by the same checks, never carried over from when it asked.

The outcome goes to the call or to a notice, decided in one hold. The notice is
in Tonarius's words, and has the outcome as well where the token of the waiting call
is gone, since a yes that did something must not go unsaid. Nor does a stop leave it
unsaid: a helper stopped while the thing is done is not started by the outcome, and
has it with its next turn (`Registry::halted`). Of what a session wrote it has the name of its own request,
quoted, and never as something the person said; what a CLI or Tonarius refused
stands after Tonarius's words for it. A core restart does nothing on its own: it
tells the session. A chat whose CLI has ended and which was not deleted is still
the one the person saw named, and gets what they allow.

Under a `requestKey` a retry asks nobody again after the person's answer, a no
as well. One kept without its text, for want of room, is not told as a success.

Tests: `a_late_yes_acts_once_and_a_notice_says_so`,
`a_yes_is_no_good_to_a_session_that_is_not_the_one_that_asked`,
`a_thread_that_presents_no_token_asks_for_nobody`,
`the_outcome_goes_to_the_call_or_to_a_notice`,
`a_call_canceled_while_it_waits_takes_its_request_back`,
`a_helper_whose_turn_is_over_is_not_through_while_it_asks`,
`an_equal_request_puts_up_no_second_question`,
`what_outlives_its_call_counts_toward_the_limits`,
`a_core_restart_tells_the_session_what_became_of_its_request`,
`the_notice_says_what_was_done_in_tonarius_words`,
`a_retry_of_a_call_that_left_the_person_asked_has_the_outcome`,
`a_stopped_helpers_request_is_taken_back_with_no_word_to_it`,
`a_request_made_as_its_turn_is_stopped_does_not_outlive_the_stop`,
`a_stop_while_it_is_done_leaves_the_outcome_for_the_next_turn`,
`a_stop_holds_back_an_outcome_that_is_yet_to_be_said`,
`an_outcome_whose_call_lost_its_cli_goes_in_a_notice`,
`a_fault_says_to_check_once_the_thing_was_begun`,
`a_canceled_call_leaves_no_equal_one_waiting`,
`a_yes_is_passed_on_only_for_a_session_that_may_still_have_it`,
`a_request_ends_before_the_helpers_own_ask_does`,
`a_spawn_allowed_after_its_call_returned_makes_one_helper`,
`a_failure_that_is_not_the_persons_no_frees_its_key`,
`a_kept_error_too_large_to_keep_is_not_told_as_a_success`

### B4-S22. A request that is read

A request's time stands still while the person reads it
([ADR-0053](../../adr/0053-a-request-outlives-its-call.md)), so a word that they do
keeps a session, one of its places and "turn off when done" waiting for longer. The
word is a window command (`corecmd.rs` `helper_approval_reading`) that no tool offers,
by the request's own id, and is refused from anything but a window's connection. It
answers nothing and gives nobody a right. A window sends it only for a key, the wheel or
a move of the mouse in the open dialog while it is in front (`dialogs/keys.rs` `Acted`);
what a session prints, a notification or a request that comes make none. However
often it is sent, the request is over 25 minutes after it was put up
(`reading.rs` `LONGEST`), and before the helper's CLI stops waiting. Taken back and
put up again for the same ask it gets neither new time nor a new end
(`operator.rs` `clock_for`). A same-user process admitted as a window can send the word as it can
answer (R3). An edit in Library Review that a session asks about goes by the same
limits and a word of its own (`library_reading`, `library/exchange/asks.rs`).

Tests: `an_operators_answer_and_their_reading_require_the_window_role`,
`only_what_is_done_in_the_dialog_is_reading`,
`two_minutes_after_the_last_act_the_time_runs_on`,
`a_request_outlasts_its_time_while_it_is_read_and_not_after`,
`reading_ends_after_twenty_five_minutes`,
`a_request_that_is_read_ends_before_the_helpers_own_ask_does`,
`a_request_put_up_again_goes_on_with_the_time_it_had`,
`a_guests_longer_time_is_cut`
