# Tonarius threat model

Scope: the Tonarius desktop app as built from this repository (the Rust app in
`src-tauri/src`, its native window in `src-tauri/crates/window`). Line
references are to the tree this document is committed with. Method: data-flow diagram,
trust boundaries, STRIDE per boundary, then the status of every finding and
what is accepted.

What Tonarius answers for, and what it does not
([ADR-0030](../adr/0030-scope-of-the-native-window.md), amendment of 2026-11-20): Tonarius is a
runtime for the CLIs that imposes as little of its own as it can, plus the
conveniences around them (the three roles with Tonarius's tools, the library).
Its own surfaces are in scope: the hub's tokens and who it admits to which
tool, a session's reach over the sessions under it, Tonarius's files and their
ACLs, the link between the window and the core, the updater and the CLI
downloads. **The CLIs' own security is not**: their permission modes,
sandboxes and network are theirs, and Tonarius guarantees nothing about them. A
session runs in the mode it asked for, or, where nothing asked, in what its
CLI's own settings say. One thing about the modes is Tonarius's to answer for
([ADR-0046](../adr/0046-authority-is-one-bit.md)): through Tonarius's tools a
session that does not run unrestricted neither starts a helper that does nor
allows a helper's permission, unless the operator lets it. What was measured
of the CLIs is kept as observations in
[CLI compatibility](../cli-compatibility.md), not as Tonarius's claims.

## 1. System overview

Tonarius is a single-user desktop app that runs Claude Code and Codex CLI sessions
on the user's behalf. Two OS processes of the same executable cooperate:

- the **window process** draws the native window (`crates/window`) and
  answers its commands (`native.rs`), passing the sessions' on to the core;
- the **core process** owns every running session, the hook/MCP listener and
  the state that must outlive a window (`coreproc.rs`).

```mermaid
flowchart LR
  subgraph host["One OS user session"]
    W["Window process<br/>native window (crates/window),<br/>native.rs, corelink.rs"]
    C["Core process<br/>coreproc.rs, corecmd.rs, agents/"]
    H["Hub: loopback HTTP<br/>hub.rs (hooks, /mcp)"]
    S["CLI child processes<br/>claude / codex<br/>pty/, background/"]
    D[("Tonarius data dir<br/>core/ (core.json: pid, endpoint),<br/>hooks/, mcp/,<br/>settings, logs, agents.jsonl,<br/>managed CLI binaries")]
    A[("Account folders<br/>CLI credentials, settings,<br/>skills")]
    P[("Project folders<br/>and worktrees")]
    Q["Question page's browser<br/>Edge or Chrome, a profile of its own"]
  end
  GH["GitHub Releases<br/>latest.json + signed bundle"]
  API["Anthropic / OpenAI APIs"]
  VR["Vendor CLI releases<br/>downloads.claude.ai,<br/>github.com/openai/codex"]

  W -- "named pipe / Unix socket,<br/>peer attested by the OS,<br/>ipc.rs frames" --> C
  C -- "spawn argv + env, pty I/O" --> S
  S -- "hook POST (per-chat secret)<br/>MCP POST (bearer token)" --> H
  H --> C
  C -- "reads/writes" --> D
  C -- "library sync, OAuth refresh,<br/>trust + settings edits" --> A
  S -- "reads credentials" --> A
  S -- "reads/writes code" --> P
  C -- "reads: .git files, git check-ignore" --> P
  S -- "HTTPS" --> API
  W -- "starts, in a job" --> Q
  Q -- "loopback HTTP, one page's listener,<br/>ticket and secret, process checked" --> W
  W -- "HTTPS, minisign-verified" --> GH
  C -- "HTTPS; Claude Code: manifest signed by a pinned key,<br/>Codex: sha256 from the same origin,<br/>and on Windows the publisher's Authenticode<br/>cli.rs, claude/cli.rs, codex/cli.rs" --> VR
  C -- "install, then exec<br/>(the managed copy only)" --> D
```

## 2. Assets

| Asset | Where | Why it matters |
| --- | --- | --- |
| CLI credentials (OAuth tokens, API keys) | account folders, e.g. `.credentials.json` (`claude/oauth.rs`) | account takeover, spend |
| Access to the core's endpoint | a named pipe on Windows, a socket in `core/` elsewhere (`endpoint/`), named in `core/core.json`; no credential anywhere, the OS's word on the connecting process is the key ([ADR-0021](../adr/0021-core-endpoint-by-os-identity.md)) | full control of the core: spawn any session in any mode |
| Hub run key (256 bits, `hub.rs mint_key`) and the per-chat secrets derived from it (`hub.rs chat_secret`) | key in core memory only. [A-S1, with a residual (R12)](#a-s1-the-hook-secrets) | forge that chat's hook events |
| Per-session MCP bearer tokens (160 bits, `agents/registry.rs`) | the `TONARIUS_MCP_TOKEN` environment of each tooled session (`codex/launch.rs:269`, `pty/start.rs:87`, `claude/launch.rs:103`); never on disk | act as that session through Tonarius's tools |
| Source code and git state of the user's projects | project folders, worktrees | integrity, confidentiality |
| The approved hooks: their versions and the index of approvals and ticks | `<data>/library-hooks/`, owner-only (`library/hooks/store.rs`) | a command that every session of the ticked accounts runs without asking |
| Prompts, transcripts, agent history | CLI transcript dirs; `agents.jsonl` (`agentlog.rs`) | may hold pasted secrets |
| Question pages and the person's answers, also to chats of environments | `<data>/question-pages/`, owner-only (`questions/store.rs`); an open one also in its browser (B12) | the person's decisions and words, typed into a chat as theirs; lost work |
| Integrity of the Tonarius binary | install dir, updater | code execution as the user |
| Availability of the PC and sessions | `power/`, `agents/` kill/delete | lost work, forced shutdown |
| Docker environment identity and data | private host `docker-environments/registry.json` and the selected engine's named volume | starting foreign workloads or losing access to guest code, settings and accounts |
| Docker Desktop engine access | its host named pipe and guest Unix socket | control over engine workloads and host files shared with Docker |

### A-S1. The hook secrets

A Claude Code chat's and a Codex chat's secret is in its CLI's environment,
`TONARIUS_HOOK_URL` (`claude/launch.rs` and `codex/launch.rs` `chat_args`),
readable by every process the session runs, as `TONARIUS_MCP_TOKEN` is, never in a
settings file, on its command line, in what Tonarius says it applied or in
`tonarius.log`, and stripped from what a CLI inherits (`pty/spawn.rs`
`INHERITED_SESSION_VARS`); its hooks post it to loopback alone (unless a
settings `env` sets `TONARIUS_HOOK_URL` itself, where curl posts the bodies to
that destination: R12), by the curl at an absolute path found at the launch
(no project folder searched, as cmd would: on Windows System32's alone,
elsewhere only PATH's absolute entries, with symlinks resolved to regular
executable files). Writers of an absolute PATH entry or its resolved target
are out of scope, as for git: they choose what the person's own shell runs.

The core probes curl without inherited environment variables (only
`SystemRoot` on Windows), so Tonarius session secrets and provider credentials do
not reach the probe. Hooks use `-q` (no `.curlrc` adding a proxy or a trace)
and `--noproxy "*"` (no inherited proxy variable taking the URL or the body
off the machine) (`codex/hooks.rs` `command`, test
`the_command_stays_on_loopback_quiet_and_names_the_variable_not_the_url`; a
Claude Code chat's the same curl command with a zero exit, as exit 2 would
block its prompt, and shell-level output suppression on Unix
(`claude/launch.rs` `hook_command`). On Windows a deleted or killed curl can
leave a shell diagnostic on stderr with exit 0. Claude Code 2.1.330 uses only
stdout for model-facing success content); a helper gets none


## 3. Actors

| Actor | Capability assumed | Trusted? |
| --- | --- | --- |
| Local user | drives the UI, owns the OS account | yes |
| Agent session (CLI child) | runs as the user; may be prompt-injected by repository content, web pages, tool output or another session's text | partially: whatever its CLI's own mode or sandbox holds (the CLI's, not Tonarius's), and with Tonarius's tools by the trust contract below |
| Other process of the same OS user | can read the user's files and process environments, connect to loopback | no defense intended: same-uid is the OS trust boundary (R3) |
| Other local OS user (multi-user Unix, shared Windows host) | can connect to 127.0.0.1, can read what file modes or ACLs let them | no |
| Web page in a browser on the same machine | can send simple cross-origin requests to 127.0.0.1 | no |
| Network attacker | on-path for HTTPS; can host content agents fetch | no |
| Release-signing key holder | signs updates | yes (single maintainer key, R7) |
| CLI vendors' release infrastructure | publishes the Claude Code and Codex binaries Tonarius downloads | Claude Code: its release key, pinned in Tonarius, not the bucket that serves it. Codex: yes off Windows; on Windows its program files must also carry the publisher's Authenticode signature (F10) |
| Docker Desktop Linux engine | resolves local resource identities, reports mount and container configuration, starts containers | yes, its CLI comes from Program Files (B8) |
| Guest process or other Docker client | can use the engine socket or modify guest-writable volume contents | not trusted to tell the host what to execute, open or delete (B8) |

### Trust contract for Tonarius's tools

Enabling Tonarius's tools for a session grants it **orchestration authority over
the sessions under it**: what it spawns, it sends to, answers for, stops and
deletes, with the account and guide reads of section 5; a person's chat also
has the cross-chat, notification and power reach listed there. Tonarius does not
rank the CLIs' modes (the 2026-11-20 amendment of
[ADR-0030](../adr/0030-scope-of-the-native-window.md)). It tells one thing about them
([ADR-0046](../adr/0046-authority-is-one-bit.md)): whether a session runs
**unrestricted**, in Claude Code's `bypassPermissions` or in Codex's sandbox
`danger-full-access`, whatever its approval. Every other mode is held.
The code meets this contract within the limits in section 6.

- A helper it spawns runs in the mode the spawn names; where it names none,
  in what its CLI's own settings say for that account and folder, or in the
  CLI's Auto where they say nothing. It runs unrestricted, or in settings Tonarius
  cannot read, only if its parent runs unrestricted or the operator allows
  that spawn (`agents/authority.rs`). No helper is rooted in, inside or above Tonarius's
  data folder or the accounts folder, or in or inside the Library's folder
  (`agents/admission.rs` `refuse_tonarius`), whatever its mode: those are
  Tonarius's own files, the sign-ins, and the texts every session gets.
- Every helper runs in the background, in the core. A chat the window runs is
  the person's own and never anyone's descendant (`ensure_*_session` registers
  it with no parent), so no agent interrupts, stops, deletes or approves for
  it. The one exception is an answer to a model's question in another of
  the person's chats, asked with `scope: "all"`: Tonarius presses the keys that
  answer that dialog, or, for a question with no dialog, types the answer as
  a message opened `[From session <id> via Tonarius]`; never a permission dialog
  or a CLI's own list (`agents/answer.rs` `answer_reach`, `answer_message`).
- A helper the person opens as a chat is handed over to them for good
  (`agents/handover.rs`): from one registry hold on, its former parent can no
  longer send to, read or wait on it as its own, stop or delete it, and is owed
  nothing by it; while it is being opened its parent can neither stop nor
  delete it. With `scope: "all"` it reaches it as any of the person's chats.
  A delete and an opening exclude each other per helper (`background::claim_delete`,
  `promoting`), and no turn starts under either, so a delete that checked
  ownership and idleness removes what it checked, and a removal
  that finds a taken-over chat refuses. A send whose text went in just before a
  handover registers no debt on the person's chat (`owe_from_at`, the handover
  count), and a notice's delivery and the handover of a session it tells of
  exclude each other (notifier `hand_off`), so a notice is either in before
  anything changes hands or not typed. A confirmation said twice hands over
  once. Waits re-check
  their `scope` on every look and before handing anything over, a `wait_many`
  returning a revoked session as `refused` with nothing of it; history stops at
  a link's current owner and at a run the log records as taken over. An opening
  survives a core restart held (`helpers.json`), the window settles it with
  retries, and one never settled goes back to the parent after 15 minutes with
  a notice; until then a pane cannot start a helper's id.
