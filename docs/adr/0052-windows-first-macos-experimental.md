# ADR-0052: Windows first, macOS experimental

- **Status:** Accepted
- **Date:** 2026-12-29

## Context

[ADR-0030](0030-scope-of-the-native-window.md) made Windows 11 the home platform, had
macOS built and tested on GitHub's macOS runners and shipped unsigned as
experimental, and left Linux unsupported, the crate still compiling there for
the Docker test runs. Since [ADR-0039](0039-docker-environments.md) a Tonarius
core also runs on Linux, inside Docker environments, which is a part of the
product.

New desktop work is for Windows. The macOS build and its window tests run on
GitHub.

## Decision

Windows comes first. New desktop code may be for Windows alone, gated so that
macOS still compiles. Code the environments use is still kept apart from
Windows-only behavior.

macOS is experimental. It is built and tested on GitHub before a release, by
a workflow run by hand (`.github/workflows/gpui.yml`), which also packs an
unsigned `Tonarius.app` for Apple silicon. Only what stops it from building or
starting, or what a user reports, is mended. No removal of its code is
planned.

The Linux desktop stays unsupported. The Linux core of the Docker
environments is a part of the product, and is kept in full.

This replaces what ADR-0030 says of when macOS is built and how it is
shipped: `Tonarius.app` is an artifact of the workflow's run, not a file of the
release.

## Consequences

- Between runs of the workflow, macOS code may stop compiling unnoticed.
- What Windows gains, macOS may lack or do worse, and no one has to make up
  for it.
- A copy of Tonarius on a Mac has no signature of an identified developer and
  does not update itself: the person opens it past Gatekeeper and replaces it
  by hand.
- The Linux build and its unit tests stay a required check, for the core the
  environments run.
