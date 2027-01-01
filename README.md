# Tonarius

[![CI](https://github.com/nrubinmosin/tonarius/actions/workflows/ci.yml/badge.svg)](https://github.com/nrubinmosin/tonarius/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/nrubinmosin/tonarius/badge)](https://scorecard.dev/viewer/?uri=github.com/nrubinmosin/tonarius)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

Tonarius is a desktop app built with Rust and GPUI that runs Claude Code and Codex CLI
sessions side by side in panes, each on an account with its own isolated config,
so an Anthropic subscription and a ChatGPT one share one window. Sessions can
orchestrate other sessions through Tonarius's MCP tools (tools it offers to the
CLI over the Model Context Protocol), and Tonarius keeps its own copies of both
CLIs current.

![Four chats in one window](docs/screenshots/panes.png)

## Features

- **Panes and boards:** five boards with 1–4 panes each. Open a chat full size
  over its board and use **To board** to seat it in a pane.
- **Two CLIs, each in its own words:** Claude Code's model, effort and
  permission mode; Codex's model catalog, reasoning effort, approval and sandbox.
- **Accounts as folders:** per-account logins, settings and history
  (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`), with usage limits that cost no tokens:
  Tonarius asks Anthropic's and OpenAI's usage endpoints, which neither
  documents, with the account's own login, and falls back on the last figures
  it or the CLI has saved.
- **Status from the CLI itself:** working / waiting / background / resting, titles and
  context use read from the CLIs' own registries and transcripts.
- **Git worktrees:** a chat's box passes each CLI's own `--worktree`, for a folder
  in a git repository. Tonarius creates and removes no worktree.
- **Agents:** a session with Tonarius tools spawns helpers on either CLI and on
  the accounts you let helpers use, sends them work, answers their prompts and
  is notified when they finish. A helper with tools of its own reaches only the
  sessions under it; your chat reaches past its own helpers only when it asks
  for all sessions.
- **Background helpers** that need no window and are kept across a restart of
  Tonarius's core. The restart stops a turn in progress; a helper spawned to
  resume carries on.
- **Skills and instructions library:** your own skills and `CLAUDE.md` /
  `AGENTS.md`, laid out into accounts, with skills chosen per project folder.
  The copies go to the accounts, not into the project.
- **Power:** keeps the PC awake while sessions work; shut down, restart or sleep
  when everything is done.
- **Separate core:** sessions run in a core process that outlives the window.
  Updates can keep that core running when the core build fingerprint matches.

![The dark theme, two panes](docs/screenshots/dark.png)

## Install

Download the setup (`tonarius_<version>_x64-setup.exe`) from
[GitHub Releases](https://github.com/nrubinmosin/tonarius/releases/latest) and install
it. Setup needs no administrator rights, so pick a folder you can write to. It
must be empty or already hold Tonarius.
Tonarius keeps its data there; if it cannot write there, the data goes to
`%LOCALAPPDATA%\tonarius-data` instead.

An update installs only after you confirm it. Updating from inside the app works
for the installed copy, started without administrator rights. Its data folder must be a plain folder of yours on a local
fixed drive: not a network drive, a link or a OneDrive folder.

The setup carries no Authenticode signature, so Windows may warn of an unknown
publisher. To check what you downloaded, see
[Verifying a release](docs/releasing.md#verifying-a-release).

**Supported OS:** Windows 11 x64. macOS on Apple silicon is experimental: the
release has no file for it, and its unsigned app
[comes from a GitHub workflow](docs/user-guide/updates.md#tonarius-on-a-mac-experimental).
There is no Linux desktop build; Tonarius's core runs on Linux only inside its
Docker environments.

## Requirements

- An Anthropic account for Claude Code and/or a ChatGPT account for Codex.
- Git, for the worktree box.
- No global `claude` or `codex` install is needed: Tonarius downloads its own, once you
  say yes to it.

## Quick start

1. Open **Menu → Accounts**, choose **Add account…**, pick Claude Code or Codex
   and a name, then **Add and sign in**.
2. **New chat** (Ctrl+N): pick a project folder and the account; in a folder in
   git, keep **Git worktree** ticked to have the CLI work in a worktree of its own.
3. Add more chats. With **Auto-tile** on, the board grows as needed up to four panes.
4. Tick **Tonarius tools** on a chat to let it spawn and drive helper sessions.

![The new-chat dialog](docs/screenshots/new-chat.png)

The [user guide](docs/README.md#user-guide) covers each part in detail.

## What Tonarius adds to a model's context

Tonarius spends a model's context only where you turned it on, and says where.
With default settings:

- **A chat without Tonarius tools:** nothing, unless another chat sends it a
  message. The message then arrives marked with who sent it.
- **A chat with Tonarius tools:** about 3,500 tokens on This PC (your own
  computer, not a Docker environment): the instructions and 23 tools. In an
  environment it is about 3,100, with 19 tools. When a session it started or
  wrote to has news, it also gets a notice: a short message from Tonarius,
  usually 40 to 105 tokens, plus the text of a question if there is one.
- **A helper Tonarius starts:** about 300 tokens of what it is told of its role,
  and about 90 after its task (Codex: after every task). A lead is a helper
  that has Tonarius tools and can start helpers of its own: about 3,300 on This
  PC, with 19 tools.

These are estimates: characters divided by four, not a tokenizer's count. A
unit test holds the sizes of the fixed texts in
[the full page](docs/user-guide/context.md#measured-sizes) to the code. The tool
figures count every tool, including those Claude Code loads only when asked.

A role text of yours goes with every request of its sessions.

What a session is told of its role and the note after its task are yours
to change in the library, under **Tonarius's texts**. The
whole list, channel by channel, with what each costs and how to turn it off:
[What Tonarius adds to a model's context](docs/user-guide/context.md).

## What Tonarius writes into your accounts

An account is a folder that its CLI writes to as usual. Tonarius writes there
too:

- **Accounts:** it makes, renames and deletes the folder when you ask.
- **Claude Code's sign-in:** when it needs the usage limits and the access token
  has expired, it renews the token as the CLI does and saves it in
  `.credentials.json`. If Anthropic rejects the login, it blanks the tokens.
- **Copy on select:** before a Claude Code chat starts, it sets `copyOnSelect`
  in `.claude.json` to your choice in Settings, which is off by default. Choose
  to leave it as the account has it and nothing is written.
- **Trust:** ticking the trust box for a Claude Code folder marks it in
  `.claude.json`; you can take the mark off in Accounts.
- **Theme:** on Windows, where the account's Claude Code theme is `auto`, it
  keeps `themes/tonarius.json` so that chats follow light and dark.
- **Settings you copy or edit:** copying one account's settings onto others (on
  request, or at each start if you turn that on), and your edits to settings and
  hooks, including pasted ones.
- **Library:** copies of your instructions files and skills, the hooks you
  approved, and for Codex a small plugin manifest for skills chosen per folder.
  It also removes copies it no longer wants. Your edits to a Library item are
  saved in the Library's own folder; the accounts get copies.
- **Listing models:** before a chat starts, Tonarius may run the CLI on the
  account to ask for its models. Claude Code may then rewrite `.claude.json` or
  renew its sign-in.
- **Environments:** a marker file after an account's first sign-in there.
- **A leftover folder:** in Docker environments and on macOS, saving a change to
  an account's settings creates a private `.tonarius-settings-stage` folder
  there. It stays.

What a CLI needs only to run inside Tonarius (its renderer, its notifications)
is passed at each start, not saved in the account.

## What Tonarius connects to

| Host | What for |
| --- | --- |
| `github.com` | checking for a newer Tonarius, unless you turned that off |
| `downloads.claude.ai` | downloading Claude Code and checking for a newer version |
| `api.github.com`, `github.com` | the same for Codex, from `openai/codex` |
| `api.anthropic.com` | a Claude account's usage limits, and the list of models with their context sizes |
| `platform.claude.com` | renewing a Claude account's expired access token |
| `chatgpt.com` | a Codex account's usage limits |
| `raw.githubusercontent.com`, `github.com` | for Docker environments: which environment image is current (only as you ask, if you turned the check for a newer Tonarius off), and Tonarius's Linux core |
| `ghcr.io` | for Docker environments: the environment image |

An update's setup is downloaded from the address that the release's
`latest.json` names. GitHub serves downloads from its own file hosts.

For environments, the desktop app fetches the image details and the Linux core.
Docker pulls the environment image, and any other image that you or a session
ask for, from that image's registry. The core inside an environment downloads
the CLIs, once you say yes there or chose automatic updates, and reads usage
limits itself, from the hosts above.

A web link you choose to open goes to your own browser. What Claude Code and Codex connect to is
up to them, including when Tonarius runs them to list models.

There is no Tonarius account and no telemetry service. Logs and crash records
stay on your computer. An update check tells GitHub the app's name and version.

## Development

The scripts need PowerShell 7.4+, and those that build or test need Docker. The Windows exe is
built in Docker with `cargo xwin build` on pinned Rust. The setup is built
with makensis from `src-tauri/windows/installer.nsi`.

```powershell
git config core.hooksPath .githooks
./scripts/build-windows.ps1 -Installer     # Windows exe and unsigned NSIS setup
./scripts/gate.ps1                         # script checks, formatting, lints, Linux tests
./scripts/test-build.ps1 -Run -Background   # the isolated test build
```

See [docs/development.md](docs/development.md) and
[CONTRIBUTING.md](CONTRIBUTING.md).

## Documentation

- [Documentation index](docs/README.md)
- [Architecture overview](docs/architecture/overview.md) and
  [decision records](docs/README.md#decisions-adrs)
- [CLI compatibility notes](docs/cli-compatibility.md)
- [Security policy](SECURITY.md) and [threat model](docs/security/threat-model.md)
- [Changelog](CHANGELOG.md)

## Trademarks

Tonarius is not affiliated with, endorsed by or sponsored by Anthropic or
OpenAI. Claude, Claude Code, Codex, ChatGPT and other names belong to their
owners. Claude Code and Codex are the providers' programs: Tonarius downloads
them from the providers, and you use them under your own account and the
provider's terms.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option. Unless you explicitly state
otherwise, any contribution intentionally submitted for inclusion in Tonarius by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without
any additional terms or conditions.
