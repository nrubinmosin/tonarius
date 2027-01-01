# Docker API proxy

[ADR-0040](../adr/0040-one-window-for-all-targets.md) defines the destination.
The [environment driver](docker-environments.md#environments-of-another-layout)
requires layout 3 for startup and attachment. The management container
mounts the filtered socket directory read-only at `/run` and runs without
group 0. Only the dedicated work volume can supply work subpaths.
The sidecar has no mount of the account or Tonarius data volume.

The driver records the creation stamps of private binary, private state
and socket volumes, plus the full bridge ID. It creates a socketless
installer on the selected image, with no network, a read-only root and
only CHOWN and DAC_OVERRIDE. It streams the verified Linux asset over
stdin and checks SHA-256 before renaming it. The host compares the
installed file's digest with the verified bytes. The sidecar verifies that
hash again on its read-only executable mount before running
`--docker-proxy`. UID 1001 has primary GID 0 and supplementary group
1000. Docker carries supplementary groups into exec. This arrangement
lets the work helper replace the primary group and lose group 0.
The sidecar has no network, no capabilities, no new privileges and a
read-only root. Its private control tmpfs is 1 MiB. The engine socket
is absent from both guest and installer.

Each start recreates the sidecar before starting the guest. A filtered
ping must succeed. Stop retires the sidecar after the guest stops.
Update, Refresh and rollback use the image of the container being
started. The locked journal records each installer or service ID, image,
role and hash before use. A failed operation can resume with that
receipt. Creation gives each new volume a random 128-bit label recorded
with Docker's creation time. Before deleting the guest and again before
deleting storage, the driver checks the sidecar resources. If it crashed
before recording a proxy, installer, private volume or bridge, it can
remove the orphan only when its exact reserved name, environment ID,
role and flavor match. It must create a fresh object before use. A
conflict persists a recovery reason. Forget on this engine cleans up
verified resources and leaves unclaimed objects for manual inspection.
Workloads still using the bridge or a volume can block removal.
Forget reports these resources and any mismatched private volumes.
Retirement needs the exact container ID, name and ownership labels.
Changed confinement prevents use, including a drain exec, but Tonarius can
still stop the container by ID and replace it. A container that disappears
between a name match and its ID check does not create an ownership conflict.

The native observer verifies a running sidecar on connection and can
repair a dead listener under the target lock after two failed checks.
Paused, restarting, dead or removing containers give a retryable state
error. Only identity conflicts trigger missing-receipt recovery.
On clean guest-core exit or native shutdown the driver retires the proxy,
leaving the guest container alone. Attachment or adoption reinstalls the
proxy when needed. The guest has no fallback while it is down. A stopped
guest has no approval worker.

Give the sidecar the engine socket at
`/var/run/docker.sock`, a private persistent directory at `/private`, its
own mode 0700 tmpfs at `/control`, the isolated work volume at `/work` and
the socket volume at `/shared`. Give the sidecar UID write access to
these directories. Give it engine group access and membership in the
guest's nonzero shared group. The guest sees only the socket directory
read-only and projects read-write. Never share private data or the executable
volume. Make work directories group writable for both users.

`/private/config.json` is a strict object supplied by the provisioner.
For example,

```json
{
  "environment": "env-1",
  "environment_name": "work",
  "control_uid": 1001,
  "gid": 1000,
  "default_network": "tonarius-env-1-bridge",
  "guest_work": "/home/agent/projects",
  "work_volume": "tonarius-work_projects",
  "socket_volume": "env-1-ipc",
  "private_volumes": ["env-1-data", "env-1-bin", "env-1-state"]
}
```

The provisioner creates a dedicated bridge named by `default_network`.
Empty, default and bridge network modes and endpoint keys use this bridge.
Explicit host networking needs approval. The none network stays isolated.
Owned workload networks require a receipt. A create request or
`network connect` can also join a user-defined This PC bridge after
approval. The proxy resolves the target to a full network ID. The native
core inspects that ID on the environment's verified engine and refuses
Tonarius-labeled networks, other environments' networks, and built-in networks.
A name reused by a different network ID needs a new grant. The proxy
uses the verified ID as `NetworkID` in every foreign endpoint, including
the implicit primary endpoint and a connect request for a stopped
container. The container's name and hostname must start with the
registered environment name followed by a hyphen. The proxy applies the
same prefix to aliases on the joined network, refuses static IPAM and
MAC settings, and drops `NET_RAW` on create. Connect requires an eligible
container that already drops `NET_RAW`. Once a grant exists, the native
core checks the proposed name, hostname and rewritten aliases against
the names, hostnames and aliases of containers already configured on the
bridge, including stopped containers. Comparisons fold ASCII case and
ignore the trailing DNS dot. The check is a snapshot. Concurrent joins
outside the same proxy, and a This PC container that later takes a
conflicting name or alias, can still create a clash.
Attached containers cannot be renamed, borrow or lend a namespace through
the proxy, or run privileged
exec. On start and restart requests, the proxy verifies that every
recorded foreign network ID still resolves to that exact ID. Containers
with attachments that lack an eligibility receipt or endpoint ID
must be recreated. The proxy pins the environment's own networks the same
way on create and connect. Left without an ID, the engine would look for the
name at the container's first start, and the environment could delete its
network by then and let a This PC network take the name. A container whose
endpoint has an empty ID is refused at start and has
to be recreated. Daemon-managed
starts, including restart policies and Docker Desktop restarts, bypass the
proxy's recheck.
An environment can detach its own container from an eligible This PC
bridge. Network list and inspect use the host's current full-ID grants
for discovery, including Compose's name filter. A granted bridge exposes
its Docker configuration, with only owned containers in its endpoint
map. The proxy drops other endpoint listings, including Services and
Peers, and refuses the `dangling` filter while a network grant can affect
discovery. Grants give no authority to delete or prune a network or change
another owner's attachments.
Container network sharing resolves `NetworkMode: container:<name-or-id>`
against the environment's receipts and inventory. An exact owned name
takes precedence over a unique owned ID prefix. The proxy inspects the full
ID, checks the owner label and refuses host networking along the donor
chain. It writes the immediate donor's full ID into the create request.
Sharing supplies the network namespace, so the create request cannot also
specify network endpoints.

The proxy binds `/shared/docker.sock` with mode 0660. The guest must resolve
its Docker socket through this directory. Replacing the socket refreshes the directory
entry visible to clients. A file bind would retain the old inode.
`tonarius_docker_proxy::engine_exposed()` probes both loopbacks on TCP 2375.
Any accepted connection counts as exposed, including a slow or malformed
HTTP reply. The driver refuses startup on sidecar layouts only. This
host check cannot see a daemon.json TCP listener confined to the VM,
a different interface or port, or a listener enabled after startup.

## Requests

Advertise 1.45 via `GET` or `HEAD /_ping` and `GET /version`. The version
document carries `Version`, `Os`, `Arch` and the two API versions and nothing
else of the engine's. The Docker CLI builds its Engine section from these when
there are no `Components`, and leaves the Go version, commit and build time
blank. Compose reads `ApiVersion`, and buildx tells the BuildKit version from
`Version`. 1.45 is the first Subpath version and the newest that the guest's
Docker CLI, Debian's 26.1.5, speaks. The guest's Compose 5.8.1 and the Python
SDK can negotiate down. Require
`/v1.45` for ordinary routes. The two BuildKit upgrade routes
also accept unversioned paths. Reject unknown routes, options, case changes to
field names, duplicate JSON keys, folded headers, bare LF, repeated length,
unmodeled transfer encodings and unexpected upgrades. Rebuild the query and
headers and serialize typed bodies. Use a fresh upstream socket per
request. The proxy closes each ordinary downstream connection after one
response. Limits are 64 active guest connections, 64 KiB of headers, 4 MiB
per ordinary request and 32 MiB per buffered engine response. At most four guest
exchanges can buffer engine replies at once. Another waits up to 30 seconds
for a slot before it is refused as busy, since Compose creates a project's
volumes side by side, and a request whose client has left by then is dropped.
Relays release their slots after the response headers. Start, stop, restart
and kill release theirs before the engine acts, since they return no body and
a stop can take the container's whole grace period.
A single 30-second budget covers the guest
headers and body. Ordinary engine responses have 30 seconds. Create,
start, build, load and wait have five minutes to respond. Stop, restart and kill get
the requested timeout (0 to 600 seconds) plus 30 seconds, or five minutes by default.
Streaming bodies continue after response headers.

| Route family | Supported operations |
| --- | --- |
| System | Negotiation, filtered events, reduced version (engine version, API version, OS and architecture) and reduced info (Linux, architecture, server version, CPU count, memory and the engine clock for attached Compose) |
| Containers | Create, list, inspect, delete, rename, start, stop, restart, pause, unpause, kill, wait, resize, top, changes, logs, stats, read archive, attach and create exec |
| Exec | Inspect, start and resize an exec created here for an owned container |
| Volumes and networks | Create, list, inspect and delete. Network connect and disconnect also verify the container |
| Prune | Containers, networks and volumes by filtered enumeration and individual deletion. Label filters only. Volumes require explicit all. Reclaimed size is unknown and reported as zero |
| Images | Shared list and inspect, tag, untag or delete, single-tag or digest pull, uploaded import and load, export of owned images |
| Build | Classic `POST /build`, h2c upgrade on `POST /grpc` and `POST /session` |

Logs, stats and archive data stream directly. Attach and exec relay bytes
only after a successful protocol upgrade and close each write half
independently. Container events require both the owner label and a receipt. Network
and volume events often omit labels, so match their actor ID against
current network IDs or volume names in receipts. Reject contradictory
owner or stamp values. An independent client reusing a volume name can
therefore cause an unrelated event to appear. Hide other event types
and events for deleted networks and volumes after retiring the receipt. The last 1,024 retired IDs remain eligible for late die and
destroy events only. Engine event errors return an HTTP status before a
stream begins. Replace every engine error body (status 400 or above) with a generic message,
or for a pull with one that tells [its kind](#failed-pulls). An image without a
[receipt](#tag-receipts-and-notices), missing or not, gets one text of its own when it is to be
saved, tagged or removed, which says what counts as the environment's.
Apply container list limits after filtering. Container list cursors are
unsupported.

## Ownership and mounts

The proxy stamps `tonarius-workload` and rejects labels
in Tonarius's namespace. A per-instance lock covers resolution, creation and
receipt updates. It resolves resource names to full IDs, checks receipts
and engine labels and acts by full ID. Targeted calls release the lock after resolving immutable IDs,
so even a long stop can overlap unrelated operations. Volume calls
stay serialized because Docker volumes have only a name. They must match a random creation stamp in addition to the
owner. The private file `/private/receipts.json` is replaced atomically.

Forced volume removal returns HTTP 204 for a missing or foreign volume.
A name without a receipt is handled locally. A name with a receipt requires
a successful engine inspection that matches the creation stamp before the
proxy forwards a delete. If inspection fails, forced removal returns 204.
The proxy omits `force` upstream so a successful local deletion does not
also request deletion of a same-named Swarm volume. An engine 404 during
removal or its ownership check retires the receipt. Other engine errors
after ownership is verified, such as 409 when a volume is in use, still
fail. Removal without force returns 404 for a missing or foreign volume.

Before a verified volume delete or volume prune, read the engine's `/info`.
Refuse with 403 if `Swarm.ControlAvailable` is true. On a manager, even an
unforced volume delete can fall back to a cluster volume after a local miss.
An unavailable or incomplete status returns 502. An independent host client
can still change the engine's Swarm role after the check. The proxy refuses
Swarm API routes, including `/swarm/init` and `/swarm/join`, through its
route allowlist.

Before each container create, persist the expected image ID and a random
pending stamp. Include the stamp in the labels. If the reply is lost, a
matching list or event can consume the stamp once and recover the full
container ID. Require the expected image ID on recovery too, using the
list's `ImageID` or a fresh inspection for an event. Stop accepting creates
at 1,024 unresolved stamps. An owner label alone grants no access.
Reconcile on startup and every minute against the engine's full list of
labeled containers and exec inspection. Retire missing containers and
missing or completed execs. After a successful inventory, expire unused
create stamps and never-started execs at ten minutes from issuance.
A container appearing after its stamp expires remains hidden.

After that, `sweep` retires the receipts of networks and volumes every minute,
and of image tags every ten minutes, that another engine client removed. A
receipt proves ownership, so only two answers in a row count: the engine's
complete list without the object, then its answer for that one object. A list
that fails, is cut short or malformed, or comes with volume warnings retires
nothing. For the single object a 404 is the engine's word by its status alone,
whatever becomes of the body; any other answer that is not clear keeps the
receipt.

A pass asks about 64 objects of a kind at most, and the next one goes on behind
the last it asked about, round and round. An object that fails is passed over. A
lost connection or a timeout ends the pass. So 4,096 stale tags take about eleven
hours to go, but each pass frees up to 64 places.

No lock on the receipts is held while the engine is asked, so each kind has its
own guard against an answer older than a creation:

- **Networks.** The engine never reuses an ID, and a receipt is written only
  once it has answered with one. The receipts are read before the list is
  asked for.
- **Volumes.** The receipt is written before the volume is made and stays when
  the answer is lost. So the volume must be missing for ten minutes, counted in
  memory from the first list without it. The wait belongs to the stamp: a new
  creation under the name starts another. A volume of another stamp under the
  name counts as missing.
- **Image tags.** Every write of a tag goes through a reservation. One that is
  open when the pass begins, or is made during it, takes its names out of the
  pass. A name the engine gives to another image has lost its receipt too, so
  that it does not come back to life if the old image gets the name again.
  A pass also needs the image store the proxy found when it started (the
  storage driver, and whether it is a containerd snapshotter), before the
  questions and after them: another store lacks every tag. An engine does not
  load the containers of another store, so a sidecar normally never meets one.
  With `live-restore` its process can outlive the engine's restart, though. Once
  it has seen another store it retires no tag until it is started again.

A tag that another client removes and puts back on the same image between two
passes, or while the proxy is down, is not noticed: its receipt stays valid.
Limit outstanding exec receipts to 256. An independent
engine client still controls all resources and can race these operations.
For container network sharing, the proxy verifies the donor chain again
before forwarding a start or restart. Docker can fall back to a name when
a donor's full ID is gone. Daemon-initiated starts, including restart
policies, bypass this recheck.

Compose resolves relative binds against the project directory before
sending the absolute source to the engine API. Rewrite both bind syntaxes
under `/home/agent/projects` to projects-volume mounts, using
`VolumeOptions.Subpath` for descendants. The proxy refuses the rest of
`/home/agent` and its ancestors before any approval request. The engine
does not have to resolve a guest-visible path. The bind policy covers mount
sources. Build context uploads can contain any files the guest client can read.
Only after network resolution, approval when required and final validation, create missing directories
as UID 1000 relative to open work directory descriptors, refuse symlink components,
preserve existing regular files and disable copy-up. The engine resolves
Subpath again on start. The host writes the verified sidecar ID on its
private control tmpfs. The proxy uses that ID for an internal
exec of the same read-only binary as 1000:1000 without group 0. Only the list of relative
paths varies. This handles a missing directory below a 0755
project without making user files group-writable. A failed check blocks
container creation. Projects sharing work are not isolated. A socket
bind at a docker.sock destination becomes a read-only mount of the entire
filtered socket volume at the parent directory. This obscures other files
there. Socket clients need the shared group. A read-only directory mount
prevents replacing the socket entry. It still permits connecting to the
socket and issuing commands, so even read-only engine binds are unsafe.

| Request | Action |
| --- | --- |
| Unknown route, method, field, query option or API version, 64-hex name or reserved `tonarius-env-` or `tonarius-seed-` prefix at create or rename, client or inherited Tonarius label | Refuse |
| Foreign container, exec, network or volume, unreceipted named or anonymous volume source, direct management, binary, work or IPC volume reference | Hide with 404 on lookup. List and inspect expose granted This PC networks with only owned endpoints. Forced volume removal answers 204. Refuse reserved volume creation. Refuse a container create that names a volume held elsewhere with 403, since the Docker CLI takes a 404 there for a missing image |
| Named volume in a container create that the engine does not have | Create it as `POST /volumes/create` would, then the container |
| Non-local volume, driver options, non-bridge network, arbitrary mount options, links, VolumesFrom, `container:` in PID, IPC, UTS, user or cgroup namespace settings | Refuse |
| `container:` in `NetworkMode` | Allow an owned target with a non-host network namespace. Forward its full ID |
| Cgroup parent, sysctls, masked or read-only path overrides, storage options, arbitrary annotations | Refuse |
| Log settings | Set or lower the limit of `json-file`. Refuse other drivers, except bare `local` and `none`, and other options ([Log limits](#log-limits)) |
| Tmpfs, as `HostConfig.Tmpfs` or a `tmpfs` mount | Allow at a clean absolute target with only `size`, `nr_inodes`, `mode`, `uid`, `gid`, `rw`, `ro`, `exec`, `noexec`, `nosuid` and `nodev`, or `SizeBytes` and `Mode`. Refuse any other option |
| `Cgroup`, `ContainerIDFile`, non-default `Isolation`, `BlkioWeightDevice`, `BlkioDeviceReadBps`, `BlkioDeviceWriteBps`, `BlkioDeviceReadIOps`, `BlkioDeviceWriteIOps` | Refuse nonempty settings |
| Negative OomScoreAdj or Ulimits other than nofile up to 65,536 and nproc up to 4,096 | Refuse. Both limits must be nonnegative and soft cannot exceed hard |
| Work bind, filtered socket bind | Rewrite |
| Engine and runtime paths, unmapped bind sources, protected Windows folders and drive roots | Refuse |
| Bind of a Windows file or folder | Verify on the Windows host. Allow a granted read-only source. Hold other verified sources with their real path, destination and access mode |
| Port binding with a missing, empty or unspecified host address | Rewrite to `127.0.0.1` |
| Port binding with an explicit loopback address | Normalize the address |
| Port binding with a non-loopback or unparseable host address | Hold with the host address, host port and container port |
| Privileged create or exec, added capabilities, devices, device requests or cgroup rules, custom runtime, host namespaces, security options beyond no-new-privileges | Hold |
| Classic tags, image exporter names, pull and tag destinations | Allow free names and matching receipts only. A pull by digest writes no tag and needs neither |
| Image tag source, untag or delete | Require ownership. Refuse force and disable parent pruning. Answer 404 for a `name@digest` source. Refuse deletion of an image a digest reference pins |
| Image export (`docker save`) | Require ownership of every image named, by the rule for a tag source. Refuse the whole request with 404 for one that is foreign, missing or being written. Refuse a platform, and more than 32 tags and images ([Exports](#exports)) |
| Classic build on any image store | Allow after checking the options and output tags |
| Image load and uploaded filesystem import | Allow after checking destination names. Refuse remote import and loads lacking `manifest.json` or containing `repositories` |
| Image push, commit, image prune, build prune and engine-wide BuildKit calls | Refuse by the command's name ([Refused commands](#refused-commands)) |

A refusal of an unmapped bind reports the source as the Docker request spells
it, with control characters escaped and long paths truncated. It explains the
projects-folder limit for guest paths and suggests `TMPDIR` under projects for
temporary sources. A Windows spelling that is not supported keeps its own
diagnostic.

A Windows path refused at the first check has one of two texts, both in
`host_bind.rs`. `protected_as_written` chooses `PROTECTED` from the text of the
source alone: a whole drive, or `C:\Users` or anything in it but
`C:\Users\Public`, in every spelling the proxy meets, those it refuses itself
among them. Any other has `REFUSED`, which says that the path is missing, could
not be checked or is one Tonarius protects. With several sources one such spelling is enough. A text that knew the
real profile, its folder or whether a path exists would answer a guest's guesses,
so a profile kept elsewhere has the second text too. `Public` has the same name on
every PC and can be mounted. Neither text is used once the first check has
passed: the person may have been asked by then.

Of a path that does not pass, the native core writes the path as asked and the
reason to `tonarius.log` (`refused_line` in `approvals.rs`), with Windows' error where
it did not open. A bind refused for something else has a line with a fixed reason
and no path: an overlap with another bind, a full or unreadable registry, a
Docker that does not list its containers, an answer too long for the link. The
text of Docker, of the registry or of another bind stays out, as it can hold what
belongs to others. A check that ran out of time has a line of its own at most. A
link writes 20 of these lines an hour, a path in them 300 bytes long. The reason
never goes onto the link to the proxy. What the proxy refuses itself, a whole
drive or a spelling that is not supported, the core does not hear of and does not
log.

The engine creates a missing named volume itself during a container create,
with no label to tell whose it is. The proxy creates it first, with the
environment's label and a stamp, and the receipt recorded before the call, so
a lost answer does not leave it out of reach. It does so only
for the final request, after any approval and the last check, with the
receipts locked until the container create is answered. A name that belongs
to anyone else by then is refused, and the container is not created. A
volume made this way stays if the container create then fails. Another
engine client can still replace a volume between the two calls, as it can
before any start.

A tmpfs lives in the container's mount namespace and names nothing on the
host. Its pages are the container's memory, under its limit if it has one;
the proxy sets none. `suid` and
`dev` stay refused because Docker's defaults leave them off.

Before container creation, inspect the image's `Config.Labels` for the
reserved Tonarius prefix. A null config supplies no labels. Preserve the
requested image name in `Config.Image` for Docker and Compose. Verify
the resulting container's `Image` ID before granting access. On mismatch
or failed verification, refuse and request removal by full container ID.
If removal fails, return an engine error and withhold the receipt.
Both inspections run outside the receipts lock.
On Engine 29.10.1 with the containerd store and API v1.45, image
inspect `Id` and container `Image` matched for both forms of
`docker run --platform linux/amd64` tested. A tag resolved to the
multi-platform index digest. A reference pinned to the amd64 manifest
resolved to that manifest digest.

Both mount syntaxes accept absolute Windows drive paths and Docker
Desktop's `/run/desktop/mnt/host/<drive>/...`, `/host_mnt/<drive>/...`
and `/mnt/host/<drive>/...` spellings. The Windows core opens the source
and resolves local junctions, symbolic links and 8.3 names. The core
opens each component relative to a held parent and reads link targets
before following them. It refuses drive
roots, the user profile, Tonarius's data directory, known CLI account
folders, including `test-build/accounts`, and the Library's folder,
wherever Settings has the last two at that moment (`host_read.rs`
`Policy::current`). It also refuses a directory bind that contains
protected folders or has a link out of its tree, a granted folder's too.
A Library folder named through a letter that `subst` made counts by its
real path. One that cannot be followed, on a share or with its drive
away, is compared as it is written and holds up no other bind. That
holds for a letter mapped to a share of this computer's own too: which
local folder the share is, is not looked up, so a bind of that folder by
its local path is not refused for the Library. An accounts folder that
cannot be followed, one named through a `subst` letter included, refuses
every bind. The time for walking a bind's folder, four seconds from when the
Library's drive has answered, is looked at before each entry, so a walk that is
past it stops at the next one. One call into the file system that does not
come back is not broken off: what waits for the check is answered after seven
seconds at most (`check.rs` `LIMIT` and `GRACE`), and the blocked call keeps its worker
thread, and with it the environment's place for such checks, until it returns.
A direct file bind must have exactly one hard link. A directory can
contain pre-existing hard links whose contents are visible inside the
mount. Tonarius does not check the link count of every file in a directory
tree. Unverifiable paths fail closed.

The host registry keeps each environment's host-read folders. Its page in the
Environments panel can edit the list. A folder or network is taken back
whatever state the environment is in, a journaled removal included; none is
given to one that is being removed. When the sidecar accepts **Remember for this
environment**, the core saves the eligible folders from its own Windows
check for that request ID. The host matches grants by directory identity
(volume serial and file ID).
The proxy forwards the resolved path in the backend's mount layout and
sets `ReadOnly: true` with recursive read-only protection for each
read-only bind. Docker cannot create a missing host source. Read-write
approvals apply once. The proxy records every resolved host source and
its identity. A writable host bind may not equal, contain or be contained
by another host bind in the same request or in an existing receipt.
The native core checks pending and existing binds across its environments
on the same engine, including stopped containers. An uncertain create
keeps its reservation until receipt reconciliation recovers the container
or expires the unused creation stamp. A release checks engine inventory
for the stamp. The core can retire an old unconfirmed reservation after
the current sidecar confirms it has no receipt for the stamp and engine
inventory confirms the stamped container is absent. After environment
removal, the core uses the same inventory check. A create still running
after the 600-second grace can complete after its unused stamp expires.
If an existing bind cannot be verified, the proxy refuses the new bind
and identifies the container to remove or recreate.

Reservations live in the registry that all environments share
([its size](docker-environments.md)). One environment can hold 512 of
them and 256 KiB, and all together 768 KiB. `host_read.rs` looks at this
at the first check, before the operator is asked, and again when it adds
the reservation. All environments share one lock for changing them
(`ADMISSION`). It is held only while the rows are read, changed and written
back. Docker's list of containers and the folders they mount are looked at
before it, so that one environment's slow Docker call holds up no other. A row
that came or was confirmed after that look is therefore kept and still
refuses an overlap, and a container that lost its row meanwhile counts with
what the row held. A check first drops the rows of containers that are gone and
saves that even if it then refuses. The refusal tells the Docker client
which limit it met. Rows of live containers are kept whatever their
number, and can still be confirmed and released.
A row of an engine that is no longer the current one goes once its
environment has left the registry and the 600-second grace has passed.
If that engine returns, its containers are still found by their label,
and those without a row have their mounts checked for overlaps.

The canonical source removes the original alias from the engine
request. Docker still opens the path by name. A guest with an overlapping
writable bind could swap a path component between create and start.
The overlap rule blocks that combination in either order. The proxy
rechecks the resolved path and identity on the Windows host before every
start or restart it forwards. Recreate any container with a changed
source or a host bind without an identity receipt. A Windows
process or an independent Docker client with write access can still race
the time between the check and the engine's open. Separate Tonarius cores
that share an engine see existing workloads but do not share pending
reservations. Docker-managed restarts skip the proxy's start recheck,
including restarts triggered by a restart policy or by restarting the
daemon or Docker Desktop. Revoking a grant applies to future creates.
Existing containers keep their mount configuration.

A hold is an explicit exception. Granting it can expose host resources
or defeat read-only mounts. The proxy refuses unknown
options and foreign targets. Tonarius installs no Docker hook in either CLI,
including chat, helper and login paths. Only the proxy asks in
Tonarius. Provider permissions and This PC behavior are unchanged. Docker
errors name the refused operation, reason and a safer alternative.
Restart policies can bring workloads back without another approval.

`PublishAllPorts` becomes explicit loopback bindings with ephemeral host
ports. The proxy uses both the request's `ExposedPorts` and the inspected
image's exposed ports, preserving explicit mappings. The proxy keeps the
first occurrence of each binding after rewriting the addresses. A container that
holds other bindings, wildcard and non-loopback addresses among them, keeps
them until it is recreated. Engine port allocation
failures appear as `engine request failed`.

From inside the environment, published ports were reachable at
`host.docker.internal:<port>` on Docker VMM. WSL 2 remains unverified.

### Refused commands

A request that a known Docker command sends and that has no route here is
refused by its method and path, before its headers are checked and its body is
read. `commands.rs` names the command and, where there is one, another way to the
same end. `grpc.rs` does so for the engine-wide BuildKit methods. Both take their
words from a fixed list and repeat nothing of the request. Any other route without
a place here gets the general answer, after its headers and body are read and
checked like those of every request.

After a refusal with words of its own (`Error::Refusal`: these commands, and
others such as a mount that is not allowed), the proxy reads and drops what the
client still sends, for two seconds and 16 MiB at most. `docker cp` would show a
broken pipe instead of the answer if the connection closed under its upload. No
second request is taken from what is read. The general answers close at once.

Named are commit, push, `image prune`, `builder prune`, `system df`, history,
search, login, export, `cp` into a container, update, import from an address,
`buildx du`, `buildx history`, and the commands for Swarm and plugins. The routes
are the ones that Docker CLI 26.1.5 and 29.10.2 were seen to use. `docker system
prune` removes the environment's own stopped containers and unused networks
before it asks for the images, and is refused there as `docker image prune`.

### Log limits

Every container created here gets a log driver and a limit in its create
request, whatever the engine's own `log-driver` and `log-opts` say. Without log
settings that is `json-file` with `max-size` 10m and `max-file` 3. The Docker
CLI sends `{"Type":"","Config":{}}` for this and Compose `"Config":null`.
`--log-opt` without a driver sends an empty `Type`, which is taken for
`json-file`. A bare `local` gets the same two options, as its own default is
100 MB. `none` keeps nothing and passes as it is.

The limit is a rotation, not a ceiling: the engine starts a new file once the
current one has reached its size, so each can pass it by one record.

A guest's `max-size` and `max-file` pass when they come to at most 30 MB
together and 10 files. The engine renames every file at each rotation, hence
the second bound. A missing `max-size` counts as 10m and a missing `max-file`
as 1, as in the engine, and both go into the request so that the daemon's
`log-opts` fill in neither. Sizes are read in the engine's decimal units. Rarer
spellings it also takes, such as `.5m`, `1e3` and `1p`, are refused, and like
any other driver or option the refusal names what is allowed. A larger limit,
or none (a negative size or zero), becomes the default rather than a refusal,
so that Compose files that set logging keep working. The reason goes into
`Warnings` of the create response, which the Docker CLI and Compose print.
Compose decides on recreating a container by the hash of its own configuration
in a label, not by the inspected log settings, so a changed limit does not
recreate it. Existing containers keep their settings.

## Builds and images

### BuildKit transport

The [buildx Docker driver](https://github.com/docker/buildx/blob/v0.39.0/driver/docker/driver.go)
uses two HTTP/1.1 upgrades with no request body. On `/session` the
engine is the gRPC client. Relay this reverse connection for FileSync,
auth, secrets and other client services using only the modeled session
headers. On `/grpc` the guest is the gRPC client. `grpc.rs` terminates
both h2c links with Rust `h2`, rebuilds the upstream requests and
relays DATA under flow control. Keep engine status trailers and discard
client trailers. Add a random per-process prefix to build references,
status lookups, gateway build IDs and session IDs, including the
explicit `SessionID` in `ResolveImageConfig`. Preserve `StoreID` so
the client can find the store within that session. Refuse `oci.session` and
`oci.store` in `ResolveSourceMeta` and raw LLB sources. Namespace each
session shared key by environment ID and hash the wire value and its
encoding flag. Other embedded session references still rely on the
unguessability of other clients' IDs.

| Service | Allowed methods |
| --- | --- |
| [Control](https://github.com/moby/buildkit/blob/v0.35.1/api/services/control/control.proto) | Solve, Status, ListWorkers, Info |
| [LLBBridge](https://github.com/moby/buildkit/blob/v0.35.1/frontend/gateway/pb/gateway.proto) | Solve, Ping, Return, Inputs, ResolveImageConfig, ResolveSourceMeta, ReadFile, ReadDir, StatFile, Evaluate, Warn |

Reject other methods, including ListenBuildHistory, Prune, DiskUsage,
gateway container execution and the alternative Control.Session tunnel.
The engine connection supports 32 concurrent streams per guest link.
Check one uncompressed protobuf message for ResolveImageConfig,
ResolveSourceMeta and each Solve, including the gateway's frontend
options. The message limit is 4 MiB with a 30-second read deadline.
Status requests are limited to 256 bytes.
At most four checks or buffered Solve responses run concurrently.
Other RPC bodies stream.

`solve.rs` checks the v0.35 outer schema, including the deprecated
exporter fields that [the client](https://github.com/moby/buildkit/blob/v0.35.1/client/solve.go)
duplicates alongside the repeated exporters. If both representations
occur they must agree on the first exporter. Check all exporters,
including every comma-separated name. Accept `moby` and `image`
with static names and modeled options, plus `local` and `tar` with
no attributes, delivered through the client session. Only inline cache
export is supported. Refuse unknown exporter types or options, dynamic
names, registry pushes, session exporters, all entitlements including
`network.host` and `security.insecure`, and frontend options requesting
host networking, insecure execution, extra hosts, `cgroup-parent`,
`ulimit` or `shm-size`. Check option names exactly so build arguments
such as `NETWORK_NAME` remain usable. The engine's BuildKit cache
and `type=cache` mounts remain shared across workloads.

Check client-supplied [LLB definitions](https://github.com/moby/buildkit/blob/v0.35.1/solver/pb/ops.proto)
in Control and gateway Solve, including frontend inputs and up to eight
levels of embedded BuildOp definitions. Inspect the original vertex
bytes without changing their digests. Refuse ExecOp Meta ulimits and
cgroup parents. BuildKit represents `shm-size` as a sized tmpfs mount
on `/dev/shm`. Refuse that mount and ambiguous sized mount paths.
This check imposes no memory limit. Unsized tmpfs at `/dev/shm` and
sized tmpfs at other unambiguous absolute paths remain allowed.
The decoder limits each message to 4,096 fields.

**Frontend-generated LLB is an accepted risk.**
A Dockerfile can select a frontend image with `# syntax=`. Its internal
calls to BuildKit do not cross the proxy. Such a frontend can still issue
operations with a cgroup parent, ulimits or a shared memory override.

**Build network access is an accepted risk.**
On Docker Desktop 4.102.0 with Docker VMM, Engine 29.10.1 and buildx
0.39.0, a default BuildKit `RUN` reaches a listener on the default bridge.
Workload bridge isolation and refusal of `network.host` still leave services on
`docker0` reachable from builds, like services at `host.docker.internal`.
The engine driver cannot redirect these steps to the environment
bridge. Forcing `none` would also prevent package downloads.

### Engine routes

For classic builds accept a tar context, repeated `t` tags, relative
Dockerfile, target, platform, typed build arguments and labels, and
quiet output and modeled cleanup and cache flags. Force builder version 1,
`rm=1` and `forcerm=1`. On classic builds and pulls, treat an empty
`platform` query as omitted and compare other values case-insensitively
with the native `Os/Arch` from `/version`. Accept `linux/arm64/v8` on
arm64 and `linux/arm/v7` on a confirmed armv7 engine. Use the
environment bridge or `none`. Reject host and arbitrary networks,
extra hosts, non-default isolation, remote contexts, forced parent
pulls, session IDs, outputs and other unknown options. Stream progress
as JSON records, independent of HTTP chunk boundaries.

Docker CLI 26 (Debian's 26.1.5, the guest's) names eleven more options in every
classic build, set or not. The proxy drops each at the value that stands for "not
set" and refuses any other, naming the option. The list is that CLI's own request;
CLI 29.10.2 leaves an option out that was not given.

| Parameter | Not set | Option |
| --- | --- | --- |
| `cachefrom` | `[]` | `--cache-from` |
| `cgroupparent` | empty | `--cgroup-parent` |
| `cpuperiod` | `0` | `--cpu-period` |
| `cpuquota` | `0` | `--cpu-quota` |
| `cpusetcpus` | empty | `--cpuset-cpus` |
| `cpusetmems` | empty | `--cpuset-mems` |
| `cpushares` | `0` | `--cpu-shares` |
| `memory` | `0` | `--memory` |
| `memswap` | `0` | `--memory-swap` |
| `shmsize` | `0` | `--shm-size` |
| `ulimits` | `[]` | `--ulimit` |

The same CLI always sends `buildargs`, `labels`, `target`, `networkmode` and `rm`
too, which the proxy models.

A Dockerfile can select another platform through `FROM --platform`,
including an expanded `ARG`. The [classic graph driver](https://github.com/moby/moby/blob/54cd494d0b39/daemon/images/image_builder.go)
can pull that platform and [replace a shared base tag](https://github.com/moby/moby/blob/54cd494d0b39/daemon/internal/distribution/pull_v2.go).
The containerd store can also replace a tag. On Docker Desktop 4.102.0,
Engine 29.10.1, a classic build with `FROM --platform=linux/arm64`
replaced a locally built amd64 image's tag with the index from a
private registry. When the tag already pointed to that same registry
index, pulling the missing platform left the digest unchanged.

Allow classic builds without asking. Reserve output tags before the
request and verify the resulting image ID at each tag before recording
ownership. The Dockerfile can still trigger a platform pull. On the
containerd store a locally built single-platform tag can silently move
to the registry index even if another client owns the name. The proxy
neither parses the Dockerfile nor rolls back tag changes.

Only build, load and image create accept uploads up to 64 MiB. Allow
at most two chunked or larger-than-4-MiB uploads concurrently. Accept
one explicit length or one chunked encoding without extensions or
trailers. Decode and send a single length upstream. Pull one explicit
tag (default `latest`) or one digest without forwarding registry
credentials. Allow load and `fromSrc=-` import without an approval.

A pull pinned by digest arrives in several forms. The Docker CLI and
Compose ([`ImagePull`](https://github.com/moby/moby/blob/docker-v29.10.2/client/image_pull.go))
send the bare repository with `tag=sha256:...` and drop the tag of
`name:tag@digest`. docker-py and dockerode split at `@`, so `fromImage`
keeps `name:tag` beside that digest. A raw API client can leave
`name[:tag]@digest` in `fromImage`, with or without a tag in `tag`. The
engine ([`postImagesCreate`](https://github.com/moby/moby/blob/docker-v29.10.2/daemon/server/router/image/image_routes.go))
takes a `tag` that parses as a digest as the digest and drops the name's
tag. A plain `tag` beside a digest in `fromImage` replaces the name's
tag, as `WithTag` does, and makes `name:tag@digest`, which the containerd
store would keep under that whole name. The proxy accepts all of these.
A `tag` holding `:` or `@` must be a digest. The digest must be `sha256:`
and 64 lowercase hex digits, and two different digests in one request
are refused. The name is parsed as strictly as a tag pull's, and any tag
beside a digest is checked, then dropped. The engine gets the normalized
repository and `tag=<digest>` only, so it writes the reference
`repo@digest` and no tag on either store
([`pull_v2.go`](https://github.com/moby/moby/blob/docker-v29.10.2/daemon/internal/distribution/pull_v2.go)
adds only a digest reference for a canonical name). There is nothing to
reserve, check or record, and no receipt is written. The graph store
never moves a digest reference to another image
([`store.go`](https://github.com/moby/moby/blob/docker-v29.10.2/daemon/internal/refstore/store.go)).
When another client pinned a multi-platform index for another platform,
a digest pull of it fails and `docker pull` shows `cannot overwrite
digest sha256:...`. The existing pin stays.

The supported references are `[host[:port]/]path[:tag][@sha256:<hex>]`.
A host is `localhost` or a lowercase DNS name of letters, digits and
inner hyphens, with an optional numeric port. Path components are
lowercase letters and digits joined by `.`, `_` or `-`, and a tag starts
with a letter or digit. Docker also accepts bracketed IPv6 hosts,
uppercase host names, tags starting with `_` and other digest
algorithms. The proxy refuses those.

That reference is shared like any other image. Inspect and container
create resolve `name:tag@digest` by its digest, and `FROM name:tag@digest`
needs no proxy route. A tag destination, build tag, exporter name, load
or import name never takes `@`. An image tag source or deletion named
`name@digest` answers 404, as an unowned tag does: no receipt covers it,
and on the containerd store
([`getSameReferences`](https://github.com/moby/moby/blob/docker-v29.10.2/daemon/containerd/image_delete.go))
removal by digest takes every tag of the repository that points at the
image.

Both stores also remove a repository's digest references with its last
tag or with the image, and the proxy holds no receipt for them. So it
refuses any deletion, by ID or by an owned tag, of an image a digest
reference pins, and the operator removes it from This PC. The
containerd store lists such references in `RepoTags`, and derives one
`RepoDigests` entry from the image ID for each tag, which pins nothing.
The graph store lists them in `RepoDigests` only, under a manifest digest
that never equals the image ID, and adds one on every registry pull, so
there an environment cannot delete an image it pulled from a registry.
Another client can pin the image between the check and the deletion.
An image ID or bare `sha256:` digest still names an owned tag's image as
a tag source or deletion.
For loads, accept uncompressed tar with at most 8,192 entries. Reject
links, extended headers, ambiguous paths, folders with a size, duplicate
metadata and `repositories` entries. The engine never receives the
client's tar. `wire.rs` replaces the upload with one that `archive.rs`
builds from the entries it read: `manifest.json` first, then the rest in
their order, each under a new header with only its name, size and type.
File contents go through unchanged, including the metadata, so image IDs
stay the same. Names are read from the rebuilt tar. Object keys in the
metadata must be ASCII and spelled as the engine spells them. Annotation
names are free. A key outside ASCII and a folder with a size are refused
with their own reason. Rebuilding rather than refusing keeps what tar writers
put in the other header fields (owner, time, mode) loadable, without
listing what each reader makes of them. It holds a second copy of an
upload, up to 64 MiB, until the new one is complete.
Require `manifest.json` even with an OCI index.
This excludes OCI-only archives such as buildx `--output type=oci`
with only `index.json` for names, even on the containerd store.
[Moby 29.10.1](https://github.com/moby/moby/blob/54cd494d0b39/daemon/internal/image/tarexport/load.go)
already rejects a missing manifest on its graph-driver path.
Read Docker `manifest.json` RepoTags and one name per descriptor of the
OCI `index.json` (up to 1 MiB per metadata file). As in
[containerd's import](https://github.com/containerd/containerd/blob/v2.4.2/client/import.go),
that name is the annotation `io.containerd.image.name`, or
`org.opencontainers.image.ref.name` where the first is missing, `null` or
empty. Any other type of either is refused, and so is a first name that is
not valid, without trying the second. Writers put the bare tag in the
second one, often `latest`, so reserving both would have unrelated loads
refused for sharing one name. Reserve the union of RepoTags and these names, or the named
import target, refusing foreign destinations before sending. Inspect tags
afterward. A named import must match the returned image ID. A load can
resolve a config digest or OCI descriptor, or leave an alternative name
unused. Report an unexpected destination in the output stream. An independent
client can race the checks and the engine can already have changed a tag before
the final inspection.

### Loaded images

A load makes an image the environment's own, with a [receipt](#tag-receipts-and-notices) for its tag,
only if it is certain that nobody else had it. `docker save`, `tag` and `image
rm` then work on it as on one that was built here. All of this must hold
(`images.rs`, `expect` and `receive`; `archive.rs`, `Contents`):

1. **The archive brings the image whole.** Each part is found in the archive by
   the digest of its bytes, and an archive without every part gives no receipt. For the graph store these are the config and, in
   order, the uncompressed layers its `diff_ids` list. For the containerd store
   they are the manifest with its config and layers, or an index with at least
   one such manifest. Each store has its own proof, since one file can read as
   either. `/info` tells the store.

   The containerd store's proof follows that store's own
   [walk](https://github.com/containerd/containerd/blob/v2.4.2/core/images/image.go):
   by the type each descriptor gives, and through every entry of `index.json`. A
   config or layer has a type known to be one (`PART_TYPES`: those of OCI and Docker
   images, build attestations and signatures), and a manifest or index that gives
   its own type gives the same one. All entries are proven, or the archive gives no
   receipt. An image with a name may leave variants out. Images of one archive can
   share a manifest, and what is of it counts for each of them.
2. **The engine did not have it before.** Its ID answers 404 after the names are
   reserved and before the archive is sent. An image the environment owns by
   another tag passes too: a second name for it is what `docker tag` gives.
3. **The tag names that image after the load**, and every other tag on it is the
   environment's or being written by it. A digest reference on it, which only
   a pull leaves, means another client.
4. **No variant the archive leaves out is on the engine.** `docker save` of a
   pulled image leaves out the platforms that were not pulled, and its index
   still names them. The proxy asks for them after the load with
   `GET /v1.48/images/<id>/json?manifests=1`, the one request it makes with a
   later API version than its clients get. The answer must list each manifest the
   archive left out, the attestations among them, as not available, and no other
   as available. An engine without this question gives no receipt.
   A variant of which the engine has only a part counts as not there.

In any doubt, an engine error included, the load goes on and gives no receipt.
The proof reads at most 16 MiB of JSON, hashes no file twice and asks about at
most 32 images.

**A save of a loaded image** has what the load brought. On the containerd store the
receipt keeps the digests that were proven, by image ID (`held` in `images.json`,
at most 32,768 in all; a load beyond that gives no receipt), and `save.rs` passes
those blobs, the `index.json` entries for them, and the `manifest.json` row if all
its files are among them. The tags the environment has on the image share the
digests, which go with the last of them. A later load of a fuller archive of the
same image adds to them. On the graph store the ID settles all of the content. A
proxy that does not know such an image refuses to start on an `images.json`
with a loaded image of the containerd store in it.

- **Several images** in an archive are judged one by one, once each is proven. One
  without a tag gets no receipt, since a receipt is for a tag, so it cannot be
  tagged here either.
- **An archive with compressed layers** gets no receipt on the graph store: its
  IDs are of the uncompressed bytes, and the proxy unpacks nothing. The
  containerd store's `docker save` writes such archives of pulled images.
- **A load that fails or loses its client** can leave images behind. They are
  judged by the same rule, which does not rest on how the load ended. If the
  engine writes the tag only after the proxy has looked, or the proxy ends
  first, the image stays without a receipt, and a later load finds it there.
- **Two loads at once** of one image under different names can each find the
  other's tag without a receipt, or the image itself. Then one or both get none.
  The same name in both is refused as busy, within one environment.
- **Two environments** have a proxy each, and the engine has no lock for a name. If
  any two operations that write a tag (load, pull, build, tag) overlap, for as long
  as they do, and end with the same image under the same tag, both environments can
  get the receipt. Either can then remove the tag or give it to another image.
- **An independent client** can bring in the same image between the second step
  and the load. Its tag gives it away in the third, unless it is gone or comes
  later. A save still has what the archive held, a removal by tag takes only the environment's tag, and one by ID needs
  every tag to be the environment's. If the client wrote the very same tag on
  the very same image, that tag counts as the environment's, as with a build.
- **The containerd store finds an image by its own ID only**, not as a variant in
  another client's index. The second step does not see that one. A save has what
  the archive held.

An image that gets no receipt stays usable: containers run from it and builds
start from it. Removing it is up to This PC.

### Failed pulls

The engine tells a failed pull by a status and a text, or, once the stream has
begun, by an error record with a code and a text. The text can hold the
registry's own words, addresses, paths and other names. So `pull.rs` reads both
for the kind of failure only, and the client gets Tonarius's words for that kind,
with the image as its request named it. No text of the engine or the registry
goes on. The other records of the stream pass as they are.

| Kind | What the client is told |
| --- | --- |
| Missing | The registry has no such image: no such repository, or no such tag or digest in it |
| Refused | The registry wants a sign-in, or has no such repository, and Docker does not tell which. A pull here sends no sign-in, so pull a private image on This PC |
| Limit | The registry's limit on pulls is reached |
| Platform | The image has no version for this PC's platform |
| Incomplete | The registry lists the image but lacks a part of it |
| Registry | The registry answered with an error of its own |
| Network | Docker could not reach the registry, or lost the connection |
| Unknown | Tonarius cannot tell the kind. A stream that breaks off ends with this too, since the Docker CLI would take a silent end for a success |

The status stays the engine's, except that a 401 becomes 403. Docker CLI 26 asks
for a password on a 401, and the proxy would not forward it. A pull to a name
that belongs to something else is refused before the engine is asked, as
`foreign image name`. A missing or foreign image outside a pull still answers
`resource not found`. What a build tells is [below](#failed-base-images).

These are the answers of Engine 29.10.2 to API v1.45, seen against a throwaway
registry. The rate limit is that registry's too (status 429, with and without
Docker Hub's token step), not seen on a public one. `X` stands for the image.

| Cause | containerd store | Graph store |
| --- | --- | --- |
| No such repository | 404 `failed to resolve reference "X": X: not found` | 404 `repository X not found: name unknown: ...` |
| No such tag | The same, so the two cannot be told apart | 404 `manifest for X not found: manifest unknown: ...` |
| 404 without a registry error body | The same | 500 `error parsing HTTP 404 response body: ...` |
| Registry asks for a password | 500 `... no basic auth credentials` | 401 `unauthorized: ...` |
| Token refused | 401 `error from registry: ...` | 401 `unauthorized: ...`, also for a 429 of the token step |
| Token given, then 401 (Docker Hub's form) | 404 `pull access denied for X, repository does not exist or may require 'docker login'` | 401 `unauthorized: ...`, or 404 `pull access denied for X, ...` where the registry says `DENIED` |
| 403 | 403 `error from registry: ...` | 404 `pull access denied for X, ...` |
| 429 | 500 `... unexpected status from HEAD request to ...: 429 Too Many Requests`, or 429 `error from registry: ...` from the token step | 429 `toomanyrequests: ...` |
| 500 or 503 | 500 `... unexpected status from HEAD request to ...: 500 Internal Server Error` | 500 `received unexpected HTTP status: ...` |
| No network, unknown host, closed port | 500 `... failed to do request: ... dial tcp ...` | 500 `Get ...: dial tcp ...` |
| No answer | 500 `... net/http: timeout awaiting response headers` after 30 s | 500 `... Client.Timeout exceeded while awaiting headers` after 15 s |
| No variant for the platform | 404 `no matching manifest for ...` | Within the stream, 500 with the same text |
| Layer missing, within the stream | 404 `... could not fetch content descriptor ... not found` | 500 `unknown blob` |
| Layer refused, within the stream | 403 or 500 as above | 404 or 401 as above |
| Layer limited, within the stream | 429 | 429 |
| Registry fails, within the stream | 500 `error from registry: ...` | 500 `received unexpected HTTP status: ...` after 50 s of retries |
| Connection lost, within the stream | 500 `short read: ...` or `... EOF` | 500 `unexpected EOF` or `EOF` |
| Wrong digest, within the stream | 412 `failed commit on ref ...` | 500 `manifest verification failed for digest ...` |

### Failed base images

A classic build tells of a failed `FROM` in its stream, with the status 200 even
with `docker build -q`. The proxy follows the stream (`pull.rs`, `Base`): after the
record `Step 1/2 : FROM <image>` and until other output of the build, an error
record is about that image. It gets the words of a pull of the same kind, for the
image as the Dockerfile names it, or as the engine does if a variable stands there.
All other records pass unchanged, among them the output and errors of later steps
and of `COPY --from`.

The error record has no code, unlike a pull's. So the text alone decides, and one
that leaves the kind open passes as the engine wrote it:

| Kind | containerd store | Graph store |
| --- | --- | --- |
| Missing | `failed to resolve reference "X": X: not found` | `repository X not found: name unknown: ...`, `manifest for X not found: manifest unknown: ...` |
| Refused | `... no basic auth credentials`, `... 401 Unauthorized`, and `error from registry: ...` with the registry's usual words for a sign-in | `unauthorized: ...`, `pull access denied for X, ...` |
| Network | `... failed to do request: ...` | `Get ...: dial tcp ...` |
| Limit, Registry | `... unexpected status from HEAD request to ...: 429 Too Many Requests`, or `500 Internal Server Error` | `toomanyrequests: ...`, `received unexpected HTTP status: ...` |
| Incomplete | `... could not fetch content descriptor ... not found` | `unknown blob` |
| Platform, without `--platform` in the step | `no matching manifest for ...` | The same |
| Passed on | `error from registry: ...` otherwise, a platform the step asked for | `unknown: ...` for a 404 that is not a registry's, a platform the step asked for |

A BuildKit build, the default, is left as it is. Its errors reach the client as
the status of the Solve call and in the progress stream, both of which would have
to be rewritten to change them. On both stores, buildx in Docker CLI 29.10.2 shows
the failed step `[internal] load metadata for X`, the line of the Dockerfile, and:

| Cause | Last part of `failed to solve: X: failed to resolve source metadata for X: ...` |
| --- | --- |
| No such repository or tag | `X: not found` |
| Registry wants a sign-in | `unexpected status from HEAD request to <address>: 401 Unauthorized` |
| Registry out of reach | `failed to do request: Head "<address>": dial tcp ...` |

These name the image, the address asked and the cause, and leave out only what to
do about it.

### Exports

`GET /images/get?names=...` and `GET /images/<name>/get` write out images the
environment owns, for `docker save`. Both CLIs above send the first, with one
`names` for each image, so that parameter alone can repeat here. `images.rs`
(`exports`) checks every name before the engine is asked for a byte: a tag by its
receipt and its present image, an ID by an owned tag on it. A repository without
a tag stands for all its tags, as with Docker, but only for those with a receipt.
If one of them is being written, the request is refused as busy.

The engine takes a name at the time it writes the archive, and a tag can have
moved to another image by then. `save.rs` therefore asks for each image by the ID
the check found, one after another, and joins the answers into one archive. By
ID the engine leaves out the names. The proxy writes them into `index.json` and
`manifest.json` itself, from the names in the request. An archive made by ID has
no names, as with Docker. Blobs pass unchanged, one that images share only once.
Left out are:

- `repositories`, the graph store's older list of tags, which a load here refuses;
- the engine's annotations on the images, which tell the repositories other
  clients pulled the same content from.

Signatures and attestations that any client fetched for the image come along, as
the engine adds them. A [loaded image](#loaded-images) is saved with what its
archive held.

The receipt covers the tag, not where the layers came from. An image built on a
foreign one is therefore exported with that image's layers, files deleted by later
ones among them, and its history. If the build kept the foreign image's ID, that ID
can be exported too, on the containerd store with the image's attestations and other
platforms. This is an [accepted risk](../security/threat-model/accepted-risks.md).

The graph store writes a copy of the whole image to disk before it answers, which
can take minutes. So an export gives its buffer slot back once the names are
checked, and has one of four slots of its own until its last byte. One more is
refused at once, not kept waiting. The proxy watches the client while it waits for
the engine, for the first image and each later one, as well as while it sends. When
the client leaves, it hangs up on the engine and frees the slot.

The archive goes out in chunks: after the first byte there is no status to report a
failure with, so on one the last chunk is left out and `docker save` reports an
unexpected end instead of writing a file that is not whole. That covers a
connection that breaks, a file no store is known to write, an archive that does not
name the ID asked for or lacks the empty blocks at its end, and an error of the
engine.

An engine that fails after its first byte puts the text of the error at the end of
what it sent: behind the archive, or in the middle of a file, where the bytes of a
blob should go on. The proxy therefore holds the last 1 MiB back until as much again
has come after it, and lets it go only when the archive has proved whole. On a
failure it is dropped. An error text longer than 1 MiB would get out in part. None
is known to come near that.

A load here takes at most 64 MiB, and an export can be larger. What was exported
can be loaded again after its removal, and is [the environment's own](#loaded-images) then.

### Tag receipts and notices

`images.rs` normalizes registry, library and tag defaults. Reserve up
to 32 distinct destinations per operation and 256 across the proxy.
Cap stored receipts plus new reservations at 4,096.
Check the engine before forwarding. Each name must be free or match
the exact name and image ID in `/private/images.json`. A successful
Solve response supplies the result digest. Classic build and import use
the result ID in the progress stream. A classic build tells it in an `aux`
record. With `q=1` there is none, and the ID is the only line of the stream that
is `sha256:` and 64 lowercase hex digits; it counts only with `q=1`, since in
any other build a command can print such a line, and only if there is one of them
and no error. A load has [rules of its own](#loaded-images). Verify each name by fresh
inspection before recording it. If the result is missing or differs,
a successful write can leave an unowned tag. After a successful pull,
record the ID returned by inspecting the resolved name. The progress
digest identifies a manifest and can differ from the config ID used
by the classic graph driver. An independent retag before inspection
can affect this receipt. Explicit tagging uses the resolved source ID.
Deleting by ID (including a unique prefix of at least 12 hex digits)
requires receipts for every tag and coverage of each RepoDigests
repository by an owned tag. Send the full ID to the engine.

Independent engine clients can change names between a check and a
write. No compare-and-swap is available. Engine image events lack
caller identity. A dedicated stream observes tag and untag events
for recorded names and queues notices only. Suppress events during
an active reservation or with the recorded ID. This can hide unrelated
changes during a reservation and same-ID removals. An event never
updates ownership, and the proxy never rolls back another client's change. Reconnect
after five seconds on stream loss. Notices during gaps can be lost.

## Approval protocol

The native core starts `docker exec -i` on the verified sidecar ID as
UID 1001. Mode `--docker-proxy-control` connects to the private socket
and relays one bounded request and reply at a time. Adoption negotiates
the control revision before polling or checking the guest listener.
It retires a verified incompatible sidecar before attempting verified
installation. The native worker waits 400 ms when idle
and drains queued bind checks without idle waits, checking for held
answers between probes. It closes a relay whose exchange stalls for seven
seconds. The exec helper also exits after ten seconds without progress.
Reconnects back off to 30 seconds.

What a request needs looked up on the host never runs between two
exchanges, because a question on the screen lasts only as long as its
link. `check.rs` runs each check on a thread of its own, and
the worker goes on listing every 400 ms and delivers an answer given
meanwhile. A check has 6.5 seconds. The Docker commands in it end with that
time. The worker waits half a second longer for the check to say how it
ended, then refuses the request with `late` in its `bind_result`. A proxy
that kept running over an update of Tonarius may not know that field and would
close the link over it. The registry entry names the hash of a proxy that
knows it (`takes_late` in `sidecar.rs`), and any other gets `"resolved":null`:
it refuses all the same, without the reason. The proxy
itself waits eight seconds for a check and seven more for each one ahead.
A thread that hangs in the file system cannot be ended, so an environment
has at most one for checks, one for saving an approval and one for clearing
out old reservations, across reconnects. While one hangs, later checks of
that environment are refused when their time is up. Saving an approval
runs the same way, and the worker fetches no new check meanwhile: a join is
looked at only once its grant is kept. A check already under way goes on and
has its result sent.

One same-build This PC UI connection receives the question, including
the registered name and the checked environment ID. The window keeps
this binding across board changes and sends `HeldAnswer` through the
native coordinator. A matching environment, request ID, UI connection
and unexpired claim are all required. The observer rechecks the registry
before answering on the original pipe. A lost window or sidecar link
cancels the claim. `HeldAnswer` returns for a yes only once the proxy has
taken it, and what it keeps is saved. A yes that could not be sent within
eight seconds, or whose request was over first, is taken back and returns an
error that says that nothing was allowed. The link then ends with no answer
sent: the command hears that its link closed, not that the operator said no,
which would make its next question wait. One that was sent and got no word
back returns an error that says so. A no returns at once, since the request
is refused whatever becomes of the link. The native process admits at most 16 simultaneous
questions and one per environment. The guest UI and guest control link
carry neither these questions nor answers.

A question has ten minutes, and **more while the person reads it**. Three clocks go
by it: the proxy's (`Hold` in `control.rs`), the core's (`Pending` in
`approvals.rs`) and the window's. For an act in the open dialog the window sends
`HeldReading`, held to the same environment, request ID and UI connection as an
answer. The worker reckons the new time by the rule of every request
([Native window](native-window.md#dialogs), `reading.rs`), sends the proxy
`reading` with what is left, and only then moves the core's clock and answers the
window, which moves its own last. The proxy says a question's age in whole seconds,
so the core counts one more, from before it asked, and passes it on to the window
older by a second or more for the way there (`Question::clock`, `pass_on`). So the
proxy's time does not end before the one the dialog shows, which is up to three
seconds less. Once the core's own is over it takes no answer, and leaves it to
the proxy to end the question: the command then hears that its time was over, not
that a link closed. The proxy knows no rule of its own but the end: 25 minutes after it
put the question up it is over, whatever it is told, and `reading` never makes its
time shorter. The command waits all that while, if its client does. The ten minutes
of an approved retry are another time and stay as they are.

`reading` closes the link of a proxy that does not know it, as `late` does, and the open
question goes with the link. So the registry entry marks a proxy that knows it in
the same way (`takes_reading` in `sidecar.rs`). Any other is never sent it: the
window gets null for an answer, and the ten minutes run on in the dialog.

The window says that one is held on a card in its corner, and the dialog
(`crates/window/src/dialogs/held.rs`) opens when the person takes it up
([Requests that wait](native-window.md#requests-that-wait)). They may still be
typing for a chat then. So its two yeses, **Allow once** and **Remember for this
environment**, take a click or a key only once it has been up for 500 ms and
the end of the request has been in view, and its keyboard goes by the rule of
every such question (`dialogs/keys.rs`,
[Native window](native-window.md#dialogs)). After any yes the dialog stays until
`HeldAnswer` returns: it says that the yes is on its way, takes no second answer,
and neither Deny, Esc nor the close box takes it down, so that a yes that failed is
always told, in the core's words. One with no answer after ten seconds counts as
failed. The title over an error says only that the approval, or the saved access,
could not be confirmed, since some errors leave open whether it took effect.
A question that ends while its dialog is up, by the proxy's event, its time, a
lost link or another question of its environment, is replaced there by words that
say so and that nothing was allowed. The event carries no reason, so none is
given. What the dialog says then, of a yes too, takes neither a click nor Esc for
500 ms, as one meant for the request may be on its way. A question that is only on the card goes with it.

The private `/control/control.sock` checks Linux SO_PEERCRED against
`control_uid`. Use the sidecar UID for the native exec client. Send
newline-delimited JSON. Requests and replies are limited to 16,384 bytes,
including JSON escaping and the newline. Oversized
questions fail closed before admission. A client polls on
one link and answers on that same link.

The private probe queue also carries full network IDs for join checks.
The native core keeps the verified network candidates for the matching
held request. Approval saves those IDs in the environment's grants.
The proxy checks the grant again before issuing a join. The native worker
publishes current engine-scoped grant IDs in the background about once a
second. List and inspect use the same local snapshot for hits and misses.
It expires after three seconds or when the publishing link closes.
Revocation takes effect for discovery on refresh or expiry. Join requests
always check the host's current grants.
A failed save prevents the join. The window shows a bounded snapshot of
container names and images from the native engine, with a count when
members cannot be shown. Network access works both ways and includes
unpublished services. The same answer approves other risks in the
request once.

```json
{"version":1,"command":{"op":"hello"}}
{"version":1,"command":{"op":"list"}}
{"version":1,"command":{"op":"bind_probe"}}
{"version":1,"command":{"op":"bind_result","id":"<id>","resolved":null}}
{"version":1,"command":{"op":"bind_result","id":"<id>","late":true}}
{"version":1,"command":{"op":"bind_missing","ids":["<stamp>"]}}
{"version":1,"command":{"op":"reading","id":"<id>","left_ms":720000}}
{"version":1,"command":{"op":"approve","id":"<id>"}}
{"version":1,"command":{"op":"deny","id":"<id>"}}
{"version":1,"command":{"op":"notices"}}
{"version":1,"command":{"op":"drain"}}
```

The idle worker can ask about up to 64 creation stamps with
`bind_missing`. A busy sidecar returns `missing: null` for retry. A list
of absent stamps is only evidence about sidecar receipts. Before the
core releases a reservation it also checks engine inventory.

Before stopping or replacing a proxy the driver sends drain through a
separate verified exec. It rejects new holds and answers a pending hold
with HTTP 403, including one claimed on a different link. A draining
proxy fails the filtered ping with HTTP 503 so adoption replaces it
even if the driver died between drain and stop. A dead or
unreachable proxy may only disconnect the client. A stalled window queue
invalidates its link: a dialog that is up says that its request ended, and a
card goes.

The notices command drains the last 16 in-memory messages as a
`notices` array with `version` and `accepted`. It does not claim a hold.
Approval replies carry `version`, `accepted` and nullable `held`. A question carries
a random ID, the configured environment, image, target name or ID,
requested command and entrypoint arrays, proxy-generated descriptions
of risky fields, `age` in seconds and a `waiting` flag for the requester. The first list claims the question for that connection.
A link should poll within the 30-second idle timeout. One hold may exist
at a time, with at least five seconds between admissions and a deadline of ten
minutes, later for one that is read. A second question is refused with the pending ID and subject.
After explicit denial the peer UID waits five seconds. Repeated denials
double the wait up to five minutes. Approval resets it. Up to 256 UIDs
share this in-memory policy.

A live CLI or Compose connection waits for the decision. For docker-py
and Testcontainers user agents, respond after 45 seconds with retry
instructions, before a typical 60-second timeout. The header only selects
the wait. On early reply or client disconnect release the request body and
keep the question with its hash. The window shows the time left and whether the
client is waiting. The native link must remain live. A denial, timeout,
drain or loss of the claiming link grants nothing.

If the requester has gone, approval allows one matching retry within ten
minutes. The in-memory key binds environment, peer UID and GID from
SO_PEERCRED, method, path, query, canonical JSON and prepared values
including resolved IDs, excluding the proxy's random creation stamp.
Sort query pairs and object keys recursively for hashing. Array order
remains significant. Forwarding still checks the original prepared body.
Changing the request requires another decision. Consume the retry under
the hold lock and recheck policy before forwarding. Processes sharing
the same Unix identity and exact request can consume that retry.
The cache holds 128 approvals, evicting the oldest first. Restart clears it.

The same verified link checks a bind batch before admitting a held
request. A bind result belongs to the link and probe ID that requested it.
A missing or rejected result stops the request. The refusal says whether
the check found against it, ran out of time or lost its link, or that the
proxy is stopping. The proxy checks again
after a hold, including for a one-time retry. A remembered approval writes
only the folders offered by the host for that claim after the sidecar
accepts the answer. Pre-approval errors sent back to the guest do not
name the resolved Windows path.

## Verification and limits

Run `./scripts/docker-proxy-test.ps1` from PowerShell against Docker Desktop.
The harness mounts the standalone test executable, builds the guest image
from its recipe and scopes cleanup to this run. It also takes a Compose project
with two networks, a published port, a healthcheck and ten volumes through
its life (`scripts/env-compose.test.sh`), as the environment acceptance run
does. It does not change the Desktop backend. Run `./scripts/docker-proxy-build-test.ps1` for the pinned
Docker CLI 29.10.2 image with buildx 0.39.1 and Compose 5.8.1. It
builds scratch images, exports files locally, pulls from a temporary
registry on VM loopback, refuses foreign load and import targets, checks tag ownership,
ID deletion and notices, and verifies
the refusal of a foreign tag, host networking and build history. Its registry also
fails some pulls, before the stream and within it. It saves images, pulled and
built, removes them, loads the archives, saves them again and runs a container from
one. An image This PC has is loaded under a second name and must not be saved.
Release still requires WSL 2 and Docker VMM coverage, lifecycle checks
and integrated tests with both providers. See the [end-to-end tests](../testing.md).
