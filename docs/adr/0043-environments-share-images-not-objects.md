# ADR-0043: Environments share the engine's images, not its objects, and read host folders by grant

- **Status:** Accepted, amended 2026-12-28 (an environment can export the images it
  owns) and by [ADR-0051](0051-files-between-an-environment-and-this-pc.md) (a file
  reaches Downloads on the person's yes)
- **Date:** 2026-12-18

## Context

[ADR-0039](0039-docker-environments.md) keeps some work sessions off the
host's file system and OS, and [ADR-0040](0040-one-window-for-all-targets.md)
puts a filtering [Docker API proxy](../architecture/docker-proxy.md) between
each environment and the shared Docker Desktop engine (B15).

A project's ordinary loop in an environment, its local checks and tests built
on `docker` and `docker compose`, asks of the proxy:

- to run an image that This PC has built, under its tag, though the environment
  may neither rebuild nor pull over it;
- `docker volume rm -f` on a missing volume to succeed;
- `--network container:<x>` for the environment's own container;
- a publish on `0.0.0.0` to work;
- a published port to be reached from the guest;
- the services the project needs, started from This PC, to be reachable.

Three directions were weighed:

- **A.** Give environments the raw engine socket.
- **B.** Keep the proxy, keep the PC boundary strict and open the rest of
  the engine.
- **C.** Keep a closed policy and fix only clear bugs.

Independent reviews weighed them.

**What the reviews found and was then checked:**

- **A gives the PC away without anyone meaning to.** The engine shares
  folders of This PC with containers: on Docker VMM those it was set to share,
  which can hold projects and parts of the user's profile; on WSL 2 every
  drive. A raw-socket client can bind one of those read-write and plant a Git
  or Claude Code hook that runs on the host. It can also mount another
  environment's volume and read that environment's CLI credentials.
- **Nobody needs to want harm.** Compose files, Makefiles, Testcontainers
  and dependencies issue engine requests the session never reviewed
  (what [ADR-0039](0039-docker-environments.md)'s guard could not see).
- **B's "use This PC's ordinary containers" also crosses the PC boundary.**
  Exec into a host container is held only when the container is privileged.
  A container on This PC often has a host folder bound read-write, a build
  container its checkout among them. So an exec writes host files without any
  bind crossing the proxy.
- **The proxy already allows running and `FROM` of any image.** Creating a
  container resolves an existing image without checking its owner. Only
  writing a name (pull, build, tag, load or import) needs the name to be
  free or the environment's own, so a refusal to run one comes from an
  implicit build or pull.
- **An allowlist the sidecar checks by path prefix cannot see Windows
  junctions.** A folder of projects also holds secrets: the account folders
  of test builds and the projects' `.env` files.

## Decision

The environment's boundary stays what it created. The shared engine is
shared for images and network services, not for objects. Host files are
reached only through folders the operator grants.

**Allowed without a question**

- Objects the environment created, work binds under its projects folder,
  and exec, logs and removal of its own containers.
- Running and `FROM` of any image on the engine.
- Building, tagging, pulling, loading and importing under a name that is
  free or that the environment owns. The proxy's tag receipts define
  ownership: a tag the environment wrote through its proxy is its own.
- `network_mode: container:<x>` when `<x>` resolves to a container the
  environment owns and that is not on the host network.
- `docker volume rm -f` of a volume that is missing or not the
  environment's returns success, as Docker does for a missing volume: the
  proxy deletes nothing it cannot prove is the environment's. A real failure on an owned volume, such as "in use",
  still fails.
- Publishing a port on loopback. An empty host address or `0.0.0.0` becomes
  `127.0.0.1`. The guest reaches published ports, its own and This PC's, at
  `host.docker.internal:<port>`.
- Read-only binds of folders on the environment's host-read list in
  Settings, which is empty by default.

**Held for the operator ("Review held Docker request")**

- Any other host bind. Read-only approvals can be remembered, which adds
  the folder to the environment's host-read list. Read-write approvals are
  never remembered.
- Publishing on a non-loopback address.
- Connecting one of the environment's own containers to a This PC network,
  so it reaches This PC's services by container name. The approval is
  remembered for that network in that environment. The environment still
  cannot create, remove, prune or change that network, or disconnect other
  containers from it. Networks of other environments, networks with Tonarius's
  labels and the host network stay refused.
- Privileged containers, devices, added capabilities and host namespaces.

**Refused**

- Exec, attach, archive, stop, kill, rename, removal, `volumes-from`,
  `container:` and volume mounts aimed at containers and volumes the
  environment did not create. This covers This PC's objects and other
  environments'.
- Anything carrying `tonarius-*` labels. Tonarius's own
  objects are matched by label, not by name.
- Writing a tag the environment does not own. A project gives its
  environment builds their own names, for example with a name prefix.
- Engine-wide prune, push, commit and the raw socket.

**Host reads**

- The Windows host core, not the sidecar, decides a host path. It resolves
  junctions and links to the real path before matching it against the
  host-read list or showing it for approval.
- Some paths are refused even inside a granted folder: drive roots, the
  user profile, Tonarius's data folder and every account folder, the test
  build's `test-build/accounts` included.
- A `.env` file inside a granted project folder can be read. Granting the
  folder accepts that. So can a file a hard link inside the folder points
  to; a file bind whose file has more than one link is refused.
- A container Docker restarts itself (a restart policy, a daemon or Docker
  Desktop restart) skips the host's recheck of its bind paths. A guest
  cannot change them, since writable binds may not overlap; a process on
  the PC still can.

**Where this lives:** the [proxy](../architecture/docker-proxy.md)
(`src-tauri/crates/docker-proxy/src/`) for the engine rules, the host core
and Settings for the host-read list and the path resolution.

## Consequences

**Easier**

- A project's checks and tests run in an environment once the project names
  its own images. A project reaches This PC's services over
  published ports, or by name after its container joins a granted This PC
  network.
- Host files stay out of reach unless the operator grants a folder.

**Harder**

- **No shared objects beyond a network join.** An environment cannot reuse
  This PC's containers or volumes, or overwrite This PC's tags. A project
  that hard-codes Docker names needs a per-host prefix.
- **A joined network works both ways.** The environment's container sees
  every service on it, unpublished ones included, and This PC's containers
  on it can reach the environment's container.
- **Reads can leave the machine.** A granted folder is readable by every
  session in that environment, and the environment has internet access.
- **Foreign names stay taken.** Creating a volume or container under a
  name another client holds fails, which shows that the name exists.
- **Older bindings and daemon restarts.** Containers created before this
  decision keep their port bindings until they are recreated. A container
  that shares an owned container's network and is restarted by the daemon
  under a restart policy is not rechecked by the proxy.
- **Loopback inside the guest.** `127.0.0.1` in the guest is the guest's
  own loopback, so tooling that dials it needs `host.docker.internal`. A
  forwarder inside the guest would be separate work.

**Owed**

- Proxy changes and their tests: the `rm -f` semantics, `container:` for
  owned targets, the loopback rewrite and the publish hold, the held and
  remembered join of a This PC network, finding why
  `0.0.0.0` failed at the engine, and refusals of foreign objects where they
  are not already enforced.
- The host-read list in Settings, host-side path resolution, the
  always-refused paths, and remembering of read-only approvals.
- Updates to [threat model](../security/threat-model/b8-docker-engine.md) boundary B8, the
  proxy architecture and the user guide ("Docker commands in an
  environment").

**Not chosen**

- The raw socket (A).
- Transparent per-environment renaming of tags, which would rewrite names
  in every engine response.

A separate engine per environment, such as rootless Podman, remains the
route to full isolation without names to coordinate.

## Amendment, 2026-12-28: an environment can export the images it owns

`docker save` was refused, though the proxy's own answers recommended it as the way
to move an image.

**Decision.** An environment can export an image it owns, by the tag receipts this
ADR defines. An image it does not own is refused by its name as if it were missing.
An image the environment built on a foreign one is its own, and is exported whole.
The proxy does not look for foreign layers in it.

**Consequences.** Sharing images now includes all that is in them. The export of an
image built on a foreign one holds that image's layers, files deleted by later layers
among them, and its history with the build arguments. Where the build keeps the
foreign image's ID, that ID can be exported too, and on the containerd store the
export also holds the build attestations and the variants for other platforms. An
attestation made with provenance `mode=max` holds the whole Dockerfile.

This is accepted, since running and `FROM` of any image were allowed already. The
files of the image itself were readable before, and so was its history. What is new
is in the [threat model](../security/threat-model/accepted-risks.md). Leaving the
attestations out was not chosen: it would change the ID of every image saved with
one and drop the image's own signatures. Secrets do not belong in build arguments,
layers or Dockerfiles of images on this engine.
