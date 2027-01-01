---
name: commit-message
description: >-
  Write or fix a commit message or a pull request's title and description in the Tonarius repo so that it passes scripts/check-commit-msg.sh, the commit-msg hook and CI: which branches the sentence rule holds on, what the subject and the body say, squashes, fixups and rewording, reverts, release bumps and dependencies moved by hand. Use it whenever you commit here, open or retitle a pull request, reword, amend or squash, revert a commit or a merge, or a message check refused one, even if the ask is only "commit this", "open the PR" or "CI is red on my commits". Not for git work that writes no message: branching, rebasing, resolving conflicts, pushing.
---

# Commit message

The rules are `scripts/check-commit-msg.sh` (its header lists each one) and
CONTRIBUTING.md, "Commits", says them in prose with a few examples. This skill
is the how: choosing what the subject says, and the git moves that keep a
branch passing.

Draft into a file, check it, commit from it:

```sh
sh scripts/check-commit-msg.sh test-build/msg.txt && git commit -F test-build/msg.txt
```

`test-build/` is ignored by git, so the draft never gets committed. If your
CLI's own instructions say to end a commit with a `Co-Authored-By:` trailer or
a "Generated with" line, leave it out: the check refuses both, and authorship
here is git's author field only.

## Where the sentence rule applies

What reaches master is what the rule protects, so it follows the history:

- **A `slice/*` branch** (and any branch but the three below) is squashed on
  its way in. Its commits only need no attribution; checkpoints, `wip` and
  `fixup!` commits are fine, and polishing them is wasted work. The hook and
  CI pass `--branch` and judge accordingly.
- **The pull request's title and description become the commit.** GitHub
  appends ` (#N)` to the title, so keep it to about 65 characters; the
  description is the body: why first, wrapped at 72, no headings or
  checklists. The `pr-message` check runs on open, edit and push. Check a
  draft before opening:

  ```sh
  printf '%s (#999)\n\n%s\n' "$title" "$(cat test-build/body.txt)" > test-build/pr.txt
  sh scripts/check-commit-msg.sh --message test-build/pr.txt
  ```

  Open with `gh pr create --title "$title" --body-file test-build/body.txt`;
  a refused one is fixed with `gh pr edit --title` / `--body-file`.
- **`master`, `iteration/*` and `release/*`** keep every commit, so each one
  follows the rule below. A slice goes into an iteration branch squashed, its
  message written then, like a pull request's. `land-slice.ps1` does it, from
  the checked-out iteration branch: it checks the message and the slice's CI,
  squashes, **pushes** the iteration branch and deletes the slice's, so run it
  only where landing the slice is yours to do. `-WhatIf` checks and stops there:

  ```powershell
  ./scripts/land-slice.ps1 slice/<name> test-build/msg.txt -WhatIf
  ```

## What the subject says

Read the diff for what is true now that was not before: what Tonarius, a script or
a module does, the way someone scanning `git log --oneline` would want to
learn it. Words that name the kind of change rather than the change
(Refactor, Fix, Update, Cleanup, Address review comments) tell that reader
nothing; the check lets them through, a reviewer does not.

- **Many files, one behavior.** When a refactor carries a behavior change, the
  subject is the behavior and the body says what moved where: a function now
  in another file, a module renamed. The move is how; the reader wants what.
- **A pure refactor** says what shape the code has now:
  `procs.rs becomes a folder, each OS's part a file of its own`.
- **A path prefix** fits when the change stays in one file or module and its
  name is what a reader would search for:
  `agents/wait.rs: tonarius_session_wait on one session or several`. It has to be a path:
  an area word (`ipc:`, `panes:`) is lowercase prose to the check, so write
  `ipc/:` or a sentence. A bare identifier is the same (`accountChoice
  always...`); give it an article: `An accountChoice always says why`.
- **Two changes** that would each make sense alone are two commits
  (`git add -p`), not a subject joined with "and".
- **Over 72 characters**, the subject usually holds its own why or a second
  change. Move the "as", "because" or "so that" clause into the body's first
  line, or split. Don't buy room by abbreviating or swapping words: the
  subject would then say something else.
