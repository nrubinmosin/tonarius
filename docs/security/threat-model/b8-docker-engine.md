# B8. Host provisioner and guest to the Docker Desktop engine

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

The [Docker driver](../../architecture/docker-environments.md) owns the
management container, data and projects volumes, bridge, sidecar and its
three volumes. The Environments panel lists owned environments and can
create, attach to, update, recover, start, stop, remove or forget one in an
enabled Windows x64 build. These are B2 host-only commands. No MCP tool exposes
these operations. The B2 relay is long-lived, keeps the guest's OS peer
checks, and validates identity before session calls. Its bounded event
and reply paths are scoped to one attachment. The native UI link stays
available even if the registry is unreadable.
The host neither opens a guest Unix socket nor uses a guest PID in a local
process operation.
Settings status reads the committed receipt and observes Docker without
claiming the guest inspection lock. It confers no authority to attach a
reader or manage a container. Those actions recheck the receipt under
their own gates. A confirmed Stop or Remove with a stale window revision
can save a bounded refusal for the existing registration. The revision
check still prevents the operation from reaching Docker.

On Windows x64, the window can open a terminal for the verified running
registration. This exec uses the same fixed local Docker endpoint and
receipt checks as the relay, under the per-target launch gate. It runs
as `agent` in the projects mount. An external engine client's race after
the receipt check has the same full-ID/name fallback residual described
below for ordinary exec. The shell runs directly through Docker.
`TONARIUS_TERMINAL=1` drops the maintenance protection of the marked process
and its terminal descendants only. Registered Tonarius work retains its own
admission checks. A detached child that removes the marker can still veto
a stop once its original ancestry is gone. Idle, power and Quit use the
state of Tonarius's sessions, helpers, removals and pending starts.

An `ssh-agent` drops it as well. It makes itself non-dumpable, so its program
and environment cannot be read by its own user, and the scan goes by what is
left (`environments/update.rs` `ssh_agent`): the kernel's word that it cannot be
read and runs as the guest's user, and its name, in `comm` and its whole first
argument. The kernel does not vouch for the name. **Accepted residual:** another
program of the guest's user passes as one if it hides itself and takes both
names, or if its file is named `ssh-agent` and may be run but not read: that
takes nothing of the program itself, as the kernel hides such a process and
running it gives both names. The scan keeps work from being ended by accident
and is no boundary against the guest's user, who can waive it for any process
with `TONARIUS_TERMINAL=1`; what passes gains only its own end with the container.
An accident needs that very name on a file its own user cannot read, and the
guest's log names the pid as the environment stops. Any other program that
cannot be read refuses the stop by name, and one that can is held to what it
runs. A pidfd held across the reads keeps them to one process and says when all
its threads have ended. Tests in `environments/update.rs` run a real
`ssh-agent`, alone and with a command, programs with one of the names, both
names and neither, one that becomes another during the look, and one whose first
thread is over.

