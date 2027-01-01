# ADR-0037: Use listed library folders for skills

- **Status:** Accepted; amends [ADR-0026](0026-session-roles-at-memory-level.md)
- **Date:** 2026-12-02

## Context

Claude Code let Tonarius replace or omit an account's instructions for a listed
folder. Codex always reads its account's instructions and has no switch to
leave them out for one session. The folder control offered different
behavior depending on the CLI.

## Decision

Listed folders select skills for both CLIs. Library instructions are
selected by account and role.

## Consequences

Both CLIs use the same library selection rules. A session in a listed folder
gets its account instructions and any instructions selected for its role.
Folder skills still use the existing per-session delivery for each CLI.
