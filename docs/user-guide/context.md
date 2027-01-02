# What Tonarius adds to a model's context

Tonarius puts text of its own into the context of the sessions it starts and
drives: tool descriptions, what a session is told of its role, notices, a
refused command's reason. This page lists every
piece, who gets it, when, what it costs and how to change it or turn it off.
Nothing else Tonarius writes reaches a model.

How to read the numbers:

- **Tokens are characters divided by four**, measured on the real text (a
  path or an answer quoted in it counts at a typical length). They are an
  estimate, not a tokenizer's count. The fixed texts are in
  [Measured sizes](#measured-sizes) below, which a unit test
  (`src-tauri/src/context_page.rs`) checks against the code: a change that
  grows or cuts one fails until this page says so.
- **Every request**: sent with each request to the model, for as long as the
  session runs. Prompt caching makes a repeat cheaper, but it still takes room
  in the context window.
- **Once**: enters the conversation once and stays in its history until a
  compaction.
- **Per event**: once each time the event happens.

The [delegates' auto-compaction setting](agents-and-tools.md) controls when a helper
or lead compacts its context. Tonarius applies it at launch without adding prompt text.

## Totals by role

A session has one of three roles ([library](library.md#whose-sessions-chats-leads-helpers)):
your own **chat**; a **lead**, a helper started with Tonarius's tools; a
**helper**, started without them.

With default settings:

| Session | Every request | Once | Per event |
| --- | --- | --- | --- |
| Chat without **Tonarius tools** | 0 | 0 | 0 |
| Chat with **Tonarius tools** | ~3,824 on This PC with 24 tools, ~3,369 in a guest with 20 tools | 0 | notices of the sessions it started or wrote to; guide topics it reads |
| Lead | ~3,285 on This PC with 19 tools, ~3,146 in a guest with 17, including instructions and its role text | the note after its task, ~87 (Codex: after every task) | the same as a chat |
| Helper | ~297: its role text | the note after its task, ~87 (Codex: after every task) | 0 |

Added to these where you turn them on: a role text you made longer goes with
every request of each lead or helper ([System texts](#what-a-session-is-told-of-its-role)).
On top of these, every session reads what you put in: your instructions files
and skills (by role, through the library's **For** column), and a helper's
**constraints** from the agents above it. Tonarius adds a heading of a few words to
each, and to the constraints a line saying they only narrow the rest (~57 in all).

## The MCP server: instructions and tools

Only a session with Tonarius's tools has Tonarius as an MCP server it can use: a chat
with **Tonarius tools** ticked (on by default), a lead (a helper spawned with
`tools: true`). Nobody else is told of it.

| Text | Who | When, where | ~Tokens | Change or turn off |
| --- | --- | --- | --- | --- |
| Instructions: what Tonarius is, how a spawn and its notice go, where the guide is | chats with Tonarius tools, leads; Claude Code and Codex | every request: Claude Code puts a server's instructions in its system prompt; whether Codex shows them to its model was not checked | 222 | the **Tonarius tools** box; a spawn's `tools`. The text is built in (below) |
| Tool descriptions and their schemas. A chat gets 24 on This PC and 20 in a guest. A lead gets 19 and 17, and its tools reach only the sessions under it. | the same | Claude Code keeps the ten tools that drive helpers loaded. Tool search loads accounts, runs, the guide, notifications, power, Tonarius's settings, the file copy, the question page and all Library tools on demand. Codex 0.178.0 defers MCP tools when tool search is available, using its own policy. [Codex source](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/features/src/lib.rs#L2802-L2807) | 3,595 for a chat and 2,516 for a lead on This PC. In a guest, 3,140 and 2,377. The estimate includes deferred schemas. | the same |
| `tonarius_guide_get` answers | whoever asks; the index and the sections leave out the tools the asker is not offered, and `moving` tells a lead only what it can do itself | per call, as a tool result; nothing asks a session to read any | the index ~199 on This PC and ~177 in guests, a topic's section about 201 to 1,598 ([Measured sizes](#measured-sizes)) | read only when the model asks |
| Tool results | the caller | per call | as large as what was asked: 30,000 bytes at most (~7,500 tokens), the rest by a cursor or in a file it names; a wait or report gives the report and a count of the rest | the call's own arguments (`last`, `reply`, `since`) |

## What a session is told of its role

Each session Tonarius starts is told of its role in layers of its own, at the
level of an instructions file ([library](library.md#what-a-session-is-told-of-its-role)).
Claude Code reads them from a file of Tonarius's: a chat at the end of its system
prompt (`--append-system-prompt-file`), read as it starts or resumes; a helper
as the `CLAUDE.md` of a folder of Tonarius's (`--add-dir`). Either way they go with
every request. Codex gets them as `developer_instructions`: at a
conversation's start and after a compaction, so once per conversation, but
they stay in its context all along.

| Text | Who | When, where | ~Tokens | Change or turn off |
| --- | --- | --- | --- | --- |
| `role-lead`: answer the agent in its language and form, split work among helpers, own what they report, status words, constraints pass down, stop leftovers, what wakes it and what does not, keep caveats, send and install nothing unasked | leads | layers, as above | 547 | Library → System texts, `role-lead` |
| `role-helper`: the same, less what is about helpers | helpers | layers, as above | 297 | Library → System texts, `role-helper` |
| The note after a task (`[A note, not part of the task: …]`): the task comes from an agent; rules for a chat with a person do not apply; which openings wake the parent, once the turn ends | leads and helpers | Claude Code: after the first task, once; Codex: after every task, so it adds up in the conversation | 87 | Library → System texts, `note` (one for leads and helpers; one line; it cannot be empty) |
| Constraints: a heading, then each constraint word for word | a helper spawned with `constraints`, and every session under it | layers, last | 57 + the constraints | the agent that spawns; nothing removes one |
| The library's instructions for some roles: a heading `# Instructions: <name>`, then your file | the roles you ticked | layers | ~5 + your file | the library's **For** column |

## Skills

| Text | Who | When, where | ~Tokens | Change or turn off |
| --- | --- | --- | --- | --- |
| Your library's skills: each one's name and description, listed by the CLI; its body when the model loads it | the roles ticked in the **For** column, in the accounts and folders it reaches | the list every request; a body once, when loaded | yours | the library: **For** (`skillOverrides` for Claude Code, `skills.config` for Codex), accounts, folders. A Codex chat's pane reports any skills left visible by the command-line cap |

## Hooks

Tonarius's hooks (`UserPromptSubmit`, `Stop`, the rest) tell Tonarius what a session
does and answer with nothing, so they add nothing. One answer does reach a
model:

| Text | Who | When | ~Tokens | Change or turn off |
| --- | --- | --- | --- | --- |
| A permission prompt's answer: "Nobody answered in time; go on without it or ask in your reply.", "The user declined." or the note the answering agent gave | a background Claude Code helper | per prompt | 5 to 16, or the note | the answering agent's `note` |

## Notices

A notice is a line Tonarius types into a session that started or wrote to another:
it opens with `[Tonarius notice, not typed by the user]` (~9 tokens), and the lines
of one moment go in as one message. Only a chat with Tonarius tools or a lead gets
them. Each costs the session a turn as well as its tokens.

| Notice | Typical ~tokens |
| --- | --- |
| Finished, its answer quoted (300 characters at most) | 85 |
| Finished, its answer in a file: the path, the report's lines, its first line | 85 |
| NOT done yet: a job, subagent or helper of its still runs (said once) | 105 |
| Nothing left running, and it said nothing since | 50 |
| Mid-turn and quiet for 30 minutes (once a turn), with how to see its screen | 55 |
| Answered, but its CLI waits on what it left in the background | 80 |
| Its CLI stopped its background work (added to another line) | 60 |
| Its background subagents ended with its turn without finishing, by name (added to another line) | 50 + 8 a name |
| Did NOT finish: Tonarius's core restarted, or it stopped on an error | 40 to 60 |
| A question or a permission prompt, with its askId (plus the question) | 30 + the question |
| Stopped on a prompt Tonarius cannot read, with how to see it | 45 |
| A lead's delegates have finished (to the lead itself) | 60 |
| An account crosses 90% or 95% of a usage window (top chat only) | 35 |
| A lead's last turn notice before the breaker stops it (added once) | 12 |
| Breaker details (top chat only) | 30 |

`tonarius_session_list` gives compact rows with ID, name, state, turn count, ask ID and parent when different;
with `scope: "all"`, a chat's board too.
The pane meter and session get diagnostics show the share of the estimated
auto-compaction limit when Tonarius can resolve it, and the share of the model
window otherwise. The meter tooltip names the basis and shows estimated
tokens to auto-compaction when available. `tonarius_session_get` names the
basis as `autoCompact` or `model` and gives the denominator in `window`.
Codex reads compaction settings at launch. Claude Code can reload them
during the session.

None of the text can be changed: a notice is status, and its words are what a
model acts on. What arrives can be shaped: `expectReply: false` on a send, a
spawn's `autoDelete`, and the breaker, past 12 notices about one session in 15 minutes.

## Other text Tonarius types into a session

| Text | Who | ~Tokens |
| --- | --- | --- |
| `[From session <id> via Tonarius]` before a message from a session not above the one it goes to | one of your chats written to by another, with `scope: "all"` | 9 |
| A message over 8,000 characters goes into a file, and the session gets "This message is N characters long, so Tonarius put it in a file: …" | the session written to | 45 |
| After Tonarius's core restarted: "Tonarius's core restarted and stopped your last turn before it finished. Carry on where you left off." | a helper resumed by `resumeOnRestart` | 35 |

## Built in, and why

The role texts and the note are system texts you
can change in the library. What stays Tonarius's own is mechanism, or too small and
too tied to a mechanism to be worth a setting:

- **The MCP instructions** (~222 tokens): what Tonarius is, what a notice looks
  like and where the guide is. A session reads them once, when its CLI connects,
  so an override would need a kind of system text of its own; most of what is
  left is the notice's tag and the meaning of ids.
- **Tool descriptions and schemas, refusals, the guide**: the contract between
  Tonarius and a model. The guide is read only when asked.
- **Notices**: status, read by the model to decide its next step.

## Measured sizes

Characters of each fixed text as it reaches a model on This PC, and tokens as characters
divided by four. The `per-request` rows add up what each role carries with
every request; they count every tool listed, the ones Claude Code defers
included. Checked by `context_page.rs`.

| Text | Characters | ~Tokens |
| --- | ---: | ---: |
| `instructions` | 888 | 222 |
| `tools` | 14,379 | 3,595 |
| `tools-lead` | 10,064 | 2,516 |
| `tools-guest` | 12,559 | 3,140 |
| `tools-guest-lead` | 9,507 | 2,377 |
| `per-request-chat` | 15,295 | 3,824 |
| `per-request-lead` | 13,140 | 3,285 |
| `per-request-guest-chat` | 13,475 | 3,369 |
| `per-request-guest-lead` | 12,583 | 3,146 |
| `per-request-helper` | 1,188 | 297 |
| `role-lead` | 2,188 | 547 |
| `role-helper` | 1,188 | 297 |
| `note` | 346 | 87 |
| `constraints-heading` | 229 | 57 |
| `notice-tag` | 37 | 9 |
| `guide-index` | 796 | 199 |
| `guide-index-guest` | 708 | 177 |
| `guide-sessions` | 6,390 | 1,598 |
| `guide-accounts` | 2,142 | 536 |
| `guide-spawning` | 5,785 | 1,446 |
| `guide-getting` | 3,725 | 931 |
| `guide-answering` | 3,265 | 816 |
| `guide-restart` | 1,205 | 301 |
| `guide-working` | 2,390 | 598 |
| `guide-library` | 1,816 | 454 |
| `guide-files` | 1,319 | 330 |
| `guide-question` | 2,539 | 635 |
| `guide-settings` | 2,590 | 648 |
| `guide-moving` | 2,280 | 570 |
| `guide-moving-lead` | 802 | 201 |