- **A dependency moved by hand** (a lockfile, an Action's SHA, an image tag
  or digest, a toolchain pin) is a commit like any other: no form is exempt
  by its author, so Dependabot's `build(deps): bump X from A to B`
  is refused like any type prefix. Say where the package is now and, in the
  subject when it fits, why: `The rustix crate goes to 1.1.6, out of
  RUSTSEC-2026-0486`. The body says what made it move (the advisory, the
  tool that needs it), how (`cargo update -p rustix --precise 1.1.6` in the
  pinned toolchain's image) and what moved with it (the other crates of a
  pinned set, such as gpui's snapshot, or a toolchain pin), or that nothing
  else did. Pins moved for separate reasons are separate
  commits.

## The body says why

The diff shows what changed; the body is for what the diff cannot show. Open
with the reason as it was seen: the symptom, the failing test, what went
wrong for whom, why the old way was wrong. When the reason came out of a
conversation, a debugging session or someone's notes, this is the only place
it will survive, so put the mechanism in, not just "fixes a bug". Then what
changed and where things moved. Wrap at 72; a small change whose subject says
it all needs no body.

```
The sample view keeps its place when the list above it is read once more

A second read of the list may come back in another order, and the view
held a row's number, not its name: it showed whatever stood there after
the read, another item under the same heading.

The view holds the row's name and finds its number at each draw.
```

## When the hook refuses

The commit was not made, as the refusal says: your changes are still staged.
Fix the message in the file the refusal names and commit again from it
(`git commit -e -F <file>`, or `-F` your own draft). `git commit --amend`
here would fold the staged changes into the commit before; amend only when the
refused command was itself an amend.

Fix every line the refusal names, then check again, because a fix can uncover
the next rule: drop `fix: ` and what is left starts lowercase, which the
type-prefix rule was masking. Capitalizing it passes the check but leaves an
instruction (`feat: show the account in the helper list` becomes `Show the
account...`); the log reads as what Tonarius does now, so say that: `The helper
list shows which account each helper runs on`.

## Before the merge: fixups and rewording

On a branch whose commits are kept (`iteration/*`, `release/*`), CI runs
`--range` over every commit a push or a pull request brings, leaving out,
off master, the ones master already holds, so each one must pass on its own,
not just the last. A squashed branch needs none of this section: reword its
pull request instead.

- **Review follow-ups**: `git commit --fixup <sha>` makes a `fixup!` commit.
- **Rewording an older commit**: an `amend!` commit. With an editor,
  `git commit --fixup=reword:<sha>` writes one. Without one (`--fixup` refuses
  `-F`), write it yourself: the first line `amend! <the commit's subject as it
  is now>`, a blank line, then the whole new message; a reword changes no
  file, so commit it empty: `git commit --allow-empty -F test-build/msg.txt`.
  The last commit is simpler: `git commit --amend -F test-build/msg.txt`.

The hook lets `fixup!`, `squash!` and `amend!` through and CI refuses them, so
fold them all in before the merge, in one rebase that needs no editor (git
2.44 or later; older git needs `-i` with `GIT_SEQUENCE_EDITOR=true`):

```sh
git rebase --autosquash "$(git merge-base HEAD origin/master)"
sh scripts/check-commit-msg.sh --range origin/master..HEAD
```

A branch that merged master in needs `--rebase-merges`, or the merge is
flattened.

Rewritten commits need a force push (`--force-with-lease`) of a branch others
may have fetched: that is a push, so it waits for a yes.

## The forms git writes

The check exempts these from the form (never from the attribution rule), so
keep git's lines as they are and add your why beneath them.

- **Merge**: git's `Merge ...` stays; its body may say what conflicted. A
  pull request merged with a merge commit (`iteration/*`, `release/*`) takes
  its title and description instead, so write those as for a squash.
- **Revert**: `git revert <sha>` writes `Revert "<subject>"` and
  `This reverts commit <full sha>.`; add a paragraph on why it goes back. The
  quoted subject may be the old, refused form: it is exempt, leave it.
- **Revert of a merge**: `git revert -m 1 <merge>` (parent 1 is the side
  merged into, master). Git writes `This reverts commit <merge>, reversing`
  / `changes made to <parent 1>.`; keep both lines. Say in the body that
  landing the branch again means reverting this revert: merging the branch a
  second time brings nothing back, since git sees its commits as merged.
- **Release bump**: exactly `Tonarius X.Y.Z`, written by
  `scripts/release.ps1 -Bump`. A dependency bump is not one of these forms.

## Pairs

Each teaches one thing the rules alone do not show.

| Refused | Instead | Lesson |
| --- | --- | --- |
| `docs: the spawn sequence's preparation is schematic, with each CLI's exact order beside it` | `Spawn preparation is schematic, each CLI's exact order beside it` | Dropping the prefix leaves lowercase prose; rewrite, don't capitalize |
| `windows-tests: builds stage only into test-build, under the lock, with a messages file of their own` | `windows-tests.ps1 stages builds only into test-build, under the lock` | An area word is not a path; name the file |
| `accountChoice always says why it took the one it took, and an askId a helper never had is called unknown` | `An accountChoice always says why; an askId a helper never had is unknown` | A bare identifier reads as prose; give it an article |
| `Tests: settings defaults that are not stock, a late answer that must lose, and no state leaking between bridge tests` | `Tests of non-stock defaults, a losing late answer, bridge tests apart` | Related parts of one change compress into one sentence |
| `Review fixes: the library pass holds no helper up and freezes no window, a window the core let go goes back to it, ...` | three commits: `The library pass holds no helper up and freezes no window`, ... | "Review fixes" is a label over several changes; split them |
| `build(deps): bump rustls from 0.23.43 to 0.23.46 in /src-tauri` (Dependabot) | `The rustls crate goes to 0.23.46`, why in the body | A bot's form is a type prefix too; say where the crate is now |
| `Tonarius 1.2.3: a turn gone quiet is told of, agents turn the PC off the way Tonarius does, ...` | `Tonarius 1.2.3` | The bump is the bare form; the list is the CHANGELOG's |
