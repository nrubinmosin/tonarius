# ADR-0018: Name the MCP tools by resource and verb

- **Status:** Accepted
- **Date:** 2026-11-09

## Context

Tools named one action at a time (`tonarius_list`, `tonarius_sessions`,
`tonarius_read`, `tonarius_kill`) are costly and ambiguous: `list` mixes sessions
with accounts, and each returns every field of every row, some 800 characters a
session; a wait that returns everything a helper said, with its screen, can take
60,000 characters; a guide in one piece makes every caller read all 16 KB of it
before its first spawn; argument names mix units (`timeoutS`, `deletesInMin`)
and meanings (`tools` granting tools on a spawn and marking tool calls on a
read). What a caller needs instead is what REST gives: list and get per
resource, and verbs for actions.

## Decision

Sixteen tools named `tonarius_<resource>_<verb>` (`mcp/tools.rs`): sessions
(`list`, `get`, `spawn`, `send`, `answer`, `wait`, `stop`, `delete`), messages
(`list`), reports (`get`), accounts (`list`, `get`), runs (`list`), the guide
(`get`), notifications (`send`) and power (`set`). A `list` is compact rows a
page at a time, filtered on the registry before anything costly is read; a `get`
is one item whole. A wait returns the report by default. Units say themselves
(`…Sec`, `…Min`). The guide is read by a fixed topic per tool plus `notices`,
`restart` and `helpers` (`mcp/guide.rs`), and the instructions name the two
topics to read first. Each tool has one name; any other is an
error that lists the tools.

## Consequences

- More tools make a session's tool list longer by about 60 tokens each, and its
  polls, waits and listings cost a fraction of what whole rows would; nobody
  reads the whole guide.
- Renaming a tool breaks every agent instruction, skill and prompt that names it,
  a person's library files among them, and a running session keeps its list until
  its CLI reconnects.
- Adding a tool means choosing its resource and verb, a topic in `TOPICS` and a
  section of the guide that answers it; the tests hold each tool to a topic and
  the tool list to a size.
