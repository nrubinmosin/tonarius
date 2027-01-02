# B10. Native core to guest core

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

The native core initiates a control link per environment independently
of B2. A guest shares its UID with sessions. Its reports describe its
own work and carry no authority to operate the host or other targets.
The text of a guest's file for the viewer does not take this link: the
window asks for it over the guest UI link (B2).

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, E | A guest acts as the window or sends arbitrary host commands | **Implemented.** OS admission precedes a dedicated `guest-control` opening frame. [B10-S1, with a residual](#b10-s1-the-control-links-admission-and-verbs) |
| T, D | Stale settings or pending starts race restoration, power or maintenance | **Implemented in part.** Creation, guest preparation and lifecycle operations exclude native idle exit and replacement. [B10-S2, with a residual](#b10-s2-seals-starts-and-settings-transfers) |
| T, I, D | A guest return escapes its source, injects a prompt or authorizes itself | **Implemented.** Typed directional control chunks, bounded sizes and time, held single-component walks, regular single-link files, checked portable names and source identity. [B10-S3, with residuals, R3 among them](#b10-s3-library-returns-and-accept-all) |
| T, I, D | Shared delivery leaks account preferences, trust, or credentials | **Mitigated.** Seed v4 and live settings control v3 carry shared Tonarius settings and the Library. The shared document excludes parent choices and account file contents. Older peers need Refresh for settings delivery. Existing account settings stay local. The window uses independent UI links for explicit paste. Each source sends the selected values to the window. The window reviews the values locally and sends them to the destination with the confirmed write. See B2 and B5. |
| T, S | A guest's answer about the Library's hooks brings a hook to This PC, puts text on the page or claims what is not so | mitigated: control v6 carries the hooks ticked for this environment (id, name, digest, accounts), then each script it lacks, only to a core whose hash is on record with that capability. [B10-S4, with a residual (an accepted risk)](#b10-s4-what-a-guest-says-of-the-librarys-hooks) |
| T, D | A hook that was unticked goes on in an environment, or an update leaves a gap | mitigated: the list is a message of its own and removes first, so no script can hold a removal back, and it is in the start's envelope, before the first session. [B10-S5, with a residual](#b10-s5-unticked-hooks-and-update-gaps) |
| S, E | A session that its CLI confines sends the environment's core a list of hooks of its own | mitigated as for every other call on that socket: `coreproc.rs` `serve_mode` checks the peer (`peer::admission`) before it reads a frame, and refuses one in another user namespace, as Codex's Linux sandbox makes, or under a stricter seccomp filter, also where the core itself runs with `no_new_privs` as in a container (tests `under_a_core_with_no_new_privs_a_namespace_or_seccomp_still_refuses_and_landlock_alone_does_not`, live `the_core_socket_refuses_a_sandboxed_codex_and_lets_a_plain_process_in`). Residual, accepted: a process confined by Landlock alone gets through, and could already act as the window there (ADR-0021); an unconfined process of the agent's user can send a list, and owns every file that the list could change |
| T, D | A Library delivery goes on in a guest that is sealed, stopping or was replaced, or holds up its stop | mitigated: the delivery has a control link of its own beside the observer's (`environments/monitor/library.rs`), shut before a closure, an idle check, a wind-down, Quit's guest part and every lifecycle operation. [B10-S6, with a residual (an accepted risk)](#b10-s6-a-library-delivery-and-a-stop) |
| T, D | A lost report or a new start permits premature shutdown | **Implemented for core lifetime.** The native core counts pending, sealed, active and unknown environments from startup, including stale heartbeats and unavailable engines. [B10-S7, with a residual](#b10-s7-shutdown-and-power-decisions) |
| S | Guest text in the message of a refused or failed operation reads as Tonarius's own | mitigated: Tonarius says the kinds it knows in its own words and never passes on others as they are (`environments/said.rs`). A program's name and any other text of the guest's stand in quotes that they cannot end, named as the environment's, cut, on one line and with hidden characters spelled out, gaps other than a plain one included. A refusal is known only by the relay's mark at the start of a failed command's output, and a quote never holds what a later pass looks for. Residual, accepted: which known kind is said, and what stands in the quotes, is the guest's word. Tests in `environments/said.rs` and `environments/control.rs`. |
| T | Guest text in a power report looks like an instruction to the calling agent | **Implemented.** In `tonarius_power_set` the host labels the target itself, places guest names, reasons and processes under `quotedData` with `guestAuthored` set, and quotes guest entries in summary lists. These values grant no authority. Tests in `power/commands.rs`. |
| D, R | Build skew or a missing control link hides work or an incomplete Quit | **Implemented for control.** Independent protocol negotiation works across app builds and UI mismatch still requires Refresh. [B10-S8, with a residual](#b10-s8-build-skew-and-quit) |
| S, T | A guest claims a question page belongs to another chat | **Limited by the window's UI link.** The host supplies the environment and requires a chat on its own list. A same-UID program can claim another listed chat and conversation within that environment. [B2-S21, with a residual](b2-question-page-offers.md) |

An older guest process runs as the same user as its inspector and can change
the inspected executable between verification and execution, just as it can
impersonate its own guest core.

Control v5 sends advisory launch facts from the verified target's host
registry row. A capability tied to the installed core hash selects the
extended seed, which supplies the same facts before startup restores
sessions. Only that ID, name and a bounded Host-read list cross for the
facts block. The version gates preserve older peers. The receiving guest checks
the ID and connection order before replacing its bounded private cache,
`core/environment-facts.json`. Reads validate the cached ID and reject links
and non-private files. The cache and its display do not participate in
Docker policy. B4 sends the data as part of Claude Code's role-layer file
or Codex's encoded config, spill file, or thread request. Escaped paths
occupy quoted data lines and are labeled as data. Names that require
escaping are marked as display only. No path is used as a command, opened by this
feature, or included in launch receipts. B5 uses the existing checked
system-text override mechanism. The MCP authorization matrix is unchanged.
A same-UID guest process can misstate its own facts. A disconnected guest
can have old advisory data, and a CLI can retain the text in its context
or transcripts. Tests cover wrong IDs, old connections, bounded and
escaped paths and version negotiation.

## Evidence

Each text goes on where its table row stops.

### B10-S1. The control link's admission and verbs

Control v1 and v2 bind one inspected guest and both process incarnations to a
host-initiated pipe. Opening messages tolerate extra fields. Bounded
directional frames, strict requests, numbered replies and deadlines follow
admission. Status, seal, unseal, stop and idle-only wind-down are available in
both versions. V2 also accepts bounded settings transfers and a revision-bound
account status query for this guest and negotiates activity, closure and
explicit wind-down. Peers that advertise Library support exchange bounded
offers and receipts. No response selects an OS action or a host command. Any
same-UID guest process can also use those verbs against its own core,
including stopping its own container, and occupy all four slots. A newly
admitted peer displaces the oldest connection. This PC holds two of the slots,
its observer's and the Library's, and a stop or an update takes a third for
its moment.

A hostile UID can still disrupt its own availability and force repeated Docker
CLI launches on the host. A short-lived connection does not reset exponential
retry delays (up to 60 seconds). This protocol does not authenticate the host
to the guest. Reserved operations have no payload or authority. No desktop,
MCP or ordinary command fallback. B10 cannot submit a Docker decision or
originate a B11 question. Negative socket and parser tests in
`environments/control.rs`.

### B10-S2. Seals, starts and settings transfers

Per-target locks serialize starts and maintenance. Prepare and Cancel check
the native process incarnation. Prepare consumes its connection's generation
before fallible setup and checks for revocation again at spawn.
**Implemented.** An acknowledged seal excludes ordinary calls and waits for
pending launches. Connection loss or expiry releases it. Coreless `inspect`
checks start and singleton locks, discovery and keeper ties without
restoration. Both stop paths verify the process namespace under seal. Only a
locked coreless stop can disregard a stale regular discovery file after
checking for keeper ties. Older inspectors are supplemented with a verified
hash-named executable. A temporary inspector checks the file identity against
its own executable before unlinking it under seal. **Implemented for shared
settings and Library content.** Start and maintenance share target exclusion.
Launch uses power admission.

An envelope binds environment, coordinator, random start ID, settings revision
and the required Library manifest hash. The singleton checks previous jobs
before account writes. Each guest helper, tie and pending record carries its
own kernel boot, PID namespace and init start time. A stale retirement file
cannot clear later jobs. A new container start retires stale records without
acting on reused PIDs. Unconfirmed jobs block account settings writes and
automatic helper resume on affected accounts or all accounts if unidentified.
The relay commits a verified receipt before automatic work. The core verifies
the settings file and private snapshot before automatic work. Failure returns
through the same exec. The host excludes account credentials, local trust and
machine-local roots. Bounded live updates reject superseded connections, stale
revisions and incomplete transfers. A busy writer vetoes automatic shutdown.
Hard refusals back off per revision.

Failed discovery launches back off to five minutes even on writer contention.
A settings transfer near the 512 KiB limit can exhaust its 12-second deadline.

Tests in `environments/seed.rs`, `control.rs`, `monitor.rs` and
`tests/relay.rs`. **Implemented for drain.** An odd rule epoch installs
provisional drain before restoration.

### B10-S3. Library returns and Accept all

No extraction of guest archives. The native core stores content outside the
Library and returns plain, paged, escaped diffs. For a single Accept the
window requires binary checks and all pages of the diff. The list tool exposes
labeled untrusted previews without a click. The MCP and guest control paths
cannot install the reviewed item. The native window can install it after the
reviewed click, subject to the same-user endpoint exception in B2 and R3.
Accept all requires neither: it installs guest returns after one confirmation
that shows no text, only each edit's item, target and files with what is done
to them (100 at a time and at most 1 MiB of paths in a reply; the totals count
every file, and the rest are listed on request), and holds back binary files,
conflicts, exclusions and pending requests for a click of their own.

A guest's sizes do not set its cost: the plan reads each staged version once
however many edits share it (at most 16 MiB of them per target), keeps names
and digests rather than content, takes 200 edits a batch and names 500 held
ones; what a bound leaves out stays in Review with that reason or is counted,
and a plan that cannot be made is said. Remove reads a stopped volume in a
separate read-only container without network or engine socket and stages
outstanding edits. A guest UID can misreport or destroy its own data. A guest
can fill its share of storage or occupy the review queue. Trust environments
with Library contents, including any embedded secrets. See
`library/exchange/tests.rs` and `environments/control.rs`.

### B10-S4. What a guest says of the Library's hooks

Back come account names, digests and one code of a fixed list per hook and
account (`library/hooks/wire.rs` `Report::read`): an answer over 512 KiB, or
with a digest that the list does not have or a word that is none of the fixed
ones, is dropped whole. A hook that This PC did not send there, or text put
beside a word, is left out of it. No path, script or message of the guest's is
in it, and nothing in it changes a hook, a tick or a file outside
`library-hooks/environments/`. Account names are held to the rules for one and
drawn as text.

Residual, accepted: a guest can say that a hook runs which it does not run;
the page's word is the guest's own. It can also mark entries of an account as
the Library's, which leaves them out of that account's own list in the window,
but only where the hook's page has a line for the account.

Tests: `neither_side_takes_what_was_not_asked_for`,
`a_connection_that_breaks_never_leaves_a_word_that_it_runs`

### B10-S5. Unticked hooks and update gaps

The version before stays until the new one arrived whole with the digest the
list names. Entries are filed by an id that a hook keeps under every name, so
a name that goes from one hook to another takes no entry along, and each copy
of one comes out. A failed or lost transfer never reads as "Runs", and what
was sent and not answered stays on the page and in a deletion's list. The
waits of one message end within the 12 s after which This PC cuts the
connection, and those at a start within its receipt's 16 s, so neither a held
lock nor a full list fails a start.

Tests: `a_script_that_does_not_get_there_leaves_the_version_before`,
`what_is_unticked_or_deleted_comes_out_and_is_listed_until_then`,
`a_hook_that_takes_a_deleted_ones_name_takes_nothing_else_of_it`,
`every_copy_comes_out_whatever_left_it`,
`it_runs_only_while_the_newest_answer_says_so`,
`what_may_have_got_there_stays_on_the_page`,
`the_longest_list_fits_into_its_share_of_a_start`.

Residual: a session opened in the first moments after a start can miss a new
hook; an entry changed by hand, or one whose removal would change Codex's mind
about other hooks, stays until the person takes it out there, and the page and
a deletion say so; on an account where a helper's exit is unconfirmed, an
unticked hook goes on until that helper is known to have ended or the
environment restarts, and the page and a deletion promise no removal
(`an_account_that_must_be_left_alone_promises_nothing_and_is_done_once_it_is_free`);
an entry found without a record, of no hook on the list, that cannot be taken
out is shown only among that account's own hooks, not on a shared hook's page

### B10-S6. A Library delivery and a stop

An exchange counts until its returns are on This PC's disk. Where it has not
ended after 2 s, a closure, an idle check, a wind-down and Remove are refused,
and Stop and Update leave it to the guest's seal. In the guest it holds the
command admission that a seal needs, begins no item once a seal asks for it,
and only one is at work at a time. Past a shut gate nothing is sent and no
return is saved, and no turn begins before the operation is over. A relay is
ended without a wait for its process.

Tests: `a_seal_waits_only_a_moment_and_nothing_is_sent_or_saved_after_it`,
`a_library_that_does_not_end_holds_up_no_heartbeat`,
`maintenance_ends_the_exchange_and_none_begins_until_it_is_over`,
`a_removal_is_refused_while_the_library_is_on_its_way_and_a_stop_goes_on`,
`an_exchange_lasts_until_what_came_back_is_saved`,
`removal_saves_the_edits_of_an_environment_whose_delivery_was_broken_off`,
`a_relay_is_ended_without_a_wait_for_its_process_to_go`.

Residual, accepted: a guest's own periodic
pass over its Library holds no admission, so a stop can come into it as a
crash would, and the next pass goes on from its journal; a layout that hangs
on the guest's disk holds the admission for as long, so every Stop is refused
meanwhile, and stopping the container in Docker Desktop is the way out

### B10-S7. Shutdown and power decisions

A higher registry schema of the same flavor disables operations and
observation so a compatible core can replace this build. Idle exit and
automatic replacement require fresh inspection or an acknowledged seal under
shutdown admission. The coordinator probes inactive containers before
requesting live seals and discards queued wind-down requests after their
deadline. Explicit native Quit, Restart core and `--stop-core` can proceed
with unknown guests. **Implemented for power.** A newer registry vetoes PC
power decisions even while permitting core replacement. `power/targets.rs` and
`environments/monitor/power.rs` count uncertainty as active. The host names
targets and checks incarnation, rule epoch, increasing sequence, stamp, counts
and bounded text. Admission freezes receipts. A fresh closing lease blocks
starts, input and answers even without drain. Guest keystrokes before
commitment invalidate the lease, disconnect its owner and require retyping.

After OS consent each guest commits the exact epoch on that pipe under its
input lock. Further input cannot revoke that lease or claim cancellation. The
same links must answer again before the OS call. The host checks every pipe
after the slowest reply, retains the Windows awake request through suspension
and checks again immediately after asking for shutdown or restart. A lost
closure resets quiet time and preserves drain. A loss inside the OS call
requests cancellation before session cleanup. A changed receipt, activity,
expired lease or timeout cancels the decision. Dropping the pipes releases
leases. Only OS consent starts session wind-down.

Tests include `a_fresh_quiet_lease_is_required_even_without_drain` and
`only_the_owner_can_upgrade_drain_to_closure_and_release_it`. A compromised
guest can lie about its own work or keep the PC awake. Its report grants no
right to arm a rule. A transport failure takes time to reach the host. An
accepted suspend cannot be withdrawn and the OS can refuse cancellation of a
pending shutdown.

### B10-S8. Build skew and Quit

Incompatible links prevent automatic exit and replacement. Only old receipts
use the old guest's fixed maintenance verb. **Implemented.** A same-user peer
on a `ui-quit` connection can request `quit_all` with a matching claimed
version and fingerprint. These claims do not authenticate the window
executable. A dedicated Quit connection accepts only shutdown calls and never
receives held frames. Refusal or timeout falls back to local shutdown and
reports unconfirmed targets. Discovery retains admission through connection
and Quit runs behind current polls. Guests persist the marker before cleanup
and report delayed cleanup as unconfirmed. The coordinator freezes starts and
retries, requests a bounded writer flush and waits for guest wind-down in
parallel before stopping locally. The log names UI-only, missing and
unsupported replies as unconfirmed, each with a reason from a closed list and
never the guest's text. A guest UID can stop its own sessions and
suppress automatic restart by writing its own Quit marker.

Tests cover endpoint refusal, partial replies and deadlines. Docker EndToEnd
checks both cores, container survival and startup.
