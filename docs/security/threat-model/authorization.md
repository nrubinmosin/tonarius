# MCP authorization matrix and the limits of Tonarius's admission

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

## 5. MCP authorization matrix

Callers are sessions holding a Tonarius MCP token, which only a session with
Tonarius's tools holds: a background Claude Code helper's permission prompts come
on its own stdout, not through the hub (B4), and one without tools has neither
a token nor Tonarius's server (`agents/spawn/background.rs`, `agents/persist.rs`
`tie_back`). Every call's arguments are held to its tool's schema
first (`arguments_fit`, `mcp/args.rs`). A helper's helper never gets tools (`MAX_TOOL_DEPTH`,
`spawn_through`, `agents/spawn/mod.rs`); a line (a person's chat and every session under it) has at most the places
the person sets for helpers at work (a turn claimed or running) and spawns under way, 32 by default, 1 to 64 (`HELPERS_RANGE`, `agents/spawn/mod.rs`; `background/places.rs`). Only a person's chat (no parent, not
an orphan, not run in the background) or the dev caller reaches past its own subtree
(`persons_chat_in`, `agents/registry.rs`; [ADR-0025](../../adr/0025-a-helper-reaches-only-its-own-subtree.md)):
a helper's `scope: "all"` is refused in every tool (`scope_all_in`, `agents/registry.rs`), and every
other target outside its subtree too (`beneath`, `agents/registry.rs`; `ids_in_reach`,
`agents/list.rs`). Into a helper only the sessions above it write, `scope: "all"` or not
(`write_reach`, `agents/registry.rs`; [ADR-0028](../../adr/0028-writes-into-a-helper-come-from-above.md)).

For get, send, message list, report get and wait, `resolve_session`
(`agents/list.rs`) checks each candidate's reach before looking up its CLI
session ID and again before naming any matches. Out-of-reach CLI IDs stay
unknown. The same tool checks below apply to the resolved Tonarius ID.
List searches only the selected rows for a CLI ID prefix and returns all
matches in reach. A Codex subagent view must name the retained thread as
its parent. Claude Code's `SessionStart` can suppress an old ID but cannot
establish a new one without registry confirmation. The call log uses the
resolved Tonarius ID, including on a keyed replay. Tests in `mcp/dispatch.rs`
cover ambiguous targets, replays and IDs outside the caller's reach.
`pty/control.rs` covers the
intervals before a new thread's rollout exists and before the Claude Code
registry confirms a resume.

In an environment where namespace creation is denied, Codex spawn and
follow-up calls reject a known sandboxed launch before starting or
interrupting a turn. Codex applies its own policy when Tonarius's result is
unknown. Caller, subtree, and folder checks still apply.

