# ADR-0020: Hand a chat over to a fresh conversation in place, on its own word

- **Status:** Superseded by [ADR-0030](0030-scope-of-the-native-window.md)
- **Date:** 2026-11-09

## Context

A chat that orchestrates long work fills its context window with
coordination: helper answers, notices, decisions. Past a point every call costs
the whole context again, and the CLI's own compaction keeps a summary it writes
itself, which loses what an orchestrator owes (which helper was asked what,
branches and SHAs, decisions made with the person). The workaround, a handoff
file written by the chat and a new chat started by hand, broke the
helper tree, as helpers, their debts and notices stay keyed to the old chat id.

Options weighed (two analyses, 2026-11-08): a successor session in the same row
or a new one beside it, both needing helpers, debts, waits and notice state moved
to a new owner; CLI hooks (`SessionStart` with `clear` or `compact`), which can
re-inject a file but cannot make the model write one; a fresh CLI process behind
the same chat id, generation-fenced; or the CLI's own reset typed into the chat:
Claude Code's `/clear`, Codex's `/new`. A live validation (Claude Code
2.1.319, Codex 0.167.0) found the reset keeps everything the switch needs: the
same process, Tonarius's MCP connection (Codex re-initializes it with the same
token), Tonarius's instructions and hooks, and Tonarius already follows a chat onto its
new transcript (`read.rs` `moved_to`). Tonarius's MCP server cannot announce a new
tool to a running CLI (no server-to-client stream; Codex's `list_changed` is off
by default). The constraint: never for every session, only one the person
opts in, with a threshold.

## Decision

Reset in place, opt-in per chat, on the session's own call (`agents/handoff/`):

- **Opt-in.** A person's chat with Tonarius tools gets "Auto-handoff at N%" in the
  new-chat dialog or its What Tonarius applied panel, kept on the chat and passed at
  every start (`handoff` in its registry settings). Only such a chat is offered
  `tonarius_session_handoff` in `tools/list`; the tool refuses any other caller.
  Turned on while the chat runs, the window resumes its CLI on the same
  conversation once it is idle, so the CLI lists the tool. (Amended
  2026-11-12 by [ADR-0024](0024-handoff-on-request.md): every person's chat
  with Tonarius tools is listed the tool, and a call is answered only under an
  open ask, the threshold's, the person's Hand off now or a move's; the
  threshold is one trigger of three.)
- **Trigger.** At each turn's end Tonarius reads the chat's context (`Context::of`);
  past the threshold one notice, and a firmer one near where the CLI would
  compact; once each per conversation, or again after the CLI compacted it
  before a handoff. What they and the tool say of how to write the handoff is
  [ADR-0022](0022-content-tonarius-serves-at-its-own-trigger.md). Tonarius never
  switches by itself.
- **The call.** `tonarius_session_handoff({file})` takes no target: it acts on the
  chat its token is. Refused while the CLI's own jobs or subagents run (named).
  The file is checked (Markdown or text, absolute, no link, at most 128 KB, UTF-8,
  not inside Tonarius's data folder) and copied to `<data>/handoffs/<chat>/<n>.md`
  with its SHA-256.
- **The switch.** A machine whose phases are saved (`handoffs.json`): Scheduled
  (notices to the chat and text sent to it wait) → at rest on two looks with no
  draft → Resetting (Tonarius types `/clear` or `/new`, fixed text) → the CLI on
  another conversation (Claude Code's registry session id, Codex's thread in its
  title) → Prompting (Tonarius types `[Tonarius handoff N` with the copy's path and a fact
  block it writes itself: helpers with task, state, branch, SHA and worktree,
  answers owed, text held, accounts and their use, the chat's settings) → the new
  transcript holds the prompt → done, and what waited goes in. A core that stops
  mid-switch leaves it Recovering: once the chat is back, the old conversation
  means try again (twice at most), a new one means type the prompt if it is not
  in. A failure before the reset tells the old conversation and leaves it as it
  was; one after tells the new one what it is and where to start.
- **Window.** One row; a divider over the terminal: "Handoff N · time · open
  handoff · previous conversation", the latter in the read-only transcript view.
  Codex's chat name is pinned (a conversation's first prompt that is Tonarius's is
  no name).

## Consequences

- The chat id, token, helpers, debts, waits and notice state never move: no
  reparenting or owner transfer exists, and none is needed.
- The CLI's own background jobs and subagents cannot cross; the session must end
  them first. Tonarius helpers cross untouched.
- The switch rests on two CLI behaviors Tonarius does not control: what `/clear` and
  `/new` keep (docs/cli-compatibility.md) and how each CLI says it is on a new
  conversation. A CLI that changes either fails the switch before or after the
  reset, never silently; `cli-upgrade` checks both.
- The handoff is still a summary a model writes. Tonarius makes it deliberate and
  adds the facts that go stale in a file, but cannot make it complete.
- Turning auto-handoff on for a running chat restarts its CLI once (same
  conversation): a few seconds, at a moment the chat is idle. (Since
  [ADR-0024](0024-handoff-on-request.md) only a CLI started before the tool
  was listed to it needs that resume.)
- New attack surface, kept to the caller's own chat: a tool with no target, a
  file copied from a path the session names (checked against Tonarius's folder and
  links), and fixed text typed into the person's terminal (threat model §5).
