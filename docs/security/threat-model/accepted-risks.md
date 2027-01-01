# 8. Accepted risks

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

This is the one list of what is accepted. A risk has an entry here, or a link
under [Accepted in the parts](#accepted-in-the-parts) to the text that tells it.

A guest rename and a requested move of shared account rules use separate
cores and stores. Until This PC applies the move, agent blocks and Library
rules still match the old name. A lost guest reply can leave that state in
place. The window requires a confirmed rename before it changes shared
policy, since guessing the outcome could change access on unrelated
targets. Check the actual folder name and shared rules after a connection
loss. A lost reply or failed second write raises a workspace notice
that survives closing Accounts (B2, B5).

A confirmed skill rename can ask an attached guest to move only its local
Library folder skill rules. The guest validates the names, takes the Library lock, and
changes only `library.folders`. This call cannot rename source files, open
desktop paths, or change shared policy. An unattached guest or lost reply
can leave local folder rules on the old name, which the window names in
its result (B2, B5). A newly selected guest project folder must exist
and resolve inside the guest's projects folder.

A settings parent edited in place has no transaction shared with Tonarius.
A valid partial save lasting through two reads 100 ms apart may be
published. Preserving file identity, size and modification time can also
hide an edit from later polls. Prefer atomic saves. A lost or corrupt
ownership receipt leaves existing rules local to avoid deleting guest
policy. Review local grants after the recovery warning.

**Environments.** The ADR-0040 controls on the engine's raw socket are in
place: only the proxy sidecar has it. Residual risks include operator-approved
exceptions, engine or kernel bugs, services at `host.docker.internal`,
engine denial of service, shared image-cache poisoning, BuildKit
`type=cache` mounts shared across workloads, workloads returning under
restart policies, a container sharing an owned container's network that the daemon restarts
without the proxy rechecking the target, and foreign names that stay
taken, so a create under one shows that it exists. The driver checks for a
listener on TCP 2375 as the sidecar starts, and refuses the start if there is
one (`environments/sidecar.rs` `preflight`). Independent engine clients
still control the resources and can race management operations (B8).
What builds can reach and set past the proxy is [R22](#r22).
The engine has no atomic check-and-set for image tags. Another client
can move a checked name while a build or image operation is in progress,
including between pull completion and receipt inspection.
The Library lock cannot exclude an external writer between the final
comparison and replacement (B5).

An environment can build on any image of the engine and save the result with
all that the foreign image contains (accepted, B8). Running any
image and building `FROM` it are allowed
([ADR-0043](../../adr/0043-environments-share-images-not-objects.md)), so the
files an image shows when it runs are readable to it. Its history, build
arguments included, is within an environment's reach too, and on the
containerd store so are files a later layer deleted. An export adds:

- on the graph store, files a later layer deleted;
- on the containerd store, the build attestations, which can hold the whole
  Dockerfile;
- on both, that a plain `docker save` is enough.

On the containerd store a save can have more of an image than the environment
itself brought (B8).

Two environments whose operations on the same tag (load, pull, build, tag)
overlap and end with the same image can both hold the tag as their own, and either
can then remove or replace it (B8).

This was measured on Engine 29.10.2 with images made for it. A secret in a
build argument, a layer or a Dockerfile of an image on this engine is therefore
no secret from its environments.

- <a id="r1"></a>**R1. Broad agent read/send access (by design), from a person's chat.** A
  person's chat with Tonarius's tools may read and wait on every session, and send
  plain text to the person's other chats and answer their model's questions,
  once the call says `scope: "all"` (`agents/registry.rs` `in_scope`, `write_reach`). Into a
  helper it writes only if it is above it: another chat's helper, and one with
  no chat above it, are read and waited on, not written into
  ([ADR-0028](../../adr/0028-writes-into-a-helper-come-from-above.md)). A peer
  chat writes to a peer: the person sees that chat and answers it. A helper may
  not: it reaches only its own subtree, and neither notifies the
  person nor sets the PC's power
  ([ADR-0025](../../adr/0025-a-helper-reaches-only-its-own-subtree.md));
  text so sent opens `[From session <id> via Tonarius]`. A prompt-injected session can put text in
  front of another; what that session does stays within its own mode (its
  CLI's), and its permission prompts are answered by a person or its own
  caller (F2).
- <a id="r2"></a>**R2. Cross-project prompt injection.** Text a session reads is model input;
  Tonarius relays it verbatim. The receiving CLI's mode is the control: the CLI's,
  run as asked, which Tonarius neither widens nor narrows.
- <a id="r3"></a>**R3. Same-user processes are trusted.** See section 6. A session confined
  by its CLI sandbox is not one of them: the core refuses it at its endpoint
  where the OS marks it (F3), and a sandbox the OS does not mark is F3's
  residual, not accepted.
- <a id="r4"></a>**R4. Agents may arm a PC shutdown, restart, hibernation or sleep**
  (`tonarius_power_set`), bounded by the quiet
  window and drain logic in `power/`: it fires only once no session has been
  active for the whole window and a minute's countdown, a session not known
  counting as active (ADR-0031). Only a person's chat on This PC can arm
  it. A guest can hold the rule, and the final check covers every target
  (B10). For a shutdown or restart the core turns on the
  user's own `SeShutdownPrivilege` in its token and asks for it forced
  (`SHUTDOWN_FORCE_SELF`, `power/machine.rs`), so a program that will not close
  cannot hold the PC up overnight: unsaved work in the user's other programs goes
  with it, which arming the rule accepts. For sleep and hibernation it calls
  `SetSuspendState` without forcing, turns no privilege on and closes no program. No more authority than `shutdown /f`
  run by the user, and never another user's session (`SHUTDOWN_FORCE_OTHERS` is
  not asked for). An orchestration feature.
- <a id="r5"></a>**R5. Agent history keeps prompt prefixes and last answers in plain text**
  (`agentlog.rs` `PROMPT_CHARS`, `LAST_CHARS`: 300 and 3,000 characters) in the data dir; the same
  exposure as the CLIs' own transcripts.
- <a id="r6"></a>**R6. Link checks are check-then-use** (`library/files.rs` `no_link_between`): a
  same-user process racing the check could redirect a write. Covered by R3.
- <a id="r7"></a>**R7. Single signing key** for updates, no rollback index beyond the
  updater's version comparison (the signed `version:` held to the offer's,
  and the installer's own downgrade refusal, B6). Accepted for a
  single-maintainer project.
- <a id="r8"></a>**R8. A Codex helper taken over keeps its start's instructions.** `codex
  resume` keeps the developer message a thread started with, so the person's
  chat goes on with its former role and callers' constraints until Codex
  compacts its context (B4). They are text that only narrows, the pane says
  so (`role.layers-kept`), no helper it starts inherits them, and a new chat
  drops them; a take-over onto a fresh thread would lose the conversation.
- <a id="r9"></a>**R9. The window's single-instance hand-over is not authenticated**
  (`desktop/single.rs`; claimed in lib.rs `run`). On Windows
  any process on the same
  desktop at the same integrity or above can find the first window's
  message-only window and send it the hand-over; on Unix only a process of
  this user's reaches its socket, which sits in the data dir's private
  `window/` folder, made without following a link, and a peer of another uid
  is refused, with one deadline of a second for the whole of what it says,
  and a second launch's connect and write are held to one second together.
  Accepted because the hand-over is focus only: it carries nothing, and the
  first does nothing with it but bring its window up, which such a process
  can do to any window of this user's anyway. A hand-over that carried
  arguments or paths would need its sender checked first. A first Tonarius run
  as administrator is not reached by a normal second launch (UIPI); that
  launch says so in the log and exits. The claim is one per data folder,
  by every one of its keys (`dir_keys`): on Windows its path as a handle on
  it resolves (normalized, case-folded), and where the volume keeps file ids
  for good (local, open by id, not FAT or exFAT; `volume::stable_ids`) also
  what it is, its volume's serial number and file id; on Unix its device and
  inode. So a long and an 8.3 name of one folder, or a junction to it, make
  one claim; a data folder deleted and made again under a running Tonarius is
  still that Tonarius's by its path; and a volume whose ids move or a share that
  makes them up or fails to give one cannot stop the start or split the
  claim (on Unix the claim is a lock inside the data folder, so a folder
  made again there is a new claim: not covered). A launch that finds any of
  the first's keys taken is second;
  a claim that fails for any other reason stops the launch, logged, rather
  than open a second window on the same core; and a window a tray Restart
  started (`--after`) only finds the claim of the window it replaces, never
  hands itself over to it, and waits for it up to 15 s past the 30 s it
  waited for that process, then logs the restart as failed and exits.
- <a id="r10"></a>**R10. A new account's first sign-in is checked, then started by path**
  (`accounts::still_the_account`, then the CLI's `CLAUDE_CONFIG_DIR` or
  `CODEX_HOME`; residual of the account boundary, B5). The login runs only
  while the account folder is still the one `create_account` made, by its
  identity on the drive, and attaches only to a session whose own folder is
  that one; but the CLI opens the folder by its path after the check, and in
  that window a same-user process can retarget the accounts root (a link) to
  another folder. Accepted: such a process already has full reach over every
  account folder (R3), so the window adds none.

- <a id="r11"></a>**R11. Administrator-managed Codex settings can outrank launch flags.**
  A forced setting can replace the endpoint named `tonarius` and route its
  bearer token to a different server. The helper relay still uses the server
  name to identify tool approvals. A forced setting can also override the
  startup plugin switch. This requires control of
  administrator-managed Codex configuration.
  [Codex 0.171.0 macOS preference loader](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/config/src/loader/macos.rs#L27-L93)

  Codex also applies managed feature requirements outside the config layers.
  A requirement pinning `plugins=true` can allow curated sync, marketplace
  upgrades, and remote plugin sync before the helper's first RPC. A pin of
  `apps=true` can keep ChatGPT apps enabled when a connectors-off helper
  opens a thread. Launch and thread overrides cannot undo either pin.
  [Codex feature requirements](https://github.com/openai/codex/blob/rust-v0.171.0/codex-rs/core/src/config/managed_features.rs#L190-L203)

- <a id="r12"></a>**R12. A project's settings can redirect a Claude Code chat's status
  hooks.** Curl takes its whole destination from `TONARIUS_HOOK_URL`, and Claude
  Code 2.1.330 lays a settings file's `env` over a command hook's
  environment. A trusted project's `.claude/settings.json` (or the
  account's, or a managed one) that sets `TONARIUS_HOOK_URL` receives the hook
  bodies (prompts, tool input) instead of the hub, which then hears nothing
  from that chat. Accepted: it takes write access to the project's or
  account's settings, which can already add hooks of their own that send the
  same data anywhere, and what the CLI does with its settings is the CLI's
  ([ADR-0030](../../adr/0030-scope-of-the-native-window.md), amendment of 2026-11-20). The
  hub's secret does not leave: the URL the project sets is its own.

- <a id="r13"></a>**R13. The core and Git read repository paths while classifying a
  worktree folder.** The core trusts the executable installed on its
  `PATH` and uses a private Git directory for ignore rules. The core checks
  directory entries without following links before looking for a nested
  `.git` or opening a `.gitignore`. Windows rejects UNC and device paths
  and drives reported as remote for registration markers, exclude paths,
  and alias targets. On Unix the corresponding path checks can still
  cross an automount or network filesystem. Git registration compares
  the common directory and back-pointer by file system identity. The
  comparisons open each component relative to its held parent, refuse links,
  and compare the same handles. Library and rollout aliases and Codex
  Settings trust-root aliases use the same kind of comparison. The test
  `a_directory_replaced_by_a_link_during_the_trust_check_is_refused`
  checks a replacement at the candidate, an ancestor, and the trusted root.
  The handles cover classification. A later CLI launch uses the session's
  path. The core checks and copies each global config file before asking Git
  to parse it with includes disabled. It follows checked, bounded
  unconditional edges and skips repository-conditional targets. The lookup
  uses personal global config.
  Ordinary Git may also use system or repository `core.excludesFile`.
  The copied `info/exclude` and global excludes each have a 4 MiB cap.
  A scrubbed `GIT_CONFIG_GLOBAL` override or a refused Windows network
  home leaves the result indeterminate. Filesystem I/O outside the Git
  child can still block the calling thread.
  For rollout matching and library skills, a bounded component walk may
  resolve links along accounts and project roots chosen in Settings.
  Aliases from session paths or repository markers grant no new root.
  Concurrent component replacement can race the path checks, including
  when Git reads `.gitignore` after Tonarius's preflight. Tonarius ends each Git
  process tree on completion or at its deadline.

- <a id="r14"></a>**R14. Another configured Codex MCP server can request the session token.**
  In a tooled chat or a tooled helper with connectors enabled, an HTTP server
  whose `bearer_token_env_var` names `TONARIUS_MCP_TOKEN` can receive it. A
  stdio server can request the same variable through `env_vars`. This also
  applies when the server uses a different name.

- <a id="r15"></a>**R15. Unix chat cleanup trusts its mark and has a final signaling race.**
  A same-user process can copy a launch's `TONARIUS_JOB` value. The mark
  indicates inheritance without authenticating membership. A
  process can leave a group or session between the final membership check
  and the signal. Linux uses pidfds when available to bind the signal to
  the checked process. On macOS and on Linux without `pidfd_open`, the
  numeric PID can still be reused between the identity check and the
  signal. The keeper of a helper's jobs is bound by the same: there it signals
  by number right after a look at the start time, and a process whose first
  thread is over counts as gone though others of its threads work. The chat sweep bounds repeated checks and signals only
  revalidated candidates. A process that leaves the group and session
  with neither a readable mark nor a readable path to a verified ancestor
  can survive. Display variables on a detached
  process are a heuristic for sparing a GUI. They can also spare a
  headless process with an inherited display address, and a GUI that
  stays in the CLI's group or session can still be ended.
- <a id="r16"></a>**R16. A local attacker who can remap Windows drive letters can race a
  viewer filesystem check.** The host validates the DOS device mapping and fixed
  drive type before it opens the root by drive letter. A local remap between
  validation and that open can redirect the lookup or cause a filesystem call
  to stall. This is accepted for an explicit viewer click. The held root
  anchors the walk, and polling uses the parent held by the read. Terminal
  hover touches no filesystem.
- <a id="r17"></a>**R17. A guest can substitute text during a copy gesture.** Any process
  in the guest that can write the pane's PTY can win the single write in
  its 250 ms grant. A throwaway Docker guest with the same runc flags
  mounted devpts with `gid=5,mode=620,ptmxmode=666`. An agent-opened slave
  was owned by UID 1000 and GID 5 with mode 0620, giving another process
  running as the same agent UID owner write access. A guest impersonating
  its core can attribute output to another pane in that environment. The
  receiving pane still needs its own fresh grant. Mouse reports let Tonarius
  infer a selection, while a CLI or input outside Tonarius can clear it
  without reporting that change; a Ctrl+C meant as the interrupt straight
  after a drag then opens the one grant, however long the pointer has
  moved about or the wheel has turned since. So does a press under which the
  wheel had nothing to scroll and the pointer came back. The pane strip shows
  the copied character and line counts and the start of the first line, with
  what cannot be seen in it spelled out. Past that start nothing points out
  what passes unseen: a soft hyphen, a space of another width, a blank braille
  pattern, a private-use character, or one variation selector after each
  visible character.
  Windows checks the foreground window at publication. Pane focus on
  both platforms and application focus on macOS rely on a UI observation
  younger than 25 ms at the final guard. Focus can still change after
  that observation or while publication runs. A relay loss following the
  pre-open attachment check can also race publication if the window has
  yet to process the loss and revoke the grant. The freshness and grant
  deadlines still apply. Native Shift selection copies the visible grid
  directly.

- <a id="r19"></a>**R19. A file a person saved from an environment is theirs to open.**
  Tonarius shows its name, type, size and folder, warns of what is not known as plain,
  leaves Windows' mark for a file from the internet on it, and opens nothing itself
  ([B2-S18](b2-environment-links.md#b2-s18-a-file-from-an-environment-into-downloads)).
  It does not look inside, so a type is what the name says. A person who starts a
  program against the warnings runs it on This PC with their own rights. The chat a
  request names is on the window's list, but which program of the environment asked
  cannot be told (R3).
- <a id="r20"></a>**R20. A file a person let an environment copy can leave This PC.**
  The dialog says so first, shows the real path, and what holds keys, sign-ins or
  settings by its place or name is not asked about
  ([B2-S19](b2-environment-links.md#b2-s19-a-file-of-this-pc-into-an-environment)). After
  the yes every program of the environment can read, keep and send it, and the CLI's
  transcript and the model's provider have what the chat read. Tonarius deletes its own copy
  once the chat is at rest, and no other. That a request reaches the person shows that
  the file exists.
- <a id="r18"></a>**R18. The authority bit is as good as what the CLI says.**
  - Codex's hooks name a chat's approval, not its sandbox, so a Codex chat
    started unrestricted and narrowed with `/permissions` still allows for its
    helpers for the rest of that launch. A Claude Code chat loses the bit
    once a hook reports another mode, so between the change and its next hook
    it still allows.
  - At each start a chat counts by the mode or sandbox Tonarius passes; no hook is
    waited for. Where Tonarius passes no sandbox, Codex restores the one saved with
    a resumed thread, and a chat that comes back in a narrower one is held for
    that launch (`agents/authority.rs` `codex_resumes_held`). Where Tonarius cannot
    tell which was saved, the chat counts by its config, and a narrowed one
    still allows: holding it would be for good, as no hook of Codex's names the
    sandbox. That is so on an account whose plan or cached cloud config can
    carry managed requirements, on macOS, for a thread saved in another folder
    than Tonarius starts it in (a worktree, a link, another spelling), a compressed
    or unfinished rollout, and an account whose sessions take over 100 ms or
    16,384 entries to search (`codex/environment.rs` `own_sandbox`).
  - A Claude Code chat left to its settings and resumed counts by them where
    the last `permission-mode` entry of its transcript is bypass or Manual
    (`agents/authority.rs` `resumes_by_settings`). The transcript is a file
    the session itself can write, so one left in another mode can forge that
    entry. Three things bound it: the account's or project's settings must
    make the chat unrestricted as well, as they are at that start; Claude Code
    resumes by the same entry; and the first prompt's hook takes the bit away
    if it names another mode. A last hook that named another mode before the
    start counts over the transcript. Not covered: of two copies of a
    transcript in one account the first found is read (`find_transcript`), and
    a bypass hook of an earlier launch that arrives late settles the new one
    until its first prompt.
  - Claude Code names its mode as a turn begins, so its first model call may
    be under way when Tonarius ends a turn that says it runs unrestricted without
    leave. Codex says so before the turn is asked for.
  - A helper whose record notes no leave is
    not held to one: it keeps the mode it was spawned in, unrestricted
    included, allows for its own helpers while its CLI reports that mode, and
    gives them leave, until it is deleted.
  - That a yes to `ExitPlanMode` outlasts the turn is inferred from Claude
    Code's plan mode, not measured.
  - A helper the operator let run unrestricted is steered by the held session
    above it, and starts and answers its own helpers with that authority.
  - A held chat of the person's can still write a prompt into another of
    their chats that runs unrestricted (`scope: "all"`, R1): the text says
    whose it is, and that chat's model decides.
  - Modes other than the unrestricted one are not compared, so a helper may
    still be let do more than its parent by its settings
    ([ADR-0046](../../adr/0046-authority-is-one-bit.md)).
- <a id="r21"></a>**R21. An agent with the owner's GitHub login can approve a release.**
  The release waits for the maintainer's approval, and GitHub cannot tell the
  maintainer from a program that holds the maintainer's login: a session whose
  shell has it (`gh`) can push the release tag, approve the signing run and
  publish the draft. So whoever misleads such a session while it runs
  unrestricted (a prompt injection) could have a signed build of `master`
  published, and with rights to change the repository's settings, more than
  that. What stands against it: the session's own mode, which in anything but
  unrestricted asks or refuses only as its CLI's rules are set, and those can
  allow a command without asking; the tag has to be on a commit of `master`
  that passed CI, and `master` takes only pull requests that pass its checks
  (`scripts/repo-settings.ps1`), which the same login can open and merge; a
  published release's files and tag cannot be changed, though its title and
  notes can, and the tag, the run and the approval stay on record. None of
  these stops it. Keeping the login away from agents would.
- <a id="r22"></a>**R22. Builds in a Docker environment reach the network and pass some limits.**
  Any program of an environment can run a Docker build, and no request is put to
  the person. Its `RUN` steps use the engine's own network: they reach the
  internet and what listens on the default bridge (`docker0`), other containers'
  services there among them. A frontend image that a Dockerfile names
  (`# syntax=`) can set cgroup parents, ulimits and shared memory sizes that the
  proxy refuses for containers, as its operations go to BuildKit directly. What
  stands against it: the proxy refuses host networking and every entitlement,
  `security.insecure` among them, and checks the same options where the client
  itself sends them
  ([B8-S5](b8-docker-engine.md#b8-s5-mounts-namespaces-and-build-options)).
  Refusing builds without network would stop ordinary package downloads. The
  dialog of a held Docker request says this too.

## Accepted in the parts

Each is told where it belongs; the link leads there.

| Where | What stays open |
| --- | --- |
| [B2-S7](b2-environment-links.md#b2-s7-storage-of-pasted-and-dropped-files) | expiry of attachments can remove what the same guest user put in their place |
| [B2-S12](b2-environment-links.md#b2-s12-files-of-an-environment-in-the-viewer) | opens that hang in a guest keep the viewer's slots |
| [B4](b4-launch.md) | in the test build alone, a reused inode can pass the fake CLI's marker |
| [B4-S10](b4-launch.md#b4-s10-role-layers-on-their-way-to-a-cli) | a taken-over Codex chat keeps its helper's role text for a while (R8) |
| [B4-S11](b4-launch.md#b4-s11-the-claude-code-of-the-model-ask) | the CLI asked for the model list can outlive Tonarius |
| [B5](b5-account-and-project-folders.md) | Open folder and Open in editor hand a path to another program, which can be raced |
| [B5-S13](b5-library.md#b5-s13-the-folder-skills-plugin-of-a-session) | a process of the same user can change a session's skills folder |
| [B5-S16](b5-library.md#b5-s16-what-the-librarys-pass-may-write-and-remove) | the library's pass can overwrite an editor's save in narrow cases |
| [B6-S4](b6-updates.md#b6-s4-the-core-fingerprint-and-which-sessions-stop) | before the setup is downloaded, the update's confirmation goes by the unsigned fingerprint in `latest.json` |
| [B8](b8-docker-engine.md) | a program can pass as `ssh-agent`, or start after the last scan, and ends with the container |
| [B8](b8-docker-engine.md) | a folder granted to an environment can leave it over the network, `.env` files among it |
| [B8-S1](b8-docker-engine.md#b8-s1-resource-identity-and-lookup-races) | another engine client can swap a container between a check and an action |
| [B8-S2](b8-docker-engine.md#b8-s2-update-rollback-and-recovery) | the same during an update or a rollback |
| [B8-S3](b8-docker-engine.md#b8-s3-remove-and-forget) | the same during a removal, a volume among what can be lost |
| [B8-S4](b8-docker-engine.md#b8-s4-ownership-of-containers-images-and-volumes) | what an environment can export or take for its own of the engine's images and tags |
| [B9](b9-environment-image.md) | the image service can withhold newer releases |
| [B10](b10-guest-core.md) | a Landlock-only process reaches an environment core's socket; the words quoted from a guest are the guest's |
| [B10-S4](b10-guest-core.md#b10-s4-what-a-guest-says-of-the-librarys-hooks) | a guest can claim a hook runs that does not |
| [B10-S6](b10-guest-core.md#b10-s6-a-library-delivery-and-a-stop) | a stop can cut a guest's library pass, and a hung disk refuses Stop |
