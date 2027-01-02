---
name: release
description: >-
  Release Tonarius: the app (version bump, changelog, tag, the release workflow and its approval, checking the draft, publishing) and the Docker environment image (env-v<N> tags, its workflow and approval, checking a published image, turning Environments on). Use it when someone asks to release, ship, tag or publish Tonarius or its environment image, bump the version, check or publish a draft, verify assets, signatures or attestations, or asks why a release or image run waits or failed, even if they only say "let's do 1.2.3", "ship a new env image" or "is the draft good?".
---

# Release

`docs/releasing.md` is the source of truth for how a release flows and for the
one-time GitHub setup; read it before the first step. This skill is the order
of work and where to stop for the person.

The Docker environment image is released separately, as `env-v<N>`. For an
image release, its one-time setup, checking a published image, or the app
release that turns Environments on, read
[references/environments.md](references/environments.md) first.

Three steps leave the machine and cannot be taken back: merging the bump's
pull request into `master`, pushing the tag (that starts the workflow), and
publishing the draft (that reaches every installed Tonarius through
`latest.json`). Do each only when the person asked for exactly that.
"Release 1.2.3" asks for the bump, its pull request and the tag; merging
that pull request still takes the person's yes, as every merge into `master`
does. "Prepare" or "get ready" a release asks for the local work only: the
bump commit, the gate, the release notes drafted, and the exact commands
that remain, printed for them. `release.ps1` tags only a HEAD that is
already on `origin/master`, and the workflow only a commit CI has passed, so
the tag itself waits until the bump has landed and CI is green on it.
Publishing always needs their word after they have seen your check of the
draft. When in doubt, prepare and ask.

## 1. Before anything

- On `master`, clean tree, up to date with `origin/master`.
- CI green on that commit (`gh run list --workflow ci.yml --branch master
  -L 3`): the workflow refuses a tag whose commit CI has not passed as a
  push. No full local gate is needed.
- The security checks passed on that commit: `security.yml`'s newest run is
  green and its jobs started within the last 24 hours (`gh run list --workflow
  security.yml --branch master -L 3`). The workflow refuses to sign otherwise, so
  a tag put off for a day needs a new run first. A run that was re-run counts
  for nothing: start a new one (`docs/releasing.md`, "The security checks").
- The live suite is recommended before a release (`docs/testing.md`; the
  `live-test` skill). Only exit 0 is a full run; 2 left tests out, which it
  names. Say if it was not run, or what was left out.
- Read `src-tauri/src/environments/image-baseline.json`. `null` means this
  release ships with Environments hidden; otherwise they are on. Say which, and
  before enabling them for the first time follow the reference above: that
  release has its own gate and a note in the intro.
- Where they are on, run the environment tests on the code being released
  (`docs/testing.md`): `./scripts/environment-tests.ps1 -Case Switch`, then
  `Update` and `EndToEnd`, one at a time. CI has no Docker environment, so a
  break in updating one, which holds the person's chats and projects, shows only
  here. They use fake CLIs in a background window, take about an hour together
  and clean up after themselves. Say which passed; a failure is a finding to
  bring, not a reason to retry until it passes.
- Whatever in this release hangs on the exe's name or path is proven under the
  release flavor's real names, not the test build's: NVIDIA driver profiles
  (the driver matches programs by exe name, and lets no exe whose name one of
  its own profiles holds have another), the installer and uninstaller,
  Start-menu shortcuts and their app id, registry keys, file associations,
  firewall rules. The test build is `tonarius-test.exe` with its own identifier,
  so it passes where the release fails: a driver profile proven only as
  `tonarius-test.exe` can be refused by the driver for the release's
  `tonarius.exe`. Which proof holds:
  - the exe's file name or path (a driver profile, a firewall rule, anything
    that matches `tonarius.exe`): a copy of the test build named
    `tonarius.exe` in a folder of its own under `test-build/`, which then
    keeps its data there;
  - the release's identity (its identifier and app id, product name,
    registry and uninstall keys, the shortcut, data paths): compiled in from
    `TONARIUS_FLAVOR` (`identity.rs`), so a renamed test build still carries the
    test ones. Only the release flavor's installer proves these, installed on
    a throwaway Windows, never this PC (`docs/development.md`, "Installer"),
    and over the last release too, as an update finds it.

  Say for each such change which names it was proven under. Where there is
  no proof, get it, or say so before the tag.
