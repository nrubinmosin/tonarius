# B3. Agent sessions to the hub (`hub.rs`, `mcp/`)

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

Docker approvals do not pass through the hub: the proxy asks through the
native link (B11).

| STRIDE | Threat | Status |
| --- | --- | --- |
| I, E | Aggregating the window extends an agent's authority across targets | **Implemented for simultaneous links.** Each core keeps its own hub, token registry, session lookup and dispatch. Even `scope: "all"` ends at that core. Neither the UI nor guest control forwards MCP requests to other targets (`environments/control.rs`, test `control_refuses_other_lanes_replays_and_desktop_and_mcp_payloads`). |
| E | A helper, or a session on This PC, asks for a file to be put in Downloads, or for one of This PC | **Mitigated.** `tonarius_file_copy` is offered and served only to a person's chat in an environment (`mcp/tools.rs` `available`, `PERSONS_ONLY`; `mcp/dispatch.rs` `persons_chat_only`; tests `only_a_chat_in_an_environment_is_offered_the_file_tool`, `the_file_tool_serves_a_chat_in_an_environment_alone`), and one waits only as long as its chat is one. It bounds which model is told of the tool; what protects This PC is the person's yes ([B2-S18](b2-environment-links.md#b2-s18-a-file-from-an-environment-into-downloads), [B2-S19](b2-environment-links.md#b2-s19-a-file-of-this-pc-into-an-environment)). |
| S, E | A helper, a session of an environment or another chat puts a question page before the person, or has its answers sent elsewhere | **Mitigated.** `tonarius_question_page_create` is served to a person's chat on This PC alone (`mcp/tools.rs` `PERSONS_ONLY`, `NATIVE`; `mcp/dispatch.rs` `persons_chat_only`; test `a_question_page_is_a_chats_on_this_pc_and_goes_by_its_own_conversation`). The chat is the caller by its token and the conversation the hub's own record of it, and no argument names either. A Codex call that names a thread the conversation does not hold is refused, as the token stays the same over a `/new` (test `a_call_of_the_thread_before_is_not_the_new_ones`), and so is one that names none. Residual, for Claude Code, which names no conversation: a cancellation that reaches the core before its call does nothing, and where a `/clear` follows before that call is looked at, its page is the new conversation's of the same chat. The tool opens nothing, and none reads a page, its answers or the list. What a page may be is [B2-S20](b2-window-commands.md#b2-s20-question-pages). |
| I, E | A guest reads the native Library queue or an agent claims authority to decide returns | **Implemented.** Only tooled This PC sessions discover the two tools. The dispatcher checks the core volume independently of arguments and scope. No tool gets a review token. Native Review, its Accept all plan and acceptance, and the pending count remain on the coordinator's window connection even without Docker support. Guests cannot dispatch the coordinator's Library operations (`coordinator.rs` `allowed_on`, `native/environments.rs` `LIBRARY`). See section 5. |
| I, E | A session without Tonarius tools reads the Library, or a guest chooses a different proposal source | **Mitigated.** The MCP dispatcher checks session admission before arguments. List, get and propose use the calling core's Library. The schemas accept no source, target, submitting session or decision. The guest control connection supplies the target to the native inbox. See section 5 and B5. |
| I | A session reads how Tonarius is set: closed accounts, trusted folders, who gets which skill | bounded ([ADR-0050](../../adr/0050-a-chat-gives-nothing-without-a-click.md)). `tonarius_settings_get` answers a person's chat on This PC alone (`persons_chat_only`; an environment has no such tool, `mcp/tools.rs` `NATIVE`), and only while Settings → Helpers lets it: `agentSettings`, on by default, read from the file on each call, so off holds at once for a chat that was offered the tool. [B3-S1, with a residual (R3)](#b3-s1-reading-tonariuss-settings) |
| T, E | A session changes Tonarius's settings to widen what it or another session may do, or a misled chat does it for one | mitigated ([ADR-0050](../../adr/0050-a-chat-gives-nothing-without-a-click.md)). `tonarius_setting_set` has the callers of `tonarius_settings_get` and its switch, and changes seven kinds of row; every other name is refused, the switch, trusted folders, hook trust, where an entry runs and instructions among them. [B3-S2, with residuals, R3 among them](#b3-s2-changing-tonariuss-settings) |
| S | A local process or web page posts forged hook events or MCP calls | mitigated: loopback only (`hub.rs:79`); every hook carries its chat's secret, in its URL's path or as a bearer token, none or a wrong one answered 403 (`hub.rs` `route`, F7); MCP needs a per-session bearer token, looked up by its SHA-256 (`agents/registry.rs`, H1); a browser cannot set `Authorization` cross-origin without a preflight the hub never answers |
| S | One session posts hook events as another chat | fixed (F7) |
| S, T | Another session of a CLI, opened from its list in a chat's terminal or kept ready by its daemon, posts its hooks as that chat, which started it: its turns, questions and mode read as the chat's | fixed: the hook names the background session it ran in, or its thread in Codex, and the hub drops what is not the chat's own (`hub.rs` `on_hook`, `pty/screen.rs` `hook_of_another`; test `a_hook_of_another_background_session_is_not_the_chats`). It keeps honest sessions apart and is no boundary: a session that forges its hooks is F7's case. **Residual**: a chat in the background of a daemon that another chat started has its hooks posted for that one, and they are dropped; its status and turns then come from the registry alone, and its questions and mode are not known until it is started again. |
| S, E | Another session of a CLI, in its background or opened from its list beside a chat, calls Tonarius's tools as that chat | fixed: a call names the background session it came from in its URL, or its thread in Codex's `_meta`, and the hub refuses one that is not the chat's own (`mcp/mod.rs` `handle_in`, `pty/screen.rs` `call_of_another`; tests `a_tool_call_of_another_background_session_is_refused`, `a_cancel_of_another_session_reaches_nothing`, `a_task_opened_in_codexs_command_center_is_not_the_chat`). Connecting and listing the tools stay open, so that a call is told why. It keeps honest sessions apart and is no boundary, as the hooks' check is none. **Residual**: a chat in the background of a daemon that another chat, or an earlier start of its own, began has no Tonarius tools until it is started again; so has one whose account's path holds a `#`, and one whose entry in Claude Code's registry cannot be read just then or is not found. In Codex the chat is the thread its terminal went to by `/new` or by a task begun from the list, so the thread it left counts as the chat's until it is opened from the list, and as another from then on |
| T | Text or an answer of Tonarius's meant for a chat goes into another session its terminal shows, which the person opened there | fixed: nothing is typed while the CLI says that another is in view (`pty/screen.rs` `shows_another`, looked at again right before the paste and each Enter, a draft put aside or not; test `nothing_is_typed_into_another_session_in_the_chats_terminal`). **Residual**: a second terminal attached to the chat's background session hides it |
| T, D | A hook a session posts with its own secret (a prompt-injected session reads it off its environment, `TONARIUS_HOOK_URL`, which its shell tools inherit) says its turn is over (`Stop`) while it works, so its lifecycle record reads ended and an armed power-off fires under it | **residual**, bounded: only that session's own record moves (F7). [B3-S3](#b3-s3-a-forged-end-of-a-turn) |
| E | Session A acts on session B through MCP | see the authorization matrix (section 5) |
| E, I | A prompt-injected helper (a lead with tools above all) reaches past its own subtree: types into the person's chats or its parent, reads another line's transcripts, notifies the person or arms a shutdown | fixed ([ADR-0025](../../adr/0025-a-helper-reaches-only-its-own-subtree.md)): only a person's chat says `scope: "all"` (`scope_all_in`), a helper is refused every target outside its subtree (`beneath`, `ids_in_reach`), hears in a spawn's `sameFolder` of none past it (`count_neighbors`), and is refused the person's notifications and power (`persons_chat_only`). [B3-S4](#b3-s4-a-helper-held-to-its-subtree) |
| I | What Tonarius writes to a file for one session (a long message, a helper's answer, what an answer has no room for) is read by another as a file | held by Tonarius's own rules, no OS boundary: each file goes to a folder of the session it is for (`agents/said.rs` `note_file`, `agents/delivery.rs` `notes_of`), a file to each where several are told, and a Claude Code chat or lead is let read that folder alone without being asked (`claude/launch.rs` `notes_rules`); any other session's is a file outside its folder to it, which its mode decides on. [B3-S5, with a residual](#b3-s5-files-written-for-one-session) |
| T, E | A person's chat, prompt-injected or confused, steers another chat's helper: text or an answer lands in a session working under another parent's brief, constraints and account, which that parent neither sees nor hears of | fixed ([ADR-0028](../../adr/0028-writes-into-a-helper-come-from-above.md)): `tonarius_session_send` and `tonarius_session_answer` into a session that is not a person's chat take the caller to be a strict ancestor of it, checked by one function (`write_reach`, `agents/registry.rs`) at the tool's gate (`in_scope`, `agents/registry.rs`, for the `send to` and `answer` verbs) and at the write (`authorize_send`, `agents/registry.rs`). [B3-S6](#b3-s6-writes-into-another-chats-helper) |
| E | A helper's token outlives its handover to the person: held by something it left behind, it acts as the person's chat | fixed (F17): the token is revoked as it changes hands (`agents/handover.rs` `change_hands`) and looked up again after a request's body is read (`hub.rs` `mcp_answer`); a call that runs on decides its rights by the token it came with, under the lock they are decided under (`registry::presenting`, `stands`), and a cancel reaches only the calls its own token made (`mcp::call_key`); the chat's pane gets a fresh one at its start (`registry::register`) |
| T, E | A parent (a person's chat or a lead) allows a helper's permission request it could not read: the command cut short with no mark, so that what a consequential argument names is gone, padded so the notice's part hides what follows, or made by a native subagent of the helper whose call is in no transcript the parent reads | fixed: `ask.detail` (`tonarius_session_get`) keeps the input's one field that says what the tool would do (a command, a path, a URL) whole up to 8 KB; past that it is cut on a character's boundary and ends `… [N more characters cut]`, for both CLIs (`Ask::permission`, `agents/ask.rs`). [B3-S7, with a residual](#b3-s7-what-a-permission-request-shows-the-parent) |
| T, E | A misspelled or mistyped tool argument is passed over and the tool runs on a default that widens it (`read_only` for `readOnly`: a helper that writes) | fixed (F14): `arguments_fit` holds each call to its tool's schema before it runs (`mcp/args.rs:26`) |
| T | Request smuggling or parser confusion | mitigated (H2): head parsed by `httparse` in its strict default; body framed by `Content-Length` only, digits only, repeats equal; any `Transfer-Encoding` is answered 400 and closed (`hub.rs:297-312`) |
| D | Thread or memory exhaustion | fixed (H2): 64 connections still sending their head (16 KiB, 5 s), then separate lanes of 32 for hooks and 128 for MCP; bodies 64 KiB (hooks) or 4 MiB within 30 s; 503 past a cap, 413 past a body cap (`hub.rs:42-75`, `admit.rs`). Helper turns capped per line at the places the person sets (1 to 64, `agents/spawn/mod.rs:30`), checked where each is claimed (`background/places.rs`): a spawn past them is refused, any other turn waits queued for a place; Tonarius's own notices to a lead pass, so its helpers' answers cannot deadlock it; helpers between turns are not capped, each a registry entry with no CLI process |
| E, T | Tonarius's `settings.json` cannot be read from the core's start (cut short, broken by hand, a newer Tonarius's), and the defaults stand in for it: an agent spawns on an account the person closed to agents, past the helpers they allow, with skills kept from its role; the default folder's accounts are listed and changed | fixed: a process that has never read the file knows that (`settings/unread.rs`), and three gates stand on it: every start (`starts.rs` `refusal`), the accounts root and list (`accounts.rs`), every library write (`library/mod.rs` `lock_or`). [B3-S8, with a residual](#b3-s8-settings-that-cannot-be-read) |
| R | Who did what through MCP | every tool call is logged with caller, target and selected steering arguments, never the `prompt` or `text` argument, and a search's `q` by its length alone (`mcp/dispatch.rs` `steering`). [B3-S9, with a residual](#b3-s9-what-the-log-keeps-of-a-tool-call) |

The window-owned `set_delegate_auto_compact_tokens` command is listed in
`native/panels.rs`. It accepts a `u32` and writes the bounded setting to
Tonarius's settings file through the existing settings writer. It accepts no path
and has no core endpoint or MCP route.

The MCP request path also records the last authentication time in the
current session entry. It rechecks the bearer and records the time under
the same registry lock after reading the body. Registering a new token or
handing over a helper clears the old time. The MCP authorization matrix
continues to use the existing token, caller, and subtree checks.

## Evidence

Each text goes on where its table row stops.

### B3-S1. Reading Tonarius's settings

A file that does not read refuses too. The rows hold names, folders, versions,
the person's waiting texts and why a CLI's update failed, which can name a
local path or an OS error; no account's settings file, hook, sign-in or key.
The folders set as trusted for Codex, those an account's `.claude.json` marks
as trusted and those with Library rules of their own are paths of the person's
projects: a full answer has only the names to ask by, a row comes for its
whole name alone and says what it lists, Claude Code's for one account in a
request (`one_claude_account`), so that a chat that looks up something else is
not handed them. An account closed to agents is not among those names and is
refused, in the words for one there is not, before anything of it is read
(`Around::now`), as `tonarius_account_get` refuses it.

Such a list has at most 200 folders and none over 1,000 characters, a whole
answer at most 30,000 bytes, which both CLIs take uncut, the rest as a count;
a name with characters that do not show or turn the text around is spelled out
(`legible`). Of an account's `.claude.json` only the names marked trusted
leave it; nothing on them is opened, and a config that does not read is an
error that quotes neither it nor its path. The account is found by its name
among Tonarius's own and held to `AccountPath`. A field added to `Settings`, or to
a struct in it that is this file's own (`settings.rs`) or `WaitingTexts`, does
not compile until `mcp/settings.rs` says whether it is shown; an account's
block record is left out whole. A file that does not read is told by its name,
without the parser's words. The folders are Tonarius's own: the rows for accounts
and Library items list the same folders as `tonarius_account_list` and
`tonarius_library_list`, and no path comes from the caller.

Residual: a chat can ask for one account after another; a session that can
read this user's files reads `settings.json` and each `.claude.json` whatever
the switch says, and one that can write them, or reaches the core's endpoint
as this user, can turn the switch on (R3).

Tests: `folders_are_given_only_by_their_whole_name`,
`a_whole_answer_is_held_to_what_a_cli_takes`,
`a_chat_reads_the_folders_one_claude_account_trusts`,
`a_list_of_folders_is_held_to_a_size_and_says_what_it_leaves_out`,
`the_switch_takes_the_tool_away_from_a_chat_that_has_it`,
`settings_that_never_read_offer_no_tool`,
`a_helper_reaches_only_its_own_subtree_in_every_tool`,
`guest_never_sees_or_calls_incoming_tools`,
`guest_cannot_call_either_library_tool_even_with_all_scope`

### B3-S2. Changing Tonarius's settings

The direction decides, never the caller or its mode: a higher helper limit, an
account opened to agents, a skill in reach of one more account or role waits
for the operator's yes in Tonarius's window, the harmless changes of its list with
it (`mcp/settings/set.rs` `Change::gives`, `library/reach.rs` `moves`,
`agents/operator.rs` `ask_for_settings`), so nothing taken away comes back
without one. The request is Tonarius's words alone, with each name whole and in a
box of its own, and no reason of the chat's; the accounts an environment has
of its own are named there as the others of their provider. Its yes counts for
the list as shown, also once the call has returned
([B4-S21](b4-helpers-and-approvals.md#b4-s21-a-yes-that-comes-after-the-call)):
under the lock the chat's standing, and that a call still waiting has not been
given up on, are asked again, and what the changes come
to is worked out once more. A chat has one such request up at a time; one
whose value moves, whose chat goes or whose call is given up on is taken back,
and no answer is a no.

A list that comes up within half a minute of one withdrawn while it was being
read says so and keeps its Allow closed for five seconds, so that a click on
its way to the first does not allow the second (`dialogs/approval.rs`
`ARM_AFTER`). Changes that were allowed and then refused are said to the
person in the window, in fixed words. Name, value, the value the chat read and
the direction are checked on the settings under their lock, and one that fails
leaves all as they were. A list edited into the file by hand that Tonarius would
not write is left to the person: what it gives now cannot be weighed. Each
change is a line in `tonarius.log` with the chat and the value before.

What only takes away shows nobody more while copies are still in the accounts:
a copy the ledger notes is hidden from each session the settings do not give
it to, whatever the removal waits for (`library/folders.rs` `hidden_here`),
and a change that would push a skill a rule keeps out off Codex's 3 KB list is
refused (`no_room_to_hide`). The core says that settings changed as soon as
they are saved, and an open Library page takes no click from when that arrives
until it has read again.

**Residual:** a click on that page made before it arrives sends the page's
whole old list for one skill, over the chat's change; it is the person's own,
as they saw it. A chat's change is weighed against that list for This PC's
accounts, not an environment's: there a skill may lose its place on it, which
that core logs (`library.hidden-trimmed`). A copy hidden only because it waits
to be taken out comes last on the list and may stay visible, to a Codex
session that saw it before. Rows the person changes in the window are not
weighed against Codex's list, which says there how many skills stay visible. A
misled chat can take away at once: lower the limit, close accounts to agents,
take skills out, let the PC sleep. That stops work and widens nothing. An
unconfined session can write the settings file itself (R3).

Tests: `what_gives_more_waits_for_a_click_on_the_whole_list`,
`nothing_taken_away_at_once_comes_back_without_a_click`,
`a_question_is_over_once_what_it_shows_is`,
`a_yes_is_good_for_nothing_once_its_call_or_its_chat_is_gone`,
`a_yes_after_the_call_returned_makes_the_change_and_a_notice_says_so`,
`a_yes_does_not_reach_an_account_or_a_skill_that_came_or_went_meanwhile`,
`an_accounts_name_is_shown_apart_from_the_words_beside_it`,
`a_long_name_in_a_request_about_settings_is_there_whole`,
`a_list_in_place_of_one_that_was_being_read_opens_its_allow_later`,
`what_the_person_allowed_and_was_not_made_is_said_until_dismissed`,
`a_library_changed_between_the_look_and_the_save_refuses_the_list`,
`a_yes_to_one_list_is_none_to_another`,
`a_chats_changes_to_the_settings_are_allowed_as_one_list`,
`a_value_that_moved_changes_nothing_and_the_error_has_it_as_it_is`,
`what_is_no_change_a_chat_may_ask_for_is_refused`,
`a_list_that_needs_repair_is_not_a_chats_to_change`,
`a_reach_widens_by_the_accounts_it_takes_in_and_not_by_its_entries`,
`skills_for_no_account_wait_for_the_user_and_show_to_nobody`,
`a_copy_that_waits_to_be_taken_out_is_hidden_from_whom_it_is_not_for`,
`a_copy_that_could_not_be_taken_out_is_hidden`,
`roles_that_would_overfill_codexs_hide_list_are_the_users_to_set`

### B3-S3. A forged end of a turn

Its registry saying busy keeps it active against the hook for as long as it
says so (a Codex chat's hooks end no turn at all: its rollout does), and every
hook moves the activity stamp, so the quiet window and the countdown must then
pass whole with no session active; what its turns started is not looked at
([ADR-0044](../../adr/0044-the-cli-says-what-holds-the-pc.md)), so nothing else
contradicts a forged end; what a session fakes about itself cuts off only its
own work. A forged `StopFailure` does the same, within the same bounds. Every
other way a record can be wrong errs active: a state not read is `unknown`,
which holds the PC and the rule
([ADR-0031](../../adr/0031-one-lifecycle-record-per-session.md))

### B3-S4. A helper held to its subtree

A helper is not offered those two tools or a `scope` argument either
(`mcp/tools.rs` `tools_for`), which only spares its context: the refusals
above are the check.

Tests: `a_helper_reaches_only_its_own_subtree_in_every_tool` (the refusals,
with the list it is offered), `a_lead_gets_no_persons_tool_and_no_scope`,
`reaching_past_ones_own_takes_scope_all`, `lineage_and_reach`

### B3-S5. Files written for one session

Whoever may read a session's messages (`authorize_view`) is given the words of
one it was sent as a file, not the path (`agents/delivery.rs` `spilled`: only
a message file in that session's own folder, whatever path the text names).
What no session is to hear of goes to a folder that is nobody's, for the log
to name. What stays open: a session that runs commands or reads files unasked
reads these as any file of the user's, and Codex's sandboxes read the whole
disk.

Tests: `a_lead_reads_its_own_notes_and_no_other_lines`,
`a_session_is_let_read_its_own_notes_alone`,
`what_two_are_told_of_is_a_file_to_each_in_its_own_folder`

### B3-S6. Writes into another chat's helper

A target that is a person's chat now is judged as one, whatever it was before;
a helper with no chat above it takes no agent's writes; the dev caller keeps
its standing for the person. A person's chat refused is told whose the helper
is. A helper is told it is outside its subtree.

Tests: `writes_into_a_helper_go_only_from_above_it`,
`reaching_past_ones_own_takes_scope_all`,
`another_chats_helper_is_written_into_only_from_above_it` (a model question
and a permission, the ask still held),
`an_interrupt_stops_only_the_callers_own`,
`text_to_a_session_not_the_callers_says_whose_it_is`

### B3-S7. What a permission request shows the parent

The notice line quotes 200 characters of it, each line's whitespace runs made
one space and each line break shown as `⏎`, and marks a longer one
`[shortened; tonarius_session_get's ask.detail has it whole]` or, past 8 KB, `has
its first 8 KB, cut there with a mark` (`Ask::line`). `ask.source` names who
made the call where Claude Code says so: the hook's `agent_id` / `agent_type`
for a terminal, the stream message that made the call (by its `tool_use_id`)
for a background helper (`background::events::made_calls`). A Codex terminal's
approval is read from every row the dialog draws the command on, not the `$ `
row alone, anchored to the dialog (its option block, the `$ ` row under its
heading), and says in the detail where the screen holds only part of the
command (`codex_command_on`); it is the person's to answer, not a parent's
(`presses_for`). `detailCut` (`tonarius_session_get`) counts what the 8 KB cap
left out, so a whole command that itself ends in the cut's words is told from
a cut one.

Residual: past 8 KB the parent reads the head and the count only, and should
refuse what it cannot read; the detail is one field, not the whole input (an
`Edit`'s new text, a `Write`'s content, a `Task`'s prompt are not in it; the
guide says so); the notice's collapsing covers whitespace, not invisible
characters that are not whitespace (zero-width ones, a braille blank), so
padding of those can push the end out of the 200 characters, but the line is
marked shortened then and points to the detail; a Codex dialog laid out unlike
the fixture's (a reason line between command and options) shows that line as
part of the command; a background helper's call whose stream message has not
been read yet names no source until it is; a Codex dialog is read as drawn,
each row trimmed and wrapped rows apart by line breaks.

Tests: `a_numbered_row_of_the_command_is_not_its_end`,
`a_stale_dollar_row_above_the_dialog_is_not_the_command`,
`a_codex_command_taller_than_the_screen_says_so`,
`the_notice_shows_a_line_break_as_one`,
`a_cut_detail_says_how_much_in_a_field`,
`a_long_command_is_never_shown_cut_without_a_mark`,
`multi_byte_text_at_the_cap`, `an_ask_names_who_in_the_session_made_the_call`,
`a_codex_command_is_read_whole_off_its_rows`,
`a_held_permission_names_the_subagent_that_made_the_call`

### B3-S8. Settings that cannot be read

A spawn is refused before an account is chosen (`agents/spawn/mod.rs`), and
`tonarius_account_list` errs rather than list. A file that breaks or goes after a
good read leaves what was read in force, and an environment is sent no
defaults in its place (`settings.rs` `look`, `snapshot`). One that did not
read and then goes is no first run: the defaults wait for the person's click
in the window (`settings_defaults`, a window command no agent's tool reaches),
refused while there is a file, and drawn away from where Open the file stood.
A marker beside the file (`<data>/settings.unread`, private) tells the next
core the same, so closing Tonarius, its idle exit or a reboot between does not end
it; one that cannot be removed only asks again. The error an agent gets, also
in `tonarius.log`, names the file and the parser's reason, which can quote a whole
value that did not parse, such as a path; the settings hold no secret.

**Residual**: a file no core ever saw broken that is missing as one starts is
a first run, with the defaults and no click: one deleted or moved away whole,
or broken and gone again with no core looking in between, or whose marker
could not be written or went too. So whoever can delete the file and restart
the core, already the person's own user, resets the limits.

Tests: `the_next_core_knows_that_a_gone_file_was_never_read`,
`a_good_read_ends_the_marker_and_a_later_break_leaves_one`,
`a_marker_that_stays_asks_again_and_no_more`,
`a_core_starts_with_its_settings`, `a_broken_file_that_goes_is_no_first_run`,
`a_file_gone_after_a_read_leaves_what_was_read`,
`a_link_to_no_file_is_no_first_run`,
`an_environment_gets_no_defaults_for_unread_settings`,
`unread_settings_refuse_a_spawn_and_list_no_account`,
`unread_settings_refuse_a_chat_new_or_resumed`,
`unread_settings_refuse_a_turn_and_keep_what_it_was_for`,
`no_account_or_library_folder_is_taken_for_the_persons`,
`a_file_never_read_is_unread_until_it_is_repaired`, `no_file_is_a_first_run`

### B3-S9. What the log keeps of a tool call

A call whose arguments do not fit is logged by the argument's name and what is
wrong, never the value, and one of a tool there is not without the name it
gave (`mcp/args.rs` `Misfit`; test
`a_call_that_does_not_fit_is_logged_without_a_word_of_it`). Of a call that fits,
the line has its steering arguments: a word the tool itself takes or a name of one
piece as it is, an `account` only where Tonarius has one of that name (in a list and in
an error too: `accounts_for`), a `board` as its number or `mine`, a `folder` only where it is a
usable path, and any other string by its length alone, since a caller can write a
prompt's words in any of them (`steering`, `argument_said`; test
`a_calls_line_has_no_free_text_of_any_argument`). Residual: one word a caller gives as
a model, an effort, an agent, an id or a setting is there as it is, since a fault is
found by it; it can be a word of anything. Up to 300
characters of any other failed call's error can appear, in which text the call gave
is replaced by the argument's name, with fixed words for those `tonarius_session_answer`
errors that quote the command or the question a session waits on
(`why_failed`, `agents::QUOTING`; test
`an_answers_refusal_keeps_the_ask_out_of_the_log`); of a result, the line has
numbers, ids and single words as they are and the length of any other text
(`outcome_said`; test `a_results_field_is_logged_only_where_it_is_no_text`),
and of a failed turn that a wait tells of its kind (`Call::failed_as`; test
`a_wait_on_a_failed_turn_logs_its_kind_and_not_its_words`); spawns and exits
go to `agents.jsonl`
