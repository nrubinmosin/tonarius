# Contributing to Tonarius

Thanks for your interest. Tonarius is maintained by one person, so small, focused
changes with a clear reason are the easiest to take.

## Before you start

- Read [AGENTS.md](AGENTS.md): the rules for anyone, person or agent, changing
  Tonarius (plan first, where things go, both providers, US English).
- For anything beyond a small fix, open an issue first and describe what you
  would change for **each** CLI (Claude Code and Codex).
- Security problems go through the private channel in [SECURITY.md](SECURITY.md),
  never a public issue.

## Build and test

The PowerShell 7.4+ scripts build Rust in Docker with the pinned toolchain.
Script checks and Windows test executables run on the host.
See [docs/development.md](docs/development.md). With write access to the
repository, `./scripts/quick.ps1` runs a narrow test or takes the window's
pictures on GitHub instead, and builds nothing on your PC.

```powershell
git config core.hooksPath .githooks     # once per clone
./scripts/gate.ps1                      # script checks, Rust formatting, lints and Linux tests
./scripts/gate.ps1 -Windows             # plus CI's Windows lints and release check
./scripts/linux-check.ps1               # Unix code and its tests
./scripts/test-build.ps1 -Run -Background   # try it on the isolated test build
```

Test only on the test build, and only on throwaway accounts under
`test-build/accounts`.

## Nothing private

The repository and everything on its GitHub is public, and stays so: a commit
that was pushed or a comment that was edited can still be read. So nothing real
of a person goes into a file, a picture, a commit message, a branch name, an
issue, a pull request, a comment or a release note:

- names of accounts, projects, chats, environments, computers and people;
- email addresses, and paths with a user's name in them;
- transcripts, logs and screenshots of a Tonarius in use.

Say what behavior is needed and why, not where the need arose: the project you
were working on, the chat or the agent's report it came up in are your own. Put
no report and no log into an issue or a pull request; tell the steps that show
the fault, with invented names.