- Pick the version with the person if they did not name one: what changed since
  the last tag (`git log --oneline $(git describe --tags --abbrev=0 --match
  'v*')..`; without `--match`, an `env-v` image tag can answer). A
  named version that skips or reuses a number against the last tag is worth one
  line of question before the bump.

## 2. Bump

```powershell
./scripts/release.ps1 -Bump 1.2.3
```

Writes the version into `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`, the
only files that carry it, and collects the changelog fragments (`changes/*.md`,
one per change) into the version's section of `CHANGELOG.md`, deleting them; it
refuses, writing nothing, on a malformed fragment or a broken compare link.
Then write the version's intro by hand, ahead of its first `###`: the whole text
of the release on GitHub and in the update window, which shows it as typed. One
line for each change a person will notice, no reasons, links or bold, and an
"After updating" line where something is to be done. `release.ps1` refuses to tag
without an intro, or with one over 10 lines, 200 characters a line or 1200 in
all, or with HTML in it. The collected entries are one short line a bullet
already, as CI holds each fragment to that: read them through and take out only
what has turned out not to be true. `./scripts/release-notes.ps1 -Repo
nrubinmosin/tonarius -Out test-build/notes.md` shows the release's text. Commit as
`Tonarius 1.2.3` and get it onto `master` the one way `master` takes changes: a pull
request from a `release/*` branch, merged on the person's yes. Never push to `master`,
even where nothing would refuse it. Wait for CI on the merged commit before
tagging.

While the release is being cut, other sessions hold their merges into `master`:
one between the bump PR and the tag moves the commit the tag must sit on, and
its fragment in `changes/` makes `release.ps1` refuse to tag until the bump is
run again.

## 3. Tag

```powershell
./scripts/release.ps1 -DryRun                   # all checks, no tag
./scripts/release.ps1                           # annotated tag v1.2.3
git push origin v1.2.3                          # starts release.yml
```

The tag is made from `master` as merged. In a worktree that is a detached
checkout, `git switch --detach origin/master`, and `./scripts/ci-wait.ps1`
then needs `-Branch master` (on a detached HEAD it exits 3: "pass -Branch").

Fix whatever `-DryRun` refuses rather than working around it.

## 4. Watch the workflow

```powershell
gh run list --workflow release.yml -L 3
gh run watch <run-id> --exit-status
```

The jobs run `verify`, then `build` and `sbom` side by side, then `sign`, then
`attest` and `publish` (`docs/releasing.md`, "How a release flows"). Only
**sign** waits: it alone binds the `release` environment and gets the signing
key, so a reviewer's approval there is the release's one approval. By then the
installer, the Linux core (`tonarius-1.2.3-linux-x86_64`, loaded on Debian 13,
same core fingerprint) and an unsigned `latest.json` are built.

A run can also look stuck in `verify`: its log repeating `CI on <sha> is
in_progress; checking again in 30 s` is `release-verify.ps1` waiting for CI on
the tagged commit (up to 45 minutes, 5 when CI never ran on it). It waits for
the security checks in the same way (up to 80 minutes). There is nothing to
approve yet.

The approval is the person's click in GitHub (Review deployments on the run),
or `gh` run by them; tell them it is waiting rather than approving it yourself,
and not to leave it for days: the `unsigned` artifact `sign` downloads is kept
for 7, after which the tag needs a fresh run.

What `sign` runs once approved, so the approver knows what the key meets: a
sparse checkout of five files only (`scripts/lib.ps1`, `release-lib.ps1`,
`release-sign.ps1`, `security-gate.ps1`, `src-tauri/updater.json`); the
`unsigned` artifact, checked file for file against the SHA-256 sums `build`
handed over as a job output; `security-gate.ps1`, which asks GitHub about the
security checks once more, as an approval can come days after `verify` did;
then `release-sign.ps1`, which signs the installer and the Linux core with the
runner image's own OpenSSL 3 (`/usr/bin/openssl`) and the release scripts'
PowerShell, nothing else: no build, no container, no dependency's code, no
signer downloaded or taken from an artifact. It holds each signature to RFC
8032's deterministic one and verifies it with OpenSSL against the public key in
`src-tauri/updater.json` (for a bridge release, the installer's against the old
one), and only then writes the installer's into `latest.json`. The core's goes
beside it as its own `.sig`, over a different message, so it can't pass for an
installer's. Last, the `sums` step hands `attest` the SHA-256 of every file.