| Tool | May target | Check | Tested |
| --- | --- | --- | --- |
| `tonarius_library_incoming_list` | Native incoming Library queue, returning target, item and diff | Only This PC sessions with Tonarius tools. Hidden and unavailable in guests. | `mcp/tools.rs`, `mcp/dispatch.rs`, `library/exchange/tests.rs` |
| `tonarius_library_incoming_decide` | Request acceptance or rejection of one queued item | Same native-only scope. Requires the operator's click in Tonarius's window (B5). No direct apply or rejection by MCP. Timeout leaves the edit pending. The caller must have been admitted by its token (`late::run`) and hears only what was decided on the edit it named. | `mcp/tools.rs`, `mcp/dispatch.rs`, `library/exchange/tests.rs` |
| `tonarius_library_list`, `tonarius_library_get` | Read the Library inventory and one file belonging to an item | Sessions with Tonarius tools. The core fixes the target and the exchange validates and holds all paths. The returned Library text is untrusted data. | `mcp/dispatch.rs`, `library/exchange/tools.rs` |
| `tonarius_library_propose` | Stage a versioned item change in the native inbox, or apply it to the caller's guest copy for exchange | Sessions with Tonarius tools. Authenticated caller and core fix the session and target. No decision or view token in MCP. Only a native Review click applies to This PC. Hooks are refused as an unknown kind, and in a skill's folder as what no session may add or change. | `mcp/dispatch.rs`, `library/exchange/tests.rs`, `library/exchange/tools.rs`, `library/skill_runs.rs` |
| `tonarius_session_stop`, `tonarius_session_delete` | own descendants, every one a background helper; never one the person is opening as a chat (`promoting`); a helper the person took over refuses its former parent (`taken_over`); a delete holds the helper from its first check to its removal and asks whose it is again under that hold (`background::claim_delete`) | `authorize` (`agents/registry.rs`) | yes |
| `tonarius_session_send` | own descendants (from any ancestor: parent, a lead between, the top chat); from a person's chat with `scope: "all"` the user's other chats too, whether or not they have Tonarius's tools (the gate looks at the caller, not the target: `agents/registry.rs` `write_reach`), the text opened `[From session <id> via Tonarius]` (`agents/delivery.rs:350-356`); never another's helper, a sibling or a helper with no chat above it, `scope: "all"` or not, the dev caller aside ([ADR-0028](../../adr/0028-writes-into-a-helper-come-from-above.md)); `interrupt` only own descendants, both providers, and never a chat's terminal (`agents/delivery.rs`); `/`- or `!`-led text only into its own helpers, checked again where queued or kept text is typed (`agents/admission.rs` `command_reach`, `command_reach_now`, `background/queue.rs:84`); a helper never past its subtree | `in_scope` (`agents/registry.rs`), `authorize_send` (`agents/registry.rs`), `write_reach` (`agents/registry.rs`), `is_mine`, `command_reach` | yes (`writes_into_a_helper_go_only_from_above_it`, `another_chats_helper_is_written_into_only_from_above_it`) |
| `tonarius_session_answer` to a question a model asked | own descendants (from any ancestor); from a person's chat with `scope: "all"` the user's other chats too, with or without Tonarius's tools; an answer typed in as a message (a question with no dialog) opened `[From session <id> via Tonarius]` (`agents/answer.rs`, `answer_message`); never another's helper, a sibling or a helper with no chat above it, its model's question or a permission alike, the dev caller aside (ADR-0028); a helper never past its subtree | `in_scope` (`agents/registry.rs`), `authorize_send`, `write_reach` | yes (`another_chats_helper_is_written_into_only_from_above_it`) |
| `tonarius_session_answer` with `allow`, or on a CLI's own list | own descendants (`agents/answer.rs` `answer_reach`); `allow: true` on a permission only from a caller that runs unrestricted, else on the operator's yes to that ask (`may_allow`, `operator_allows`), which Tonarius asks for by itself where no session above may allow (`agents/escalate.rs`). A spawn permission requires the current `askId`, which includes a per-core epoch. A permission in a chat's terminal is never pressed for (`presses_for`) | `answer_reach`, `may_allow` | yes (`an_on_request_leads_spawn_waits_for_its_parents_decision`, `a_held_sessions_allow_is_the_operators_to_settle`) |
| `tonarius_message_list`, `tonarius_report_get`, `tonarius_session_wait` | own descendants; from a person's chat with `scope: "all"` any session but itself, a helper never past its subtree; a `wait` holds to its `scope` on every look and before it hands anything over, so one any ancestor has out on a helper the person takes over ends with nothing of it (`wait.rs`, `in_scope`) | `in_scope` (`agents/registry.rs`), `authorize_view` (`agents/registry.rs`), `beneath` | yes |
| `tonarius_session_spawn` | a new background helper in any account not on the denylist `agent_blocked_accounts` (empty by default, `agents/spawn/account.rs` `allowed_account_dirs`; no spawn while the settings that hold it were never read, B3). [M-S1](#m-s1-what-a-spawn-may-name) | `agent_folder` (`folder_arg`, `named_folder_holds`), `derived_ok`, `refuse_tonarius`, `background_spec`, spawn cap, `constraints_for` | yes, including protocol tests for both providers' approval replies |
| `tonarius_power_set` | the whole PC (shutdown, restart on Windows, hibernate, sleep; or cancel the user's), from a person's chat on This PC only; `quietSec` the saved quiet window unless given, held to 30 s to 6 h; `drain: true` refuses agents' spawns and sends and lets an answer only address a pending ask, stop and delete staying open | `persons_chat_only` (`mcp/dispatch.rs`), then `power/commands.rs` | the gate (`a_helper_reaches_only_its_own_subtree_in_every_tool`), drain admission and the action check (`power/admission.rs`, `power/commands.rs`); what a person's chat may arm, R4 |
| `tonarius_session_list`, `tonarius_session_get`, `tonarius_run_list`, `tonarius_account_list`, `tonarius_account_get` | from a person's chat, every session's metadata (state, turn count, parent where different and, with `scope: "all"`, a chat's board in list; get adds folders, settings and transcript paths when requested with `include`); from a helper, its own subtree's only (`ids_in_reach`); another's `ask` and `task`, and others' past spawns with their prompts and last replies (`tonarius_run_list`), only with `scope: "all"` (`agents/list.rs`, `mcp/dispatch.rs` `runs_in_scope`: a run's lineage goes by each link's owner now while it is known, and stops at a run the log records as taken over by the person); `tonarius_account_get`'s `folder`, where one is named, an absolute plain path whose text, on Windows, names no network share (Tonarius would connect to the SMB host the caller named and could leak the user's NTLM credentials to it; B5), and the folder it reads, named or the caller's own, none that a spawn is refused in | `scope_all`, `own_or_self`, `ids_in_reach`, `agent_folder` (`mcp/dispatch.rs` `folder_arg`) and `refuse_tonarius` | yes |
| `tonarius_settings_get` | Tonarius's settings on This PC, read only, from a person's chat there, while `agentSettings` is on | `NATIVE` (`mcp/tools.rs`), `persons_chat_only` (`mcp/dispatch.rs`), then the switch (`mcp/settings.rs` `allowed`) | yes |
| `tonarius_setting_set` | the keep-awake, copy-on-select and auto-compaction settings; the helper limit, accounts helpers and leads may use, and a skill's accounts and roles, where somebody gains only on the operator's yes; from a person's chat on This PC, while `agentSettings` is on | as `tonarius_settings_get`, then `ask_for_settings` for what gives, then `make` under the settings' lock (`mcp/settings/set.rs`) | yes (`mcp/settings/set/tests.rs`) |
| `tonarius_file_copy` | one file of the environment, read as the sessions' own user, to the person's Downloads on This PC, or a copy of one file of This PC into the chat's pasted files, on their yes to each; from a person's chat in an environment only, one open a chat and four a core | `available` (`mcp/tools.rs`), `persons_chat_only` (`mcp/dispatch.rs`), then the window's own checks and dialog (B2-S18, B2-S19) | yes (`the_file_tool_serves_a_chat_in_an_environment_alone`) |
| `tonarius_question_page_create` | one question page of the calling chat's, kept on This PC for the person to open; from a person's chat on This PC only. Its answers go into that chat's conversation by the person's send alone, and nothing of them is read or changed by a tool | `NATIVE` (`mcp/tools.rs`), `persons_chat_only` (`mcp/dispatch.rs`), then the form's check in the window's process (B2-S20) | yes (`a_question_page_is_a_chats_on_this_pc_and_goes_by_its_own_conversation`) |
| `tonarius_notification_send`, `tonarius_guide_get` | notify the user under the chat's own name (from a person's chat only, once in 10 s a chat, a body of at most 300 characters), or read the guide | `persons_chat_only` for the notification; tools only for the guide | yes |

Arguments that bound what a row grants:

- `requestKey` (spawn, send, delete): a key stands for one call's arguments,
  by caller, handover generation and tool; a duplicate still running is
  refused and a finished result replayed while it is kept, an hour at most and
  never past a core restart, 64 a caller and 1,024 in all, whole results kept
  to 16 KiB each and 2 MiB in all (past either, the outcome alone); a failed
  call keeps nothing (`mcp/dispatch.rs` `keyed`).
- `tonarius_session_delete` takes `id` or `ids`, each target checked and answered
  on its own; a run that ended in the caller's own history answers
  `already: "deleted"`.
- `askId` on an answer to a background helper picks the pending ask, and the
  answer is checked against that ask as it is recorded. An answer to a helper
  without one is refused before anything is answered (`ask_id_given`). A chat's answer goes to
  the dialog Tonarius reads once it holds the typing slot (`agents/answer.rs`, `background/ask.rs`).
- `tonarius_session_wait`: 600 s unless `timeoutSec` says otherwise, 1 to 1,800 s;
  `ids` up to 16 distinct targets, each checked, `mode` `any` or `all`, no
  `afterTurn` with them.
- Every tool's answer holds to 30,000 bytes and an error to 8,000
  (`mcp/size.rs`). What has no room is written owner-only to the caller's own
  folder, where the notices' answers to it are (`said::note_file`, B3), swept
  with them after a week (copies of what a conversation holds sooner, where
  they pass 1 GiB together, `agents/keep.rs`), and the answer names the file: it holds nothing its
  caller was not being given.
  `tonarius_settings_get` writes none: folders it has no room for are only counted.
- `tonarius_report_get` with `ack: true` collects only an answer owed to the
  caller, once the whole report is read and the debt, turn and transcript
  still match; a canceled response puts the debt back (`agents/read.rs`).

## 6. Limits of Tonarius's own admission

Tonarius's admission (who reaches which session, what text goes in) is a policy
inside Tonarius, not an OS boundary, and the CLIs' modes are theirs. What it does not cover:

| Limit | Consequence |
| --- | --- |
| The CLIs' modes are theirs | Tonarius passes the mode a session asks for, records it, and compares none: it does not weigh allow rules, skills, hooks, extra writable roots or a config's network, and the pane's chip shows the mode picked, not the one the CLI ends up in (a Claude Code chat started in Auto whose CLI falls back to Manual still shows Auto). [L-S1](#l-s1-modes-as-the-cli-honors-them) |
| Helpers may be rooted in any folder except Tonarius's own | a helper is refused only in, inside or above the data dir and the accounts folder, and in or inside the Library's folder (`refuse_tonarius`), a worktree of a repository there included, and not in a worktree Codex made in an account, which its repository decides; what another folder lets its mode reach (another project, an account folder by its path) is the mode's, the CLI's. A project that holds the Library is open, and the Library in it with it |
| The folder check is of a moment | a lead kept listening takes messages into the process it has, for three hours at most, so a folder closed in Settings meanwhile counts from its next process. A folder is resolved and judged, and then its CLI started by path: a junction or link swapped between the last check and the process start leads the CLI elsewhere, the data folder included. Whoever can swap one in that moment already writes as the user beside the folder |
| The folder check goes by paths and by Git's registration | the accounts or the Library on a share of this computer's own are not recognized in the local folder that is shared. A worktree's repository on a share or an absent drive is not looked at and counts by its path as it is written. A link in the folder itself that leads to a share is followed as the folder is resolved (`library::resolved`), so Tonarius connects to that host: the settings reads and the CLI that come after would as well ([B5](b5-account-and-project-folders.md), residual). In a Windows folder set to tell case apart, `Library` and `library` count as one, which refuses too much and never too little |
| The folder check is no wall against Git files written by hand | it finds work that lands in the accounts or the Library by Git's ordinary layouts: a repository, a linked worktree, a submodule, a bare or separate Git folder. Not looked for: a folder that is itself a Git folder, `core.worktree`, a hook or a link inside a Git folder, and the like. Whoever can write those can as a rule write to the accounts or the Library by their path. Not so an agent its CLI holds to its own folder (Codex's `workspace-write`, Claude Code's sandbox): it can leave such files there, and the Git of a session with wider rights that works in that folder later follows them |
| Same-user processes can open the core's endpoint and read environments | anything running as the user unconfined, an agent with a shell included (Claude Code's Bash where it runs unasked), can open the core's endpoint as the window does, or read another process's environment and act as that session. The layer is no OS isolation (R3). A process the OS marks confined (a restricted or AppContainer token, a lower integrity, another user namespace, `no_new_privs`) is refused at the endpoint (`peer/`, F3) |
| A weaker session can still ask a stronger one in plain words | plain text from a person's chat to the person's other chats stays open with `scope: "all"` (R1), marked as the caller's, and into a helper from the sessions above it (ADR-0028); a helper's reaches only its own subtree; the stronger session's own mode, and its person, decide what it does with it |
| A Codex helper's configuration can change between the read and thread open | Codex can reload files and policy when it opens the thread. A connector added after the read can escape suppression. Plugins are disabled whole, including their skills and hooks. Codex's runtime plugin inventory and policy are its own |
| Codex's Windows sandbox, as observed (the CLI's own, not Tonarius's) | measured on 0.169.0, unelevated (`codex sandbox -P :read-only` / `:workspace` and `codex exec -s …` on a throwaway account, docs/cli-compatibility.md): `read-only` writes nothing; `workspace-write` writes the folder and temp, never `.git`, the account's folder or `HKCU`, child processes held alike; both read whatever the user can. "No network" is proxy variables at `127.0.0.1:9`: raw TCP (to port 22 and 443), ssh, plain http and TLS outside schannel (git with OpenSSL) all connect. So a Codex session there can send what it reads out. Tonarius makes no claim on it: it is Codex's sandbox, outside this model's scope, kept here as what was seen |
| A library entry's audience, a session's role layers and its constraints are instructions, not containment | an entry for some roles only is kept out of other roles' context (Claude Code `skillOverrides`, Codex `skills.config` on the command line, with the full list also sent in helper thread config; `library/audience.rs`) or given per session only, never through an account. [L-S2, with a residual](#l-s2-audiences-role-layers-and-constraints) |
| A helper the person opened as a chat | it is the person's chat from then on, started as any of theirs, with its account's servers and connectors; its own helpers stay its, under the person's chat |
| Screen detection depends on CLI versions | only the person's chats have a screen. Their dialogs and the lists a CLI holds its screen on are recognized from the terminal (`agents/ask.rs:195`, `agents/ask.rs:204`) as Claude Code 2.1.318+ (2.1.325, its floor, the oldest run) and Codex 0.167.0 draw them, for `state` and for an agent's answer to a question a model asked; a permission there is never an agent's. A dialog another version draws differently is not recognized, and waits for the person |
| One explicit relaxation | the dev caller (`TONARIUS_DEV_TOKEN`, `agents/registry.rs`, test builds) stands in for the user and is exempt from the subtree rules |

