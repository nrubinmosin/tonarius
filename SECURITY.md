# Security policy

## Supported versions

Only the latest release on
[GitHub Releases](https://github.com/nrubinmosin/tonarius/releases/latest) gets
security fixes. Tonarius updates itself, so a fix ships as a new release; older
versions are not patched.

## Reporting a vulnerability

Report privately through GitHub's
[Private Vulnerability Reporting](https://github.com/nrubinmosin/tonarius/security/advisories/new)
(the repository's **Security** tab, **Report a vulnerability**). Please do not
open a public issue, discussion or pull request for a suspected vulnerability.
The same channel takes a bug that cannot be told without real names (of an
account, project, chat, computer or person, or a path) or without lines of the
log: a public issue takes neither.

A useful report says which version and OS, what an attacker needs (local
account, a session's MCP token, a malicious repository, a network position),
the steps or a proof of concept, and the impact you observed.

## Response targets

| Step | Target |
| --- | --- |
| Acknowledge the report | 3 business days |
| Initial assessment and severity | 10 business days |
| Fix released for critical or high severity | 30 days |
| Fix released for medium or low severity | next regular release, or 90 days |

You are kept informed through the advisory, credited in it unless you prefer
otherwise, and asked before details are published. Tonarius is maintained by one
person; these are targets, not guarantees.

## Scope

In scope: the Tonarius app built from this repository, including

- the core process, its window-to-core endpoint (a named pipe on Windows, a
  local socket elsewhere), its loopback hub for hooks and MCP, and their
  authentication;
- authorization between agent sessions through Tonarius's MCP tools;
- the files Tonarius writes: its data folder, account folders it syncs into;
- how Tonarius launches the CLIs (arguments, environment, hook commands);
- the updater and the release signing chain;
- how Tonarius downloads, verifies, installs and selects the CLI binaries it runs;
- the native GPUI window and the commands its host handles or forwards to the core.

Out of scope:

- vulnerabilities in Claude Code, Codex, the model APIs or other dependencies
  themselves (report them upstream; a way Tonarius makes one worse is in scope);
- the CLIs' own permission modes, sandboxes and network: Tonarius runs them as
  asked and guarantees nothing about them. What an agent does within the mode
  or sandbox its session runs in, a helper's as its spawn named it, and
  prompt injection that stays inside that, is the CLI's;
- what a session does through Tonarius's tools within the authority they grant.
  Enabling Tonarius's tools for a session grants it orchestration authority over
  the sessions under it. See "Trust contract" and "Limits of Tonarius's own
  admission" in the threat model. A way for a session to reach past what the
  threat model's MCP authorization matrix grants (send to, answer for, stop or
  delete a session not under it, type a command into one; a person's chat
  may, with `scope: "all"`, send text to and answer model questions in the
  person's other chats), to act without the hub's token, or otherwise to
  break that contract, is in scope;
- attacks that need unsandboxed code already running as the same OS user,
  unless Tonarius hands that code more than it already has;
- exactly what an entry of the threat model's
  [list of accepted risks](docs/security/threat-model/accepted-risks.md)
  describes, and nothing wider, and the documented limits of Tonarius's own admission; its residual findings
  (F3, F10) are not out of scope;
- denial of service that needs local access and only affects the attacker's
  own sessions.

## Threat model

The assets, trust boundaries and the status of every finding are documented in
[docs/security/threat-model.md](docs/security/threat-model.md) and its parts, the
accepted risks in
[one list](docs/security/threat-model/accepted-risks.md); the part on
the [supply chain](docs/security/threat-model/supply-chain.md) lists the checks CI runs
and what they leave open.