What the approver checks before the click; give them each with its evidence:

- the run is for tag `v1.2.3` (`gh run view <id>` names the ref), and the
  tag's commit is the bump on `master`;
- `verify` and `build` passed, and build's `sums` step lists the installer,
  the Linux core and `latest.json` with their SHA-256: the files `sign` holds
  the artifact to;
- the workflow file at that commit is the one they expect: the sign job's
  checkout lists only those five files, and its steps are the checksum check,
  the security checks, `release-sign.ps1` (or a dry run's throwaway signing),
  the `sums` step and the upload (`git diff <last release tag> <commit> --
  .github/workflows/release.yml scripts/lib.ps1 scripts/release-lib.ps1
  scripts/release-sign.ps1 scripts/security-gate.ps1 src-tauri/updater.json` is
  empty or reviewed);
- the repository's Security tab, **Code scanning**, has no open alert on
  `master` that matters. A green `security.yml` says that CodeQL ran, not that
  it found nothing, and its alerts stop no release, so only this look does.
  List each open one with what it is (`gh api
  "repos/nrubinmosin/tonarius/code-scanning/alerts?state=open"`);
- the `release` environment's variable `UPDATER_TRUSTED_PUBKEY` is `embedded`,
  unless this is a key rotation's bridge release: then it holds the old public
  key, copied from the `updater.json` of the last published release, never
  from the build (`docs/releasing.md`, "The signing key: rotation and
  recovery"). Set it back to `embedded` once that release is out.

`attest` and `publish` then leave the draft.

On a failure, `gh run view <id> --log-failed`, find the step, and bring a
diagnosis. In `build`, a core that does not load on Debian 13, or "not built
from the same sources and flavor as the installer", is the Linux core's. No
message carries anything of the key or its password, so the step's error can be
quoted whole. In `sign`:

- *The security checks passed on this commit within a day* (`verify` asks it
  too): the message says which run and why. Too old, canceled or never there: a
  new run of `security.yml` on the tag, then a re-run of the release's failed
  jobs. Failed: an advisory or a secret is mended in a new commit and a new
  version. Never a re-run of the security run itself, which counts for nothing
  (`docs/releasing.md`, "The security checks").
- *Check the bundle against its checksums*: the artifact `sign` downloaded
  is not what `build` hashed. Do not re-run past it; find what changed it.
- *Sign the installer and Linux core*: the error says which check stopped it.
  An empty `UPDATER_TRUSTED_PUBKEY` means the environment lost its variable. A
  key that is not the one the signature is checked against means the wrong
  secret, or a bridge release without the old key set. A key whose checksum
  fails, a password that does not open it, or scrypt parameters refused are the
  secrets (`TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`;
  `docs/releasing.md`, "One-time setup"). A signature that is not RFC 8032's or
  does not verify is a stop for the person, not a re-run. Nothing is signed and
  `latest.json` stays unsigned. An error about the Linux core's file (name,
  size, not an x86-64 ELF) is the build's output, not the key.
- *Sign a copy with a throwaway key* (a dry run off a branch): the signing
  code itself fails; the same would stop a release.

A re-run on the same tag is Actions → Release → Run workflow on the tag with
`dry-run` unchecked (`docs/releasing.md`, "Dry runs").

## 5. Verify the draft

Download into a folder under `test-build/` and check every item; the
commands are in `docs/releasing.md` ("Verifying a release").

```powershell
gh release view v1.2.3 --json isDraft,assets,tagName,body
gh release download v1.2.3 -D test-build/release-v1.2.3
```

- **Assets**, five, no more, no less, and still a draft: the
  installer `tonarius_1.2.3_x64-setup.exe`, `latest.json`, the Linux core
  `tonarius-1.2.3-linux-x86_64` with its `.sig`, and `tonarius-1.2.3-licenses.zip`.
- **Attestations**, the proof of who built a file: `gh attestation verify <file>
  --repo nrubinmosin/tonarius --signer-workflow
  nrubinmosin/tonarius/.github/workflows/release.yml` for each of the five, and the
  SBOM attestation on the installer and the Linux core (`--predicate-type
  https://cyclonedx.org/bom`).
- **Digests**: every file matches the SHA-256 GitHub shows. That says only that
  the download is what GitHub holds; it replaces no attestation.
- **latest.json**: `version` is 1.2.3; `platforms.windows-x86_64.url` is
  `https://github.com/nrubinmosin/tonarius/releases/download/v1.2.3/<installer
  name>`, with no Linux platform; `core_fingerprint` is present; `notes` is the
  version's intro.
- **Updater signatures**: `Assert-ReleaseSignature` makes the checks every Tonarius
  makes before it installs an update or copies the core into an environment,
  with OpenSSL 3 or 4 (on PATH, or Git for Windows' own), no build. It takes the
  installer's signature from `latest.json` (empty only in a dry run off a
  branch), holds its form and trusted comment to this installer, version and
  core fingerprint, and verifies it under the key in `src-tauri/updater.json`;
  then the core's `.sig`. Run it from a checkout of the release being verified:

  ```powershell
  . ./scripts/lib.ps1; . ./scripts/release-lib.ps1
  Assert-ReleaseSignature test-build/release-v1.2.3 1.2.3
  ```

  For a bridge release, add `-Pubkey <old key>`, the one
  `UPDATER_TRUSTED_PUBKEY` held for that run (the core is still checked
  against the embedded key).
- **Notes**: the body is the intro, those of any version since the last
  published release, and the compare, CHANGELOG and "Verifying a release" links.
- **Plausibility**: the installer is megabytes, not kilobytes. The zip holds an
  SBOM and a notices file for the installer and for the Linux core: each SBOM
  lists the project's real dependencies, each notices file opens with
  `Third-party notices for Tonarius 1.2.3` and lists what its
  executable carries. A file that hashes right can still be the wrong file.

Report each check as passed or failed with the evidence (hashes,
`gh attestation verify` lines). Any failure means no publish: find the
cause (the run's logs; `scripts/release-bundle.ps1` writes `latest.json`,
`scripts/release-sign.ps1` its signature) and propose a fix and a re-run or a
new version. Never edit a draft's asset by hand: that breaks its attestation.

## 6. Publish — only on the person's word

Look at the Security tab once more first: days may have passed since the
approval, and publishing cannot be taken back.

```powershell
gh release edit v1.2.3 --draft=false
```

Then confirm
`https://github.com/nrubinmosin/tonarius/releases/latest/download/latest.json`
serves the new version.

## The signing key

Rotation, a lost key and a leaked one are in `docs/releasing.md` ("The
signing key: rotation and recovery"). A new key is made with OpenSSL through
the release scripts (`. ./scripts/lib.ps1; . ./scripts/release-lib.ps1;
New-UpdaterKey <file>`: the secret key at `<file>`, private from the start,
and its public half at `<file>.pub`), never in the repository and only when
the person asked for a rotation. Its public half goes into
`src-tauri/updater.json` for the bridge release. That release's installer is
signed with the old key but its Linux core with the new one, so `release` also
needs `TONARIUS_CORE_SIGNING_PRIVATE_KEY` (and its password, if any) for that run,
removed afterwards.

## Without the workflow

`./scripts/release.ps1 -Local` builds, signs and uploads a **published** release
from this machine: the same five files, with no attestations and only the Linux
notices in the zip (no SBOMs). `-UpdaterKey` or `TONARIUS_UPDATER_KEY` names the
key. The build runs in Docker on an export of the commit
(`src-tauri/target/release-source`), never on the checkout, and never sees the
key; nothing it made runs on this machine. `release-sign.ps1` alone reads the
key, signing here with the OpenSSL (3 or 4) Git for Windows carries, found through
`HKLM\SOFTWARE\GitForWindows` (so Git for Windows must be installed for all
users), and the release scripts, as the workflow does. `-SkipBuild` signs only
an export of the same commit, and a `-Local` build starts from a cold target
folder. What only the workflow's fresh runners rule out are the Docker cache
volumes every local build shares (`docs/releasing.md`, "Without the
workflow"). A bridge release of a key rotation takes the old public key as
`-TrustedPubkey` (or `TONARIUS_UPDATER_TRUSTED_PUBKEY`). Use it only when the
workflow cannot run and the person chose it, `-Local -DryRun` first.
