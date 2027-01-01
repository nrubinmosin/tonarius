# Releasing Tonarius

Releases are built, signed and attested by GitHub Actions
([`.github/workflows/release.yml`](../.github/workflows/release.yml)), not on the
maintainer's machine (`-Local`, below, is the exception). The maintainer bumps the version, pushes a tag, approves the
signing job and publishes the draft the workflow leaves.

## How a release flows

1. **Bump.** `./scripts/release.ps1 -Bump 1.2.3` writes the version into
   `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`. It collects
   [changelog fragments](../changes/README.md) into a dated section below an
   empty `## [Unreleased]`, updates the compare links, and removes the
   collected files. A fragment that breaks
   [its rules](../changes/README.md) (one line a bullet), a missing version link, or an
   `[Unreleased]` comparison from the wrong version stops the bump before
   any file is written. Write the new section's intro by hand, ahead of its
   first `###` subsection ([below](#the-intro)): it is the release's whole text
   on GitHub, and what the update window shows. Commit (`Tonarius 1.2.3`) on a branch
   of its own. `master` is
   protected (see [One-time setup](#one-time-setup)), so the bump goes in through a
   pull request like any other change: push the branch, open the PR, and merge it once
   CI has passed.
2. **Tag.** On `master` as merged (`git switch master; git pull --ff-only`),
   `./scripts/release.ps1` fetches `master` and checks that the tree is clean, HEAD is
   on `origin/master` (it says when `master` has moved on since),
   the versions agree, the release notes render from `CHANGELOG.md` (the version's
   intro, and that of any version since the last published release, is there and
   within its limits), and the tag is free here and on `origin`.
   Both release modes and their dry runs check that.
   If new fragments arrived after the bump, both tag mode and `-Local` stop.
   Run `./scripts/release.ps1 -Bump 1.2.3` again with the same version to
   collect them into that version's existing section; an intro already over the
   limits stops it, with nothing written. Review the intro and
   merge the updated notes into `master` before releasing. Tag mode makes the
   annotated tag `v1.2.3` (message `Tonarius 1.2.3`) on the commit it checked and prints `git push origin v1.2.3`. `-DryRun`
   checks without tagging.
3. **The workflow** runs on the tag push:

   ```
   verify ─┬─ build ── sign (signing key, `release` environment) ─┬─ attest ── publish (draft)
           └─ sbom ─────────────────────────────────────────────────┘
   ```

   - **verify**: the versions agree with the tag; the tag is annotated and points at a
     commit on `master`; the release notes render from `CHANGELOG.md` against the latest
     published release, looked up once here for the whole run (a version behind it is
     refused: releases go forward only); CI (`ci.yml`) has
     passed on that very commit as a push. A run not there yet is waited for up to five
     minutes, and one still going up to 45 minutes in all, so the tag can go out with
     its commit. [The security checks](#the-security-checks) have passed on it too.
   - **build** builds the NSIS installer with `scripts/build-windows.ps1` in the same
     Docker image as a local build. It also builds the Linux x86-64 environment
     core with `scripts/build-linux-core.ps1` using the pinned Rust toolchain on
     Debian 13, and loads it in a Debian 13 guest with only the runtime
     dependencies. The bundle checks that both builds report the same
     fingerprint and writes `latest.json` without a signature
     (`scripts/release-bundle.ps1`). It holds no secret and names no environment:
     the build runs every dependency's build scripts and proc-macros, any of which
     could read a key in reach. It hands the next job the SHA-256 of each file as a
     job output.
   - **sign** waits for a reviewer's approval of the `release` environment, the one
     approval of a release, and only then gets the key. It checks out only the files
     the signing reads (the release scripts and `src-tauri/updater.json`), checks the
     build's files against their job's checksums, asks about
     [the security checks](#the-security-checks) once more, and runs `scripts/release-sign.ps1`,
     which signs with the runner image's own OpenSSL 3 (Ubuntu's `/usr/bin/openssl`)
     and the release scripts' PowerShell, and nothing else: no dependency's code, no
     build, no container. OpenSSL opens the key (scrypt, as minisign encrypted it) and
     signs (Ed25519 as RFC 8032 has it, deterministic); the scripts check the key's
     checksum and that it is the key the signature is checked against, write the
     trusted comment as they sign, and hold every signature to the one RFC 8032 makes
     for that key and message, so that none can carry a nonce chosen to give the key
     away. The key and its password are never on a command line, nor in the
     environment of anything the scripts start: OpenSSL is the only process they run
     while the key is held, and takes the password on its input, as the UTF-8 bytes the
     Tauri CLI and minisign derive the key from, so a password beyond ASCII opens it on
     Windows as on Linux. No message says anything of them. The signature is in Tauri's form, with the
     core fingerprint added to its trusted comment. Its form is then held to exactly
     that, every field of the trusted comment to this installer, version, core and the
     time of signing; OpenSSL verifies both its signatures under the trusted updater key
     (`UPDATER_TRUSTED_PUBKEY`: `embedded` for the one in `src-tauri/updater.json`,
     the old key for a rotation's bridge release, [below](#the-signing-key-rotation-and-recovery)) (BLAKE2b-512 of the installer, Ed25519); and the bundle
     must be file for file what it was. Only then does `latest.json` take it, so a
     wrong key stops the release here, before anything is signed. The Linux
     core is signed over the ASCII domain `Tonarius environment-core v1` with a
     trailing LF followed by the executable's binary SHA-256 digest. Its
     trusted comment strictly binds `purpose:environment-core`,
     `tonarius_version:`, `target:linux-x86_64` and `file:`, with no installer
     `version:` field. The different signed bytes also keep this signature from
     ever passing as an installer's. Nothing of the build's runs in this job. It hands attest the SHA-256
     of each file as a job output, as the build does here.
   - **sbom**: a CycloneDX SBOM of the Rust crates in each target build
     (`scripts/sbom.ps1`), checked to be a file the attest step takes (`bomFormat`,
     `serialNumber` and `specVersion` all set), so a bad SBOM stops the run here rather
     than after the signed build; and the third-party notices
     (`scripts/third-party-notices.ps1`) for each target: the Windows
     installer carries its own copy. Linux notices cover the executable's
     Rust dependencies and embedded Cascadia Mono. Debian's shared libraries
     are installed by the image and not distributed in the executable.
     The job builds the SBOM tool, which writes into the job's folder, so the folder
     has to hold these four files and nothing else, each a plain file of 1 KB to
     16 MB (`release-lib.ps1`, `Assert-ReleaseDocuments`). It then zips the four
     into `tonarius-<version>-licenses.zip` (`New-ReleaseLicenses`), which comes out the
     same for the same files: ordered by name, one fixed date, stored without
     compression. The SHA-256 of all five go to attest as a job output.
   - **attest** downloads the signed files and the SBOMs, notices and zip into a
     folder each, and holds both to their exact names and their job's checksums.
     The zip has to be, byte for byte, the one the four files beside it make, and
     `latest.json` has to carry the text of the installer's `.sig`. Only then does
     it copy the [five files a release publishes](#what-a-release-holds), by name,
     into one folder (`Join-ReleaseAssets`); anything else in either stops the run.
     The installer's `.sig` stays behind there. It then makes a build provenance
     attestation of each of the five, from the checksums the jobs gave (a
     `SHA256SUMS` kept in the run, not published), and attests each SBOM
     against its own executable. It checks out two release scripts and builds nothing.
   - **publish** checks what it downloads against the checksums attest gave as a job
     output. Right before the draft it asks GitHub which
     commit the tag names, and stops unless that is the commit the run built. It then
     creates a **draft** release with the five files.
     Its text is made from `CHANGELOG.md`
     (`scripts/release-notes.ps1`): the version's [intro](#the-intro) and nothing else
     of its section; under a heading each, the intro of every version newer than the
     latest *published* release, so a version that was tagged but never published has
     its changes told here; a link to the compare view from that release and to the
     CHANGELOG; and a link to [Verifying a release](#verifying-a-release).
4. **Publish.** Look the draft over, and the Security tab once more, and publish it.
   Installed copies read `latest.json` from the latest *published* release (`endpoint` in `src-tauri/updater.json`), so
   nothing reaches them before this.

### The security checks

CI says that the code works; `security.yml` says whether a crate has an advisory, a
secret was committed and CodeQL has looked the code over, and its answer changes with no change
to the code. So nothing is signed with a key that counts unless that workflow
succeeded on the very commit within the last 24 hours (`scripts/security-gate.ps1`).
It is asked twice, by the app's release and the environment image's alike: by
**verify**, before anything is built, and by **sign** in the step before the key, as an
approval can come days later. The image's signing step asks a third time, after it
has checked the provenance.

- **The newest run decides**: a push's to `master`, the weekly one or one by hand, each
  of which scans the whole history for secrets. A green one before a red one does not
  count, and neither does a pull request's: it checked the merge GitHub made for it.
  Each of the workflow's jobs has to have succeeded.
- **A run that was run again counts for nothing**, in part or whole: GitHub's pages do
  not say which answer and time it lists for the jobs a re-run left out. Start a new one.
- **24 hours**, since RustSec publishes advisories on most working days. What counts is
  when the first of the run's jobs started. The checks are not run in the release itself: they would put
  their tools into the job with the key, or an approval between them and the signing.
- **A run still going** is waited for, up to 80 minutes, since CodeQL's jobs may take
  70; one that is not there, up to 5. The image's signing step waits for none.
- **What is left**: a run that begins, or an advisory that comes out, between the last
  question and the signature, some seconds in which the key is read and used; and
  whatever comes out in the up to 24 hours since the run, or before you publish.
- **CodeQL's alerts stop nothing.** A green run says that the analysis ran and its
  results went up, not that it found nothing. So before you approve the signing, look
  at the repository's Security tab, **Code scanning**, for open alerts on `master`.

When it stops a release, its message says which run and why:

- **Too old, canceled or never there**: run the checks on the tag, which is a ref on
  that commit (GitHub [takes a branch or a
  tag](https://docs.github.com/en/rest/actions/workflows#create-a-workflow-dispatch-event)
  there, not a commit), and when they passed re-run what failed of the release:

  ```powershell
  gh workflow enable security.yml             # only if GitHub switched it off
  gh workflow run security.yml --ref v1.2.3
  gh run rerun <the release's run> --failed   # sign may ask for the approval again
  ```

  GitHub [switches a workflow with a schedule
  off](https://docs.github.com/en/actions/reference/workflows-and-actions/events-that-trigger-workflows#schedule)
  in a public repository after 60 days without activity; no push starts it then, and
  none can be started by hand.
- **Still not done** after the wait: let that run end, then re-run what failed of the
  release. Start no other: it would be the newest, and waited for in its turn.
- **Failed**: read the run first. An advisory or a secret is mended in a new
  commit, or an advisory ignored there with a reason and an expiry
  ([development.md](development.md#supply-chain)), and that commit is released under a
  new version. Only a failure of GitHub's or the network's own calls for a new run on the tag,
  started as above and not as a re-run.

GitHub re-runs a run [for 30
days](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs),
and the unsigned files are kept for 7; after that the tag needs a fresh run of the
release (**Run workflow** on the tag, `dry-run` unchecked).

Not held to it: a branch's dry run, which signs with a throwaway key, and
`release.ps1 -Local`, which asks GitHub about no run. Look at the newest run of
`security.yml` yourself before that one.

### What a release holds

Five files:

| File | What it is for |
| --- | --- |
| `tonarius_<version>_x64-setup.exe` | the Windows installer, with its third-party notices inside |
| `latest.json` | what installed copies read: the version, the intro, where the installer is and its signature. Windows only |
| `tonarius-<version>-linux-x86_64` | the Linux core Tonarius puts into Docker environments |
| `tonarius-<version>-linux-x86_64.sig` | its signature, which Tonarius fetches with it |
| `tonarius-<version>-licenses.zip` | the third-party notices and the SBOM of each of the two executables. From `release.ps1 -Local`, the Linux core's notices alone |

No Tonarius fetches anything else from a release. The updater fetches
`latest.json` and the installer it names, and takes the signature from
`latest.json`; `environments/artifact.rs` fetches the core and
its `.sig`. So the installer's own `.sig` is not published, and neither is a
list of checksums: GitHub shows each file's SHA-256 on the release page.

### The intro

The text between a version's heading in `CHANGELOG.md` and its first `###`:
one short line for each change a user notices, as a list, and an "After
updating" line where something is to be done. At most 10 lines (blank ones not
counted), 200 characters a line and 1200 in all; `release.ps1`, the workflow's
verify job and `release-notes.ps1` refuse a longer one, naming the limit.

The update window shows it as plain text, line for line, in a box of about
seven lines that scrolls. So keep a change on one line rather than wrapping it by
hand, and use no Markdown links or bold there: they would show as typed. An HTML
comment, or a line starting with `<`, is refused: on GitHub it can hide what
follows it.

To see the release's text before the bump is merged:

```powershell
./scripts/release-notes.ps1 -Repo nrubinmosin/tonarius -Out test-build/notes.md
```

### Permissions, dry runs and the way without the workflow

Every job holds only the permissions it uses: `contents: read` throughout, plus
`actions: read` for verify and sign, which read the runs on the commit, `id-token: write` and `attestations: write` for attest, and
`contents: write` for publish alone. Only sign holds the signing key, and only attest
the OIDC token; the build, which runs the dependencies' code, holds neither. The
workflow does not run on branch pushes or pull requests.

What the separation does not cover: a dependency that runs in the build can still put
what it likes into the installer, which sign then signs and attest attests as built
here. It keeps the key from that code, so a compromised build is one bad release, found
and replaced, rather than a key that signs updates for every installed copy from then
on. The signing itself runs no package of anyone's: the key is handled by the
runner image's OpenSSL and the release scripts alone, so no dependency can read it
or choose what a signature carries. That matters beyond reading it: a valid Ed25519
signature whose nonce someone knows gives them the key, and a signer that picked its
nonces (minisign hedges them with fresh noise) could leak the key in signatures every verifier takes. Here every signature is
RFC 8032's deterministic one, checked against what the RFC derives from the key and
the message. What the job does trust with the key is the runner image, its pwsh and
its OpenSSL, as it trusts it with the secret in its environment.

**Dry runs.** Actions → Release → Run workflow, with `dry-run` checked (the default),
runs everything short of the attestations and the release; the assets are kept as the
run's `release-v<version>` artifact. On a `v*` tag the protected sign job still
needs approval and signs with the configured keys, which checks that both keys
for a rotation bridge are present and correct. On a branch, the sign job
signs a copy with a throwaway key (`release-sign.ps1 -Throwaway`) and leaves
the passed-on bundle unsigned, with an empty signature in `latest.json`.
Unchecking `dry-run` on a tag releases that tag, e.g. after a run that
failed once the tag was out. A manual run uses the workflow and scripts as the chosen
ref has them: a fix to those reaches a tag only through a commit that carries it, so a
tag whose run failed on the workflow itself is released as a new version (or re-tagged
on the fixed commit, which the tag ruleset lets only the maintainer do).

**Without the workflow.** `./scripts/release.ps1 -Local` builds, signs and
publishes from the local machine: it signs with the key that
`-UpdaterKey` or `TONARIUS_UPDATER_KEY` names, and uploads a published release with `gh`
(no SBOMs or attestations; the text from `CHANGELOG.md` as above).
The checks before it are tag mode's: `master` is fetched, HEAD has to be on
it, and the tag has to be free here and on `origin`, a leftover one without a release
included. All of that comes before the build, and the tag is looked up again before the
upload. GitHub makes the tag on the commit that was built, wherever `master` is by
then, and the script reads it back from `origin`: a tag on another commit is an error
that says to take the release and its tag down, and one that could not be read back an
error that says the release is out. Where HEAD's workflow files are not those
`master` has now, GitHub makes the tag only for a token that may change workflows
([its docs](https://docs.github.com/en/rest/releases/releases#create-a-release)), so
the script asks for `gh`'s `workflow` scope before the build
(`gh auth refresh --scopes workflow`); a fine-grained token does not say what it may
do, and gets a warning. The Windows installer contains its notices. The Linux notices are
generated from the same exported source as the Linux core, and the licenses zip
holds them alone. The upload is the same five files, the installer's `.sig` left
out once `latest.json` is seen to carry it. The signing is the workflow's: `release-sign.ps1` signs on this machine with
the OpenSSL Git for Windows carries (`/usr/bin/openssl` elsewhere) and the release
scripts, nothing else holding the key, and checks the signature with OpenSSL. That
OpenSSL has to be a 3.x or a 4.x, the versions `release-lib.test.ps1` has been run
with (Git for Windows 2.56 carries 4.1.0; the workflow's runner has 3); another major
version is refused until it has been tried and added (`release-lib.ps1`,
`$OpenSslMajors`). It is found under the folder Git for Windows' installer registered in
`HKLM\SOFTWARE\GitForWindows` (`InstallPath`), which only an administrator can change,
never through `PATH` or by running `git`: Git for Windows has to be installed for all
users, and the folder it was installed in is trusted as it is, so keep it where only
administrators can write (`C:\Program Files\Git`, its default). The build
runs in Docker on an
export of the commit (`git archive` into `src-tauri/target/release-source`, with no
`.git`), never on this checkout, so the code it runs cannot change the scripts that sign
afterwards; the commit the export holds is written beside it, for `-SkipBuild` to check.
The host creates a fresh sibling directory, `src-tauri/target/release-linux-core`,
for the Linux executable and its fingerprint. No Windows build receives that
directory, and the Linux builder checks the full path for links or junctions
before mounting it. It reads the clean export before the Windows build uses it.
Linux notices go into `src-tauri/target/release-linux-notices`, which the
builds never mount. A notices file left in the Linux build output is ignored.
The host refuses links in the path to the executable and its fingerprint and
copies only the executable into the bundle.
Nothing the build made is run on this machine: `release-bundle.ps1` takes the core
fingerprint from the `core-fingerprint.txt` build.rs leaves, reads the installer and that
file only as plain files (a link anywhere below the export is refused), and the key is
read by `release-sign.ps1` alone, never by a container. The export is deleted from inside a
container, where `rm -rf` cannot follow a junction out of it. A `-Local` build starts
from cold targets, so it takes as long as a first build. The Linux release
build uses a fresh anonymous Docker target volume that Docker removes with
the build container. `-Local -DryRun` builds, signs with the configured
release keys and composes without uploading;
`-Local -SkipBuild` signs and uploads what
the last build of the same commit left.

What remains on this path: the Docker volumes the builds share (the cargo registry and
the xwin cache) are written by every build, a development build's included, so code that ran in one build can plant something the next build
runs. That reaches the next installer, which then gets signed, but not the key, which
no container sees. The installer itself is, as in the workflow, whatever the
build made. The workflow, whose runners start empty, has no such carry-over.

## One-time setup

1. **The settings** of the repository are in `scripts/repo-settings.ps1`, which
   compares them with what GitHub has, or sets them:

   ```powershell
   ./scripts/repo-settings.ps1 -Repo nrubinmosin/tonarius -Check  # exit 1: a line for each difference
   ./scripts/repo-settings.ps1 -Repo nrubinmosin/tonarius         # says each change, then makes it
   ```

   For a release these matter: the environments `release` and `env-release`, with
   the maintainer as reviewer, no way around for administrators, and only `v*` and
   only `env-v*` tags; those tags made, moved and deleted by the maintainer alone;
   `master` changed only through pull requests that passed the checks, which makes
   "on `master`" mean reviewed; releases whose tag and files cannot change once
   published (the title and the text can); and
   the workflows' token reading unless a job asks for more. The sign job waits for
   the reviewer's approval before a key is handed over; the build before it needs
   none, as it gets no secret. With one maintainer, whoever pushes the tag also
   approves the run. The rest is in
   [development.md](development.md#repository-settings).

   On a new repository run it before the first push, and again after it: the rules
   on `master` would refuse the push that makes the branch. Run the check before
   each release, and after a change to the script.

   GitHub's description of the environments' call does not name the setting for
   administrators. The script sends it and reads it back; where it did not take,
   clear "Allow administrators to bypass configured protection rules" in both
   environments by hand ([GitHub's
   page](https://docs.github.com/en/actions/how-tos/deploy/configure-and-manage-deployments/manage-environments)).
2. **Secrets and variables** the script never sets: it ends by naming those that
   are missing. Each goes into its environment; keep signing keys out of repository
   secrets, which reach every job of every workflow.
   - `TAURI_SIGNING_PRIVATE_KEY`, in `release`: the contents of the updater's private
     key file, as they are.
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, in `release`: its password. For a key
     without one, leave the secret out and an empty password is used. A password may be
     any Unicode text but a line break or another control character, up to 1023 bytes as
     UTF-8 (what OpenSSL reads of one on its input); the signing refuses the rest.
     The key's scrypt parameters have to be the ones every key the Tauri CLI or
     minisign makes has (N = 2^15, r = 8, p = 1), or at least within N 2^20 and p 64:
     a key made with others is refused on purpose.
   - For a rotation bridge only, `TONARIUS_CORE_SIGNING_PRIVATE_KEY` and
     `TONARIUS_CORE_SIGNING_PRIVATE_KEY_PASSWORD`, in `release`, hold the key the
     bridge itself embeds and its optional password.
   - The variable `UPDATER_TRUSTED_PUBKEY`, in `release`, always defined: `embedded`, except
     for the bridge release of a key rotation (see
     [the signing key](#the-signing-key-rotation-and-recovery)). The sign step reads it
     through `vars`, which falls back to a *repository* variable of the same name when the
     environment has none, and repository variables any collaborator can create, while
     an environment's only the repository owner can (GitHub's "Store information in
     variables"). The job's token cannot list variables, so it cannot tell where a value
     came from; instead the environment's value, always there, takes precedence over any
     repository one, and the sign step stops on an empty value, which means the
     environment lost its. What is left: if the environment's variable is deleted while a
     collaborator has defined a repository one, that value is used. A wrong key still
     fails closed (the signature does not check out), so the worst it does is stop a
     release.
   - The environment image's are in [Bootstrap once](#bootstrap-once), and the list of
     private names, which CI needs from the first push on, in
     [development.md](development.md#quick-runs).
3. **Attestations** need a public repository (or GitHub Enterprise Cloud for a private
   one).

## The signing key: rotation and recovery

The updater installs an update only if its signature verifies against the public key built
into the running Tonarius, the `pubkey` of
`src-tauri/updater.json`. A new key takes effect
once the installed copy takes a release carrying it.

A pair made before the first release needs no bridge, as no app trusts another key yet.
Its public half is committed in `src-tauri/updater.json`, its private half and password go
into the `release` environment ([One-time setup](#one-time-setup)), with
`UPDATER_TRUSTED_PUBKEY` set to `embedded`, and a copy of both stays offline.

Keep an offline copy of the private key and its password (a password manager): GitHub
never shows a secret again.

- **Planned rotation.** Generate a new key with OpenSSL through the release scripts
  (`. ./scripts/lib.ps1; . ./scripts/release-lib.ps1; New-UpdaterKey <file>`): the
  secret key at `<file>`, in the Tauri CLI's form with an empty password, and its
  public half at `<file>.pub`. The key file is readable by you alone from the moment it
  is made: mode 600 on Linux and macOS; on Windows a protected DACL, nothing inherited
  from its folder, that lets in you, SYSTEM and Administrators only, as Tonarius's own
  private files have. A folder on a volume that keeps no file permissions (FAT or
  exFAT, a USB stick say) is refused, as the DACL would be dropped there. Release N with the **new** public key in
  `src-tauri/updater.json`, its Windows installer still signed with the **old** key. The sign step
  checks a signature against the public key the release embeds, which for N is the new
  one, so for N give it the old one installed copies hold: set the `release`
  environment's variable `UPDATER_TRUSTED_PUBKEY` to the old `pubkey`
  (or pass `-TrustedPubkey`, or set `TONARIUS_UPDATER_TRUSTED_PUBKEY`, for `-Local`), and
  set it back to `embedded` once N is out. The Linux core is for copies of N
  itself, so sign it with the **new** key using the bridge-only secrets above
  (or `-LinuxCoreKey <file>` and the optional password variable for `-Local`).
  Remove the bridge-only secrets after the rotation. Copy the old public key
  from the `updater.json` of the last
  published release, never from the build. Once installed copies have taken N, replace the
  environment secrets with the new key; N+1 onward is signed with it. A copy that skipped N cannot verify N+1: its update fails on the
  signature, and its user installs N+1 by hand from the release page, over the existing
  install; Tonarius keeps its data in the install folder, so nothing is lost.
- **Lost key.** No installed copy can be updated automatically again. Put a new key's
  public half in `src-tauri/updater.json` and release; every user installs that release by hand
  once (say so in its notes and in the README), and updates carry on from there.
- **Leaked key.** Whoever holds it can sign an update that every installed copy accepts,
  though it still has to be served from this repository's latest release. The updater
  has no revocation: rotate at once as planned (release N, signed with the old key,
  carrying the new public key), check the repository's releases and access, and treat
  copies that never take N as trusting the leaked key.

## Verifying a release

With the files of a release downloaded into one folder:

```sh
# Each file built by this repository's release workflow, from the tagged commit.
for file in tonarius_1.2.3_x64-setup.exe latest.json tonarius-1.2.3-linux-x86_64 \
  tonarius-1.2.3-linux-x86_64.sig tonarius-1.2.3-licenses.zip; do
  gh attestation verify "$file" --repo nrubinmosin/tonarius \
    --signer-workflow nrubinmosin/tonarius/.github/workflows/release.yml ||
    echo "NOT VERIFIED: $file"
done

# The SBOM attested against each executable.
gh attestation verify tonarius_1.2.3_x64-setup.exe --repo nrubinmosin/tonarius \
  --predicate-type https://cyclonedx.org/bom
gh attestation verify tonarius-1.2.3-linux-x86_64 --repo nrubinmosin/tonarius \
  --predicate-type https://cyclonedx.org/bom

# Every file against the digest GitHub shows for it.
gh release view v1.2.3 --repo nrubinmosin/tonarius --json assets \
  --jq '.assets[] | "\(.digest | ltrimstr("sha256:"))  \(.name)"' | sha256sum -c
```

The attestation says who built a file, and `gh` needs a sign-in to check it. The
digest says only that the download is what GitHub has. In PowerShell, compare
`(Get-FileHash tonarius_1.2.3_x64-setup.exe).Hash` with the SHA-256 beside the file on the
release page. A release made with `-Local` has no attestations, only digests and
signatures.

The SBOMs and the third-party notices are in `tonarius-1.2.3-licenses.zip`, whose
attestation covers them.

The installer's signature is in `latest.json`: base64 of a minisign signature file
(Ed25519 over the installer's BLAKE2b-512, with a trusted comment naming the file, the
version and the core fingerprint), which Tonarius checks itself against its built-in public
key. From a checkout, OpenSSL 3 or 4 (on PATH, or
Git for Windows' own) makes the same check, with no build, and
holds the signature to its form:

```powershell
. ./scripts/lib.ps1; . ./scripts/release-lib.ps1
Assert-ReleaseSignature <folder> 1.2.3            # -Pubkey <old key> for a bridge release
```

Run this from the checkout of the release being verified. It verifies both
signatures. The optional old bridge key applies only to the installer, while
the Linux signature is always checked against that checkout's embedded key.

## Releasing the Docker environment image

Production image signing and publishing are release-time setup. Until the
image key, protected `env-release` environment, GHCR publication, and
verified baseline are in place, release builds fail closed on environments.
The loopback acceptance fixtures and the local signing dry run do not
exercise production signing or publication.

The `env-v<N>` series is separate from Tonarius's app releases. `N` is a
positive decimal `u32` without leading zeroes. The workflow pins the Debian
base and the exact HTTPS snapshot `InRelease` hashes for all three suites.
APT still verifies their signatures and the package checksums. The build
checks the pinned hashes before installing any package. It publishes and tests a **single
`linux/amd64` platform manifest**, not a manifest index or a Docker config ID.
The same GHCR digest identifies the provenance subject, the signed
descriptor, and the engine pull and create reference. GHCR retention must
keep the per-run tags for every digest still used by a supported app.

### Tool and package pins

Bump these pins by hand with their checksums in
`docker/env-tonarius/install-tools.sh`, following
[ADR-0029](adr/0029-dependencies-move-by-hand.md). Pick the Linux x86-64
artifact and compare its SHA-256 with the publisher's checksum or release
asset digest before updating the recipe. Verify the signed checksum list or
release attestation where listed below. The build checks each download
against the digest committed in the recipe before using it.

| What ships | Where to get the next version and checksum |
| --- | --- |
| Git, Git LFS, GCC, G++, make, libc headers, unzip, xz, OpenSSH client, and nano | Use a new [Debian snapshot](https://snapshot.debian.org/) when refreshing Debian packages. Update both archive timestamps in the Dockerfile and record the checksums of the three authenticated suite indexes in `docker/env-tonarius/inrelease.sha256`. Review the installed versions and verify the corresponding Debian copyright files. |
| Node.js LTS and its bundled npm | Use the active LTS in the [Node release index](https://nodejs.org/dist/index.json). Follow [Node's binary verification instructions](https://github.com/nodejs/node#verifying-binaries) for `SHASUMS256.txt`, then take the `linux-x64.tar.xz` entry. |
| pnpm | Use the [pnpm release](https://github.com/pnpm/pnpm/releases) digest for `pnpm-linux-x64.tar.gz` and verify the release asset attestation. Check and pin the tagged license file too. |
| CPython, pip and venv | Keep CPython on **3.15 throughout layout 3**. Take patch updates from [Astral's Python Build Standalone releases](https://github.com/astral-sh/python-build-standalone/releases), which package upstream CPython with pip and license texts. Update the patch version, build date and SHA-256 of the glibc `install_only_stripped` archive and verify its release asset attestation. A minor change requires a new image line and a release note explaining which Python installs to recreate. |
| Go | Use the [Go download list](https://go.dev/dl/) and the listed checksum for `linux-amd64.tar.gz`. The image omits Go's upstream compiler tests and API release checks. |
| Rust | Verify the dated [stable channel manifest](https://forge.rust-lang.org/infra/channel-layout.html#channel-manifests) with its detached `.asc` signature and the [Rust release signing key](https://forge.rust-lang.org/infra/other-installation-methods.html#standalone-installers). Take the release date and the five Linux `xz_hash` entries for rustc, rust-std, cargo, rustfmt and clippy from the verified manifest. |
| GitHub CLI, uv, mise | Use the Linux release asset digests from [GitHub CLI](https://github.com/cli/cli/releases), [uv](https://github.com/astral-sh/uv/releases) and [mise](https://github.com/jdx/mise/releases), and verify the release asset attestations. Check the tagged uv license files when moving uv. |
| SBOM scanner | Update the [Syft](https://github.com/anchore/syft/releases) version and Linux amd64 image digest together in `scripts/env-image-sbom.ps1`. |

For the GitHub release assets, run
`gh release verify-asset <tag> <downloaded-file> --repo <publisher/repo>`
against the named upstream release. This verifies the immutable release
attestation and checks that it includes the downloaded file's digest.

Debian's notices are under `/usr/share/doc`. The upstream archives retain
their bundled notices under `/opt`, with copies of the notices for pnpm,
GitHub CLI, uv and mise under `/usr/local/share/doc`. The image's SPDX SBOM
includes the scanned OS and application packages and the image recipe's tool
inventory for executables the scanner cannot identify.
The image smoke test uses a second Node.js release to check mise's project
selection. Its version and SHA-256 are in `scripts/env-image-verify.ps1`.
Use the signed Node release checksums when refreshing the fixture.

### Bootstrap once

1. `scripts/repo-settings.ps1` makes the `env-release` environment, the rules on
   `env-v*` tags and those on the locator branch ([One-time
   setup](#one-time-setup)). The workflow validates the entire tag and checks that
   its commit is on `master` before any privileged job.
2. With OpenSSL 3, in a private operator-controlled directory on Linux or
   another POSIX shell, make a **new** Ed25519 key. Never reuse the updater
   or Linux core key.

   ```sh
   umask 077
   openssl genpkey -algorithm ED25519 -out env-image.pem
   openssl pkey -in env-image.pem -pubout -outform DER |
     tail -c 32 | openssl base64 -A > env-image-public.b64
   gh secret set TONARIUS_ENV_IMAGE_SIGNING_PEM --repo nrubinmosin/tonarius --env env-release < env-image.pem
   gh variable set TONARIUS_ENV_IMAGE_PUBLIC_KEY --repo nrubinmosin/tonarius --env env-release < env-image-public.b64
   ```

   Back up the private key in the operator's key store. Do not define either
   value as a repository secret or variable. The public file is the raw
   32-byte public key in base64, not a PEM.
3. Make the locator branch, once, in a clone with its hooks on and after `master`
   is on GitHub (the first branch pushed to an empty repository becomes its
   default one). It shares no commit with `master`: it starts with a commit of its
   own that holds the one file, `env-image.txt`, with a single LF in it, so it
   carries no workflow and its pushes start none. In Git Bash or another POSIX
   shell:

   ```sh
   blob=$(printf '\n' | git hash-object -w --stdin)
   tree=$(printf '100644 blob %s\tenv-image.txt\n' "$blob" | git mktree)
   commit=$(git commit-tree "$tree" -m 'Initialize environment image channel')
   git push origin "$commit:refs/heads/environment-image-channel"
   ```

   Only the publisher, with its job's Contents write token, and the maintainer, in a
   recovery, write this branch. Its rules refuse a deletion and a force push and
   nothing else: one that asked for a pull request or a check would stop the
   publisher.
4. The build job uses the repository's `GITHUB_TOKEN` to create the linked
   GHCR package on its first push. If the package already exists, grant
   `nrubinmosin/tonarius` Actions access in the package settings. Make the
   package public before enabling Tonarius clients. Confirm a fresh Docker
   configuration can pull by digest without credentials. Immutable releases, one
   of the settings, keep a published numbered asset as it is, and the publisher
   itself never replaces or clobbers one.

### Publish and verify

Review `docker/env-tonarius/min-tonarius.txt` and the recipe pins before tagging.
The file names the oldest Tonarius that may use the image: raise it when an image
needs something only a newer app does. A Tonarius below the floor refuses the
image and stays on the one it has.
Once the workflow is on the default branch, a branch dispatch of
`env-image.yml` uses only a throwaway signing key and
makes no package, GitHub attestation, environment deployment, or release.
Both the dry run and the tag build enable Docker's
[containerd image store](https://docs.docker.com/engine/storage/containerd/)
on the Ubuntu runner so Buildx includes the single-platform manifest
descriptor in its `--load` metadata. The preliminary `--load` recipe check
builds a separate image with a random label, so its digest differs from
the release digest. The tag build verifies the `--push` descriptor, resolves
the pushed digest from the registry with `docker pull`, and smoke-tests
that image. The workflow scans the tested image with pinned Syft, attests
the SPDX SBOM and build provenance against the pushed digest, and signs the
same digest for Tonarius clients. The workflow retains the SBOM as an artifact.
No two artifacts meet in this workflow: its jobs run one after another, each
artifact is one file that one job reads by its name, and the digest goes from
job to job as a job output.

For local rehearsal, enable the same image store. **Switching from the
classic store hides its existing images and containers until you switch
back.** In [Docker Desktop](https://docs.docker.com/desktop/features/containerd/),
open **Settings > General**, select **Use containerd for pulling and storing
images**, and select **Apply**. For Docker Engine, set
`features.containerd-snapshotter` to `true` in `daemon.json` and restart
Docker. Then run
`./scripts/env-image-dry-run.ps1 -Out test-build`.
It scans the locally built image without publishing it and proves that a
mismatched Debian index pin prevents package installation. How `gh` is asked
to verify provenance is tested with a stand-in
(`scripts/env-image-verify.test.ps1`); the dry run verifies no published
attestation.

Images are numbered from 1. The app shows Environments only with a verified
baseline, and the scripts refuse an image that is not of layout 3
(`tonarius-layout`). A failed tag build
uses up its number. If `env-v<N>` fails, tag the next build as `env-v<N+1>`.
Never reuse a number.

```sh
git tag -a env-v1 origin/master -m "Tonarius environment image 1"
git push origin refs/tags/env-v1
gh run list --workflow env-image.yml --branch env-v1
```

The build job has Contents read and Packages write. Attest has Contents
read, Attestations write, and OIDC. Sign has Contents, Packages and
Attestations read, plus the protected key only after approval. Before
approving, fetch `master` and the tag, resolve the tag to the same commit
printed by the verify job, and confirm it is on reviewed `master` history.
Open the **exact workflow and the three scripts the signing runs at that SHA**. Do not
approve code only reviewed on a moving branch. Also review the recipe,
snapshot pins, and the digest printed by the build job.

```powershell
git fetch origin master --tags
if ($LASTEXITCODE) { throw 'Could not fetch release source' }
$commit = git rev-parse "$tag^{commit}"
if ($LASTEXITCODE -or $commit -cne $reviewedSha) { throw 'Tag does not match the reviewed run' }
git merge-base --is-ancestor $commit origin/master
if ($LASTEXITCODE) { throw 'The tagged commit is not on reviewed master history' }
foreach ($file in @('.github/workflows/env-image.yml', 'scripts/env-image-manifest.ps1', 'scripts/env-image-verify.ps1', 'scripts/security-gate.ps1')) {
    git show "${commit}:$file"
    if ($LASTEXITCODE) { throw "Cannot inspect $file at the tagged commit" }
}
```

Set `$tag` to the image tag and `$reviewedSha` to the verify job's full
commit SHA. The signer uses only runner tools and the sparse-checked-out
signing scripts. It checks the registry digest, platform, and verified
provenance bound to this repository, workflow, tag and commit before signing, and
that [the security checks](#the-security-checks) passed on that commit within a day,
as the verify job does before the build. CI it does not ask about: see that it passed
before you tag, and look at the Security tab for CodeQL's open alerts.
Publish has Contents write alone. It never uses the private key, and
publishes each numbered prerelease with `--latest=false`, even if a newer
run completed first. A stale run cannot move the pointer backward. The app's
`releases/latest/download/latest.json` channel is unchanged.

Use the signed asset from the numbered release and the operator's public key
to verify it. Run the PowerShell 7 example from the **target app version's
checkout**, with that app's final version set in Cargo. The preparation
script uses the same Rust claim checks as that app, including its image
floor, `min_tonarius`, and the required signing time.

```powershell
$number = 1
$tag = "env-v$number"
New-Item -ItemType Directory test-build/image-verify | Out-Null
gh release download $tag --repo nrubinmosin/tonarius --pattern environment-image.json --dir test-build/image-verify
if ($LASTEXITCODE) { throw 'Could not download the numbered descriptor' }
./scripts/env-image-baseline.ps1 -Tag $tag -Asset test-build/image-verify/environment-image.json `
    -PublicKey /private/env-image-public.b64 -Out test-build/image-verify/image-baseline.json
$prepared = Get-Content test-build/image-verify/image-baseline.json -Raw | ConvertFrom-Json
$envelope = $prepared.envelope | ConvertFrom-Json
$claims = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($envelope.payload)) | ConvertFrom-Json
. ./scripts/env-image-verify.ps1
$commit = git rev-parse "$tag^{commit}"
Assert-EnvImageProvenance $tag $commit $claims.digest
$claims
```

The locator branch's `env-image.txt` must name the highest published tag
that has advanced the channel. If release
upload succeeds but the pointer write fails, verify the existing signed
asset and its provenance as above. Read the current pointer and its blob
SHA with `gh api 'repos/nrubinmosin/tonarius/contents/env-image.txt?ref=environment-image-channel'`.
Only if `Test-EnvImageAdvance $current $tag` is true, write it with that SHA.
GitHub makes this commit, and without a name and an address it takes your
account's own, so give the ones your clone commits with:

```sh
gh api --method PUT repos/nrubinmosin/tonarius/contents/env-image.txt \
  -f branch=environment-image-channel -f sha="$blob_sha" \
  -f message="Advance the environment image channel to $tag" \
  -f content="$(printf '%s\n' "$tag" | base64)" \
  -f 'committer[name]'="$(git config user.name)" -f 'committer[email]'="$(git config user.email)"
```

The author is then the committer. Do not delete the numbered release,
rerun it with different bytes, or move the pointer backwards. A read or
write conflict calls for a fresh read and comparison.

For the first app build that offers environments, copy the prepared
`test-build/image-verify/image-baseline.json` into
`src-tauri/src/environments/image-baseline.json` after verification. The
file embeds the public key and whole signed descriptor, preserving all
claims. Commit it with the app release. A verified baseline holds the signing
key and shows Environments on Windows x64 with supported Docker
Desktop Linux engines (VMM and WSL 2). Creation needs a verified layout 3
image; embed such a baseline for offline creation. A build
without a verified baseline hides the section.
Include the user-facing Environments note in the release that enables it,
covering creation, switching, and image updates. Subsequent app releases keep
a compiled known-good baseline at or above the floor. If discovery is unavailable,
Tonarius uses its baseline or, if a newer version was already accepted, the
cached compatible descriptor. Selecting the baseline also advances the
local high-water mark. Offline creation still needs the selected image in
the engine.

### Rotate or recover the image key

Generate a replacement with the same bootstrap commands. Change only the
`env-release` secret and public variable. Publish a **higher** image tag
under the replacement key with `min_tonarius` set to the upcoming app version.
Verify and prepare it as above, then ship that Tonarius app version through the
normal app updater with the new prepared baseline file. Older apps refuse the new
signature and stay on their baseline or verified cache. The newer app
never deletes its anti-rollback state to force a downgrade. If the old key
was stolen, revoke it promptly and investigate affected installations before
recovery. A forged higher accepted version can prevent automatic recovery.