- `tonarius_session_answer` with `allow`, or an answer to a list the CLI holds its own
  screen on, works only on the caller's own helpers (and theirs). An `allow` of
  a permission counts from a caller that runs unrestricted; any other's goes
  to the operator, whose yes goes as far as the CLI takes an answer to that
  ask, which the dialog says (`agents/answer.rs` `may_allow`,
  `background/ask.rs` `reach`). A deny is free.
- Text a CLI reads as a command (`/` slash command, `!` shell mode) goes only
  into the caller's own helpers (and theirs), never into a person's chat or
  another's helper (`agents/admission.rs` `command_reach`).
- Stopping a turn (`tonarius_session_send` with `interrupt`) works only on the caller's own
  helpers and theirs, of either provider, as kill and delete do (F12).
- A helper, one spawned with tools (a lead) included, reaches only its own
  subtree: every tool refuses it `scope: "all"` and any session not under it,
  its parent and the person's chats among them, and it neither notifies the
  person nor sets the PC's power
  ([ADR-0025](../adr/0025-a-helper-reaches-only-its-own-subtree.md)). An
  injection into a helper stays in its tree.
- From a person's chat, reading and waiting on other sessions, and sending
  plain text to and answering a model's question in the person's other chats,
  stays open (R1), as that is how the person's chats hand work to one another,
  but only when the call says `scope: "all"`; text sent so, an answer
  typed in as a message included, arrives opened `[From session <id> via
  Tonarius]`, not as the user's own words.
