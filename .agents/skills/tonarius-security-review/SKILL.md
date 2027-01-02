---
name: tonarius-security-review
description: >-
  Security review of a Tonarius change against docs/security/threat-model.md: which of Tonarius's own trust boundaries it crosses, which rows it touches, the negative tests it needs, an independent adversarial review, and the threat model kept true. Use it before calling a change done that touches the hub or MCP tools and who may call them, the window–core link, how a CLI process is launched, private files and ACLs, writes into account, project or Library folders, the updater, installer or CLI downloads, Docker environments (their driver, images, control link, Docker proxy and approvals), or release signing; and when someone asks "is this safe?" or for a security review of Tonarius code. It covers Tonarius's own surfaces, not the CLIs' modes, sandboxes or network.
---

# Security review

`docs/security/threat-model.md` is the map: the assets, the actors, the trust
contract for Tonarius's tools, and the list of its parts in
`docs/security/threat-model/`: a STRIDE table per boundary, the MCP
authorization matrix, the limits of Tonarius's admission, the findings and the
accepted risks. Section numbers are those of that list: §5 here is the part it
gives for 5.
A review places the change on that map, checks it against the rows it lands
on, proves the refusals with tests, and keeps the map true.

## What Tonarius answers for, and what it does not

Tonarius is a runtime for Claude Code and Codex that imposes as little of its
own as it can (`docs/adr/0030-scope-of-the-native-window.md`). It answers for **its own surfaces**:

- the hub's tokens and who it admits to which tool, and a session's reach
  over the sessions under it (its subtree);
- Tonarius's files and their ACLs: the data folder, the core's endpoint, the
  secrets Tonarius keeps;
- the link between the window and the core;
- the updater and the CLI downloads;
- the Docker environments Tonarius makes: what the host does to the engine and to
  a guest, the image it takes, and what a guest may ask of the host.

It guarantees **nothing about the CLIs' own security**: their permission
modes, sandboxes and network are theirs, run as their settings and the flags a
session asked for say. Modes are not ranked
(admission is `agents/admission.rs`), and what a CLI observably does
is recorded in `docs/cli-compatibility.md`, not claimed as Tonarius's. Tonarius
compares one bit (ADR-0046, `agents/authority.rs`): a session is unrestricted
in Claude Code's `bypassPermissions` or Codex's `danger-full-access`, whatever
the approval, and held in any other mode.

This decides what a finding is. A change that passes a mode, an approval or a
sandbox flag a caller asked for is reviewed for Tonarius's side only: is the value
spelled exactly or taken from a fixed list, does it go as an argv element
never through a shell, is it the right session that may name it (admission),
and does Tonarius's text claim nothing the CLI does not guarantee. "The CLI's
sandbox does not contain X" or "one held mode allows more than another" is
not a finding against Tonarius: say it is the CLI's and leave it out of the
verdict. Do not ask for a ranking of held modes. A way past the one bit is a
finding: a held session that, without the operator's yes, starts an
unrestricted helper or has a helper's permission allowed; a say that outlives
its process or turn; or a request that shows the operator less than their yes
covers, or says it holds for less long than it does. What else stays Tonarius's:
no helper rooted in, inside or above the data folder (`reaches_tonarius`), text a
CLI reads as a command going only into one's own helpers (`command_reach`),
no token or hub secret on a command line or in a log.

## 1. Place the change

From the diff (`git diff master...`, or the branch the change was cut from),
list every boundary it crosses. First read `docs/security/threat-model.md`
whole: its table of parts (§4) has the boundaries there are, and the table here
is only a way in. A boundary there and not here is still one to check. Then
read each part a boundary's row names below, whole: every part fits in one or
two reads. In the report, give each boundary one line: read, or not touched
and why.