## Evidence

Each text goes on where its table row stops.

### M-S1. What a spawn may name

It names its account, folder, model and mode, or it is refused before anything
starts (`mcp/args.rs`, `agents/spawn/named.rs`); nothing of them is filled in
silently, and the answer says what the helper runs on (`agents/spawn/taken.rs`).
`"mine"` is the caller's own account and folder, `"account"` what the account's
and the project's settings say.

The account is one that agents may use, by its name; of a list, the one with
room, which the answer names. The caller's own is that one or a refusal with
the reason: Tonarius picks no other in its place. It is told by its folder on the
disk, not by how the path is written, and a folder that cannot be read is
refused (`checkout.rs` `same_place_read`); so is the account of a yes or of a
spawn started afresh after a restart. What is kept is the path: a folder put in
its place under the same path counts as that account. A name that stands for two
accounts (one of each provider's, or one really named `mine` beside the word) is
refused until the call says which. Tests:
`mine_is_the_callers_own_account_and_never_another`,
`an_account_really_named_mine_is_not_taken_for_the_word`,
`a_name_both_providers_have_is_not_picked_between`.

The folder is a named one that is an absolute plain path (`AbsPath`, checked
at the MCP edge: `mcp/dispatch.rs` `folder_arg`; a blank one is refused as missing)
whose text names no network share (Windows; `boundary.rs` `agent_folder`: Tonarius
would connect to the SMB host the caller named and could leak the user's NTLM
credentials to it, B5), or with `"mine"` the caller's own folder or the
worktree its shell is in, that shell folder taken only as a plain absolute
path on no share the caller's folder is not on, before anything there is looked
at; a link in it to a share is not followed. A worktree of the caller's that no helper
works in, or that Git's registration does not confirm, is refused, not passed over for
the folder; whose it is goes by that registration and the resolved places of both, not by
the path's text, except where the worktree is off this computer's disks: one in the
place of the caller's own or of Codex's by its text, or in any such place where the
caller's folder is off them too, is refused (`agents/spawn/folder.rs`
`caller_worktree`, `may_be_own`, `derived_ok`); either way
except Tonarius's data dir and the accounts folder, what is in them and what holds them, an account elsewhere
that a session is still on and the Library's folder, and what is in those, links resolved, as the settings have them at that moment,
checked before the folder's `.git` is read and again on the repository of every linked
worktree the folder lies in, whatever its path and Git's layout, where what the
worktree's files name is enough to refuse, and so is a `.git` or `commondir` that
cannot be read as Git reads it (`checkout.rs` `checkouts`, `agents/admission.rs`
`refuse_tonarius`, `refuse_project`, `agents/spawn/mod.rs`), and again as each
process of the helper's starts.