- Text and answers go into a helper only from the sessions above it: its
  parent, a lead between, the chat at the top
  ([ADR-0028](../adr/0028-writes-into-a-helper-come-from-above.md)). Another
  chat, a sibling and that chat's helpers are refused, `scope: "all"` or not,
  and a helper with no chat above it takes no agent's writes; reading and
  waiting stay open.
- A helper reaches out of Tonarius only as far as its spawn asked: it gets Tonarius's
  MCP server only when spawned with `tools: true`, and starts without its
  account's MCP servers and connectors unless spawned with `connectors: true`;
  every helper always starts without memory, Claude Code's auto-memory and
  Codex's memories alike (F13; how far a Codex helper's run can be kept from
  its servers is section 6's).
- Every argument a tool is called with is checked against its schema before
  it runs: what it does not know or cannot take is refused, never passed over
  (F14).

## 4. Trust boundaries and STRIDE

Each boundary has a part of its own in [threat-model/](threat-model/), as have
sections 5 to 9: "section 5" or "§5" in code and docs is the part with that
number here. The window renders no web page and no markup from a CLI's text:
terminal output is drawn as terminal cells, and the file viewer renders
restricted Markdown. A question page is shown by a browser, which is a boundary of
its own (B12). A change that rendered a page or a CLI's markup in the window would
be another.