| Boundary | Code that puts a change on it | Read in `docs/security/threat-model/` |
|---|---|---|
| B2 window → core (the core's endpoint: a named pipe on Windows, a Unix socket elsewhere; no token, the OS-attested peer is the key), and the window's own commands, run in the window process | `endpoint/`, `peer/`, `ipc.rs`, `coreproc.rs`, `corecmd.rs` (`COMMANDS`, dispatch), `corelink.rs` (`passes`), `native.rs` (`dispatch`, `OWN`, `OWN_SENT`) and `native/` (`panels.rs`, `dialogs.rs`, `desktop.rs`), `boundary.rs` (account and folder path arguments) | `b2-endpoint.md`; `b2-environment-links.md` for what goes to or comes from a guest; `b2-window-commands.md` for files, the editor, settings and hooks |
| B3 sessions → hub (hooks, MCP): who is admitted to which tool, and how far | `hub.rs`, `admit.rs`, `mcp/` (`dispatch.rs`, `args.rs`), `agents/registry.rs`, `agents/admission.rs`, `agents/answer.rs`, `agents/authority.rs`, `agents/escalate.rs`, `agents/operator.rs`, `agents/handover.rs`, `agents/spawn/`, `background/ask.rs`, `background/appserver.rs`, `background/events.rs`, `crates/window/src/dialogs/approval.rs`, `crates/window/src/dialogs/mod.rs` | `b3-hub.md`, `authorization.md`; `b4-helpers-and-approvals.md` for spawns, approvals and `background/` |
| B4 core → CLI processes: how they are started, not what their mode allows | `pty/spawn.rs`, `pty/start.rs`, `background/command.rs`, `claude/launch.rs`, `codex/launch.rs`, text Tonarius types into a session | `b4-launch.md`; `b4-helpers-and-approvals.md` for a helper |
| B5 core → account and project folders | `library/`, `accounts.rs`, `account_settings/`, `claude/trust.rs`, `codex/trust.rs`, `codex/config.rs`, `claude/oauth.rs` | `b5-account-and-project-folders.md`; `b5-library.md` for `library/` |
| B6 updater | `desktop/updater.rs` (its key in `src-tauri/updater.json`), `windows/installer.nsi`, release signing | `b6-updates.md` |
| B7 managed CLI downloads | `cli.rs`, `claude/cli.rs`, `codex/cli.rs` | `b7-cli-downloads.md` |
| B8 host provisioner and guest → the Docker Desktop engine: what the host creates, updates, stops and removes, the relay into a guest, a guest's Docker requests | `environments/driver.rs`, `lifecycle_driver.rs`, `update.rs`, `update_driver.rs`, `process.rs`, `coordinator.rs`, `store.rs`, `inspect.rs` (all in `environments/`), `core_volume.rs`, `crates/docker-proxy/`, `docker/env-tonarius/` | `b8-docker-engine.md` |
| B9 host image selector → the environment channel and registry | `environments/image.rs`, `image_claims.rs`, `artifact.rs`, `image-baseline.json`, `.github/workflows/env-image.yml`, `scripts/env-image-*.ps1` | `b9-environment-image.md` |
| B10 native core → guest core: the control link, settings and Library transfers, and every text a guest gives (it is not trusted) | `environments/control.rs`, `monitor.rs`, `monitor/`, `seed.rs`, `facts.rs`, `said.rs`, `library/exchange/` | `b10-guest-core.md` |
| B11 native core → Docker proxy sidecar: held requests, the operator's approvals, host-read and network grants | `environments/sidecar.rs`, `approvals.rs`, `host_read.rs`, `net_join.rs`, `crates/docker-proxy/`, `crates/window/src/dialogs/held.rs` | `b11-docker-proxy.md` |
| B12 a question page's browser → the window process: a listener on loopback, who may speak as the page, the browser Tonarius starts | `questions/serve.rs`, `pages.rs`, `browser.rs`, `deliver.rs`, `web/` (all in `questions/`), `native/question_pages.rs` | `b12-question-browser.md`; `b2-window-commands.md` for the form and the store |

Also: private files and ACLs (`secret.rs`, `paths.rs`; F4 in `findings.md`), the
installer (`src-tauri/windows/installer.nsi`, `hooks.nsh`; `installer.md`), the
NVIDIA driver profile (`desktop/gsync.rs`; `nvidia-profile.md`), the
single-instance hand-over (`desktop/single.rs`; R9 in `accepted-risks.md`)
and the terminal's answers to a program's queries
(`crates/window/src/term/`; it draws a CLI's text, answers its queries back
into the session and allows one guest clipboard write under a local copy grant,
`b2-environment-links.md`), and release signing and the
supply chain (`scripts/release-*.ps1`, the release workflows; `b6-updates.md`,
`supply-chain.md`). If none
applies, say so and stop. Grep every path above against the tree before relying on it:
a path that is gone means the row naming it is stale too.

## 2. Check each row it lands on

For each boundary, read its STRIDE table, with the text under the ID (such as
`B3-S2`) that a row links to, and ask of the diff:

- Does a "mitigated" or "fixed" row still hold? The row names its mechanism and
  file; confirm the change keeps it on every path, including new ones (a new
  MCP tool, a new command, a new spawn path, a new file written).
- New MCP tool or a new target for an old one: which row of the matrix (§5,
  `authorization.md`)
  covers it, which check guards it (`authorize`, `authorize_send`,
  `authorize_view`, `write_reach`, `in_scope`, `scope_all_in`, `beneath`,
  `persons_chat_only`, `answer_reach`, `command_reach`, `reaches_tonarius`), and
  does it respect the trust contract in §3: a caller acts only on the sessions
  under it, writes go in only from above (ADR-0025, ADR-0028), a helper never
  reaches `scope: "all"`, a person's chat is never anyone's descendant? A
  change that widens who may act on whom (a lead answering a grandchild, a
  sibling writing, a helper notifying the person) changes the admission
  model: that is a decision for the person, with the matrix row and its test
  updated, not a detail.
- A new window command or core command: the list it joins (`corecmd::COMMANDS`
  and its lane, which `corelink.rs` `passes` and the core's endpoint
  (`coreproc.rs` `off_lane`) both hold each frame to; or `OWN` / `OWN_SENT` in `native.rs` or `native/` for one the
  window process runs itself, with `every_command_the_window_names_is_dispatched`),
  whether its path arguments are `AccountPath` / `AbsPath`, what it can write
  into the data folder or an account and whether it can be steered through a
  link. Any same-user process the endpoint admits can send a core command,
  not only the window, each on its own lane (the core holds every frame to
  its command's lane, `coreproc.rs` `off_lane`), say it is a window and hear every event, sessions' output
  among them, and ask the protocol's `shutdown` (threat model B2).
- New input from a less trusted side: is it bounded (size, time, count) and
  parsed strictly, as B2/B3's H2 rows require?
- New file with a secret or state another user could read or replace: created
  private (`secret::create_private` / `open_private` / `write_private`), no
  link followed, ACL checked where the threat model says it is?
- Launch: argv only, never a shell; values checked against fixed lists;
  inherited session variables stripped; no token or hub secret on a command
  line or in `tonarius.log`.
- Does it widen a §6 limit (`authorization.md`) or touch an §8 accepted risk
  (`accepted-risks.md`)? Then it is a decision
  for the person, not a detail.

## 3. Negative tests

Each refusal the change relies on gets a test that the forbidden thing is
refused, beside the code, as the existing ones do (`agents/admission.rs`,
`agents/answer.rs`, `agents/registry.rs`, `hub.rs`, `mcp/`, `secret.rs`
tests): e.g. a caller outside the target's subtree, a write from a sibling or
from below, a token of another session, an oversized or slow body, a command
the allowlist does not name, a link where a folder should be. A matrix row
whose "Tested" would turn "no" is a gap to close or to name.

## 4. Independent adversarial review

Your own reading is anchored on your intent. Get a second one from a reviewer
that did not write the change, ideally the other model family (a fresh
subagent or the other CLI, where available). Give it the diff, the boundaries
from step 1 and the threat model path, not your conclusions, and ask it to
break the change: find a path from a less trusted actor (§3) to an asset (§2)
the change opens or leaves open, through Tonarius's own surfaces. Check each claim
it makes in the code before accepting or rejecting it; a claim that rests on a
CLI's mode or sandbox being weak is out of scope (see above).

## 5. Keep the threat model true

Update the part it belongs to in the same change when it adds a tool,
command, listener, file or download; moves a mitigation (line references
included); fixes or opens a finding; or changes what §5 or §6 says. A new
residual goes in §7 (`findings.md`) or §8 (`accepted-risks.md`) with why it is
accepted. A row holds the threat and its status in brief; what is longer goes
under a heading with the next free ID, which the row links to.
`scripts/check-threat-model.ps1` holds each file to its size and its links.

## Report

Each boundary of §4: crossed, or not and why; per STRIDE / matrix row: holds, changed (how), or broken
(with the path); what is the CLI's and so out of scope, named as such;
negative tests added; what the independent reviewer found and what you made
of each point; threat-model edits; anything left for the person's decision.
