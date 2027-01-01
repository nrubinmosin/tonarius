# ADR-0054: A CLI is installed on the person's yes, or by a setting they chose

- **Status:** Accepted
- **Date:** 2027-01-02

## Context

Tonarius runs its own copies of Claude Code and Codex
([ADR-0013](0013-own-cli-binaries.md)) and takes the newest release that passes
its checks ([ADR-0030](0030-scope-of-the-native-window.md)). Doing that by itself
fetches some hundred megabytes of another vendor's program on the first start,
before anyone asked for it, and changes what every session runs while the person
looks elsewhere. The checks say that a version is the vendor's and that it still
takes Tonarius's flags. They do not say that the person wants it now.

An environment ([ADR-0039](0039-docker-environments.md)) has a core of its own
that downloads for itself, and the sessions in it can write its files.

On the table: a check at each place that starts a download; a flag in the update
pass; or a value that a download cannot be made without.

## Decision

**A version is fetched, probed and made current on a permit for that exact
version**, and `cli/consent.rs` alone makes one (`Permit`). The gate is at the
fetch, the probe and the flip, where every way to them meets, not at who calls.

- **The person's yes**: a click in the window on a button that names the version.
  It installs this one, whatever is newest by then. It is kept in the core's
  memory and used once; a core that ends in the middle forgets it, and the
  version is on offer again. Kept on disk it could be carried out days later, or
  be written there by something else.
- **The setting `cliUpdates`**: `ask`, the default, or `automatic`. Its permit holds
  for as long as the setting does, looked at again all through a download and once
  more as the version is made current. What cannot be read counts as `ask` at once,
  though it read `automatic` a moment ago.
- **A version on disk is no version agreed to.** It gets a proof in its folder when it
  has passed its probe and is made current on its permit. Without the record of what is
  current, lost or not to be read, only one with that proof is taken.
- **No session gives either.** There is no tool for them, and the commands are
  refused on a connection that is no window's. A helper whose CLI is missing is
  refused, and told that the person has to install it. A chat can read the
  settings ([ADR-0050](0050-a-chat-gives-nothing-without-a-click.md)).
- **Going back asks nobody**: it returns to a version that ran here.
- **An update of Tonarius is no yes to a CLI.** Where it raises the oldest version it
  runs past the one here, nothing starts on that CLI until the click. Running an
  unsafe version meanwhile would undo what the floor is for.
- **Environments follow This PC.** It sends its setting with the others; the core
  there keeps it in memory, never in a file of the environment's, and installs by
  it only over a control link that has brought it, and only while one is open.
  Without one it goes on with what it has. A yes for an environment is a click on its own line, sent to its
  core. What that core says of its versions stays its claim.
- **Copies that run unattended say so**: `"cliUpdates": "automatic"` in their own
  `settings.json`, and for the test build a variable its scripts set and no
  release reads.

**Tonarius's own updates**: `appUpdates` is `atStart`, the default, or `never`, when
the window asks nobody for a version until the person does: not for one of the
app, and not for a newer environment image, at a start, a reconnect or a mismatch.
None was ever installed without a click. An environment with a core of another
version then waits for the click that looks for its update, and its page says so.

This amends ADR-0013, ADR-0030 and ADR-0050 where they say that the pass installs
the newest version by itself.

## Consequences

- Nothing large is downloaded and no CLI changes without the person knowing.
- A fresh install has no CLI until the first click. Every place that needs one
  says so, with the way to it.
- People stay on older versions for longer, security fixes in them included,
  unless they choose `automatic`. Only a raised floor stops an old version, and
  then until the click.
- A session that runs as the same user can write `settings.json`, as it can write
  any file of that user's (threat model R3). With `automatic` put there it gets the
  vendor's newest release, through every check, and nothing else.
- A new way to a download has to have a permit to compile. What a compiler does
  not hold, tests do: no fetch, probe or flip without a word, a word that ends on
  the way, a version that is gone, two at once, a restart.