| Section | IDs | Covers | Part | Read it when |
| --- | --- | --- | --- | --- |
| 4 | B2 | The core's endpoint: who may connect, which commands it takes, stops for an update | [b2-endpoint](threat-model/b2-endpoint.md) | `endpoint/`, `peer/`, `ipc.rs`, `coreproc.rs`, `corecmd.rs` or `corelink.rs` changes, or a core command is added |
| 4 | B2 | The window's links to environments: clipboard, attachments, file links, notices, settings copied between targets, question pages | [b2-environment-links](threat-model/b2-environment-links.md), [b2-question-page-offers](threat-model/b2-question-page-offers.md) | the window sends something to a guest or shows or does something a guest said |
| 4 | B2 | The window's own commands: files, folders, the editor, account settings, the Library's hooks, drafts | [b2-window-commands](threat-model/b2-window-commands.md) | `native.rs` or `native/` changes, or the window opens, reads or writes a file |
| 4 | B3 | The hub: hooks, MCP, Tonarius's settings through tools | [b3-hub](threat-model/b3-hub.md) | `hub.rs`, `admit.rs`, `mcp/`, `agents/admission.rs`, `agents/authority.rs` or `agents/registry.rs` changes, the hook command does (`codex/hooks.rs`, `claude/launch.rs`), or who may call a tool |
| 4 | B4 | How a CLI process starts, what it is given, its jobs, what the log keeps | [b4-launch](threat-model/b4-launch.md) | a launch changes (`claude/launch.rs`, `codex/launch.rs`, `codex/hooks.rs`): arguments, environment, the hook command, role layers, trust for one start, process jobs |
| 4 | B4 | Helpers: unrestricted work, permission requests, the operator's answer, the app-server channel | [b4-helpers-and-approvals](threat-model/b4-helpers-and-approvals.md) | a spawn, an approval or a helper's channel changes |
| 4 | B5 | Account and project folders: settings, sync, trust, sign-in, deletion, folder checks | [b5-account-and-project-folders](threat-model/b5-account-and-project-folders.md) | Tonarius reads or writes in an account or a project folder |
| 4 | B5 | The Library: its source, copies in accounts, hooks, Review | [b5-library](threat-model/b5-library.md) | `library/` changes |
| 4 | B6 | The updater, release signing, the Linux core as a release file | [b6-updates](threat-model/b6-updates.md) | `desktop/updater.rs`, `windows/installer.nsi`, the release scripts or workflows change |
| 4 | B7 | Managed CLI downloads | [b7-cli-downloads](threat-model/b7-cli-downloads.md) | `cli.rs`, `cli/`, `claude/cli.rs` or `codex/cli.rs` changes |
| 4 | B8 | The host and a guest at the Docker Desktop engine | [b8-docker-engine](threat-model/b8-docker-engine.md) | what the host does to the engine, or what a guest may ask of it, changes |
| 4 | B9 | The environment image and its channel | [b9-environment-image](threat-model/b9-environment-image.md) | the image, its selection or its publishing changes |
| 4 | B10 | The control link to a guest core | [b10-guest-core](threat-model/b10-guest-core.md) | a message to or from a guest core changes |
| 4 | B11 | Held Docker requests and grants | [b11-docker-proxy](threat-model/b11-docker-proxy.md) | an approval, a host-read grant or a network grant changes |
| 4 | B12 | A question page's browser: the listener on loopback, who may speak as the page, the browser that Tonarius starts | [b12-question-browser](threat-model/b12-question-browser.md) | `questions/` (but for the form and the store, B2), `questions/web/` or `native/question_pages.rs` changes |
| 5, 6 | M, L | The MCP authorization matrix and the limits of Tonarius's own admission | [authorization](threat-model/authorization.md) | a tool, its targets or its checks change, `agents/admission.rs`, `agents/authority.rs` and `agents/registry.rs` among them |
| 7 | F, H | Findings and their status, the repair of data folder permissions | [findings](threat-model/findings.md) | a finding is opened or closed, or private files and ACLs change |
| 7.1 | — | The installer and the uninstaller | [installer](threat-model/installer.md) | `src-tauri/windows/` changes |
| 7.3 | — | The NVIDIA driver profile | [nvidia-profile](threat-model/nvidia-profile.md) | `desktop/gsync.rs` changes |
| 8 | R | Accepted risks | [accepted-risks](threat-model/accepted-risks.md) | a change leaves a risk open or touches one accepted before |
| 9 | — | Supply chain | [supply-chain](threat-model/supply-chain.md) | a dependency, a pin, an Action or a check of them changes |