One place in the accounts is judged by its repository instead: a worktree Codex made,
`<account>/worktrees/<4 hex>/<repo>` and nothing else of that shape or around it, once
Git's whole registration holds, from both sides (`Proof::Holds`). Another
folder takes its own `.git` and the repository's record of it, so an agent that rewrites
the `.git` of the worktree it is in opens no folder but that one; a repository it makes
in there lies in the accounts, and is closed.

Tests:
`a_linked_worktree_is_judged_by_its_repository_wherever_it_lies`,
`a_worktree_is_judged_by_its_repository_in_every_layout_of_git`,
`a_repository_that_is_away_is_judged_by_its_written_path`,
`a_link_is_followed_up_to_a_share_and_no_further`,
`a_git_file_is_read_as_git_reads_it`,
`a_folder_whose_git_file_cannot_be_read_is_closed`,
`a_worktree_made_in_wsl_or_a_container_is_closed_only_for_a_kept_folder` (Windows),
`an_account_a_session_is_on_stays_closed_when_settings_name_another_folder`,
`a_renamed_accounts_worktree_is_refused_with_what_mends_it`,
`a_spawn_is_not_started_afresh_in_a_folder_closed_since`,
`a_worktree_codex_made_in_an_account_is_judged_by_its_project`,
`a_registration_made_from_inside_a_worktree_opens_no_other_folder`,
`accounts_in_the_data_folder_leave_codex_worktrees_open_and_nothing_else`,
`a_callers_own_worktree_is_where_mine_runs_or_the_call_is_refused`,
`a_turn_does_not_start_in_a_worktree_of_a_project_in_the_accounts`,
`a_turn_asks_about_its_folder_again_just_before_the_process`,
`the_kept_folders_are_known_through_a_subst_letter`,
`no_helper_works_in_the_accounts_or_the_library_kept_elsewhere`,
`the_kept_folders_are_known_through_links`,
`the_kept_folders_are_known_in_any_case_and_by_their_short_names`,
`a_root_that_is_away_still_keeps_its_folders`,
`the_kept_folders_are_the_ones_the_settings_name_now`,
`a_spawn_into_the_accounts_or_the_library_is_refused`,
`a_turn_does_not_start_where_the_accounts_or_the_library_are_by_now`. A spawn started afresh after a restart
holds a kept folder other than the caller's own to `agent_folder` again
(`agents/spawn/settle.rs` `named_folder_holds`).