**Accepted residual:** nothing keeps a program from starting after the last scan
has passed and before the init child is signaled, as by a `docker exec` from
outside Tonarius or a process that forks. It ends with the container, unnamed. The
seal keeps out all that Tonarius starts itself, and the scan runs again right before
the signal, so the gap is the rest of that scan, which gives up after two
seconds, and a few file writes. What gets a pid the scan had looked at falls in
it too, and so does the command of an `ssh-agent command` that begins after the
scan has read that name for the last time: the program that hid itself as the
agent becomes the command under the same pid.

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, T | A foreign or opposite-flavor resource shares a Tonarius name or the daemon changes | mitigated for accidental collisions and stale state: fixed local Linux named pipe, verified Docker Desktop Linux x64 and root layout, rechecked engine ID, private registry and full container IDs recorded from Tonarius's own create responses. Never use an unrecorded resource. [B8-S1, with a residual (an accepted risk)](#b8-s1-resource-identity-and-lookup-races) |
| T, E | A replacement container grants additional mounts, user privileges or host namespaces | mitigated: exact selected image ID, layout-specific mount set, socket source and access mode, expected user and groups, all capabilities dropped, no-new-privileges and private namespaces, checked against daemon inspection before use |
| T, D | A volume is swapped between lookup and allocation, or a crash leaves a partial tree or executable | mitigated: create a stopped holder with copy-up disabled, verify the volume through the holder, and start the socketless initializer by ID. Its verified mount stays pinned through management-container creation. The initializer adds only missing directories, and the executable installer hash-checks before a no-replace rename. Tests cover a replacement after lookup, a partial tree, and retries after recording the container ID, after seed removal, and after installing the executable. Residual: before pinning there is no Docker volume ID, so a replacement indistinguishable by name, labels, creation stamp and mount metadata is not detectable. |
| I, E | Host account or Docker configuration leaks into the guest, or a CLI launch chooses someone else's Docker | mitigated: B4's guest identity is unprivileged, and the host CLI uses absolute argv, protected Program Files, a known working directory and no inherited environment or user Docker configuration. B5's accounts for both providers stay under the guest volume's own `tonarius/accounts`, without a configurable override or a host account mount |
| D | A Docker CLI operation hangs or floods host pipes | mitigated: operations bound both pipes and share a deadline. The quiet image pull has an hour and can be canceled during Create. Cancellation and timeout close the same Windows job and reap its child. A canceled attach cannot start the container after inspection. The long-lived relay bounds its hello and stderr and is canceled on detach. The Windows job contains the local relay and its descendants before any can run, including descendants retaining pipes after the leader exits. |
| T, D | Updating races a session start, misidentifies a rollback target, or discards the data volume | mitigated within Tonarius: guest admission and PID namespace verification precede the old container's exit. [B8-S2, with a residual (an accepted risk)](#b8-s2-update-rollback-and-recovery) |
| T, D | A stale row, active guest or substituted resource leads to permanent deletion | The host checks the native connection revision, the target ID, the locked registry fingerprint and explicit volume confirmation. [B8-S3, with a residual (an accepted risk)](#b8-s3-remove-and-forget) |
| T, I, E | A guest with the raw socket acts as an independent engine client | mitigated: the guest has no engine mount and no group 0. Only a networkless sidecar with its own UID, group 0, read-only root, dropped capabilities and no new privileges gets the raw socket. Group 0 is primary on the proxy so the 1000:1000 work helper loses it on exec. For filtered environments the host checks both loopback families and refuses start if TCP 2375 answers. The probe misses a daemon.json listener inside the VM, a different port or interface, and listeners enabled later. |
| T, D | A UI reconnect starts work during maintenance or revives a layout this build does not take | The native core owns lifecycle and explicit preparation. UI relays only attach and recheck the original container ID from committed receipts. A changed ID ends retries. Detach and connection loss revoke pending preparations. Maintenance invalidates start claims after acquiring the target lock. A per-target gate excludes relay launches during maintenance. The guest acknowledges a seal over commands and pending starts or attests coreless idle under both locks (B10). Refuse start and attachment on another layout. Schema 6 makes a reader that does not know it refuse the registry before acting on a layout 3 receipt. |
| T, I, D | A nested mount or another layout leads to data exposure or loss | An environment of another layout is retained for explicit removal by verified receipts, without starting its core or copying its volumes. Provisioning stops on a volume whose creation receipt is missing. Update and Refresh mount the same two stamped volumes. The guest core opens home and projects as held directories and verifies distinct Linux mount IDs with the core data on the home mount. The folder browser permits the one projects mount transition and refuses any other mount change. |
| T, E | A session replaces the proxy or reaches the engine while it is down | **Implemented on filtered layouts.** A socketless installer writes the verified Linux core into a private volume. Check SHA-256 on install and launch and mount the executable read-only. Journal installer, runtime, volume and network receipts. The guest sees the socket directory read-only and has no access to the private binary or state volumes. Require readiness before start and two failed health probes before replacement. Retire on confirmed idle exit and native shutdown. Ask the proxy to deny pending holds before retirement. A draining listener fails readiness even across a native restart. Proxy loss interrupts access until recovery. The guest has no raw fallback. |
| T, E | The proxy and daemon interpret a request differently | Mitigated in the [proxy](../../architecture/docker-proxy.md) for modeled v1.45 requests. Reject ambiguous framing, unknown, repeated or mis-cased fields. Serialize typed requests on fresh upstream connections. Relay upgraded attach and exec. Reframe tar uploads with explicit lengths. Send an image load as an archive rebuilt from the entries the proxy read, and take its names from that archive. Model classic builds. Terminate h2c on `/grpc` and allow only checked Solve, scoped Status, ListWorkers, Info and required LLBBridge operations. Relay the reverse FileSync, auth and secrets channel on `/session`. Reject engine-wide ListenBuildHistory, Prune and DiskUsage calls and all entitlements, including network.host and security.insecure. |
| S, I, E | A client reads, modifies or impersonates another workload | The proxy checks private receipts and ownership labels under a lock, resolves full IDs and refuses 64-hex names. [B8-S4, with residuals, an accepted risk among them](#b8-s4-ownership-of-containers-images-and-volumes) |
| T, E | A workload gains host privileges or mounts private data | The proxy restricts options, namespaces, devices and capabilities. [B8-S5, with a residual](#b8-s5-mounts-namespaces-and-build-options) |

**BuildKit access to the default bridge is an accepted risk**
([R22](accepted-risks.md#r22)). A default `RUN` on Docker VMM reached an HTTP
listener on `docker0`. Refusing host networking and isolating workload
bridges cannot redirect the engine's build network. Forcing offline
builds would prevent ordinary package downloads.

**Frontend-generated LLB is an accepted risk** (R22).
A frontend image chosen with `# syntax=` can set cgroup parents, ulimits
or shared memory overrides in operations sent directly to BuildKit.
Only client-supplied definitions cross the proxy.

On Windows with WSL 2, Docker Desktop has no File sharing list. A client
holding the socket can bind-mount from any Windows drive and from WSL
distribution files available to the engine. On Docker VMM only configured
Windows shares are reachable.
The [proxy](../../architecture/docker-proxy.md) enforces policy
at the engine boundary. No guest Docker hook runs. B11 limits a late
approval to one identical retry from the same Unix identity for ten
minutes. External engine clients retain the management races of [B8-S1](#b8-s1-resource-identity-and-lookup-races).

**[ADR-0043](../../adr/0043-environments-share-images-not-objects.md) status.**

| Change | What it adds |
| --- | --- |
| Images shared, objects not | **Implemented.** Images are shared and writes require free or owned names. Object operations such as exec, attach, archive, stop and removal are restricted by ownership receipts. `volumes-from` and volume mounts cannot access another owner's objects. `container:` networking is limited to verified containers owned by the environment and refuses host networking and This PC network attachments along the donor chain. |
| Host reads by grant | **Implemented.** The Windows host core resolves junctions, links and alternate spellings to the real path. Drive roots, the user profile, Tonarius's data folder, all known CLI account folders, including `test-build/accounts`, and the Library's folder are refused, in them, of them and above them, in a granted folder too ([B8-S7](#b8-s7-the-accounts-and-the-library-kept-outside-the-data-folder)). A file saved in Downloads by the person's yes ([B2-S18](b2-environment-links.md#b2-s18-a-file-from-an-environment-into-downloads)) and one copied from This PC by such a yes ([B2-S19](b2-environment-links.md#b2-s19-a-file-of-this-pc-into-an-environment)) go through the window, not the engine, and open the profile to no bind. Other host binds are held unless the resolved source is inside a grant and the proxy forces the bind read-only. Only read-only approvals can be remembered. Writable overlap is refused across environments managed by the same core. Proxy-controlled starts and restarts recheck the resolved path and file identity. |
| Accepted risks | A granted folder's other files, such as `.env`, are readable by every session in that environment, and the environment can send them out over its internet access. |
| Ports | **Implemented.** Omitted and wildcard publish addresses and automatically published ports use host loopback. An explicit non-loopback address is held. Existing bindings remain in effect when a container is restarted. |
| This PC networks | **Implemented.** Creating or connecting a container on an eligible This PC bridge is held. [B8-S6, with a residual](#b8-s6-networks-of-this-pc) |
| Clean-up semantics | **Implemented.** `volume rm -f` of a missing or foreign volume returns success without deleting it. An in-use owned volume still fails removal. Volume removal and prune are refused on a Swarm manager, where Moby could fall through to a cluster volume. |

The [acceptance case](../../testing.md#docker-environment-acceptance) uses one
throwaway test window, signed test fixtures on a loopback registry, and a
networkless Compose service. After Stop, Start and Stop succeed, Settings
confirms removal of the disposable environment, including its named volume.

What a live run still has at its end, or had when it was killed, the scripts
remove (`scripts/environment-leftovers.ps1`), also with `--force` and while
it runs: its guests hold fakes. They act on the engine the run's ledger names
and prove each object again right before its removal:

| Object | Removed only when |
|---|---|
| Container | it carries the run's random ID, or the test build's label with an environment ID from the run's registry or ledger; and its ID is in that registry, it has the exact name the script gave it, or its image does not have that label (a container started by hand from the run's image does) |
| Network | it carries the same labels, which come from its creation alone |
| Volume | its name and label are the test build's; its owner, role, random creation stamp and creation time match the receipt in the registry or ledger; no container uses it |
| Image | it carries the run's ID, every tag is, whole, a name the scripts give with that ID, every digest is of such a tag or a reference the run wrote in its ledger when it published the image, and no container uses it |
| Buildx builder | its name holds the run's whole ID; the run's own Buildx configuration removes it |

Whatever fails a proof stays, and is printed with the reason and the command
that would remove it. A ledger that is torn, names no known case, or was
written in another folder removes nothing, and neither does one of another
engine. The scripts take a registry that cannot be read, or is not the run's,
for no proof at all. The run with real accounts is held apart: nothing of it
goes unless its guest stopped through sealed idle maintenance, and its
volumes never do. The Windows core of a run that passed ends through the same
idle check; that of a failed or killed run is ended by pid, found by its path
in the run's folder.

These checks do not protect against a concurrent engine client: Docker
removes a volume by name alone, so one that takes the name between the look
and the removal goes. Nor do they make guest-writable volume contents
trustworthy, or stop a program of this user that forges a ledger, which could
as well call Docker itself.

## Evidence

Each text goes on where its table row stops.

### B8-S1. Resource identity and lookup races

For sidecar cleanup, a lost stopped guest or initializer receipt, or an
unpublished Update candidate, require the exact reserved name plus
environment, role and flavor before removing an orphan. New volume stamps
include a random creation label. A receipt with only a timestamp cannot
distinguish same-second replacements with copied labels.

Accepted residual: the checks and operations run on separate CLI connections.
Moby looks up a full container ID first, then falls back to an exact name when
no container has that ID. A full ID is a valid name, so if the verified
container disappears after the check, a later operation can act on a different
container named with that ID. This includes Update's maintenance `exec` on the
original, rollback `stop` and `rm` on the candidate, `rm` on the original, and
the final candidate `rename`, as well as ordinary start and exec. The
ownership checks do not protect against a concurrent engine client, which
already has full control of the engine and can act on Tonarius's containers and
volumes directly.

### B8-S2. Update, rollback and recovery

With starts sealed, the core refuses active keeper ties and reaps only its own
empty keeper by closing its pipe. The process scan still refuses unexpected
processes, including unverified keepers, and lets go an `ssh-agent` told by
its name (above). The host journals full IDs and phases before operating on
the replacement and requires a verified stopped container at the check before
removal. A rollback first verifies the unpublished candidate has only its
expected probe processes before stopping it. Recovery is bound to the
displayed journal, and a canonical name lookup can veto a rename but cannot
confer a receipt. A missing receipt never authorizes adoption or cleanup. No
volume is created or removed by update. The concurrent Docker-client residual
above applies to every check followed by a destructive call.

### B8-S3. Remove and Forget

Only a Start, which deletes nothing, is asked again by the window with the
fingerprint of a fresh list; the core runs all its checks on it anew. Running
guests must admit idle maintenance. The removal journal keeps original
receipts and requires fresh confirmation to resume. Forget requires a lasting
cleanup mismatch and positive stopped or absent container evidence from the
original engine under the lifecycle lock. A timeout, pause or running guest
keeps the registration and its monitor on the original engine, including a
running replacement found by exact name without a receipt. A confirmed
different engine or an unavailable engine with a missing receipt before the
first volume checkpoint permits registration-only Forget without Docker
inspection of the old guest. Forget clears only the local registration and
host workspace, including when a replaced volume blocks removal.

The window freezes and flushes the target writer before the request and
retires it only on success or confirmed absence. The core removes only the
validated ID's host workspace through a held directory before clearing the
row.

Accepted residuals with a concurrent engine client: container removal adds
another use of Moby's full-ID/name fallback above. After the last holder goes,
Docker has no atomic conditional volume removal. A replacement after final
verification can be deleted. Tonarius verifies again immediately before each
removal, never forces it and never retries automatically. The engine and its
clients already control these resources.

### B8-S4. Ownership of containers, images and volumes

It filters lists and events and deletes individual owned resources on prune. A
network or volume event without labels uses the receipt ID alone. An external
client reusing a volume name can cause a misattributed event. Image reads are
shared. Check every Solve exporter, classic tag, pull, named import and tag
destination against free names or private name and digest receipts. A pull by
digest is sent as the parsed repository and digest alone, writes no tag and
takes no receipt; a `name@digest` reference is never a tag source or deletion
(an image ID or bare `sha256:` digest is, for an image with an owned tag), and
no deletion, by ID or by an owned tag, goes ahead while a digest reference
pins the image, since the engine would remove that reference with it. Another
client can pin the image between that check and the deletion. On the graph
store a digest pull never moves another client's pin; a pull resolving to
another image fails with `cannot overwrite digest`.

Inspect results before recording ownership. Require owned sources for tag,
deletion and export. An export checks every image named before any is read,
and one that is not owned refuses all with the answer for a missing one. It
then reads each by the ID the check found, so a tag that moves in between
brings no other image in; the proxy writes the names of the request into the
archive and leaves out the engine's own, which can tell what other clients
pulled. Ownership is that of the tag, not of what is in the image: a build
`FROM` any image on the engine gives the environment such a tag, so an export
can read a foreign image that way, though never by its own name. It holds that
image's layers, with files a later layer deleted, and its history, with build
arguments. On the containerd store a build that adds nothing can keep the
foreign image's ID.

An export then also holds the image's signatures, its build attestations and
its variants for other platforms; an attestation made with provenance
`mode=max` holds the whole Dockerfile, and one can name the image. While an
owned tag shares the foreign image's ID, on either store, that ID can be
exported too, but not deleted. Accepted, see [section 8](accepted-risks.md). A
failure after the first byte ends the stream without its last chunk. The
engine can put the text of an error behind the archive or in place of a blob's
bytes, so the last 1 MiB is held back until more has come or the archive has
proved whole, and dropped on a failure. At most four exports are prepared or
sent at a time, apart from the slots other requests take, and one ends when
its client leaves. A refused command is named from a fixed list.

A load gives a receipt only for an image nobody else had: the archive holds
all of it, by the digests of its bytes; its ID was not on the engine before the
load; the tag names it afterwards, beside no other client's; and the engine says
of each platform variant the archive left out that it is not there. The proof
follows the containerd store's own walk, and an archive without every part gives
no receipt. In any doubt there is none. The answer to a save, tag or removal is the same for an image without
one as for a missing image.

On the containerd store the receipt of a loaded image keeps the digests that were
proven. A save passes those blobs and names no others, under each tag of the
environment on that image and by ID, for as long as it has one. On the graph store the ID settles all of the content.
Checked live on both stores of Engine 29.10.2; tests in `tests/load.rs` hold
each refusal.

**Residual** ([section 8](accepted-risks.md)): (a) Another client can bring in the
same image between the look and the load and be missed if its tag is gone again by
the second look or comes after it. A save still has what the archive held, and no
removal takes a tag the receipt does not cover, except one that client gave the
very same name. (b) A name is reserved within one environment only, and the engine
has no such lock. If two environments' operations that write a tag (load, pull,
build, tag) overlap, for as long as they do, and end with the same image under the
same tag, both can get a receipt for it. Either can then remove the tag or give it
to another image, though the other uses it.

A failed pull is told by one of a fixed set of kinds and the name its request
gave: the texts of the engine and the registry, which can hold paths,
addresses and other names, are read for the kind and go no further, before the
stream or in an error record within it. The kind tells a client more than the
status alone, which is the same 500 for a closed port, a registry's own error
and a request for a password. It is no new reach: a BuildKit build whose
`FROM` names the same image shows the engine's own text on it, which says all
this and more. A classic build is told the same kinds, from the text alone, and
gets the engine's text where that leaves the kind open. A pull to a name that belongs to something else is
refused before the engine is asked, with the same answer as any other foreign
name. Use image events only for notices because they lack caller identity.

Retire the receipt of a network, volume or tag another client removed only on
the engine's complete list and then its answer for that object, never on an
error, a partial list or an answer older than a creation in flight, and for a
tag never on another image store. A tag removed and put back on the same image
between two passes is not noticed and stays the environment's. `/version` and
`/info` give only the fields the clients need. Allow load and import without
asking. Reserve every Docker name and, for each OCI descriptor, the one name
the engine takes, and inspect results. Drop a classic build's resource options
only at the value that means "not set", and refuse any other by name. An
independent retag or unexpected engine resolution can change a tag before
detection. Never try to roll it back. Restrict platform queries on classic
builds and pulls to native values. Dockerfile FROM can independently request
another platform. Accepted risk on both stores. Classic builds are allowed
without approval.

A platform pull can silently replace another client's base tag, including a
locally built containerd tag superseded by a registry index. Record the
inspected ID after a clean pull. Reject reserved image labels on create,
preserve the requested name and verify the resulting image ID before granting
ownership, including on recovery. Request removal on a create mismatch.

### B8-S5. Mounts, namespaces and build options

A verified full sidecar ID on private tmpfs lets the proxy execute only its
fixed directory helper as the work owner. Relative paths are data.
Descriptor-relative traversal rejects symlinks. No change to existing project
modes is needed. Scope session shared keys by environment. Prefix the
ResolveImageConfig session ID and preserve the client's store ID within that
session. Refuse oci.session and oci.store on ResolveSourceMeta and raw LLB
sources. Other embedded session references rely on unguessable IDs. Reject
cgroup parents, ulimits and shm-size frontend options. Check raw Solve
definitions and frontend inputs for cgroup parents, ulimits and sized tmpfs at
/dev/shm. This imposes no memory limit. Unsized tmpfs at /dev/shm and sized
tmpfs at other unambiguous absolute paths remain allowed. Require bridge
networks and plain local volumes.

Create a missing volume named by a container create with our label and receipt
first, after any approval, and refuse a name held outside the environment.
Allow a container's tmpfs with size, inode, owner, mode, access and exec
options only: it is the container's memory and names no host path. Have the
engine rotate every container's log at 30 MB in all or less, where a file can
pass its size by one record, and refuse other log drivers and options. Rewrite
socket binds and check receipts for other volume sources in both mount forms.
Refuse runtime roots, the WSL subtree and binds below approved writable host
paths. B11 questions show the supplied host path and warn that the engine
follows symlinks.

Under ADR-0043 the Windows host instead resolves every host bind to its real
path before a grant or a question, shows the resolved path, forwards it forced
read-only where read-only was granted, refuses a writable host bind that
overlaps any existing host bind, and rechecks host binds at each
proxy-controlled start. A writable host bind that overlaps any pending or
existing host bind on the engine is refused across environments, through
reservations the host core keeps, limited per environment and in total so that
the shared registry has room for the others, updates and removals; residuals:
restarts Docker makes itself (restart policy, daemon or Docker Desktop
restart) skip the recheck, separate Tonarius cores on one engine do not see each
other's reservations, and a host process can still change a path between the
check and the engine opening it. Only modeled exceptions can go to B11. The
default bridge and socket volume are per environment.

The proxy rewrites projects binds to the separate projects volume with
VolumeOptions.Subpath. It refuses home and its ancestors or other descendants
before offering any exception. Open components relative to held directories
without following links. Even a change during engine resolution cannot select
a sibling Tonarius directory outside that volume. Workloads sharing work can
affect one another.

### B8-S6. Networks of This PC

Grants belong to one environment, engine and full network ID. The proxy pins
joined endpoints to that ID and verifies it again on proxy-controlled start
and restart. The environment's own networks are pinned by ID as well, so a
This PC network that takes the name of a deleted one before a container's
first start is not joined; an endpoint with no recorded ID is refused at
start. Daemon-managed starts bypass the recheck. List and inspect expose
granted network configuration and only owned endpoints, with no request-time
native lookup. Membership-dependent filters are refused while grants can
affect discovery. Revocation hides the bridge on snapshot refresh or expiry,
affects later joins and leaves existing attachments in place. The registered
environment name prefixes name, hostname and aliases. The native core rejects
collisions with existing bridge members. Concurrent joins outside the same
proxy and later This PC names or aliases can still collide.

Static addresses, MAC addresses, renames while attached and raw network
capabilities are refused. The environment can detach its own container. Other
environments' networks, Tonarius infrastructure and the built-in host, none and
default bridge networks are refused as join targets. Containers on an approved
network can reach each other both ways, including unpublished services and
workloads from other approved environments.

### B8-S7. The accounts and the Library kept outside the data folder

The accounts hold sign-ins, and the Library's texts reach every session of This PC,
so neither is mounted into a container, whichever drive the person keeps them on. A bind
is refused when its source is one of these folders, lies in one, holds one or has a link
into one, by its written path and by the resolved one (`environments/host_read.rs`
`Policy::current`, `keep_library`, `check_private`, `check_tree`). That comes before the
person is asked, and before a granted folder counts: a grant of a project that holds the
Library opens the project's other folders, not the project whole. The list is made anew
from the settings for each check, the one before a container starts or restarts through the
proxy included. A container that runs as the folder is chosen keeps its mount until then.

An accounts folder that cannot be followed, one named through a `subst` letter included,
refuses every bind. A Library named through such a letter counts by its real path
(`desktop/volume.rs` `unaliased`). One that cannot be followed counts by its written path
and by where the system says it leads, as what is on a share or an absent drive cannot be
bound. **Residual**: a Library kept on a share of this computer's own, by its name or by a letter
mapped to it, is not recognized in the local folder that is shared, and a bind of that
folder by its local path is asked of the person as any other.

Tonarius itself mounts only Docker volumes into an environment, and the engine's socket
into the proxy (`driver.rs`, `sidecar.rs`). The accounts folder's and the Library's paths
are not in the settings it sends (`seed.rs`). Library items go to an environment by the
exchange ([B10](b10-guest-core.md)). A single file goes by [B2-S19](b2-environment-links.md#b2-s19-a-file-of-this-pc-into-an-environment):
none of the accounts; one of the Library on the person's yes to that very file. None is
saved into either ([B2-S18](b2-environment-links.md#b2-s18-a-file-from-an-environment-into-downloads)).

Tests: `host_read_the_accounts_and_the_library_kept_elsewhere_are_closed_to_binds`,
`host_read_the_settings_say_where_the_accounts_and_the_library_are`,
`host_read_a_library_named_by_a_subst_letter_is_closed_by_its_real_path`,
`host_read_the_time_a_bind_has_starts_after_the_library_was_looked_at`,
`a_subst_letter_is_written_out_and_one_of_a_share_is_not`,
`host_read_one_file_of_the_library_may_be_read_and_none_written`,
`host_read_accounts_kept_in_onedrive_are_protected_and_other_folders_can_be_bound`.