**IDs.** `B` is a boundary, `F` and `H` a finding, `R` an accepted risk. A table
row holds the threat and its status in brief. What does not fit stands under a
heading of the same part, which the row links to: `B2-S1` is the first such text
of B2, counted through all of its parts; `A-S`, `M-S` and `L-S` are those of the
assets, the matrix and the limits, and a finding's text has the finding's ID.
A link that says "with a residual" or "with residuals" leads to a text that
leaves something open, and names the accepted risk where the text does; "among
them" says that the text leaves more open than that. Read a new text whole for
this: it does not always call what stays open a residual. An ID is never given
to something else, so a number missing from a list is of something that is
no more. A new text takes the next free number.

**Size.** A part is read whole. `scripts/check-threat-model.ps1` fails CI for a
file over 60,000 bytes or a line over 1,500 characters, and for a link to or
within these files, or in any other document, that leads nowhere.

## Where each ID is

Findings: [F1](threat-model/findings.md#f1), [F2](threat-model/findings.md#f2), [F3](threat-model/findings.md#f3), [F4](threat-model/findings.md#f4), [F5](threat-model/findings.md#f5), [F6](threat-model/findings.md#f6), [F7](threat-model/findings.md#f7), [F8](threat-model/findings.md#f8),
[F10](threat-model/findings.md#f10), [F11](threat-model/findings.md#f11), [F12](threat-model/findings.md#f12), [F13](threat-model/findings.md#f13), [F15](threat-model/findings.md#f15), [F16](threat-model/findings.md#f16), [F17](threat-model/findings.md#f17),
[F14](threat-model/findings.md#f14), [H1](threat-model/findings.md#h1), [H2](threat-model/findings.md#h2).

Accepted risks: [R1](threat-model/accepted-risks.md#r1), [R2](threat-model/accepted-risks.md#r2), [R3](threat-model/accepted-risks.md#r3), [R4](threat-model/accepted-risks.md#r4), [R5](threat-model/accepted-risks.md#r5), [R6](threat-model/accepted-risks.md#r6),
[R7](threat-model/accepted-risks.md#r7), [R8](threat-model/accepted-risks.md#r8), [R9](threat-model/accepted-risks.md#r9), [R10](threat-model/accepted-risks.md#r10), [R11](threat-model/accepted-risks.md#r11), [R12](threat-model/accepted-risks.md#r12), [R13](threat-model/accepted-risks.md#r13),
[R14](threat-model/accepted-risks.md#r14), [R15](threat-model/accepted-risks.md#r15), [R16](threat-model/accepted-risks.md#r16), [R17](threat-model/accepted-risks.md#r17), [R18](threat-model/accepted-risks.md#r18), [R19](threat-model/accepted-risks.md#r19), [R20](threat-model/accepted-risks.md#r20), [R21](threat-model/accepted-risks.md#r21),
[R22](threat-model/accepted-risks.md#r22).