The mode is the one it names, spelled exactly, each part of it, or for a part
given as `"account"` the effective default: the mode its CLI's settings set, else Tonarius's Auto (Claude
Code) or `on-request` in `workspace-write` (Codex), closed where Tonarius cannot
read a Codex layer (B4) (`agents/spawn/background.rs` `background_spec`);
unrestricted only under a caller that is, or on the operator's yes
(`agents/authority.rs` `of_spawn`); a Codex one with the approval named,
`never` or `on-request`, what it asks reaching the sessions above it unless
the reviewer is `auto_review`. A model it names is passed on as given, held to
the characters of a model's name (`model_id`), so that it is no option of the
CLI's. The calling CLI applies its spawn approval policy before the call
reaches the hub (B4). The test-build-only dev caller reaches the hub directly.

Its `constraints` add to the caller's chain only, plain text within 4 KB a
spawn and 16 KB a chain (`agents/spawn/mod.rs` `constraints_for`), and are
told to the helper as instructions: no right comes or goes with them (§6)

### L-S1. Modes as the CLI honors them

A mode holds only as the CLI honors it: Claude Code before 2.1.323 could start
`--permission-mode auto` (which Tonarius spawns and inherits, and starts a chat in
when the person picks Auto) in a mode that allows more where auto mode was
unavailable, and skipped some `lsof` and `rm` prompts; before 2.1.325 some
compound Bash commands ran without asking, a Bash allow rule could run another
program than the one it names, some deny and ask rules missed certain Bash
commands, and zstd-compressed responses were decoded with a security issue
(docs/cli-compatibility.md), so Claude Code's floor (`cli.rs` `floor`) is
2.1.325 and nothing older runs (B7)

