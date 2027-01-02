# Agents: MCP tools, registry, notifier

Sessions that run sessions. A chat started with **Tonarius tools** gets Tonarius as an
MCP server and can spawn helpers, talk to them, answer what they ask and delete
them. User-facing behavior is in the [user guide](../user-guide/agents-and-tools.md);
decisions in [ADR-0012](../adr/0012-agents-over-mcp-with-notices.md), in
the 2026-11-20 amendment of [ADR-0030](../adr/0030-scope-of-the-native-window.md): Tonarius
ranks none of the CLIs' modes, and in
[ADR-0046](../adr/0046-authority-is-one-bit.md): it tells a session that runs
unrestricted from every other.

## Responsibility

- Serve the MCP tools on the hub and authorize every call.
- Keep lineage (who spawned whom), tokens and rights.
- Track what each caller is owed and deliver it: in a `wait`, a `read`, or a
  notice typed into the caller.
- Type into terminals safely around a person's draft.
- Remember enough across a core restart to tell callers the truth
  ([background helpers](background-helpers.md#outliving-the-core)).

## Key modules

| Path | What it holds |
| --- | --- |
| `hub.rs` | loopback HTTP: `/hook/<chat>/<secret>`, `/mcp` (bearer); a thread per request in bounded lanes (`admit.rs`: 64 connections reading headers, 32 hooks, 128 MCP calls; a full lane answers 503); the POST is authenticated before its body is read; headers get 5 s, bodies 30 s, a hook body 64 KiB, an MCP body 4 MiB |
| `mcp/mod.rs` | JSON-RPC, one message per POST: `initialize` (with `instructions`; protocol `2025-06-18`, `2025-03-26` or `2024-11-05`), `ping`, `tools/list`, `tools/call`, and the notification that cancels a call (a notification gets 202 and no body); `mcp::Call` per call in flight |
| `mcp/tools.rs` | the tools, and which a caller is offered (`offered`): eighteen everywhere, in an environment also `tonarius_file_copy`, on This PC also `tonarius_power_set`, two for Library review, two for Tonarius's settings and `tonarius_question_page_create`; a lead's list leaves out `PERSONS_ONLY` |
| `mcp/args.rs`, `mcp/dispatch.rs`, `mcp/guide.rs` | strict arguments (`arguments_fit`); each call to the agent layer and its log line; the guide by topic (`TOPICS`) |
| `agents/registry.rs` | the `Registry` behind one lock (`reg()`): tokens (by SHA-256), `Known` sessions, lineage, spawns under way, debts, waits, receipts, names, boards, helpers taken over |
| `agents/owed.rs` | answers owed (`Owed`), `hand_over` and its undo |
| `agents/ask.rs` | what a session waits on (`ask_of`), screen recognition of dialogs |
| `agents/read.rs`, `agents/said.rs` | transcripts and rollouts read with a byte cursor; what a session said and how a result puts it (`reply_of`, `report_of`) |
| `agents/stretch.rs` | how much one read of a conversation takes and where it stops ([below](#reading-a-conversation-of-any-length)) |
| `agents/lost.rs` | what never reached a helper |
| `agents/keep.rs` | the room that copies of what sessions said may take on disk |
| `agents/admission.rs` | Tonarius's own admission of text and folders (`refuse_tonarius`, `command_reach`, `plain_text`) |
| `agents/delivery.rs` | `tonarius_session_send`, typing into a chat's terminal (`TypingInto`, `type_text`, the draft put aside) |
| `agents/held.rs` | text held for a person's draft (`hold`, `deliver_held`; past 16 MB held for one chat a send is refused, saying why) and text a core went in the middle of typing (`reconcile_held`) |
| `agents/handover.rs` | a helper the person opens as a chat, handed over for good (`take_over`) |
| `agents/answer.rs`, `wait.rs`, `list.rs` | `tonarius_session_answer`, `tonarius_session_wait`, `tonarius_session_list` |
| `agents/authority.rs` | whether a session runs unrestricted (`lets_itself`), what a spawn comes to (`of_spawn`) and its refusal's words |
| `agents/operator.rs` | a request to the operator, about a helper or a chat's changes to Tonarius's settings: shown in the windows, waited for as long as its clock says (`OPERATOR_WAIT`, and while it is read), answered once |
| `agents/late.rs` | a tool's request to the operator that outlives its call ([below](#requests-that-outlive-their-call)) |
| `agents/escalate.rs` | a helper's permission no session above it may allow, put to the operator as it is held |
| `agents/teardown.rs` | kill, delete, the person's guarded delete (`delete_by_user`, `at_stake`), `reap` (autoDelete), `forget` |
| `agents/question.rs` | what a person's chat's last report asks of them, by its last line ([below](#what-a-report-asks-its-person)) |
| `agents/persist.rs` | ties across cores: a helper's in `helpers.json`, the person's chats' debts, held sends, spawns under way and untold lines in `chat-ties.json` |
| `agents/spawn/` | `tonarius_session_spawn`: `account.rs` (account lists), `background.rs`, `folder.rs` (where the caller works, who else is there), `settle.rs` (spawns that never completed) |
| `agents/notifier/` | the notifier loop; `lines.rs` what a notice says; `usage.rs` quota news |
| `agentlog.rs` | `<data>/agents.jsonl`: a line per spawn and per end |
| `tonarius_guide.md` | the manual `tonarius_guide_get` returns a section at a time, by a fixed topic per tool and `notices`, `restart`, `helpers`, `moving` (`mcp/guide.rs` `TOPICS`; a lead's `moving` is a text of its own, `MOVING_LEAD`), or with no topic the offered topics by section |

## How a session gets Tonarius

Each delegate CLI start reads `Settings::delegate_auto_compact_tokens` before
`background/command.rs` builds its launch. Claude Code gets
`CLAUDE_CODE_AUTO_COMPACT_WINDOW` in its environment, subject to settings-file
`env` overrides. Follow-up turns in the same Claude Code process retain its
launch environment (`background/events.rs`, `LISTEN_MS`). Codex gets
`-c model_auto_compact_token_limit=<n>` on its app-server command line each
turn, including on cold resume. CLI default omits the override. Tonarius records what it
applied and keeps the launch inputs for the estimate in `background/rows.rs`,
which reads token usage from the transcript or rollout. Claude Code's
settings are reread when they change. Codex's `config/read` snapshot
reports the effective limit with launch flags above account and project
config and below legacy managed config. A delegate restored after a core
restart refreshes its snapshot on the next turn. PTY chats, including handed-over delegates, start with
their usual CLI settings.

- **Claude Code:** `--mcp-config <data>/mcp/<chat>.json` with
  `"timeout": 1900000` and header `Bearer ${TONARIUS_MCP_TOKEN}` (the token in the
  environment, never in the file). `--allowedTools` lists the fully qualified
  names from `mcp/tools.rs`, omitting `tonarius_session_spawn` so it follows
  Claude Code's permission mode.
- **Codex:** `-c mcp_servers.tonarius.url=…`, `bearer_token_env_var=TONARIUS_MCP_TOKEN`,
  `tool_timeout_sec=1900`, and `default_tools_approval_mode="approve"`.
  `mcp_servers.tonarius.tools.tonarius_session_spawn.approval_mode="prompt"` lets
  Codex handle spawn approval. Tonarius pre-approves spawn when it passes
  `never` and can rule out managed approval changes. A helper started with
  no named policy saves the policy Codex reports once its first turn starts.
  Any pre-approval based on that saved policy applies only to the resume
  request. A replacement thread prompts and supplies its own policy. The
  app-server relays Tonarius tool approval elicitations and fallback spawn
  questions as permission asks only if Tonarius supplied its server to that
  turn's process. The answer uses the current ask ID and approves only that
  call.
- Tokens are per session and reissued on every spawn. The instruction travels
  in `initialize`; together about 2k tokens once.
- Every session has `TONARIUS_SESSION_ID`; a helper also `TONARIUS_PARENT_ID`. A
  session is told its role at memory level (ADR-0026, [library: role
  layers](library.md#role-layers)): a lead (spawned with `tools`) or a helper
  that its task comes from another agent, to answer it in the language and
  form the task asks for, and what it still owes of the rules written for a
  person's chat: to stop, before its turn ends, the background work it started
  that nothing needs any more, keep each caveat with its claim, send nothing
  outward unasked, and install nothing and change nothing machine-wide or in
  its CLI account's folder unless its task names that change; a lead also that
  it owns what its helpers report and passes its constraints on. Those are
  system texts the person may override (`role-lead`, `role-helper`). Claude
  Code reads them from `hooks/<id>/CLAUDE.md`: a helper as memory of that
  folder (`--add-dir`) at every turn, a chat at the end of its system prompt
  (`--append-system-prompt-file`) at every start;
  Codex in `-c developer_instructions` (a chat) or its thread's
  `developerInstructions` at every turn's `thread/start` or `thread/resume`
  (a helper), after its config stack's own value.
  The library can keep the person's chat's rules from it altogether (an
  entry's audience, [library](library.md#audiences)). Beside the task, a
  one-line note (`note`, one for leads and helpers, `pty::helper_prompt`) says it
  comes from another agent, not a person, after a Claude Code helper's first
  prompt and every Codex one's: a Codex thread may have compacted its task far
  from its developer message. Its tag is `[A note, not part of the task: …]`,
  naming neither Tonarius nor any session. The transcript readers drop the note
  (`without_note`): Tonarius's default and every override note ever served (by
  hash, `<data>/notes-served.json`, the last 64). Slash-command prompts go without.
- **Constraints** (`SpawnParams::constraints`, `spawn::Constraint`): text a
  spawn adds, word for word, to the chain its caller carries (read from the
  caller's registry settings, `constraints_of`); checked as plain text (no
  control characters but line breaks and tabs), at most 4 KB per spawn and
  16 KB per chain. The chain goes on the helper's `Spec` and into its registry
  settings as `"constraints"` (kept across starts, `CORE_SETTINGS`; shown by
  `tonarius_session_get`), never changes after the spawn, and is the last of its
  role layers at every turn, under a heading that lets it only narrow the
  session's other instructions (the stricter applies where they conflict:
  an injected lead's text must not loosen its descendants' rules). Taken
  over as the person's chat, a session drops it with the other helper
  settings (`HELPER_SETTINGS`), so no helper it starts inherits it; a Codex
  thread still carries it (see "Handed over"). Text, not enforcement:
  what a session may do is still its mode's, its CLI's.
- The instruction says the CLIs' own subagents cannot use another provider or
  account, which Tonarius's helpers can: otherwise an orchestrator may reach for
  its own `spawn_agent` for work meant for one of those.
- A helper gets Tonarius's server and none of its account's, unless spawned with
  `connectors: true` (`Spec::connectors`, kept as `connectors` in its settings,
  one of `CORE_SETTINGS`). Claude Code:
  `--strict-mcp-config` (no user, project, plugin or claude.ai server) and a
  settings file (`HelperSettings`) with `disableClaudeAiConnectors` and
  `autoMemoryEnabled: false`, the latter even with `connectors`, and
  `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` in its environment and that file's `env`,
  as an inherited `0` would turn auto-memory on ahead of the setting. Codex:
  the helper's app-server supplies the active layers (`codex/snapshot.rs`
  `helper_mcp`). Tonarius sends `features.apps=false` in the thread request
  and disables each loaded server by name, keeping its own `tonarius` entry
  when the helper has tools. Configured keys of the same name can merge
  with Tonarius's; its `http_headers_helper = "echo {}"` replaces an inherited
  header command, so none runs (F13). The request disables non-library plugins, their skills and
  hooks, and sets `plugins._default` off for unlisted plugins. Server and
  plugin names stay whole even if they contain dots. A failed config read
  ends the turn before the thread opens. A managed layer that sets servers,
  plugins or apps above the thread overrides requires `connectors: true`.
  A chat the window starts is never a helper
  (`ensure_*_session` registers it with no parent), so it keeps its account's
  servers, as one started by hand would.

## Rights

| Tool | May target |
| --- | --- |
| `tonarius_session_list`, `tonarius_session_get` | the caller's own; from a person's chat, with `scope: "all"` every session of this launch, and with `ids` any session's row, as metadata: another's `ask`, `askId` and `task` only with `scope: "all"`. A helper names only itself and its subtree (`ids_in_reach`) |
| `tonarius_run_list` | the caller's spawns and its helpers' (by owner now, else the recorded lineage); everyone's with `scope: "all"`, from a person's chat |
| `tonarius_message_list`, `tonarius_report_get` | its descendants; from a person's chat with `scope: "all"` any session but its own |
| `tonarius_session_send` | its descendants; from a person's chat with `scope: "all"` the person's other chats too, the text opened `[From session <id> via Tonarius]` (`as_sent`), never another's helper (`write_reach`); `interrupt` descendants only; command text (`/`, `!`) only into its own helpers, whatever mode it runs in (`command_reach`) |
| `tonarius_session_wait` | its descendants; from a person's chat with `scope: "all"` any session but its own |
| `tonarius_session_stop`, `tonarius_session_delete` | descendants only, never one the person is opening as a chat (`promoting`) |
| `tonarius_session_answer` to a model's question | its descendants; from a person's chat with `scope: "all"` the person's other chats too, an answer typed in as a message opened as `tonarius_session_send`'s (`answer_message`), never another's helper (`write_reach`) |
| `tonarius_session_answer` with `allow`, or on a CLI's own list | descendants only, whatever mode either runs in |
| `tonarius_session_spawn` | a background helper on the account, in the folder, on the model and in the mode it names ([What a call names](#what-a-call-names)), never in or above the data folder and the accounts folder, nor in the Library's folder (links resolved, a worktree judged by its repository too: [Spawning](#spawning)); what a Codex one asks comes to its caller |
| `tonarius_notification_send`, `tonarius_power_set` | a person's chat only (`persons_chat_only`): a helper's word reaches the person through the chat above it. `tonarius_power_set` works on This PC only: an environment's tool list and guide leave it out (`mcp/tools.rs` `offered`), and a call by name is refused with the reason |
| `tonarius_file_copy` | a person's chat in an environment only: one file for Downloads on This PC or from This PC into the chat's pasted files, on the person's yes to each ([ADR-0051](../adr/0051-files-between-an-environment-and-this-pc.md), [how](docker-environments.md#a-file-copy-to-or-from-this-pc)). Waits as any request that [outlives its call](#requests-that-outlive-their-call) |
| `tonarius_question_page_create` | a person's chat on This PC only, for itself: the page is its own, and its conversation is the hub's record of it ([how](native-window.md#question-pages)) |
| `tonarius_settings_get`, `tonarius_setting_set` | a person's chat on This PC only, while **Let chats read and change Tonarius's settings** is on (`mcp/settings.rs`, `mcp/settings/set.rs`, [ADR-0050](../adr/0050-a-chat-gives-nothing-without-a-click.md)). A call's changes are made all or none, by one write, each against the value the chat read; with one among them that gives anybody more than now, the whole list waits for the operator's yes, whoever calls (`agents/operator.rs` `ask_for_settings`), which is good for the list as it was shown and no other. An open page of the window reads again (`settings://changed`) |

Every descendant is a background helper: a chat the window runs has no parent,
so no agent interrupts, stops, deletes or approves for it.

### What a call names

What decides on whose account, where, with what rights or on whom a call acts is
the caller's to name, and nothing of it is filled in for it. What a schema can say
for both CLIs and every caller is in its `required` (a spawn's `prompt`, `account`,
`folder` and `model`, a chat's `scope` of `tonarius_session_list`); the rest Tonarius checks:

| Call | Named | Checked in |
| --- | --- | --- |
| spawn | Claude Code: `permissionMode`; Codex: `approval`, and `sandbox` unless `readOnly: true` stands for it | `agents/spawn/named.rs` `mode_named` |
| spawn, an account name both providers have | `provider` | `named.rs` `one_provider` |
| wait on `ids` | `mode` | `mcp/args.rs` |
| answer to a helper | `askId`; a chat in a terminal has none to give | `agents/answer.rs` `ask_id_given` |
| list with a `board` | `scope: "all"`: the caller's own are helpers, and on no board | `agents/list.rs` |

- The defaults have words. `"mine"` is the caller's own account and the folder or
  worktree it works in; `"account"` is what the account's and the project's settings
  say, for the model, the effort and each part of the mode. `named` turns them into
  `None` in `SpawnParams`, which is what Tonarius's own code leaves out and what a spawn
  kept over a restart holds, so no word is ever read a second time.
- `None` for the account is the caller's own or a refusal with the reason
  (`own_account`). Tonarius moves a helper to no other account by itself. The caller's
  own is that one by its folder too, the folder on the disk however it is spelled
  (`checkout.rs` `same_place_read`; one that cannot be read is none): after a change
  of the accounts root one of its name there is another account. A spawn started afresh after a restart is held to
  the folder on its record the same way, and one the operator allowed to that of
  their yes (`agents/spawn/mod.rs` `spawn_through`).
- An account really named `mine` is told from the word: `["mine"]` in a list, which
  has names alone, and `"mine"` is refused while it could be either. In a list where
  no account has that name it is refused, not passed over. A folder has to be
  absolute, so `mine` is never one.
- `"account"` has one meaning: what the account's and the project's settings say.
  Where they set none of a mode, the whole mode is Tonarius's own for helpers, and one
  part of a Codex mode Codex's own default (`CodexModes::of`).
- A refusal says what is missing, what to write and which value asks for a default.
  It comes before anything is started, answered or, of a keyed call, kept.
- A key that is another tool's name for an argument (`prompt`, `message`, `account`)
  is refused with the one to use (`named_here`), never taken.
- `Unnamed` tells a refusal of what the caller wrote, logged as its own to read,
  from what stood in its way (settings unread, its account closed or blocked, its
  token ended), logged as a warning.
- What stays optional is in the answer: a spawn returns what Tonarius starts it with
  (`agents/spawn/taken.rs` `Taken`, read off the `Spec` and, for what no flag goes
  for, off the CLI's config, before the CLI is up). `Left` keeps apart a setting no
  file has, one a file has and one Tonarius cannot tell; with a file unread all that is
  left to the files is of the last kind, as `authority.rs` has the mode. Also in an
  answer are a list of `mine` how many sessions the scope left out,
  `tonarius_power_set` the quiet time where it was held to the range, a send that waits
  a `note` that it has arrived.

**A helper reaches only its own subtree**
([ADR-0025](../adr/0025-a-helper-reaches-only-its-own-subtree.md)). Only a
person's chat (`registry.rs` `persons_chat_in`: no parent, not an orphan, not
run in the background; or the dev caller) may say `scope: "all"`, notify the
person or set the PC's power. A helper, a lead with tools included, is refused
`scope: "all"` in every tool (`scope_all_in`, `SCOPE_ALL_REFUSED`), and
`in_scope`, `authorize_view` and `authorize_send` (`beneath`) refuse it any
session not under it, its parent and the person's chats among them, saying
that what is for anyone else goes in its reply. A prompt injected into a
helper deep in a tree stays in that tree.

**Writes into a helper come from above it**
([ADR-0028](../adr/0028-writes-into-a-helper-come-from-above.md)). Text and
answers go into a helper only from its ancestors: its parent, a lead between,
the chat at the top. `registry.rs` `write_reach` decides it, for the tool's
gate (`in_scope`, for the `send to` and `answer` verbs) and for the write
itself (`authorize_send`), and says why it refuses (`WriteRefused`): a
person's chat writing into another's helper (`NotAbove`) hears whose the
helper is, that it may still read and wait on it with `scope: "all"`, and that
the person can move it to that chat in the window; a helper hears
`not_under_you`; a former parent hears the takeover's words. A person's chat
still writes to the person's other chats with `scope: "all"` (R1), and the dev
caller anywhere. A helper with no chat above it (an orphan, one run in the
background with no parent) takes no agent's writes. Whoever writes into a
session is owed its answer, not only its parent: a send or an answer makes a
debt for the caller (`owed.rs` `owe`), and the notice names the session as one
"which you wrote to" (notifier `run`).

Every call's arguments are held to its tool's schema first (`arguments_fit`):
an unknown key is refused naming those the tool takes, a value of the wrong
type or outside its enum is refused, a required one must be there and not
empty; a null counts as left out, and an integer is a whole number from zero
up. `wait` and `delete` need `id` or `ids`, and a wait on `ids` its `mode`. `scope` is checked in
`mcp/dispatch.rs` before the tool runs (`agents::in_scope` for send, answer,
wait and the transcript reads; list, get and the run history check their own);
an unknown session or the caller itself is left to the tool's own refusal.

Tool depth is 1 (a helper's helpers get no tools). A line, a person's chat and
every session under it, has as many places for sessions at work as Settings →
Helpers says (`Settings::max_helpers`, 32 by default, held to 1–64 by
`max_descendants`); see Places below. The full matrix with code references is in the
[threat model](../security/threat-model/authorization.md#5-mcp-authorization-matrix).

**Lineage.** Children outlive their parent (`forget`): each passes to the
parent's own parent; with none it is an orphan (`Known::orphan`, saved in
`Ties`), listed under "Helpers with no chat" (`LooseHelpers`), and joins
`auto`. A helper started without a folder works where its caller does, in the
worktree its CLI made for the caller included (`agents::caller_worktree`: a
read of where the caller works, nothing made). That is a worktree where a CLI puts
them, with links on the way to it and to the caller's folder resolved, that Git's
registration shows to be of the same repository as the folder, which may itself be a
worktree: Claude Code puts its own at the main checkout. The helper works at its
root, wherever in it the caller's shell is, a submodule or a folder Git ignores
included. Where no helper works
in it, or Git's registration does not hold, the call is refused with the reason; the
folder does not stand in for it. Nor does it where the shell is off this computer's
disks (a mapped network drive, or its share by name), in the place of such a worktree by the path as it is
written (`may_be_own`). A shell in another project's worktree, or anywhere
else, leaves the caller its folder. A helper that passes to another
parent (`pass_up`) is told as it next starts.

**Handed over.** A helper the person opens as a chat (`background_promote`,
then the window's `background_promoted`) becomes theirs for good
(`handover::take_over`), in this order:

1. While its record still stands with `promoting` set (no turn starts, sends
   queue, and `authorize` refuses its parent's kill and delete), one hold of
   the registry takes its parent away, every debt anyone was owed by it, its
   seen counts, receipts, delivery floors and breaker counts, its `auto` and
   `borrowed` marks and a helper's settings (`HELPER_SETTINGS`), and records
   `taken_over` (helper → former parent). From then on its former parent's
   send, read and wait are refused as its own (`in_scope`), its kill and delete
   by `authorize`, both with the takeover's words. A `wait` in flight holds to
   its `scope` on every look and before it hands anything over (`wait.rs`), so
   every ancestor's wait without `scope: "all"` ends with nothing of it, and a
   `wait_many` lists it `refused`, with only why (`Waited::refused`); with
   `scope: "all"` it reaches the chat as any of the person's.
2. Then the helper's record is taken (`background_promoted`), with what was
   queued for it and what never reached it, and `drained` moves its count on
   (`handovers`) and clears its debts again: a send whose text went in before
   that checks its debt against the count it took first (`owe_from_at`) and
   registers none, and the notifier drops a notice prepared on a debt gone
   since (`debts_moved`). A notice's delivery and a handover share one
   exclusion per session (notifier `Telling`, `hand_off`): the delivery checks
   its debts under it and holds it until its text is in, the whole handover
   runs under it, so either the notice is in before anything changes hands or
   it finds the handover and goes nowhere. The window's word is acted on once
   (`Entry::handing`); said again, or after the record is gone, it changes
   nothing.
3. Its former parent, each caller with an active or watched debt, and each
   sender of that text gets one line in
   `Registry::news`: its parent that the person took it over and nothing more
   is owed, the others that nothing more is owed by it; each with the file its
   undelivered text is in (`note_file`). `news` is saved in `chat-ties.json`,
   so the line outlives a core; the dev caller's goes to the log.

The helper's own helpers stay its; the chat the person now has owes them
nothing new. A Codex helper's thread keeps the developer message it was
started with (`codex resume` sends no `developer_instructions`), so the same
hold keeps what it carried apart from its settings (`STARTED_WITH`: its role,
its constraints' words), `background_promoted` adds the thread it ran in
(`started_in`), `register` keeps it across starts, and the pane that resumes
that thread says it in `role.layers-kept` (`carried_into`); a new thread
says nothing. A Claude Code session reads its layers at every start, so a
chat's replace a helper's. Its MCP token goes in the same hold: with no
parent its bearer would pass for a person's chat, so whatever kept it (a shell
its turns left, a copy of its environment) is refused from then on, and the
pane that resumes it is registered with a new one (threat model F17). A call it
made before the hold runs on with no rights: the hub holds the token on the
call's thread (`registry::presenting`), and each right is decided by whether
that token still names the caller, under the lock the right is decided under
(`stands`); a cancel finds only the calls its own token made. A row the
window could not make leaves everything as it was.
`agents.jsonl` records the run as ended `taken over by the person`
(`agentlog::TAKEN_OVER`): a history's lineage goes by each link's owner now
while the core knows it, and past a gone link by the spawner its run records,
never past such a run (`mcp/dispatch.rs` `runs_in_scope`).

The helper rows (`background_helpers`) carry `top` (the person's chat the
line hangs from, when there is one) and `watchedBy` (the person's chats with
a `wait` in flight on the helper that are outside its line).

**Deleted.** Every delete of a helper, an agent's, the person's or `reap`'s,
first holds it (`background::claim_delete`): no turn starts and it cannot be
opened as a chat until the delete has removed it or let it be, and an opening
under way refuses the delete. An agent's delete asks `authorize` again under
that hold, so ownership and idleness are what it removes; `remove` refuses a chat the person took over.

### Calls of another session

A CLI can run other sessions beside a chat: Claude Code in the background, Codex
as tasks of its Command Center. A call says where it comes from: Claude Code's
by `?job=` in the MCP URL (`pty/start.rs` `claude_mcp_file`, `hub.rs`
`url_job`), empty in the terminal's own process, Codex's by `threadId` and
`sessionId` in `_meta`, a subagent's `sessionId` being its parent's.
`PtyManager::call_of_another` holds that against the background session the
chat went on in, or the threads opened beside it, as `hook_of_another` does for
hooks. A background session's call for a chat Tonarius has no terminal of is
another's too.

`mcp::handle_in` refuses each such `tools/call` with words for the model, and
passes over a cancel from a background session. Codex's cancels name no
thread; a refused call is answered at once, so another thread has none of its
own to cancel. `initialize`, `tools/list` and `ping` are answered: the
CLI connects as it opens a session, before Claude Code's registry may name it,
and a server that refused then would stay off for good. A chat that lost the
tools so has them back when it is started again.

## Spawning

A model a spawn names goes to either CLI as given, checked only for reading as
a model's name (`agents/spawn/background.rs` `model_id`): which models an
account may run is its CLI's to say. None named, no `--model` goes.
An effort a spawn names goes to either CLI as given, checked only for being
one word ([providers.md](providers.md#defaults)).

No helper works in a folder that Tonarius keeps for itself (`agents/admission.rs`
`refuse_tonarius`). Which one it is decides how far that goes:

| Folder | Refused for a helper | Why |
|---|---|---|
| The data folder | the folder, what is in it, and what holds it | settings, logs, the CLIs Tonarius runs |
| The accounts folder (`accountsRoot`, or the default in Documents) | the folder, what is in it, and what holds it | the accounts' sign-ins |
| An account outside the accounts folder that a session known here is on (`account_paths_of_sessions`) | the account's folder and what is in it | sessions go on in the former accounts folder after Settings names another |
| The Library's folder (`librarySource`, or `library` in the data folder) | the folder and what is in it | its texts reach every session; a person may keep it in a project, so what holds it is open |

Both paths are compared with links, short names and, on Windows, case resolved as far as
the path exists, and the rest as it is written (`place`): a folder whose drive is
away still counts by its written path. Each check looks at them afresh, so a share that
does not answer holds up each start for as long as the system waits for it. The folders are read from the settings at
each check, and settings that were never read refuse. The refusal says which of
them it is and repeats only the path it was given, never the repository's a
worktree leads to.

A linked worktree is judged by its repository too, wherever the worktree lies, as
work in it writes there: every one the folder lies in, by the files Git goes by
(`checkout.rs` `checkouts`). The worktree's `.git` names a folder, `worktrees/<id>` in the
repository; its `commondir` names the repository, and its `gitdir` the worktree
back. The repository is a project's `.git`, a bare one, a submodule's or a separate Git
folder alike. To refuse, it is enough that the named folder or the repository lies in
a closed folder, whether the rest holds or not. A `.git` or `commondir` that
says something but cannot be read as Git reads it (over 1 MiB; on Windows not UTF-8, or `D:x`)
refuses too (`Proof::Unread`); a `.git`
that Git would not take refuses nothing. On Windows a path with a root and no drive, as a
worktree made in WSL or a container has it, is compared by its text alone, on any drive and with
`/mnt/d/` and `/d/` read as `D:\` (`why_on_any_drive`), and refuses on a match. Links on the way are followed one at a time
(`followed`), and nothing off this computer's disks is looked at: a repository on a
share or an absent drive is judged by its path as it is written. Codex puts its
worktrees in the account, at `<account>/worktrees/<4 hex>/<repo>`. A folder in one is
judged by that repository instead of by the accounts folder (or by the data folder,
where that holds the accounts, as in an environment), when it has exactly that
place and the whole registration holds, from both sides (a renamed account leaves Git's
record on the old place, and the refusal names `git worktree repair`); `worktrees` itself, a folder that only looks like
one and everything else of the account stay closed. So does a worktree whose
repository is itself in an account, one made inside a Codex worktree included.

It is asked, in this one way, at the spawn, a spawn started afresh after a restart
included; by `tonarius_account_get`; of the folder a caller's shell is in
(`caller_worktree`); and at the start of every helper turn (`background/run.rs`
`spawn_turn`: before anything of the turn is built, and again before the process),
so a folder chosen in Settings meanwhile counts from the helper's next process. A turn already running goes on, and
a lead kept listening (`events.rs` `keeps_listening`) takes its messages into the process it
has, with no check, for `LISTEN_MS` at most. A turn refused at its start ends as
one that could not start, and its senders get their text back. In an environment
the accounts are in the data folder, and the Library is a working copy that
helpers may edit ([library](library.md#environment-working-copies)), so only the
data folder counts there. What a person starts in the window is not held to this.

Every helper runs in the core (`spawn/background.rs`, [background
helpers](background-helpers.md)); the window takes no part. `spawn` settles the
account, folder and role (`settle_role`; `refuse_tonarius`), records the
spawn on disk (`SpawnUnderWay`), registers the helper with its parent
(`spawn_is` notes its task), starts its first turn and returns its `id` and
`sameFolder` (a count of other live sessions in reach working in the same
directory). Wait uses turn 0 as the initial baseline, which spawn records
on the debt. It returns too what the helper runs on (`Taken`): provider, account,
folder, model, effort, the whole mode and `autoDelete`. An account
list adds `accountChoice`, and a mode with a part left to the settings
its source in `modeFrom`. That one covers a mode named in part, `closed` only where
Tonarius passes something narrower for it; the `modeFrom` in the
helper's own settings is there only where the spawn named none of it, as
`authority.rs` goes by. A Codex spawn also returns
`skippedProjectHooks` when its first launch finds project hook declarations
without a grant. Each skipped handler has an event, a command and a
`reason`. Inspection failures carry only a reason. The same list in
`tonarius_session_get` settings reflects the latest launch. For
`folder outside codexTrustedRoots`, start the helper in a folder inside
a trusted root. For `.codex directory outside codexTrustedRoots`, check
the hook source in the main checkout. Tonarius refreshes grants under trusted
roots and in account-trusted projects at each start by default. Skips
include `project layer not trusted by Codex` and `hook launch state exceeds
8192 bytes`. With `trustCodexHooks` off, the
original grants under Settings roots limit later starts. Other reasons are
`added after the session started` and `changed since the session started`.
When the initial size omissions exceeded the pin's record, an unknown
handler gets `not granted at session start (launch state limit reached)`.
For both CLIs `skippedLibraryHooks` names each hook of the Library that is
ticked for the account and does not run, with a `reason` that holds no path
([Hooks](library.md#hooks)).
Tonarius makes and removes no worktree
([ADR-0030](../adr/0030-scope-of-the-native-window.md)): a caller that wants isolation
makes one with `git worktree add` and passes it as `folder`, and `tonarius_session_spawn`
refuses a `worktree` argument saying so (`mcp/args.rs` `worktree_instead`).

**Places.** The cap is the line's, on its helpers at work, and it is
checked in one place: where a helper's turn is claimed, under the helpers'
own lock (`background/places.rs`, `room_for_turn`, `claim_queued`). A line is
its top (a person's chat, or a helper with no parent) and every helper below
it by `Spec::parent`. A place is taken by a helper with a turn claimed or
running (`Entry::run`: its record's `running` or `asking`), and by a spawn
under way (`promise_place`); each session counts once, as its spawn's
promise is taken over by its first turn in the hold that makes the helper
(`start_on`). A helper between turns takes none, whatever its turns left
running (shells, a job that would not list): those hold no PC either
([ADR-0044](../adr/0044-the-cli-says-what-holds-the-pc.md)), and no turn of its CLI runs. A Claude Code lead whose CLI
stays up past its answer for its background tasks keeps its run, and its
place, until that process goes: its background subagents are model work,
and the turns its CLI starts by itself at a task's end pass no check of
Tonarius's. Every descendant is a background helper, so a session with no
helper record yet is one being spawned, which its promise covers.

Every claim passes the check: a send to an idle helper (`place`), the next
turn on what was queued as a turn ends (`turn_over`), what waited behind a
stop between turns (`end_left_marked`) or a hold (`go_on`: an opening refused or a power-off called off), an interrupt of an idle helper,
and a turn a core's going cut short, resumed after a restart (`resume`) by
the number of places the settings say then. With no place free the turn is
not refused: its text stays queued, the helper is marked waiting
(`Entry::waits_since`, in the order marks are given), and a send says so
(`Placed::Waits`, `waitsForPlace`), its answer still the next turn's end.
Turns waiting start in that order, line by line, as places free: `wake`, on
every `changed` (a turn's end, a delete, a stop), a
spawn's place given back and a change to the number of places, runs `go_on`
for each waiting turn that has a place, on a thread of its own, one pass at a
time. A turn that has waited longer is ahead of one asked for later, a spawn
included: a spawn is refused while the turns at work, the spawns under way
and the turns waiting fill the line. The exception, by design: a turn on
Tonarius's own text (a notice or a wake, `Queued::from` none: a helper's answer,
a question it asks) starts past the limit, as a lead whose line is full of
its own helpers would otherwise never hear them.

A spawn is refused early, before folders and logins are read (`room_now`),
and again where its place is promised (`SpawnUnderWay::begin`); the agents'
layer reads the lines off its own lock (`background::lines`), as the helpers'
lock is never taken under the registry's. `places` (`Places`, from
`tonarius_session_get` with `include: ["places"]`) is `inUse` (helpers at work and spawns
under way on the caller's line) of `of`, `underYou` (those under the caller
itself, and its spawns) and `waiting` (turns waiting for a place). A refusal
says what takes a place, the spawns under way and turns waiting, and names
the caller's own at work, to wait for or stop (`free_first`); below the top
it says the rest are the top chat's to free, and the top chat hears it
(`refused_a_place`, kept in `Registry::places_refused`): one line per burst
of refusals, riding its next notice or going alone after `RIDE_MAX_MS` as
other riders do (`riders_go`), cleared once that notice is in
(`places_told`); a refusal after that starts a new line. The
number of helpers a line keeps between turns is not capped: each is a
registry entry and its files, with no CLI process (but what its turns left
running, which `tonarius_session_stop` ends).

**Mode left to the account.** With `"account"` for `permissionMode` (Claude Code) or for
`approval` and `sandbox`, and no `approvalsReviewer` (Codex), a mode in the CLI's config gets no mode
override (`background_spec`, `Spec::own_mode`, `settings.modeFrom: "cli"`).
Otherwise Tonarius passes Claude Code `--permission-mode auto`, or Codex
`on-request`, `workspace-write` and the reviewer `user`
(`codex/defaults.rs` `HELPER_APPROVAL`, `HELPER_REVIEWER`; `modeFrom:
"tonarius"`). An unreadable or unsupported
Codex layer still takes precedence and gets `on-request` and `read-only`
(`modeFrom: "closed"`). A mode named is validated, and compared with the
caller's by one bit alone ([Authority](#authority)). `CodexModes::of` refuses
`auto-review` and `read-only-net`, which are no words of Codex's, with the settings to
pass instead; in the registry a session's modes are the CLI's keys and words,
null where they are left to it (`codex/defaults.rs` `mode_settings`).
Codex approval requests
come to the caller as held asks, except when a reviewer model answers them
([background helpers](background-helpers.md#asks)).

`account` may be a list of one provider's accounts: the first signed in with
every window under 95%, else the one with most room; `accountChoice` says why.
Only the windows the provider reported count, whatever their name: one it did
not send is neither room nor full, and an account with none at all is taken
like one whose usage is unknown.
`readOnly: true` takes Edit, Write and NotebookEdit from Claude Code (whose Bash
can still write) and puts Codex in `read-only` (with `networkEnabled`, its
network on); it is refused with Claude Code's `acceptEdits` or any other
Codex sandbox named (`agents/spawn/role.rs`). Claude's
"read-only" is a list of tools, not an OS sandbox: Tonarius never confines Claude
Code, and a session is held only by its permission mode and its rules, unless
its user turns on Claude's own sandbox (none on native Windows).

A session cannot drive the core: nothing in `<data>/core/` lets anyone in, and
the core refuses a client its OS marks confined, Codex's sandbox among them
(threat model F3, [ADR-0021](../adr/0021-core-endpoint-by-os-identity.md)).
`core/` is still kept from sessions where the CLI can say so, a second wall
(off Windows the core's socket is there):
- Claude Code: every settings file Tonarius writes (`claude_settings`) denies
  `Read(//<core>/**)` to its file tools (`claude_read_deny`; a Windows drive
  as `//e/…`). A rule, not a sandbox: Bash, where it runs unasked, reads
  anything.
- Codex off Windows: `read-only`, with or without its network, runs under a profile of
  Tonarius's, named afresh at every start, that extends `:read-only` and denies
  `core/` (`codex/launch.rs` `denies_core`, `profile_args`), the path in the
  TOML value so its dots survive Codex's `-c` key split. `workspace-write`
  stays Codex's own mode, as `:workspace` drops an
  account's `[sandbox_workspace_write]` roots and network.
- Codex on Windows: no deny. The unelevated sandbox refuses every command
  under a profile with one; its restricted token is refused the core's pipe
  by the pipe's DACL.
`agent: "<name>"` is Claude Code's `--agent`; Codex refuses it.

## Authority

A session is unrestricted in Claude Code's `bypassPermissions`, or in Codex's
sandbox `danger-full-access`, whatever its approval. Every other mode is
held, and held modes are not compared
([ADR-0046](../adr/0046-authority-is-one-bit.md)).

- **The say.** `Registry::standing` holds one flag per launch (`Standing`),
  and `lets_itself(caller)` hands it out while it is up. A chat's is set as it
  registers, from the bit its start wrote into its settings
  (`authority::UNRESTRICTED`; `claude_chat`, `codex_chat` from the launch
  flags, or from the config where the mode is the CLI's own);
  `tonarius_session_get` leaves the key out. A helper's is down at each turn's
  start (`turn_starts`) and goes up only as its CLI reports, at the opening
  of that turn, that it runs unrestricted, and it was let to
  (`background/events.rs` `runs_in`). `revoke` drops a session's tokens and
  takes the flag down for good: at an exit, a replacement, a hand-over and
  `forget`.
- **A chat that moves.** Claude Code's hooks carry `permission_mode`. One
  other than `bypassPermissions` takes the chat's bit for the rest of its
  launch (`chat_reports`), and with it the say of every helper that runs on its
  leave (`leave_lost`); so does a launch in a held mode after one that was not.
  None gives it, and a subagent's hook is passed over. Codex's name its
  approval alone, which has no part in the bit.
- **A chat back from another core** is saved with its settings while a helper
  of its may run unrestricted (`agents/persist.rs` `chats_now`), and its saved
  bit gives nothing while it is `Known::waiting`. Its start reads the bit
  afresh, and settles it where the mode is on the command line
  (`passes_its_mode`; always for Codex).
- **A Codex chat resumed with no sandbox passed** comes back in the one saved
  with its thread. `codex_resumes_held` asks the rollout for it
  (`codex/environment.rs` `own_sandbox`, the answer the environments' preflight
  goes by): a narrower one makes the launch held, and one Tonarius cannot tell
  leaves the config's word, since no hook would ever clear the doubt.
- **A chat resumed in the mode of Claude Code's own settings**, in this core
  or another, may come back in the mode it was left in instead. `pty/start.rs`
  asks its transcript (`resumes_by_settings`: the last `permission-mode` entry
  is `bypassPermissions` or `default`), before `register` takes the lock, in
  the last 8 MB and for 2 s at most (`last_permission_mode`). Borne out, the
  launch settles it. Otherwise, and whenever the last hook heard from the chat
  named another mode (`REPORTED_OTHER`, saved with its settings), it is
  `Registry::unproven` until a hook reports `bypassPermissions`, and
  `lets_itself` is no for it.
- **What a helper would run in** (`unrestricted_child`): the named mode, else
  the config's. `claude/defaults.rs` `configured_mode` and `codex/defaults.rs`
  `reach` read the layers for this one question. A file that will not read and
  a value Tonarius does not know count as unrestricted, also where New chat shows
  the mode of the file below it. A project's own
  `bypassPermissions` or `auto` does not: Claude Code ignores both there and
  goes by the account's mode (`claude/defaults.rs` `in_force`). For Codex a named approval
  or sandbox beats every layer but the managed ones, and a layer Codex may
  distrust adds to what it might be without settling it. For a chat, as a
  parent, the same doubt counts as held.
- **A spawn** (`spawn_through`) asks `of_spawn` once its account and folder are
  settled and before anything is recorded or started. One that needs the
  operator stops with what they are to be asked (`Asked`: both modes with
  their origin, the account, the folder). `once_allowed` puts it to them
  and, on a yes, runs the spawn again from the top, which has to come to the
  same `Asked`: a config, an account or a folder that changed meanwhile is
  refused. A spawn started afresh after a core restart asks again. The folder
  of the second run is the one shown, wherever the caller works by then.
- **An ask nobody above may allow** (`escalate.rs`): each permission a
  helper's CLI holds is watched from then on (`watch`, called in
  `background/run.rs`). With no live session above that may allow and was told
  of the ask, it goes to the operator at once. `Registry::asks_told` says who
  was told and when: by a notice that went in, or a `wait` that came back with
  the ask. One that was has it to itself for 30 s while idle and for 120 s in
  all; one about to hear (a `wait` out, a notice due while it is idle, or one that
  is going in) gets 12 s to (`Times`). A notice's turn begins before Tonarius knows that
  its text went in, and only then is the session told, so the notifier says for that
  long which ask is on its way (`Registry::asks_going`, `Going`). A look (`above`)
  therefore reads what the session does first and the registry after. One busy with an
  earlier turn is not about to hear. A notice tells as it is taken for the session,
  typed or queued, whatever became of its debt meanwhile (`finish_notice`): when a
  queued one is read, nothing says for sure (a stop drops it, a CLI may take it on
  stdin within its turn). The cost: behind a long turn on something else, the
  operator is asked up to 120 s later. Notices go into Claude Code and Codex, chats
  and leads, by this one path. Whatever that adds up to, it goes to the operator once only
  their own time is left of the 30 minutes the CLI holds it (`last_call`), and
  a request for it ends 5 s before that (`ends`, `background::ask_until`). The
  answer goes to the helper itself: a yes, or a no with why.
- **An answer** (`answer_asking`): `allow: true` on a permission of an own
  background helper needs `lets_itself(caller)`, whose flag `may_allow` reads
  again under the helpers' lock as the answer lands. Any other caller's joins
  the request that is up for the ask, or puts it up, and waits for its end
  (`operator.rs` `settle`, one request per ask). A yes to one it put up itself
  goes to the helper through `Ticket::act`, its standing and that the helper is
  still under it asked in the hold of the registry it is passed on in
  (`pass_on`, `background::allow_checked`); where that fails, the watcher asks
  again. `allow: false` settles the
  ask and so takes the request back. A canceled call or a caller that no
  longer stands leaves the ask to its watcher.
- **Later turns.** `Spec::unrestricted` holds what the spawn settled, and
  `Spec::operator_under` the parent under which the operator said yes. Before
  each turn `hold_to_parent` asks whether that leave still holds
  (`still_allowed`, up through the parents). On `Leave::No` the helper starts in
  the CLI's own Auto from then on (`background::start_held`). On
  `Leave::NotYet` (a chat above is waiting, unproven or not yet known again, or
  a helper above has not run in its own mode since) it does so too, but its
  mode is put by in `Spec::kept`, saved with it, and `let_again` brings it back
  at the first turn that finds `Leave::Yes`. Either way its parent gets a line
  of news, once. `resume_stopped` waits for a `NotYet` to settle, at most
  `PARENT_WAIT` (60 s); meanwhile no notice and no `tonarius_session_wait` tells
  the turn as cut short (`background::resume_waits`). A hand-over that leaves a running helper without leave takes
  its say at once (`parent_changed`); the turn itself goes on. A turn whose
  CLI says it runs unrestricted without leave is ended (`runs_in`): Claude
  Code by the `permissionMode` of its `init`, Codex by the `sandbox` of its
  opened thread, before `turn/start`. A thread on a permission profile of
  Tonarius's goes by that profile. A helper whose record says nothing of leave is left alone.
- **The request** (`operator.rs`) carries all a yes covers as `details`, name
  and value: `background/ask.rs` `covered` for a Claude Code tool's input and
  what `background/appserver.rs` keeps of a Codex request (its own `cwd`, the
  patch, an MCP call's arguments). `reach` says how far the yes goes, by the
  answer Tonarius gives the CLI: `once`, `turn` (Codex's
  `item/permissions/requestApproval`), `planOver` (`ExitPlanMode`) or `helper`
  (a spawn). One past `WHOLE_MAX` (192 KB) or of more parts than the guest link
  carries (`guest_wire::event_fits`), one whose CLI did not say what it covers,
  and a file change with a `grantRoot`, are a no without being shown
  (`Verdict::Unshown`). It goes out as the
  event `helper-approval://ask` with its id, the time left and the question,
  to every window, to one that connects later as well (`show_open`), and is
  taken back with the id alone. The answer is the window command
  `helper_approval_answer`, taken once.
  Its time is a `Clock` (window crate `reading.rs`, which the window goes by too):
  `OPERATOR_WAIT` (120 s), stopped by each `helper_approval_reading`, the window's
  word that the person did something in the dialog. `IDLE` (2 minutes) after the last
  it runs on from what was left, `LEAST` (30 s) at least, and it is over `LONGEST`
  (25 minutes) after the request was put up, or by `ends` where a helper's ask ends
  sooner. The answer has the time there is then. A request that went with its call
  while its ask still stood is kept in mind (`leave_off`), and the next one about the
  same ask goes on with its clock (`clock_for`). The wait is on the thread of the
  tool's request ([below](#requests-that-outlive-their-call)) or the watcher's,
  with no lock held and outside power admission. A
  chat's changes to Tonarius's settings go the same way as `changes`, in place of
  `details`: from This PC's core alone, one list of a chat at a time. A
  session may have 4 open and a core 16; past that a spawn is refused unseen
  and a watched ask waits for room, 120 s at most, then is denied. Each core counts its own, a Docker
  environment's apart from This PC's. With no window process This PC's core
  raises the desktop notification itself. A guest core has no desktop: its
  requests are told and shown only by a window attached to it, and without
  one the wait runs out, a no.

### Requests that outlive their call

`agents/late.rs` ([ADR-0053](../adr/0053-a-request-outlives-its-call.md)) runs
what a tool asks the operator for in a thread of its own. A tool calls
`late::run(caller, Asking { tool, called, print }, &call, work)`: `called` is
what a notice names the request by, `print` what an equal one is known by, and
`work` gets a `Ticket`. It asks with `still` going by `ticket.stands()`, hands
the answer to `ticket.heard`, and does the thing in `ticket.act`, which runs at
most once. The spawn, the answer, the settings tool and the file copy go this
way. So does `tonarius_library_incoming_decide`, for the outcome alone: the person's click
in Library Review does the thing, and its thread waits for that and calls `ticket.did`
in place of `act` ([Library](library.md#environment-working-copies)).

- **The record** (`Registry::late`) holds the session, how often it had changed
  hands and how far the request is. The thread presents it in place of a token
  (`registry::By::Request`), so `stands` and all that goes by it ask `fallen`:
  the session is there, has Tonarius's tools, was not handed over and was not
  stopped since. `run` takes no caller without proof of its own (`proven`).
- **The call** waits `QUICK` (20 s). `let_go` and `finish` each take the
  registry's lock: whichever comes first decides whether the call has the
  outcome or a line in `Registry::news`, the notice. A call that is let go is
  committed, so a later cancel does nothing; one canceled while it waits takes
  the request back. A cancel that crosses the response brings the notice too,
  and so does an outcome for a call whose token is gone by then (`heard_out`):
  its CLI ended or was started again, and nobody reads the result.
  The dev caller, which has no terminal, waits to the end.
- **An equal request** while one waits returns `already: true` and asks nobody
  (`joined`). If the first is then canceled, a notice says that nothing was
  done. One being taken back is not joined: the new one waits until its thread
  has seen so, half a second at most, and asks anew (`winds_up`).
- **A keyed call** that returned `asked` keeps its slot (`dispatch.rs`
  `key_waits`). Its retry gets the outcome once there is one (`settle_asked`)
  if that was the person's: done on their yes, a no, no answer. So it is where
  the call itself has the outcome (`Call::keeps_its_result`). Any other failure
  frees the key.
- **A fault** (a panic) in the work ends the request all the same. Before
  `act` nothing was done. In it Tonarius cannot tell, and says what to check; the
  key is kept. Work that ends without knowing says so itself (`Ticket::unsure`:
  a file copy whose link went after its last piece), in its own words.
- **Limits**: `PER_CALLER` and `IN_ALL` count records as well as questions.
- **Not idle**: a session with a record reads `background`
  (`waits_on_helpers`), its notices carry
  `[a request of its own waits for the user]`, `reap` leaves it, and
  `late::open` holds the core's idle exit, `Welcome.sessions`, a replacement
  and the power rule. `tonarius_session_stop` takes its requests back, but for one
  that is being done, and says how many (`requestsTakenBack`); so does the
  window's Stop (`teardown::stop_by_user`). Both look again once the turn is
  killed (`halt`), and from there on that turn can ask nothing. A stopped
  session gets no notice of them, which would start it again. What came of one
  that was being done, was done and yet to be said, or was done by the person's own
  click just as the stop came, is kept
  (`Registry::halted`, saved in `chat-ties.json`) and goes in with the text of
  the helper's next turn, whoever writes it (`with_unheard`), and is let go once the
  CLI says that it took that text (`heard`). A turn that dies before, or a core
  that goes, leaves it for the turn after, so it can be told twice but not lost;
  beside a command to
  the CLI, or in a helper opened as a chat since, it comes in a notice after that
  turn. A delete drops them with the session. A CLI
  that ends by itself, an interrupt and a chat left closed leave them open.
- **A core restart**: `chat-ties.json` has each record, with `acting` written
  before the thing begins. The next core tells the session that nothing was
  done, or what to check (`cut_off`). A spawn that has its own record there by
  then is told by that one alone.

## State and asks

Tool answers carry one `state` (`state_of`: `working`, `waiting`, `question`,
`background`, `idle`, `starting`, `exited`), read off the session's lifecycle
record ([power and lifecycle](power-and-lifecycle.md#the-lifecycle-record);
a record not known yet reads `working`), and an `ask` (`ask_of`): a
background helper's held call; for Claude Code the tool its hooks name
(`PreToolUse` for `AskUserQuestion`, `PermissionRequest`), else a held tool call
in the transcript; for Codex the rollout's open question or an approval its
screen shows (`codex_command_on`): the dialog is found by its last `1. ` row
that has a `2. ` row below it, and its command by the `$ ` row right under the
heading "Would you like to run the following command?", read down to those
options, so a `1. ` line of the command (a heredoc's) does not end it and an
earlier `$ ` row on the screen does not start it. A command the screen does
not hold whole (its end not drawn, its start off the top, two dialogs on it)
says so in the detail, in square brackets.

A permission's `detail` is the one input field that says what the tool would
do (a command, a path, a URL), whole up to `DETAIL_MAX` (8 KB), past it cut on
a character's boundary and ending in `… [N more characters cut]`, with the
count also in `detailCut` (absent when whole, so a command that itself ends in
such words is told from a cut one) (`Ask::permission`, for both CLIs): a
parent allows what it reads there, so it is never cut without a mark. It is
one field, not the input: a `Write`'s content, a `Task`'s prompt and an MCP
tool's other arguments are not in it. The notice line (`Ask::line`) quotes 200
characters of it, each line's whitespace runs made one space and each line
break shown as `⏎`, and marks a longer one
`[shortened; tonarius_session_get's ask.detail has it whole]`. Invisible
characters that are not whitespace (zero-width ones, a braille blank) are not
collapsed, so padding made of them can still push the end out of the 200; the
mark is there then too. Where Claude Code
says who made the call, `source` names it: `{by: "session"}`, or
`{by: "subagent", agentId, agentType}` for a native subagent whose call the
session's own transcript does not hold. A terminal's comes from the
`PermissionRequest` hook's `agent_id` / `agent_type`; a background helper's
ask on its stdout (`can_use_tool`) names only its `tool_use_id`, matched to the stream
message that made the call (`background::events::made_calls`), whichever comes
in first. A Codex screen names nobody.

A helper's ask is answered on its record (`background::answer`), checked against
the very ask it lands on; asks carry an opaque `id`, which `tonarius_session_answer` takes
as `askId`. In a chat's terminal (`scope: "all"`) only a question its model
asked is answered, as keys: an option is arrows down and Enter, free text in the
row after the options, several Claude Code questions end on a review Enter
submits; an async question is answered by a message. A permission there is the
person's. `send` into a session on a blocking dialog refuses.

## Reading and waiting

- `read` comes from the transcript (Claude Code: user/assistant without
  `tool_result`; Codex: `response_item` messages) with a byte cursor over whole
  lines. Held to one answer's size (below): from `since` it keeps the oldest
  messages that fit and moves the cursor to where they end; with `last` the
  newest, and `restSince` is where the ones left out begin; `rest` counts them.
  A message with no room by itself is cut and names a file with the whole.
- **Every answer is held to 30,000 bytes** (`mcp/size.rs` `ANSWER`), as Codex
  keeps 10,000 tokens of a result, at four bytes each, and cuts out its middle,
  and Claude Code puts one past 25,000 tokens or 50,000 characters in a file
  ([CLI compatibility](../cli-compatibility.md)). Counted is the text the CLI is
  handed: the JSON with its escapes, in bytes, and the screens beside it. A tool
  with a cursor ends its page there (`read`, `tonarius_session_list`). All others
  pass `size::answered` on the way out: screens keep their last lines and
  replies their start, sharing the room; a wait on several keeps each session's
  row and takes what is long out of it (`rows`); then the longest field goes, a
  list down to the rows that fit and anything else entirely, since a Library text
  that ends early could be written back as the whole. `leftOut` counts what is
  missing by field. The whole is in a private file beside the notices' answers to
  the caller (`said::note_file`), which the answer names; where none can be written, a cut
  reply names `tonarius_message_list`. An error is held to 8,000 bytes,
  as Claude Code keeps 5,000 characters of each end of one over some 11,000.
  `tonarius_settings_get` counts what it leaves out and writes no file (ADR-0050).
- `screen` is the pty's output drawn by `vt100` at the pty's size, the
  terminal kept per session (`pty::Drawn`): the last 40 lines a person would
  see.
- `wait(turn_done)` counts turn ends (the record's `turnsEnded`, `activity::Life`) and
  returns everything said past the debt's transcript offset, report first.
  `wait_many` (`ids`,
  `mode: any|all`) is one `wait` per id on its own thread, at most 16 distinct
  ids. A wait lasts `timeoutSec`, 600 s unless set, held to 1 to 1,800 s.
- `send` waits up to 12 s after Enter for a turn to begin.
- `requestKey` (spawn, send, delete; at most 128 characters): the core keeps a
  finished call's result for up to an hour (64 keys a caller, 1,024 in all,
  16 KiB a result and 2 MiB in all, past which only the outcome), by caller,
  handover generation, tool and key; the same call again gets that result,
  other arguments under the key or a call still running are refused, and a
  failure frees the key, but for the person's no
  ([requests](#requests-that-outlive-their-call)). A core restart forgets them (`mcp/dispatch.rs`
  `keyed`).
- `read` and `wait` follow a session onto a new transcript: what is owed is read
  from the start of a fresh one or the end of one gone back to (`read.rs`
  `moved_to`; Claude Code's `/clear` and `/resume`, Codex's `/new` and the like).
- `read` and `wait` on timeout return `starting` for a session that has not drawn
  yet. A chat's CLI started again after a restart is as blank, however far its
  count has gone (`still_starting` goes by this process's turns), and for its
  first minute a notice waits for its prompt too (`drawn_for_notice`).
- `wait(turn_done)` on a helper stopped on a prompt returns `waiting` with the
  screen, since the turn will not end; for 8 s after a `send` from the same
  caller into it the prompt counts as answered.
- A `wait` on a session with the caller's text held waits for it to go in and
  then for the turn it starts, not the `afterTurn` given (`Owed::late`); a session
  that exits first is announced as such (`Owed::lost`).
- The window sends chat names and boards as `chat_names` when they change and
  when it joins a new core. `tonarius_session_list` uses them; the log has only those
  a person chose (`given`). Each target's workspace tells its own core about its
  own chats, so an environment's core knows their boards and no others.
- Boards are 1 to 5 in the tools, 0 to 4 in `chat_names`. The `board` filter
  takes `"mine"` for the caller's own.
  A row has `board` with `scope: "all"` only, `tonarius_session_get` always, both for
  chats alone: a helper has no row in the window, and giving it its chat's
  board would name sessions the filter does not find. A lead is offered no
  `board`, as it reaches no chat.
- Session get returns `task` and on request `Signs` (turn start, last activity, model, `context` via
  `Context::of`), `leftRunning`, `deletesInMin` and `settings`. Codex's model is
  the rollout's `turn_context` of a turn its model actually answered.
  `defaults` per account come from `claude::defaults::flags` /
  `codex::defaults::helper_defaults`; `usage` is what the window last sent
  (`account_usage`): the core never calls the limits endpoints for agents.
  Each send is numbered by its window's run (`sender`, `seq`), as the
  window's calls may reach the core out of order; one older than the last
  taken from that sender is dropped (a count per sender). Whichever window
  sent it, the sends are merged per account (`merged`): the reading taken
  later (`takenAt`) stands, and an account a send has with no time (a window
  just started, nothing read yet) or leaves out keeps a dated reading held,
  unless the window says it was just made (`made`: made again at its name,
  it keeps nothing of the last one's) or it is no longer an account (the
  accounts listed as the send is taken; where they cannot be read, none left
  out is kept). An account whose usage was refused is sent with `old: true`,
  which a reading held over it takes too: `tonarius_account_list` passes it on, a
  choice from a list says `(old)` after such a figure, and a quota notice
  `old figure`.

## Debts: what a caller is owed

A helper does not report on itself. `spawn`, `send` and `answer` record an
`Owed` (caller, session): `turnsEnded` at the time and the transcript offset
before the text went in (0 for a spawn). Asked again while a debt is open, the
caller is owed both (`min` offset, new baseline).

Invariants:

- Only an outcome that carries the answer settles a debt: a `wait` ending
  `turn_done` past the baseline, or a `read` that began at or before the
  offset, returned everything uncut, ends on an assistant message, and found
  the session idle with nothing of its own running. A timeout only restarts the
  autoDelete clock (`looked`).
- Text typed into a chat's terminal mid-turn may join that turn or start the
  next, so a `queued` debt counts a turn end only once no turn has begun 8 s
  later (`QUEUED_GRACE_MS`, `queue_settled`).
- Every debt has a revision (`Owed::rev`); `take_debt` looks and takes in one
  hold of the lock, and `settle_told` and `job_done` go by the revision.
- Each tool call has an `mcp::Call` whose fate is decided once by
  `compare_exchange`: Running→Committed when `wait`/`read` hands the answer
  over (`hand_over` returns an undo), Running→Canceled on cancel. A cancel that
  crosses the response (an answered call stays findable for 10 s,
  `LATE_CANCEL`) runs the undo. A cancel never loses the answer; at worst it
  arrives twice.
- A `wait` its caller lets go hands nothing over: the MCP cancel notification,
  the caller's session gone, or for a Codex caller its turn over with no other
  begun for 8 s (`LET_GO_MS`).
- `wait_many`: finished ones stay owed and reserved from the notice
  (`reserved`) until the response; a cancel undoes them together except an
  answer a later call delivered (`receipts`). Partial responses retain
  separate receipts for the request IDs each collected.

## Session tool results

`tonarius_session_list` returns `me` and rows with `id`, `name`, `state`, `turnsEnded`
and `askId` when available. `parent` names an owner other than the caller.
The page includes `nextCursor` and unknown IDs when applicable.
After the registry filters, `q` also searches CLI session IDs for a
prefix of 8 to 36 hex digits and dashes. All matches go through the
state filter before paging. CLI ID comparisons ignore ASCII case.

For the singular `id` of get, send, message list, report get and wait,
`mcp/dispatch.rs` keeps an exact Tonarius ID or resolves a full 36-character
CLI ID once per call. Several matches in reach are an error. The log
records the Tonarius ID even on a keyed send's replay.
`agents/list.rs` reads the current ID as diagnostics does, from
the background session, Claude Code's live registry or the name of Codex's
rollout. This happens outside the agent registry lock. After a Codex
thread switch the old rollout still tracks the transcript. The chat
has no CLI ID for lookup until the new thread has a rollout. A subagent
view keeps the chat's ID only when the subagent names that thread as its
parent. When Claude Code announces a switch in `SessionStart`, lookup
waits for the live registry to confirm the announced ID.
The tool works with the resulting Tonarius ID
throughout, including a wait's scope checks and a report acknowledgment.

`tonarius_session_get` returns identity, a chat's board, state, `turnsEnded`, and the caller-visible
task and full ask. `include` requests extra fields by group. `settings` adds
effective settings, `paths` adds folder, cwd and transcript, `diagnostics` adds
session IDs and version, activity, context, background work and
the auto-delete countdown, and `places` shows the caller's line capacity.
All groups use the same session reach checks.

## The notifier

A thread looks at debts every 2 s. When the caller is between turns on two
looks in a row (idle, not starting, not typed into for 20 s) it types one line
`[Tonarius notice, not typed by the user] …` with Enter: the helper finished a
turn, stopped on a prompt (once per stop) or exited.

- The answer is everything said past the debt's offset (`replies_since`),
  written to `<data>/agents/<reader>/<id>-<sha256, 128 bits>.md` (the caller's
  folder, `notes_of`; the helper's id; named by content),
  report first (`report_of`: the longest message of the last turn, or with every
  one under 400 characters the last; when that short turn is one the CLI started
  by itself (`Said::by_cli`, a background job's end), the longest message of the
  latest turn before it that wrote one of 400 or more (`Said::starts`)), then the last, then the rest. The notice quotes about
  150 characters of the report's first line (`opening_line`) on successful
  turns. `Report <path>:1–N` locates the report (`report_span`). Short replies
  are quoted whole. A notice gives one request's number and key or the count
  and latest number and key for several. Matched replies still have separate
  `Re request N` sections in the file, newest first.
  `tonarius_report_get` (`read::report_get`) gives that report alone, from `since`,
  else the debt's offset, else the transcript's start, with `rest` and a file of
  the whole; it starts the autoDelete count over (`looked`), and with `ack` a
  report of all of an owed answer, its turn over, hands it over as a whole read
  does (`hand_over`, undone by a cancel); else nothing. It reads as a read does: its cursor stops before a line still
  being written, a report too long for one answer is cut and its file holds it
  whole, which an `ack` collects too, and a `since` that finds
  nothing finds nothing (only a read with no cursor falls back to a resumed
  conversation's last word).
- A `wait` still out for that answer (`waits`) delivers it instead; if it has
  not within 10 s the notice goes (Claude Code moves an MCP call past 120 s to
  the background and may drop it).
- After a turn leaves work running, a status notice can name it with
  `[helpers pending]`, `[a request of its own waits for the user]`,
  `[job running]` or a subagent count. Activity comes from
  the session record (`activity::Life`, `TurnState::children_busy`): shells,
  crons, subagents and the helper job's processes. A helper's
  `[job running: …]` is read from its job where the notice is written, not
  as the look read it (`background::lives`, every few seconds): the notice
  carries where each footer stands in its text and whose it is
  (`background::JobFooter`, kept with the text in the queue and across a
  core), and each is rewritten in place as the text goes onto a lead's
  stdin, as a turn starts on it, or right before it is pasted into a
  person's chat, a draft put aside first (control.rs `refresh_jobs`,
  `refresh_queued`; delivery.rs `type_text`). A job that cannot be read
  then (it will not list, its helper is in a turn again, stopping its job,
  gone, or back across a core with no handle on it) reads `[job running]`,
  names left out; one with nothing left reads
  `[job just ended]`, and the debt for its end stays, so the notice of that
  end follows. Nothing else in the notice is touched, a reply quoted in it
  that reads alike included. The notifier and `wait`
  share a 20-second grace on the debt for a job's end
  (`held_for_wait`, `job_end_stood`).
- A notice is an ordinary turn of the caller; a dev caller with no terminal gets
  none, its lines going to the log. Typing one takes seconds and the turn it
  starts may ask again meanwhile. A notice, wait or complete read settles the
  request numbers it covered, scoped to the transcript and each request's
  delivery state. A notice acknowledges the restart interruptions and loss
  IDs carried in its rendered text. If Enter produces no observed turn and
  the composer still holds the text, Tonarius keeps the debt and marks the draft.
  With an empty or unreadable composer, Tonarius acknowledges the write and
  leaves the turn unmarked, so later notices can proceed. Caller notice
  expiry leaves a report cursor available for a transcript line still being
  written.
- Lines no debt brings (a helper taken over, a queued text
  refused, or a system notice) wait for a caller a restart has yet to bring back for as
  long as any caller is waited for (`CALLER_RETURN_MS`), and are saved with
  `chat-ties.json` until told.
- **Wake policy.** A fresh `DONE`, `BLOCKED`, `QUESTION`, `FAILED` or `PLAN`
  opening wakes an owed caller after the turn ends. A prompt, question,
  failure or exit can also wake it. A status or answer covers a numbered
  request after the CLI confirms delivery or its transcript shows the prompt. An untold request
  that wants a reply gets one idle stall, carrying what the session said,
  including any interim reply when a background job ends silently.
  Work, queued inputs and due replies keep that stall back. A peer's due
  reply holds it even while the peer is idle, including an actionable status
  from an FYI. Callers inside the same idle
  cycle can get their own stalls. Callers outside the cycle wait for those
  due replies. The notifier samples the dependency graph once per tick and
  reuses transcript, failure, and activity checks across notices. A draft holds only its
  own notice. Interim and suppressed text
  stays readable. After a PLAN, the idle stall stays covered through that
  turn and later turns started by FYIs or a lead's delegate notices. A
  joined FYI stays part of the original turn. A turn seen before its prompt
  is written is reconsidered if its transcript grows. For eight seconds
  after a silent or skipped end, a status appended past the last complete
  line the notifier read can reopen the debt. If a new turn starts, busy
  polls check for the status before its transcript boundary and delivery
  waits for idle. Once found, the status stays
  owed across batching, a busy caller, and a core restart. Permission prompts,
  failures, exits and restart
  interruptions still go to the caller. A tripped breaker allows the first
  failure of a pair and leaves the pair's other debts as they are. When it
  lifts, the notifier renders the accumulated replies and the current
  outcome. A failure or restart cut after a silent settlement wakes that
  caller for a later PLAN turn or a turn
  started by one of its requests. A separate allowance per task covers
  the 30-minute quiet check, including when a turn waits for its own background
  work.
  Ties save request intent and coverage, idle plan state, quiet allowance,
  the transcript boundary confirmed by the last notice, and untold restart
  interruptions. A move to another transcript captures
  the destination offset and invalidates settlements from the old file.
  Silent debts are saved separately, so a core that does not know them skips
  them.
- **Riders.** Later quiet lines accompany another notice. A place refusal
  can go alone after ten minutes or when the top chat has no active debt.
  An untold refusal holds the power-off countdown for up to ten minutes
  while its top chat can take it. A claimed refusal holds it through power
  admission. It expires with that chat or its line.
  Suppressed answers hold no countdown. Quota and system notices keep
  their own policy.
- **Company.** A notice ready for an idle caller that is owed an answer by
  another session still mid-turn (`Turn::Busy`) waits for it up to
  `COALESCE_MS` (20 s; `hold_for_company`, counted from the first look it was
  ready at, on the monotonic clock), so helpers ending seconds apart wake the
  caller once. Past that, or with nothing else at work, it goes as it would
  have; one that carries a question or a permission prompt (`Settled::Waiting`,
  `Settled::Asked`) never waits.
- A helper with its own helpers out (`waits_on_helpers`) reads `background`; a
  turn on a notice from them counts once it has all their answers.
- **Leads.** Turn ends while delegates work follow the same rule as for helpers.
  The skipped turn's transcript end (`Owed::held_to`) distinguishes its interim
  text from an answer after its delegates finish.
  Once all its delegates are done (`Verdict::JobOver`, or a turn on its own
  helpers' notices once they have all answered, `turns_on_helpers`) with
  nothing said of them (`quiet_on_helpers`, `quiet_since_held`: that last
  turn wrote nothing, or nothing since `held_to`; what it wrote while they
  worked waits for its parent and is no word on their end),
  Tonarius wakes the lead instead of telling its parent (`wake_lead`), unless
  a recorded PLAN is awaiting approval. Whether
  its interim turn was held back first is no matter: a helper that answers
  within that turn's reply grace ends before the notifier has looked at it.
  A notice never drops what a session wrote because its last turn wrote
  nothing (`written_since`, `replies_since` stopped). The wake is a queued
  line opening `Your delegates have finished` (`WAKE_HEAD`), naming what it
  was last seen waiting on (`note_delegates`), once per end (`Registry::woken`,
  by the count it was seen at; a notice of the lead's end to another of its
  callers, told without a wake, leaves it standing until the lead has ended
  a turn past it, notifier `settle_delivered`), counted by the breaker as the
  pair (lead, lead). The turn it starts is marked `NoticeTurn::wake` and counts as the
  lead's own; if it ends with nothing said since the wake, the parent hears
  the lead "seems stuck" (once: it settles the debt). A wake not taken up
  within `WAKE_WAIT_MS` (10 min), or one the breaker stops, leaves the parent
  told as before.
- **Nothing running.** A helper's or lead's turn end told to its parent as
  "finished its turn" adds `[idle; send to resume]` (`NOTHING_RUNNING`) when
  nothing would start its
  next turn (`runs_nothing`): idle with nothing its turns left
  (`children_busy`: what a helper's job holds, what a chat's CLI names; a Claude Code `-p` turn
  stays open while its background subagents work, and a Codex turn's server
  goes, its subagents with it, as the turn ends), no answer owed to it by anyone
  but that parent, no `wait` of its out, nothing queued, held or reserved for
  it (background `work_and_count`), and no line waiting to go in, such as
  a wake or a spawn a core's going cut off. Each is read when the notice is
  put together.
  What it wrote does not count: a lead can end a turn saying it waits for
  work it never started, and its parent would read that as work under way.
  Not with a cut-off line, which already says a send has it
  carry on, nor to a caller that is not its parent.
- **Cut-off work.** A helper's background work its CLI stopped, or took with
  it as its turn's process went, is said in every line that settles a
  caller's debt and in the `backgroundStopped` of a wait, read or report,
  once per caller owed an answer then (lines.rs `background_stopped_line`,
  [background helpers](background-helpers.md)), and keeps a lead's wake from
  standing in for the notice. Claude Code subagents the process never said
  were done go by name: "2 background subagents ("Implement part A",
  "Implement part B") ended with its turn without finishing; their work is
  not done" (`subagents_lost`, the first five named), never "finished", which
  a parent would take for work that is done. Codex's are worded the same
  ("1 subagent ended with its turn …"), named where their rollout names
  them. After Tonarius's own stop of the turn the line says only that they
  were cut and their work is not done, with no advice on how to work.
  Each turn's loss is its own, with its own cause: a caller hears each it
  has yet to hear of, once, a woken lead's "seems stuck" line included,
  and a reply acknowledges the losses it included. An outstanding loss can
  wake the caller after the answer has settled. A launch that fails before
  opening the prompt records the undelivered batch before it publishes the
  turn end. Loss collection waits for the request number and delivery ID
  before exposing a send's lost text. Interrupting sends keep their
  replacement's ID, so that failure settles exactly the requests in the batch.
  Claude Code's own stop with none named keeps its own line
  (`BACKGROUND_STOPPED`).
- **Requests.** Each (caller, session) numbers the caller's requests (owed.rs
  `Requests`: a spawn 1, each send one more, with its `requestKey`), and a
  debt covers those made since the last one settled. With more than one,
  `Said::asked` puts each message down to the latest request whose text (its
  first 60 characters, `request_head`) opened a prompt at or before it; the
  notice says it answers several and which the quoted report is for
  (`answering`, `begins_re`), and `answer_text` sets each request's part apart
  under `Re request N`, the latest first, as do `tonarius_report_get` and
  `tonarius_session_wait` (`report_text`). A preview with no prompt match is
  marked `[unmatched]` when there are multiple ordinary prompts. A pending
  reply carries its prompt match past the read cursor. Session ties save the
  count, open request heads, and pending match. A debt saved
  without a number stays so until settled.
- **No reply asked.** `expectReply: false` wakes only for a status, ask, or
  failure. It retains the existing task's wake state. A send that wants a
  reply starts a new task. A send that
  takes in a debt a notice may be telling of as it comes keeps what it owes
  of its own past each debt it took in, the last four (`Owed::since`, by
  `rev`): once that notice settles the debt it was put together on, whichever
  that was, what is left is what came after it alone, from where the first
  ask after it was asked, wanting a reply only if one of them did, with their
  requests (owed.rs `told_before`), so an earlier answer is not told again.
  The rest is the debt as it stands: the last ask's baseline and what was
  decided of it (`queued`, `late`, `unsure`, `cut_short`). A session gone on
  in another transcript has every offset its debts keep moved there
  (read.rs `moved_to`: the cursor, `held_to` and each `since`'s).
- **The breaker.** Past 12 turn-end notices in 15 minutes for one (caller,
  session) pair (`BREAKER_NOTICES`), that pair's turn and job news stops. A
  chat caller hears in the last notice. A lead gets a short warning in
  that notice and its top chat gets the details while the breaker is active.
  A core restart clears the breaker and any pending trip details. The log
  warns, the desktop is told once, and a person
  typing into either chat lifts it. Prompts, questions, exits and a pair's
  first failure still come. The first-failure allowance resets when the
  breaker lifts. Other failures count toward the breaker. A loss-only notice
  counts once for the IDs it acknowledges, with the same allowance for the
  first failure after a trip. If its report file cannot be written, the
  notice carries the text itself: up to 2000 characters, shared evenly
  among the messages.
- **System news.** The notifier tracks the highest threshold reached in each
  account's usage window, including accounts with no live helpers. It queues
  a notice for each known top chat with live helpers on the account at any
  depth when a reading first reaches 90% or 95%. A jump past both queues the
  higher threshold. A passed reset time or a drop more than five points below
  the last threshold starts a new window. Crossing state and queued notices
  are saved together in `<data>/chat-ties.json`. Reset time drift updates the running core's estimate. The saved reset time
  stays as it was when the threshold was reached. Breaker lines, folder-skills
  failures and places notices also go to the top chat. Folder-skills news is
  told once until the cause changes or clears. Queued news can wait for a top
  chat to return after a restart. Leads still hear their delegates' outcomes,
  including failures on a usage limit.
- **Context.** The pane meter and on-demand `tonarius_session_get` are the two
  places Tonarius shows context use (`background::Context`). Its basis is the CLI's estimated
  auto-compaction point where resolved, and otherwise the model window.
- **The log.** Each notice's line names, per session told of, what became of
  it (`kind_of`, the `Settled` variant) and how long it was held for company
  (`Notice::held_for`): what a wider batching window would have saved is read
  off there.

## Typing into terminals

- Tonarius types one thing at a time per terminal (`TypingInto`): notices on their
  own threads, held sends on `tonarius-held`, `send` and `answer` in the call's
  thread (waiting up to 25 s for their turn; a send not let in is held, an
  answer refused). A second Enter for one the CLI missed goes only while the
  composer still holds the text (`still_holds`), so never into a dialog or a
  draft come up since, and never over keys typed since. A CLI at its composer
  that has said nothing yet is in no turn (`turn_on`), whatever its record
  reads: its Enter is looked into like an idle chat's. Where no turn is seen to
  begin, a composer empty again says the CLI has the text (`Typed::Taken`,
  `taken: true` to the caller). `type_text` holds a person's keys back (`hold_keys`) from its
  look at the draft to the Enter; they go on after, into an empty composer.
- **Drafts.** `write_session` counts a likely draft from keystrokes
  (`pty::draft_after`), never from a write marked `reply` (the native
  window's terminal answering the program's queries, which goes straight to
  the PTY, past a key hold too; taken so only for one terminal answer whole,
  `terminal_reply`, anything else so marked going as keys); once keys settle
  (1.5 s) `has_draft` reads the composer off the screen, with the cursor or
  without (`composer_seen_on`), whatever the count: text gets there with no key
  counted (Up, Ctrl+R, Tab, Ctrl+U on one line of several, Esc giving a prompt
  or a queued message back, the person's editor). Text there is a draft, and
  the row's tag and every delivery go by this one look (`has_draft_at`).
  An empty composer says that there is no draft, and clears a count, only where
  the screen is newer than the keys (`Session::draft_shown`): output has come
  since the last key of any kind, or 10 s have passed (an arrow may draw
  nothing). After text there has to be output, but for the commonest commands
  of vim mode (`VIM_COMMANDS`), which draw nothing either: 60 s of looks at a
  silent CLI do, the time the PC slept left out. A count takes more: its text
  has been seen, or 10 s have passed, as that output may have been on its way
  already; or it went
  somewhere else, as the digit that answers a dialog, no composer being up when
  it came or at two looks since with nothing drawn in between. A Codex overlay, a dialog or an incomplete repaint can
  hide a draft: a count stands until the composer is readable. With no count, a
  Codex chat waits for a visibly empty composer; a Claude Code one does once a
  key of any kind has come since it was last seen empty, and else takes the
  text, as a chat no one has typed in need not show a composer. The look is
  taken again right before the paste, the person's keys held. Where the count
  and the screen first disagree, one line in the log says how many characters
  each has and how old the last key is, never the text.
  Claude Code's own text there (a placeholder, a suggested prompt) is told from a
  draft by its look, dim or gray. With `NO_COLOR` it has none, and looks as
  typed; what is left is the caret, before all of it (`Composer::caret`, read only
  where the rule over the composer has no color either). It is the terminal's
  cursor, or one letter in reverse with that hidden. On Linux a pane without the
  focus has neither, and the hidden cursor stands where the caret would; in a
  frame half drawn it may stand anywhere, and that look counts nothing and says
  nothing, unless the next one finds the same screen: then it may be a draft.
  A draft may have its caret there too (Home, Down through the history), so that
  alone decides nothing: the text is the CLI's own where no key has come since
  the composer was seen empty and no draft put aside has come back, or where the
  person's last key put theirs aside. After a key it is taken for a draft, until
  a Ctrl+S of Tonarius's leaves it exactly as it was: with that key not bound to
  something else in the account's `keybindings.json` (`undo::claude_stash_in`), no
  draft is left in place by it, so any characters counted are gone (Esc twice,
  Ctrl+W), and the text goes in (`not_a_draft`). That is good for one text: a CLI
  that had only stalled puts the draft aside once it wakes, and brings it back
  after Tonarius's text, so the next one needs a Ctrl+S of its own. The keys of a
  visit to the list of agents, or to a session opened from it, do not count: Left
  opens that list over an empty composer only, so back in the chat the composer
  is as empty as it was, unless a key came that may have gone into it
  (`Keyed::behind`, `Way`: any after the Enter or Esc that may have led back, or
  one that types, with no look since that found the chat still away). The CLI has
  read every earlier Ctrl+S by then, and the mark says if it put a draft aside:
  that holds for more than one text. Three tries that
  do not tell, on one text, and Ctrl+S is not pressed again until the person
  presses a key or the text changes. With text of the CLI's own under the caret no second Enter goes
  (`Composer::typed`): the first one brings the draft back, and it would send that.
  After a Ctrl+X of the person's no Ctrl+S goes until the chord is over: the CLI
  reads the two as "send now" and sends the draft (`Keyed::chord_over`).
  A draft that stays in the way (one aside already; a composer scrolled so far
  that it cannot be read; a Ctrl+S that does nothing) is said once in the log and
  in the row's balloon (`Stays`), not at each try. With one aside, what stands
  there may be the CLI's own, and a Ctrl+S to tell would bring the first back or
  replace it: the balloon says what holds of both.
  In Claude Code a real draft is put
  aside (`stash_and_type`: Ctrl+S, text, Enter; the draft coming back, its
  "draft restored" toast, is the sign the text went), unless a stash is
  already shown (`› stashed`, `draft stashed` from Claude Code 2.1.330): the
  CLI keeps one, and Ctrl+S on text overwrites it. The mark is known by its look,
  or by its place at the right end of the row over the composer. A stash that does not show
  within 1.5 s gets as long again to empty the composer and 0.5 s more for
  its mark, and Ctrl+S is pressed a second time, to
  bring the draft back, only on an empty composer; and neither time before the
  CLI has put something out since the last key (or 10 s, 60 s after one that
  typed), since a Ctrl+S of the person's and since Tonarius's own last typing
  (`press_stash`): on a stalled CLI a second one would put aside what came
  since, over the draft. A notice no turn was seen to begin on goes again only
  where it still stands in the composer itself, on a screen newer than its
  Enter (`Typed::Unsent`): other text there is the draft put back, or a new
  one. It is not typed again beside its copy, but gets another Enter
  (`press_what_stands`), as long as no key has come since; where the text has
  changed meanwhile, the copy goes first and the new text follows it.
  Claude Code's agents view (Left on an empty composer) has a composer of its
  own, where a prompt starts a new session: with it on the screen
  (`agents_view`) there is no prompt, whatever the keys counted, and an answer
  is not pressed either. After a Left the empty composer is no prompt until the
  view has shown or 10 s have passed (`Keyed::view_due`), as output drawn in
  between may be older than the view; in Codex, whose Command Center opens the
  same way, for the 10 s.
  Another session opened from either list stands in the chat's terminal with a
  composer that reads just like the chat's, so the screen cannot tell it:
  `PtyManager::shows_another` does, by Claude Code's registry
  (`another_in_view`: the chat's own background session is `unwatched`, or has
  no entry while others have) and by Codex's title (`take_modes`: the thread
  changed as the Command Center said `Opening…` under a task). `/new` and
  `/clear` beside the list, and a task begun from the list, change the title
  with no such word, and take the chat along. While it holds there is no prompt and no draft, a text is
  not typed (`type_text`, and again right before the paste and before each
  Enter), Ctrl+S not pressed and nothing concluded from what it did
  (`press_stash`, `not_a_draft`, `draft_stays`), an answer not pressed, a deleted Claude Code chat signaled and not
  sent its exit keys, and the notifier counts what waits. It ends when the
  chat's own session is back in view. It errs to holding: a Claude Code
  session whose background session was deleted from the list holds its
  messages until the chat is opened again. Two cases it cannot see: a second
  terminal attached to the chat's background session makes that one look
  watched, and Claude Code before `unwatched` (2.1.325 has none) says of
  nothing what is in view.
  The chat itself is followed meanwhile, not what its terminal shows: title,
  status, usage, transcript and the id it resumes by come from its own
  session's entry (`gone_on`) or its own thread (`Modes::chats_thread`), and
  hooks of any other session are dropped in the hub (`hook_of_another`).
  Until it is first prompted there, a Claude Code chat gone into the background
  has no transcript of its own, and is read by the conversation it came from,
  as it is until the copy holds the last line of that one or is 10 s old
  (`copy_to_come`): the file comes a tenth of a second before what is in it.
  Another session's turn, in view or left running behind the chat, is not the
  chat's, but holds the PC ([the record](power-and-lifecycle.md#the-lifecycle-record)).
  `tonarius_message_list` with `screen: true` still shows the terminal as it is.
  Codex has no
  stash (0.169.0's keymap has none: Tab queues the draft itself, Ctrl+S is the
  history search's next match; `puts_draft_aside`), and a draft cut out of its
  composer by other keys does not come back with its pastes and images: so a
  notice or send is never typed over it. The text is held (`Registry::held`, `deliver_held`, `held: true`), as is
  a send into a chat typed in within 5 s, and a send or notice to one whose CLI
  stands on a prompt it starts with (`at_start_prompt`: folder trust, Codex's
  review of hooks), until the person has answered it and the composer is up.
  Until a Claude Code is heard from, only its composer lets text in: its
  start-up prompts follow each other with nothing in between. Until either CLI
  is, the composer has to stand for `COMPOSER_STANDS` first, and an Enter is
  not pressed if such a prompt has come up since the text went in
  (`enter_would_answer`): the text is then held, or, at the second Enter,
  reported as not started. For an otherwise idle Codex chat
  with no clear prompt, the notifier counts the lines it would deliver
  without sending them or settling the debt. `sessions_meta` carries `draft`,
  `held` and `promptHidden` (messages wait and no composer is on the screen, in
  either CLI, but not under a question or a permission, which Esc, the way back
  the balloon names, would refuse) for the row tag and the pane balloon, and
  with it `anotherShown` where another session is the reason: its way back is
  the list, not Esc. With the list itself up, Esc is, and `anotherShown` is not
  set.
- Terminals are the person's chats only: what types into one is a notice to a
  chat with tools, a `tonarius_session_send` with `scope: "all"`, or an answer to a question
  its model asked. Nothing presses a key for an agent there.
- `send` with `interrupt: true`, to the caller's descendants only (every one a
  helper): the text goes behind any already queued, its held asks are
  cleared, and its turn is asked to stop, killed where the CLI cannot be
  asked; the answer may be `queued` while the old turn is still ending
  ([background helpers](background-helpers.md)).
- A message past 8,000 characters reaches a chat as a file in its own folder
  under `<data>/agents/` (open to it by a `Read` allow rule in the `--settings`
  of a Claude Code chat or helper with tools; who reads that session's messages
  with `tonarius_message_list` gets the words, `delivery::spilled`; Codex sandboxes read anywhere, but
  `read-only`, with its network or without, is off Windows denied `core/` (F3) — `workspace-write` and
  every Windows sandbox still read it, the latter through the data folder's
  private DACL), swept after a week.

## Failed turns

`failure_of`: a background helper's `error` (Claude Code's `result`, a Codex
server's `error` or failed `turn/completed`, a refused request of Tonarius's, a
non-zero exit; a turn Tonarius stopped, by `tonarius_session_stop` or an interrupting
send, is no failure: a wait carries that in its `stopped` field instead);
Claude Code's last transcript line when it is
`isApiErrorMessage`, else its `StopFailure` hook; Codex's `task_complete.error`
or `turn_aborted` reason (`Scan::failed`); a pty session's exit code. The notice
says "stopped on an error"; `wait` returns `failed`. API-error lines,
injected user lines (`<task-notification>`, interrupt markers, compaction
summaries) and `<synthetic>` replies are not messages (`message_of`). A turn cut
short hands over what it said before. A Claude Code transcript is looked for
under the registry's cwd, then in every project folder (`located_transcript`);
none is `transcriptMissing`, not "no reply".

## Reading a conversation of any length

A transcript grows for months, so no read of one holds more than a part of it
(`agents/stretch.rs`). Both providers' readers (`messages_some`) stop at so
many bytes or messages (`Most`) and hand back the cursor there (`Stretch`).

- A page of `tonarius_message_list` keeps what one result may carry and counts the
  rest a megabyte at a time (`read.rs` `counted`, `newest`, `past`).
- A page of a Codex rollout that ends inside a turn looks ahead for the turn's
  end, which may be all that says a message of the page was the answer
  (`look_ahead`; a reader of answers alone, `heard_from`, gets it again as the
  answer from the end itself). The turn itself is kept for the read that goes on there
  (`codex/session/read.rs` `TurnSoFar`, the last 256 cursors): a steer is still
  one, and an end that repeats an answer handed over adds nothing. For any other
  cursor the turn is looked for in the file, as far back as it began
  (`said_before`).
- What a session said since a question (`said.rs` `recent`) holds the newest
  8 to 16 MB of its words. What came before is only a place in the transcript
  (`Said::earlier`), and the answer's file takes it from there as it is written
  (`answer_file_of`): the file has the whole answer, whatever its length. Of the
  prompts let go, the newest 512 keep their first 4,096 characters, to tell
  which request a reply is to.
- One line is held up to 64 MB (`pty/probe.rs` `RECORD_MAX`), more than either
  provider's API takes in one request. A longer one is passed over, the log says
  where, and the reader is told: `passedOver` in a wait, read or report, and a
  line at the end of the answer file.

## autoDelete and history

`reap`, on every notifier pass, deletes a helper with no debt either way, no
`wait` on it, no helper of its own, nothing its turns left still in its job
(its record not active, however long that has done nothing), and no turn for 30 minutes, as `delete` would.
Any `read` / `wait` / `send` restarts the clock (`deletesInMin`).
A silent settlement keeps its unread cursor without holding up a lead.
The notifier marks unread answers before checking whether their caller can
take a notice. Unread text holds auto-delete until it is read or 24 hours elapse, even
after the notifier stops waiting for a caller to reopen after a restart.
A helper an agent stopped mid-turn (`Auto::stopped_at`) is given 72 idle hours
instead of 30 minutes, until its next turn begins (`turn_began`): what it was in
the middle of is there to go on from, but not for good. That count is saved with
its ties and goes on in the next core, which leaves it at least 30 minutes; any
other helper's starts over with a core. On by default; one spawned with
`autoDelete: false` never goes by itself, stopped or not. An auto-delete is told
as any delete is: `tonarius_run_list` has the helper as `auto-deleted`, and a call on
its id says it is gone. No line is sent to its parent.

The person's Delete on a helper, or on a chat with its helpers ticked
(`delete_by_user`), refuses one at work (a turn, an ask held, what its turns
left running) unless told to stop it. A worktree it ran in stays as it is.
The dialog asks the core what each has at stake
first (`at_stake`) and offers each as a box of its own. From a chat's dialog
it names that chat (`of_chat`) and refuses a helper whose line hangs from
another chat by then, asked under the delete's hold (`claim_delete`).

Before any delete `remove` writes a `left` line to `agents.jsonl` (transcript
path, and the last message up to 3,000 characters). `tonarius_run_list` shows up
to 160 characters of a run's prompt and 240 of its last message, 10 runs
unless asked, 50 at most.

## Failure modes

| Failure | Behavior |
| --- | --- |
| Hub down | hooks fail open; MCP calls fail |
| Caller's CLI cancels a `wait` | nothing handed over; the notice brings it |
| The person answers after the call that asked has returned | Tonarius acts on the yes, once, and a notice says what came of it; a session handed over since is told that nothing was done |
| Two models answering each other | breaker after 12 notices in 15 min |
| Core dies mid-turn | debts, ties and queues restored from disk; callers told "cut short" ([background helpers](background-helpers.md#outliving-the-core)) |
| Window gone while opening a helper as a chat | the next window settles it by whether its row exists (`Workspace::settle_openings`) |
| A chat's CLI draws a dialog differently | not recognized: it waits for the person |

## Testing without a second Tonarius

In the test build, `TONARIUS_DEV_TOKEN` (+ `TONARIUS_DEV_FOLDER`, `TONARIUS_DEV_ACCOUNT`)
registers a caller `dev` with that bearer token; its helpers are listed under
"Helpers with no chat", and its notices go to the log. The registration is
compiled into the test build alone (`tonarius_test`, registry.rs
`register_dev_caller`), and so is what the id `dev` stands for: every check
of the dev caller asks `registry::is_dev`, false outside `tonarius_test`. A
release has no code that reads these variables for it, and a session given
the id `dev` there is an ordinary one, so no environment and no session can
have a caller that stands in for the person.
`scripts/test-build.ps1 -Run -DevCaller` sets them ([development](../development.md)).

## What a report asks its person

A chat's turn can be over with a question in its report, which the lifecycle
record rightly calls ended. `agents/question.rs` reads the last line of each
finished message (Claude Code's `end_turn`, Codex's `final_answer` or
`task_complete.last_agent_message`) of the person's own chats and holds it
against `waitingTexts` in `settings.json`. A part of the line between `·`
counts as its start does, `STATUS:` or Markdown marks before it or not. A text
listed with `STATUS:` matches only after one; marks round a listed text do not
count; one holding `·`, or no words, is refused. A text ending in a colon takes
a number: 0 is no question, and one past 999 counts as 999. A line quoted or
in code, and a text elsewhere in the message, say nothing. `Question::waits` is
a listed text without a number, `goes_on` a `STATUS: WORKING` beside the
number. With another status, or a bare `QUESTIONS: 2`, neither is said.
Settings this process never read list nothing.

The fold over the transcript, one per chat (`Reports`):

| Message | What it does |
| --- | --- |
| the person's own, a command or skill they gave the model among them (not one a schedule gave: Claude Code's `turnOrigin`) | ends the question |
| text Tonarius typed (a notice, another session's send), or what the CLI brings from another session, a subagent or a teammate | nothing |
| a command the CLI carries out itself (`/model`) | nothing |
| a report whose last line asks | the question stands on that report (`Question::key`) |
| a report whose last line is a status without a question | ends it |
| any other report | nothing |

`Question::tell` names the report last worth a notification: each one that says
the chat waits, and one that says only how many questions there are when that
number grew, or is the first since the person wrote. A chat that goes on
reports the same question every few minutes. **Clear question** hides it until
the next such report. What was asked before Tonarius first read a resumed
conversation is shown and not told (`tell` empty). Another conversation in the
chat (`/clear`, `/resume`) leaves the question behind; a fork (`/branch`,
Codex's `/fork`) keeps it, told as it was. Both CLIs' readers have a
`heard_from` of their own for this. A Codex message with no `phase`, read
before its turn's end, comes again once `task_complete` names it.

`sessions_meta` carries it beside the status, or alone (`ChatLook::question`)
for a chat whose session does not run: a CLI's exit or a new core answers
nothing, so the core reads on in the transcript it read last, and the window
shows, counts and tells the question as it does a running chat's. Once that
transcript is gone from its folder, so is the question. A resumed Claude Code
chat moves to a conversation only when its registry entry is found by its pid
or the session resumed, not by the folder (`surely_its`): another chat's
there can look like its own until it has written one. The window shows a chat at rest
with a question as waiting, and one at work as working with a mark. The
lifecycle record, and with it `power/`, does not know of it (ADR-0030's
amendment of 2026-12-24). The fold's state, with the cursor past the last
message that changed it, is kept in `chat-ties.json` (`questions`), and the
window keeps the `tell` it last told with the chat (`questionTold`): a restart
of either tells nothing twice. A core killed before it saved reads the last
report again, and may.

The same fold records the byte span and SHA-256 of the report behind
`Question::key`. A later report with no status leaves that source in place.
Claude Code's daemon can copy the record to a new transcript without changing
the report's original conversation and cursor identity. Only the window can
call `report_questions`, with the chat ID and the badge key. The selected
core opens the recorded JSONL line and checks the decoded text against
its digest. A missing source, a changed badge or an unreadable record gives
`unavailable`. Saved badges with no recorded source also give `unavailable`.
The core gives `busy` when a badge snapshot stays locked through a short wait,
another report read holds the worker slot or the read deadline expires. The
window can retry with the same badge key.

The core also remembers the last report with a question section until the
person writes or a report settles the questions. A badge report with no
matching heading can use that earlier report if the badge states a positive
count the earlier section can cover. The core uses the earlier report's
stated count, or counts its list items if it states none. The reply identifies
the earlier report with `fromBadge: false`. An unreadable earlier record leaves
the badge report as the answer. The window sends its `reportQuestionHeading`
preference (Settings → New chats → **Heading above the questions**). The core
starts with `QUESTIONS` and uses the last requested
heading when recognizing sections in subsequent reports.

The extractor looks for the standalone heading outside quotes and code blocks.
It reads the section through the next peer heading, status footer or the end
of the report. A heading written as a single emphasized or code span can end
the section after a blank line when no items follow and any stated count agrees.
A standalone line after a blank between items keeps the split only where the
list continues with its next number or letter.
A consistent list becomes individual items with the original markers,
options, continuation lines and spacing. Opening and closing paragraphs are
returned beside the list. An unclear list or a mismatched count gives the whole
section as one item. An absent or repeated
heading gives one marked tail. A reply includes up to 128 KiB of original
report text, or just a marked tail of up to 16 KiB for a longer report. The
badge's notification and lifecycle rules are independent of this read.

### The answers, as one message

`agents/submit.rs` puts the person's answers to a report into that chat as their
own message. Only the window asks for it (`submission`: send, look, take back),
and no tool does. The words both sides use, and the message itself, are made in
the window crate's `submission.rs`: the core takes only a text that `inert`
passes, so what the sheet shows is what is typed. Nothing in such a text is a key
or a command. Line breaks are of one kind, other control characters are gone,
a paste's own marks among them, a word of Tonarius's or a number stands before a
leading `/`, `!`, `#` or `@`, and a last word that a composer would complete gets
a closing line after it.

It is no second way into a chat. It waits where any text of Tonarius's waits and
goes through `delivery.rs` `type_text` under `TypingInto` and the notifier's
exclusion for the chat. It goes in unsigned: no session's words, no answer owed,
and the question's mark ends as after any message of the person's.

| What is in the way | What happens |
| --- | --- |
| a turn at work, a dialog, a CLI still starting, keys typed just now, another session's view, a core that is stopping | it waits, and says for what (`Waits`); it never interrupts and never answers a dialog |
| a draft in the composer | Claude Code: put aside and brought back. Codex, which has no stash: it waits |
| a menu or anything else that leaves no prompt to type into (`delivery.rs` `would_take`) | it waits; nothing is written down for a try that cannot type |
| the chat was deleted, or does not run for longer than a restart takes | it is refused |
| the chat is on another conversation than the report's (`question.rs` `where_is`) | it is refused. A fork goes on from the report and holds its questions: that is the same conversation |
| the conversation cannot be told | it waits |
| a long text | it goes in as a file with a line that points at it, as any long text; refused where the file cannot be written |

All of it is looked at when the message is taken on (the conversation), before
each try, and once more when the record of the try is on disk, before the typing
begins: a save may take its time, and the person goes on meanwhile.

The window names each press of Send with 32 random hex digits. The same id twice
is one message; the same id with other words is refused. The record is in
`chat-ties.json` (`submissions`): `Waiting` before the window hears that it was
taken on, `GoingIn` before the first key. A record that cannot be written types
nothing. So the next core knows at each step: what was waiting goes in once the
chat is back, what was going in is `Unsure` and is never typed again.

The other way round, nothing is said to be taken back or refused before the disk
has it so, as the next core would type in what it finds waiting. Until then it is
said to wait, and the write is tried again at each beat (`settle`). A take-back
while the message is `GoingIn` is remembered, and holds where that try typed
nothing. A take-back of an id the core does not know, which may still be on its
way or in a file that could not be read yet, is remembered as taken back: it never
goes in. Where two files of the last core know the same id, the record that is further
on holds, whichever is read first: one that is over, then one that may have been
typed, then one that waits (`take_up`). The window relies on that for **Send again**, where a new id goes only
once the old one is given up.

`Sent` means that the CLI began a turn on it or put it in its queue, or that the
chat's conversation has the message. Text that stands in
the composer with its Enter missed is `Standing`. The Enter of the next text that
Tonarius puts into the chat sends it along, as it does any text of Tonarius's left
there: it is the person's own message and goes once. Anything less is `Unsure`, an empty composer
included, which a CLI that has read nothing yet shows too. Each later look at one of those two
reads the chat's transcript from where it ended before the typing, and finds the
message there in either CLI's format. A chat waits for at most four, and the last
sixteen that are over are remembered.

A chat in an environment has all of this in the environment's own core, over the
window's link to it: the record, the typing and the transcript are there.