Write examples, demo scenes, fixtures and mockups with invented names:
`you@example.com`, `C:\Users\me`, `/home/agent`. Record a CLI on a throwaway
account in a throwaway folder, or clean the recording before you commit it. A
reviewer reads the diff for this and looks at every picture in it. Something
already published goes to the maintainer at once, privately if it is sensitive
([SECURITY.md](SECURITY.md)); editing it away hides it from the one who has to
act on it. The maintainer's GitHub login, git's author field and the
repository's address are public on purpose; which email address git's author
field may hold is in [Your address on a commit](#your-address-on-a-commit).

`scripts/check-private.sh` looks for two things: general patterns (an email
address outside example domains, a home folder of a user outside the invented
names) and, where there is one, a list of real names. It runs:

| Where | Over |
| --- | --- |
| the pre-commit and commit-msg hooks | the staged lines and new paths; the message and the author's and committer's names |
| the pre-push hook | the commits the remote does not have, the branch's or tag's name, a tag's message and its tagger's name |
| before an agent's `gh` command | the text and files it would send |
| CI | the pushed commits; a pull request's title, body, branch name and commits; what the maintainer's account wrote in issues, comments, reviews, discussions, milestones and releases, and on commits |
| `gate.ps1 -Group scripts` | every tracked file |

A line of a file that has to keep an address or a path the general patterns
find says `private-check: allow` on that line. Nothing excuses a listed name.

Of a path with no user's folder in it (`D:\work\x`) the check cannot tell whether
it is real: the tree's invented ones begin with some 160 different folders, the
ordinary words real ones have among them. Your own count only as expressions in
your list.

The list is never in the tree, and you need none: the hooks then say so and run
the general patterns. To keep names of your own out, put them in
`info/private-names` in the git folder (`git rev-parse --git-common-dir`), which
all worktrees share: one extended regular expression (`grep -E`) a line, matched
without regard to the case of ASCII letters, `#` for a comment. A refusal on your
machine names the line of the file that matched; CI's log is public and names
only the place. An expression that does not parse stops the check, and so does a
list with none in it or one that is not UTF-8 text.

With `git config tonarius.private-names required` the hooks refuse where there is no
list at all, for a clone that is never to go without one (the maintainer's).
`sh scripts/private-names.sh --names FOLDER` says which folders' names in
`FOLDER` your list lacks, with an expression for each. Those find a name as a word
of its own, not grown into a longer one (`AmberTides`); the script's head has the
rest.

## Your address on a commit

Each commit names its author's and its committer's email address, an annotated
tag its tagger's, and what was pushed once can be read for good. So decide
before your first commit which address that is. The one GitHub gives you serves
best (Settings > Emails, `...@users.noreply.github.com`): it counts as yours on
GitHub and reaches nobody.

`scripts/check-address.sh` lets through that kind, `noreply@github.com` and the
project's public address, whose digest the script holds and no other file does.

- **If you contribute from a fork**, no check on GitHub refuses your address:
  it is yours to publish, and a pull request of yours never fails for it. The
  hooks on your machine do ask, once, in case you did not know: set the noreply
  address (`git config user.email ADDRESS`), or say that yours may be public
  (`git config --add tonarius.address ADDRESS`).
- **Whoever works on a branch of this repository** commits with a noreply
  address or the project's. The commit-msg and pre-push hooks refuse another
  one, and so does CI, over the pushed commits and a pull request's. CI's log is
  public: it names the commit, never the address.
- **The maintainer** also turns on "Keep my email addresses private" in the
  account's own settings ([GitHub's
  page](https://docs.github.com/en/account-and-profile/how-tos/email-preferences/setting-your-commit-email-address)).
  GitHub makes the commit of a squash or a merge itself, with the address of the
  account that merges, and no check sees it before it is on `master`: that
  setting is what keeps a private one out. CI looks at master's commits too and
  turns red on one of the maintainer's, which is then out already, and on one
  of no account that the merge itself wrote. A contributor's commits pass there
  under their own address, squashed where it belongs to an account. The setting
  next to it, "Block command line pushes that expose my email", stays off where
  the project's address is one of the account's: it would refuse that one too.

## Commits

Master's history is the record: each change on it is told as a sentence, what
the behavior is now, not what kind of change it was. A pull request from an
ordinary branch (`slice/*`, a fork's) is squashed, so its commits on the way
are yours to shape and only need no attribution; its title and description
become the commit and follow the rules below ([Pull requests](#pull-requests)).
Commits on `master`, `iteration/*` and `release/*` reach master as they are
and follow them each; of those a merge brought to `master`, CI asks there only
that they carry no attribution. The commit-msg hook and CI refuse what strays, by the
branch the commit is on; `sh scripts/check-commit-msg.sh FILE` checks a draft
and `sh scripts/check-commit-msg.sh --range origin/master..HEAD` a branch.

- **The subject says what the change does**, in at most 72 characters, with no
  period at the end. It starts with a capital letter, a digit or the path-like
  name of what it is about (`agents/wait.rs: tonarius_session_wait on one
  session or several`). No type prefix (`docs:`, `fix(scope)!:`): the type is in the
  sentence.
- **A blank line, then why.** The body says why first, then what changed and
  where it moved, wrapped at 72. A line with a URL, an indented line (a command,
  a table row) or a single unbreakable token may run on. An issue is a
  sentence: "Fixes #12."
- **No attribution trailers**: no `Co-Authored-By:`, no robot emoji, no
  "Generated with ...". Authorship is git's author field only. Commit a
  pull request's work under one name and email: a squash of commits by
  several authors gets GitHub's own `Co-authored-by:` lines, which master's
  check then refuses.
- **The forms git writes itself stay as they are**: `Merge ...`,
  `Revert "..."` and the release bump `Tonarius X.Y.Z`. On a branch whose
  commits are kept, a `fixup!`, `squash!` or `amend!` commit passes the hook
  and fails CI: squash it before the merge.
  A message the hook refused was never committed: fix it and commit again
  (`git commit -e -F <file>`), not `--amend`.
- Everything in US English (`pwsh -File scripts/check-text.ps1`).
- Match the surrounding code: naming, idioms, comment density; comments say why.
- Delete what a change makes obsolete in the same change; commit no scratch
  files.

For example:

| | Subject |
| --- | --- |
| good | `The sample view keeps its place when the list above it is read once more` |
| good | `agents/wait.rs: tonarius_session_wait on one session or several` |
| good | `procs.rs becomes a folder, each OS's part a file of its own` |
| refused | `docs: the spawn sequence's preparation is schematic, with each CLI's exact order beside it`: a type prefix, and 90 characters. Instead: `Spawn preparation is schematic, each CLI's exact order beside it` |
| refused | `check-text passes over symbolic links and directories, as a skill's .claude/skills link is`: 90 characters. The "as" clause opens the body: `check-text passes over symbolic links and directories` |
| refused | `fix: gate step for the commit-message tests.`: a type prefix, lowercase prose and a period. Instead: `The gate runs the commit-message check's tests` |

## Pull requests

A pull request is squash-merged: its title becomes the commit's subject, with
GitHub's ` (#N)` after it, and its description the commit's body. So the title
is a commit subject (at most 72 characters with that suffix, about 65 without)
and the description is the body: why first, wrapped at 72, no Markdown
headings or checklists. The `pr-message` check holds both to the rules above,
and runs again when either is edited. An `iteration/*` or `release/*` pull
request is merged with a merge commit instead, titled and described the same
way.

Record notable changes in a [changelog fragment](changes/README.md). Product
changes that need no release note still need a fragment with `### None` and
one line that says why.

CI runs the PowerShell checks, the commit-message check, the check for
[anything private](#nothing-private), the Linux Rust gate,
the Windows build and the Windows unit tests. Before you open it, check:

- `./scripts/gate.ps1` passes (`-Windows` for Windows-only code, and
  `./scripts/linux-check.ps1` for Unix code), and the change was tried on the
  test build, on throwaway accounts.
- What each CLI does here is in the description ("Codex needs nothing,
  because …" is fine).
- The docs moved with the code: the user guide or an architecture page, an
  ADR for a decision costly to reverse, `docs/cli-compatibility.md` for a new
  CLI observation.
- US English (`pwsh -File scripts/check-text.ps1`), nothing obsolete or
  scratch left in the tree.

## Issues

Every issue starts from a form: **Bug** and **Feature** for anyone, **Task** for
work the maintainer or an agent takes on, with a goal, the evidence and a
"Done when" list someone else can check. Bug, Feature and Task are issue types;
questions go to [Discussions](https://github.com/nrubinmosin/tonarius/discussions)
and vulnerabilities to [SECURITY.md](SECURITY.md). Search open and closed
issues first: a comment on an existing one beats a new one, and a larger
effort is a parent issue with sub-issues.

The labels, kept by `scripts/labels.ps1` (run it after changing this table):

| Label | When |
| --- | --- |
| `area:window` | the native window: panes, boards, chats, settings |
| `area:sessions` | launching the CLIs, terminals, status, worktrees, the library |
| `area:agents` | helpers and leads, MCP tools, notices |
| `area:accounts` | accounts, usage limits, the managed CLI copies |
| `area:core` | the core process, power, updates, the installer |
| `area:repo` | CI, scripts, docs and skills for contributors |
| `cli:claude`, `cli:codex` | only that CLI has the problem or needs the change |
| `needs-info` | waiting on the reporter; set by the maintainer with a comment saying what is missing |
| `blocked` | waiting on another issue or an outside change, named in a comment |
| `good first issue` | small and self-contained, a fit for a first contribution |
| `help wanted` | the maintainer would welcome a pull request |

The maintainer sets them in triage; an issue carries the areas it touches and
no `cli:` label when both CLIs are concerned. A question that blocks the work
is a comment on the issue, answered by a comment opening with `Decision:`.
GitHub's close reasons (completed, not planned, duplicate) stand in for
`duplicate`, `invalid` and `wontfix` labels.

By contributing you agree that your contribution is dual licensed under
MIT OR Apache-2.0, as described in the [README](README.md#license).