### L-S2. Audiences, role layers and constraints

One edited there is the person's, and every session on the account reads it,
whatever its role, until they remove it, as it does one that would not go yet
(a program holding it, a link in its place); the per-chat notice reports how
many skills stay visible past the command-line cap; a session can still read
any of it with its own tools wherever its mode reaches the account or the
library folder. "Send, push or post nothing outward unless asked", "install
nothing and change nothing machine-wide or in your CLI account's folder unless
your task names that change" (the system texts `role-lead`, `role-helper`,
ADR-0026) and a spawn's `constraints` are requests to the model, at memory
level: what stops it is its mode, sandbox and the CLIs' own prompts.

The person may override the role texts (the library's `system/`, B5); a
spawn's `constraints` are text from the calling agent, held to plain text and
4 KB / 16 KB (`agents/spawn` `constraints_for`), passed only down its own
chain and never removed by a later spawn, and told as able only to narrow the
session's other instructions, the stricter applying where they conflict
(`library/role.rs` `CONSTRAINTS_HEADING`, test
`golden_constraints_narrow_the_other_instructions_and_never_outrank_them`): a
lead steered by what it read cannot word its descendants out of the role
texts' or the account's rules, though the model may still weigh them as it
will; a Codex chat's inline `developer_instructions` is held to 24,576
characters of its command line, escaped and quoted (`library/role.rs`
`CODEX_ROLE_MAX`), longer layers going into a private file, and a helper's go
whole in its `app-server` request (B4)
