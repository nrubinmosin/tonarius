# B5. Core and window to account folders and project folders

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. Account folders,
project folders, settings, trust and sign-in. The other part of B5: [the
Library](b5-library.md).

The guest's first settings write defaults Codex trusted roots to its own
`/home/agent/projects`. This authorizes eligible, verified declarations in
projects placed there to run with Codex's hook permissions, as with a
trusted root chosen on This PC. The guest can clear the list. Subsequent
shared settings delivery preserves it. Host-supplied roots and the host's
automatic hook trust switch stay local. The window binds each roots
read and write to the selected core; a changed attachment invalidates
pending picker results. The existing hook eligibility checks still apply
to linked directories, project layers, and changed declarations.
A checkout in `/home/agent` enclosing `~/projects` is owned by the same guest
user who already controls its project configuration.

The guest core derives its private `tonarius/accounts` tree and Library source
from the engine-visible volume the driver supplies. It ignores saved
overrides in overview, editing, sync, and session launch.
The Library's held root open does not follow a link at the source. Guest
account enumeration holds the provider and account directories on the
volume without following links, ignoring unrelated names and vanished entries
without treating an inaccessible account as absent. Guest settings sync
records account identities, then reopens and checks the destination under
the usage hold and edit lock. Guest sync checks device, inode and Linux
`STATX_BTIME`. The provider-directory watch invalidates the snapshot on any
removal, move-out, or move-in, regardless of the event's spelling, even if a
replacement reused the inode within the same birth-time tick. Tonarius's create,
rename and delete invalidate outstanding snapshots under the edit lock.
Copies without verifiable continuity through admission fail with a
redacted status, including if the edit lock cannot be taken, birth time is
unavailable, the filesystem's notifications are not known to be local, or
the watch loses events. Each guest parent sync holds one destination at a time for bounded,
no-follow file reads and replacement. The copy is written to a private temporary
file in the held directory and flushed with no lock held. All of these checks
are then made again, and the file is renamed only if it is still the one written
and its text still the one wanted. An external rename after
admission can leave the admitted directory at a new name when the write
commits. Sync rejects multiply linked settings files. The native sync still
uses its existing path and link policy. Direct
project paths are checked on that core's OS. The folder browser lists
directories through a held Linux directory within the volume and refuses
parent traversal, symlinks along the walk and filesystem crossings. Each
call scans at most 16,385 entries and returns at most 128 names and 32 KiB.
Folder placement takes an absolute path on the receiving core and writes
the receiving core's settings under the Library pass lock. The selected
project path is a scope and receives no files. The widening command
checks the repository parent on that core outside the pass lock.
This is not protection from competing writes by the volume owner, who can
already change that core's files (R6).

The pane's Git lookup walks through held directories and reads `.git`,
`commondir`, and the registration's `gitdir` relative to held directories.
Each read is bounded and checks the file and volume through its handle.
For a CLI-reported worktree, the host compares the project named by
its marker with the saved project's held directory before opening the
registration. It checks the common directory and backlink's parent
against the held Git and checkout directories. The backlink names the
same `.git` marker read from that checkout.
The walk refuses symlinks, junctions and other reparse points, UNC paths,
mapped network drives, and volumes the existing viewer check recognizes
as network or automount filesystems. Unix filesystems outside that
detection can still be reached. Opening a derived path checks each
directory component again. The saved folder can be opened through a
link or share the user chose, which can delay the off-thread operation.
The desktop shell resolves a pathname after the directory check, so an
actor with write access to a component can race its resolution. Tests cover
foreign worktrees, forbidden registration targets, links in ancestors,
missing folders, files in place of directories, and UNC share spellings.

The viewer's Open folder action checks the file's parent using the held
local-directory walk in B2. Like the pane's folder action, it hands a
pathname to the platform file manager. An actor who can replace a path
component after the check can race the file manager's resolution. This
residual is accepted for the explicit Open folder gesture. The file reader
and modification check use held handles throughout their operations.
The file manager reads the folder's contents, and `desktop.ini` or `.lnk`
icon paths can contact a network host, as with the pane's folder action.

Open in editor also passes a pathname to a separate process. Tonarius holds
the parent and checked regular file through spawn, and the editor resolves
the pathname independently. An actor able to replace a path component can
race that resolution or change the file contents the editor processes.
This residual is accepted for an explicit click using the editor the
operator configured. The editor and its plugins handle the opened content.
The same command goes to a chat's CLI as `VISUAL`, for Ctrl+G (`editor.rs`
`for_chat`) on This PC. The program is named by the full path Tonarius
found for it on its own PATH or the operator gave, so a file of that name in
the project is not run. In an environment the setting is not used: `VISUAL` is
`/usr/bin/nano` there, a path only the image writes, and only where that file
is. A Claude Code settings file or a Codex account's `.env` that Tonarius cannot
read may set an editor of its own, so then Tonarius passes none. The chat's agent runs its commands with that variable
in their environment, which tells it nothing it could not read anyway. Tests:
`a_command_goes_by_its_full_path_and_splits_into_the_same_words_again`,
`golden_a_chat_is_given_the_editor_for_ctrl_g`,
`an_environment_has_its_images_editor_or_none`,
`an_editor_in_codexs_dotenv_is_left_alone`.
The editor command lives in the data folder and shares its trust with the
CLIs downloaded there. Startup repair establishes current ownership and
ACLs without vouching for the command or binaries written when others
could write there (F4).

The window's account settings editor
([ADR-0038](../../adr/0038-edit-cli-account-settings-in-tonarius.md)) derives one
fixed filename from the provider. It validates the account name and uses
`accounts::held_local_account` to open the account inside the configured
root. On Windows the editor requires a
fixed local drive and rejects UNC and mapped network roots before opening
them. It checks the volume of the held root. Resolving a root junction can
contact its target in order to check that it is local. On macOS the held
filesystem must be marked local and must not be automounted. On Linux
`fstatfs` checks the held filesystem against a denylist that includes
autofs, proc, sysfs, FUSE, and known network filesystem types. Linux
accepts unclassified filesystem types. The provider and account are opened without
following links or junctions, and the account's held identity must match
the selection. Settings files are opened relative to the held directory,
with symlinks, junctions, hard-linked files and non-regular entries refused.
Tests cover traversal, wrong identity, links and both providers' file selection.

The core holds the account against starts while saving and refuses an
account a Tonarius CLI process is using. The shared settings lock serializes
Tonarius's writes, account renames and deletions, and changes of the accounts
root. The revision covers contents, identity, and access metadata
and is checked before staging and immediately before rename. Windows uses
the staged file's handle to rename. Unix verifies the source identity by
handle and renames between held directory descriptors, with the source in a
private directory. A same-user process can still change either name after
the final checks (R3). The replacement preserves Unix owner, group, and
ordinary permission bits or Windows DACLs, with inherited-only DACLs left
to inherit. Unix saves refuse access metadata they cannot preserve and
report a directory sync failure after successful replacement separately.
External CLIs and editors can still race the final destination check. A
link put there in that interval cannot redirect the rename. Force covers
syntax alone. See the negative tests in `account_settings/editor.rs`.

The hooks list reads and saves `settings.json`, `config.toml` and Codex's
`hooks.json` through the same target, with the same refusals (test
`a_linked_hooks_file_is_neither_read_nor_written`). To mark a missing script
the core looks at a path taken from a hook's command, which may have come from
another account or an environment through Paste. It asks only for metadata of
a plain absolute path. On Windows it refuses UNC and device paths by their
text, any drive but a local fixed disk by its device name and type, and stops
at the first link or junction on the way, so that a listing
does not offer the user's credentials to a host the file names. On Unix a
network mount is not told apart: a lookup there may touch it, and the time
limit bounds the wait. The check and the lookup are apart, so a
same-user process can swap a folder between them (R3). Each lookup runs on
its own thread, 16 at once at most, and the listing stops waiting after a
second (tests in `account_settings/editor/hooks/script.rs`).

With automatic hook trust on, the working folder and source can qualify
through Codex's saved system and account decisions for the directory,
project root or repository root. A registered worktree with a local
`.codex` can use its main checkout's trust. Settings roots independently
qualify even if an account refusal is superseded by the launch override.
Both routes require the effective project layer to be trusted.
For Settings roots, the working directory must also be under a trusted
root except for the isolated chat case below. Tonarius checks
directory identity through held, plain directories and opens plain files
relative to those handles. It refuses links and reparse points in the walk.
Tonarius releases those handles before Codex loads its configuration. Each grant
binds the source key, including event and handler position, to a SHA-256 hash
of the normalized declaration. Codex can accept the same key and hash from an
identical replacement reached through a link at load time. A replacement with
different normalized content fails that comparison. A script named by an
unchanged command can still change independently. These are properties of
Codex's own declaration trust as well.

For a new `--worktree` chat, Tonarius checks the launch folder and hook source
in the trusted main checkout. Codex 0.177.4 uses that source's keys in the
worktree it creates, which can be outside the roots. Tonarius pins the main
checkout's resolved path and available filesystem identity with the grants.
Every chat resume with grants requires a known rollout directory matching
the requested folder and uses Codex's current-directory resume mode.
For Settings roots, an isolated chat may resume outside the roots only
in that account's saved worktree with a verified Git registration back
to the same trusted main checkout. Only redirected declarations from
trusted layers qualify. A pin without a verified checkout identity
cannot authorize the exception. Helpers never use it.

The account's saved trust remains Codex's input. A helper spawn returns a
bounded `skippedProjectHooks` result. Skipped handlers carry `event`,
`command` and `reason` for folder or source location, layer trust, a field
Tonarius does not know, the launch size limit or the session pin. Such a field's
name comes from the project's file, so the reason holds at most 64 characters
of it, with control and other unprintable characters escaped. A diagnostic carries only `reason`
when a path, file or declaration could not be inspected.
`skippedLibraryHooks` carries the name of a hook ticked for the session's own
account and why it does not run, in fixed words of Tonarius's with no path and
nothing of the script (test `what_an_agent_reads_of_a_skipped_hook_has_no_path`).
An authorized `tonarius_session_get` can show later skips in the session's settings.
Tonarius submits that text only as result data. It leaves declarations behind
links unread and refuses a whole hook file when a known event is malformed.
Tests cover sibling prefixes, nested repositories, registered worktree
redirects, escaping links, linked roots, Windows case and separator variants,
and refused verbatim, share and trailing-dot paths. The Windows alias test
also exercises 8.3 names on volumes that assign them.

| STRIDE | Threat | Status |
| --- | --- | --- |
| T, I | Configuration delivery transfers login or trust state or overwrites the wrong account | **Implemented.** Guest parent sync checks held account identity and continuity under the settings edit lock and takes the Codex usage hold. [B5-S1, with a residual](#b5-s1-delivery-and-renames-of-account-settings) |
| T, S | A new account's first sign-in runs on another folder: the accounts root (a link) retargeted, or another folder put at the account's name, between the create and the login, or a live login of the same name on another folder attached to | mitigated: `create_account` makes the folder through the provider's held handle and answers its identity on the drive (`CreatedAccount`); the login carries it (`accountId`), the core starts the CLI only while the folder at that path is still that one (`still_the_account`), and attaches only to a live session whose own folder had that identity as it started (`pty::spawn` `same_account`, `accounts::folder_identity`). Residual, accepted (R10): the CLI opens the folder by path after the check, and a same-user process can retarget the root in that window; it already reaches every account folder (R3). |
| T, D | An account's deletion is led elsewhere: its provider's folder or its own planted as a link or junction, a mount inside it, or the folder swapped between the question and the yes | mitigated: the folder is held to `boundary::account_in` first (neither the provider's folder nor the account's a link or junction, and the account inside the accounts root once both are resolved). [B5-S2, with residuals, R6 among them](#b5-s2-deleting-an-accounts-folder) |
| T | Tonarius deletes a worktree it should not, or one a session or helper is in | **closed** ([ADR-0030](../../adr/0030-scope-of-the-native-window.md)): Tonarius creates, inspects and removes no worktree; no chat's delete, helper's delete or sweep touches one, and `tonarius_session_spawn` and `tonarius_session_delete` refuse the `worktree` and `dropWorktree` arguments (`mcp/args.rs` `worktree_instead`). [B5-S3, with a residual (R13)](#b5-s3-worktrees-are-only-read) |
| T, D | A temporary folder's deletion takes what is not one: a folder of the person's with such a name, one put at its path, what a link or junction in it or on the way to it leads to, or one that something still uses; or an agent writes the record so that another folder is offered | mitigated (`temp_folders.rs`, `held.rs`): only a folder whose identity is on record, at its recorded parent, and only on a person's click that showed the path. [B5-S9, with residuals](#b5-s9-temporary-folders) |
| I | OAuth refresh exposes tokens | fixed (F5); errors are logged without token values |
| T, E | The settings sync copies one Codex account's hook trust (`hooks.state`: each reviewed hook's source and hash, 0.169.0) into every other, so hooks nobody there reviewed run there, and drops the account's own | **fixed** (F16): the sync keeps the child's `hooks.state` and never writes the parent's, as it keeps its trusted `projects`; the hooks themselves, taste, still travel; the child's kept tables go under headers of their own whatever form it wrote them in, and the copy is parsed before it is written (`account_settings/sync.rs` `CODEX_KEEP_UNDER`, `headed`; test `a_sync_keeps_each_accounts_own_hook_trust`) |
| T, E, I | The list of a Claude Code account's trusted folders, or taking one back, writes outside the account, widens what it trusts, hides a trust, or looks where the config leads | mitigated: the account is an `AccountPath`; `claude_untrust_folder` takes a name of the list as text, opens no path by it and can only remove that entry's mark (`claude/trust.rs`), under the CLI's lock and never through a link (`claude/config.rs` `edit`). [B5-S4, with a residual](#b5-s4-taking-back-a-trusted-folder) |
| T, D | A refused refresh wipes a login that still works: the tokens blanked over a newer one a CLI or a login saved meanwhile, over a refusal that was no verdict on the token, or after the locks went stale mid-exchange and a CLI rotated the token; or a sign-out leaves the file half written | mitigated: Tonarius blanks `.credentials.json`'s tokens, as Claude Code does, only on a 400 or 401 `invalid_grant` not marked `account_on_hold` (as a string or an object `error`, `claude/oauth.rs` `refusal`). [B5-S5, with a residual](#b5-s5-signing-out-on-a-refused-refresh) |
| T, E | Another OS user who can write an account folder steers its CLI: its config (`settings.json`, `config.toml`), its credentials, its hooks and skills, or Codex's `cap_sid`, which names the capability SIDs its Windows sandbox grants itself on each writable folder and is reused unchecked (0.167.0, [cli-compatibility](../../cli-compatibility.md)), so a SID of theirs written there is granted Modify on what the chat's sandbox may write | **precondition, not mitigated by Tonarius**: the account folders, and the accounts root above them, must be writable by this user alone. They are the CLIs' own, not Tonarius's data folder: Tonarius neither makes them private nor checks their ACL, and reads no `cap_sid`. Where another user can write them, they hold that CLI whatever Tonarius does |
| I, D | A folder check reads files a project controls or is held up by the folder: the new-chat dialog's look ahead of Create (`chat_folder_check`), every chat start and every spawn (`pty/folder.rs`) | mitigated: the folder must be an absolute plain path (`AbsPath`, boundary.rs) before anything is looked at, a spawn's named one at the MCP edge before its arguments are read, where one whose text names a network share is refused too (`mcp/dispatch.rs` `folder_arg`, `boundary.rs` `agent_folder`, B5). [B5-S6, with a residual](#b5-s6-folder-checks-ahead-of-a-start) |
| D | Reading what an account's and a project's Claude Code settings say holds a start up: the new-chat dialog's defaults (`claude_defaults`, `claude/defaults.rs` `resolve`, `read_settings`), a helper's spawn and `tonarius_account_get` (`claude/defaults.rs` `flags`), and every Claude Code chat's and helper's start (`pty/start.rs` `claude_settings_dirs`, for `permissions.additionalDirectories`) read the account's `settings.json` and the project's `.claude/settings.json` and `settings.local.json` | mitigated. [B5-S7, with a residual](#b5-s7-reading-settings-files) |
| I, D | A Codex project steers the core's auto-compaction estimate to a catalog at a relative path, share or device | mitigated: the chat mirror reads catalog settings from the system, account, trusted project and managed layers (`codex/config.rs` `compaction`). The helper takes the app-server's merged config (`codex/snapshot.rs` `compaction`). It refuses relative paths, share and device spellings before opening the catalog (`codex/compact.rs` `local_catalog_path`). The bounded settings reader supplies catalog data, and the pane's context meter tooltip shows only a derived estimate. Tests: `the_project_catalog_needs_codex_trust`, `catalog_paths_refuse_share_and_device_prefixes_before_a_read`, `the_config_stack_and_the_catalog_are_read_where_codex_reads_them`. A local filename can still lead through a link, as for settings files ([B5-S7](#b5-s7-reading-settings-files)) |
| S, T, E | Inherited Git overrides or a project's Git config steer the core's worktree classification or start a program as the core | mitigated (`checkout.rs`): the executable comes from an absolute `PATH` entry. The core scrubs inherited Git overrides and runs `check-ignore` with explicit worktree and Git directory arguments. [B5-S8, with a residual (R13)](#b5-s8-git-run-for-worktree-classification) |

## Evidence

Each text goes on where its table row stops.

### B5-S1. Delivery and renames of account settings

Startup sync takes the guest maintenance admission guard. Paste reuses the
checked editor save, refuses an unconfirmed guest helper exit for both
providers, and requires idle for Codex. It compares all TOML comment tokens
before and after merging and refuses if any would be lost. See B2 and B10.
Only a confirmed move on This PC changes shared rules on rename. The question
covers both names and rules already on the destination. The window checks the
revision again before a guest rename. The native writer checks a revision
covering the approved names, blocked accounts and Library settings. A guest
receives no selector decision. The window uses only the approved names after
the bound guest rename succeeds. The two writes are separate. Failure of the
native move leaves the guest rename in place and raises a notice.

Tests include `selector_choice_is_bound_to_both_names_and_the_current_rules`
and
`failed_shared_move_still_follows_the_guest_folder_and_warns_after_panel_close`.

### B5-S2. Deleting an account's folder

Then, under the library's lock, the accounts root in Settings is checked to be
the one the deletion started from, and the folder is removed through handles
(`held::Dir::remove_tree`, `accounts.rs` `remove_account_dir`): the root
opened as it leads (a link of the person's choosing), the provider's folder
and the account's opened relative to it as themselves (on Windows any reparse
point, not only a link, is refused; on Unix `O_NOFOLLOW`, and both on the
root's device), the account's emptied relative to its own handle (a link or
junction inside removed as itself, never followed; on Unix the whole tree is
checked first and a folder on another device refuses removal before anything
goes; Linux also checks mount IDs on held directories, including same-device
bind mounts) and then removed.

The native window's Delete... names the folder by path and identity on its
drive (`account_identity`: volume serial and file id, or device and inode,
reached through the same handles), and its yes removes only the folder whose
handle has that identity (`delete_account_checked`): one made again at the
name is refused with nothing deleted. On Windows the account's folder is held
without delete sharing, so it is neither renamed nor deleted by anyone else
while it is emptied.

Tests: `a_deletion_goes_through_no_link`,
`a_deletion_takes_only_the_folder_asked_about` (a folder made again between
question and yes; a junction or symlink and a read-only file inside),
`held::tests::a_tree_goes_as_held_and_no_further`,
`held::tests::another_device_is_not_removed_into` (the device decision; no
mount is made in a test), `a_root_changed_under_the_lock_deletes_nothing` (the
root looked up again under the lock).

Residuals: on macOS a mount is found by its device (`st_dev`) alone, so a
same-device mount can still lead deletion into the mounted tree; on Unix,
between the last look at the emptied folder's name and its `rmdir`, another
empty folder put at the name goes instead and the emptied one stays (R6); a
change of the accounts root in Settings is not itself under the library's
lock, so one made after the recheck changes the settings but not which folder
goes

### B5-S3. Worktrees are only read

What Claude Code makes under `<folder>/.claude/worktrees` and Codex under
`<CODEX_HOME>/worktrees` is the user's. Tonarius only reads there:
`checkout::project_of` and `root_of` read a `.git` file and run `git
check-ignore` to tell which project a session's folder belongs to (no write,
nothing deleted), and a chat's Git worktree box is a flag to the CLI
(`--worktree`), for a folder in a git repository only. An existing worktree is
classified only after bounded, no-follow reads verify its Git registration and
check each path component on a plain absolute path (`checkout.rs`
`registered_repo_of_linked`, B5). The Git subprocess and its residual are
covered in [B5-S8](#b5-s8-git-run-for-worktree-classification) (R13)

### B5-S4. Taking back a trusted folder

A config that will not read is an error, never an empty list. What decides
whether another folder keeps one trusted (`claude/trust/rule.rs`), for the
list and for New chat, is looked at only where its text is a plain path on a
disk of this machine, link by link from the drive down, so a name in the
config, a link on the way, a `.git` that is a link, the pointer in a `.git`
file and the `commondir` it leads to cannot lead to a share or a mapped drive;
there, and wherever Tonarius is not sure, the answer is that it is not known,
never that Claude Code will ask. An answer takes 3 seconds at most.

Tests: `a_trust_taken_back_takes_the_one_mark_and_nothing_else`,
`a_config_that_will_not_read_is_no_empty_list`,
`a_trust_is_not_taken_back_through_a_link`,
`a_name_the_cli_does_not_use_is_told_from_one_not_looked_at`,
`what_leads_to_another_machine_is_not_looked_at`,
`another_spelling_of_a_marked_folder_is_not_known`,
`a_look_that_hangs_holds_up_no_answer`.

Residual: another trusted folder can leave one trusted after its mark is gone,
which the list says (`without`); a folder replaced by a link between the check
and the look is followed, by someone who can write in a project the person
trusts

### B5-S5. Signing out on a refused refresh

It does so under the CLI's two locks, only if the refusal came back within 30
s of reaching for them (half their 60 s stale window; the exchange's own
deadline is 20 s, `SIGN_OUT_WITHIN`, `EXCHANGE_DEADLINE`), and only if the
file re-read there still holds the refused token; every other field is kept,
and the file is replaced through a private temp file and a rename only, never
written in place (`sign_out`): a rename refused leaves the file as it was.

Tests: `a_refusal_through_refresh_signs_out_only_while_sure` (the production
refusal arm: blanked; a newer token left alone; a refused rename leaves the
file and posts the token no more; a late refusal touches nothing),
`a_refused_token_still_on_disk_is_blanked_and_nothing_else`,
`only_a_bad_grant_is_a_sign_out`.

Residual: a writer that ignores the locks between the re-read and the rename
is overwritten, as with a renewal

### B5-S6. Folder checks ahead of a start

The check opens no file and runs no git, it only asks whether the folder is
one and whether it or a folder above it has a `.git` (`folder_check`,
`in_git_repository`); the dialog's look runs off the window's thread; what
goes back is a refusal or whether the folder is in git, no file content.

Tests: `mcp/dispatch.rs` `a_spawn_s_folder_is_typed_before_anything_is_made`,
`an_omitted_folder_is_held_as_a_named_one`, `pty/folder.rs`
`a_folder_that_is_not_there_is_refused`,
`a_worktree_needs_a_git_repository_and_is_offered_only_in_one`.

**Residual**: a folder on a network share that does not answer (the person's,
or a drive letter mapped to one) holds the look with no deadline; off the
window's thread, it holds only that dialog's answer (Create waits), that start
or that spawn

### B5-S7. Reading settings files

Each, and the managed settings file, its managed drop-ins, the account's
`settings.json` for the model restrictions (`claude/models.rs`
`restrictions_in`) an account's settings file the settings sync copies
(`account_settings/sync.rs`), and every Codex `config.toml` read through
`codex/config.rs` `read` (the sync's child, the new-chat defaults' and a
session's server layers, the project's among them) and Codex's `rules/*.rules`
beside them (`codex/rules.rs`, up to 256 entries and 1 MiB a folder, parsed
and never run, only whether one may allow told), is read by
`boundary::read_settings_file`: opened without waiting (`O_NONBLOCK` on Unix),
read only where the opened handle is a plain file, so a FIFO or a device at
the name, or one a link leads to, is refused at once, and no further than
`SETTINGS_MAX` (4 MiB, a real file being a few KB), a larger file refused
whole; for model and effort, a refused file says nothing, and New chat names
it as unread.

For permission mode, a refused file or a `permissions.defaultMode` that is no
plain word prevents Tonarius from applying Auto (`claude/defaults.rs`
`read_layers`). A link at the name is followed to a plain file, as Claude Code
follows it (a settings file kept with dotfiles is a link): it leads to nothing
the folder's writer could not put there as a file. The account and folder are
typed first: the window's as `AccountPath` and `AbsPath` (B2);
`tonarius_account_get`'s account is one Tonarius lists, picked by its name, and a
`folder` it names is an `AbsPath` checked at the MCP edge (a blank one is none
named); that folder, or the caller's own where none is named, is refused where a
spawn's is (Tonarius's data folder, the accounts, the Library), before any CLI
settings file is read, though a link in the folder is still resolved as it is looked at
(`mcp/dispatch.rs` `folder_arg`, `agents/admission.rs` `refuse_tonarius`).

On Windows a folder either tool is named whose text names a network share, in
any spelling (`\\server\share`, `//server/share`, `\\?\UNC\…`, `\\.\UNC\…`;
`boundary.rs` `agent_folder`, `share_host`), is refused, with word to map it
to a drive letter: looking at it, Tonarius would connect, as the user, to an SMB
host the caller named, and Windows would offer that host the user's NTLM
credentials. A spawn naming no folder can look for a worktree at its caller's
shell folder (`agents/spawn/folder.rs` `caller_worktree`).

The shell folder is looked at only as a plain absolute path on a share its
caller's folder is already on, or on a local path, and is taken for none
otherwise (`boundary.rs` `derived_ok`: no device or verbatim form,
`\\?\GLOBALROOT\…`, `\\.\…` and `\??\…` among them, no relative path or `..`
part, then `foreign_share`); so are a helper's saved cwd as it is taken back
after a restart (`background/persist.rs` `home_of`, which then takes the
helper's folder) and a Codex rollout's cwd (`codex/session/rollouts.rs`
`in_folder`); a caller's shell folder in a folder of Tonarius's own (data, accounts, Library) is
none too, before its `.git` is read, and where it lies in the caller's own worktree
the call is refused; a link that leads it to a share is not followed (`checkout.rs` `followed`); a spawn refuses those folders before it reads the folder's
`.git`, and the repository that file leads to after. Of an account only the `.git` of a folder at a
Codex worktree's exact place is read first; a spawn started afresh after
a restart holds a kept folder other than the caller's own to `agent_folder`
again, its caller told why (`agents/spawn/settle.rs` `named_folder_holds`).

An existing linked worktree must also pass registration checks, which refuse
UNC paths before opening any marker. A drive letter mapped to a share is
taken: the person mapped it. The window's own folders, the person's choice,
are not held to this.

**Residual**: the check is of the text; a link inside an accepted folder (a
symlink or junction such as `sub`, `.claude\settings.json` or `.codex` leading
to `\\host\…`) is followed by `refuse_tonarius`'s resolve and by the settings
reads. That is within the project writer's reach, which is the project's
(ADR-0030), and the CLI started there follows the same link. What it and a
spawn take of a Codex config's `model` (`codex/defaults.rs` `flags`) goes on
only as a model id, at most 256 ASCII letters, digits and `-._:/@+`
(`model_id`), else as none, so a project's file does not come back as text.

Tests: `mcp/dispatch.rs`
`an_account_s_folder_is_typed_before_anything_is_read`,
`a_folder_on_a_network_share_is_refused_by_both_tools` (Windows),
`an_omitted_folder_is_held_as_a_named_one`, `boundary.rs`
`a_share_and_its_host_are_told_by_the_text`, `checkout.rs`
`a_worktree_pointing_at_a_share_leads_to_no_repository` (Windows),
`a_worktree_s_repository_is_taken_only_as_a_plain_path`, `boundary.rs`
`a_derived_path_is_looked_at_only_as_a_plain_one`, `background/events.rs`
`where_a_helper_works_does_not_follow_its_shell`, `agents/spawn/settle.rs`
`a_kept_folder_no_agent_may_name_is_refused_on_the_restart`,
`codex/defaults.rs` `flags_pass_on_a_model_only_as_a_model_id`, `boundary.rs`
`a_settings_file_is_read_only_as_a_plain_file_within_its_cap`,
`a_fifo_in_a_settings_file_s_place_holds_nothing_up` (Unix),
`claude/defaults.rs`
`a_project_settings_file_too_large_or_no_file_says_nothing`, `pty/start.rs`
`a_settings_file_too_large_or_no_file_adds_nothing_and_holds_no_start`,
`codex/config.rs`
`a_config_too_large_or_no_file_does_not_read_and_holds_nothing_up`.

Residual: Claude Code's own state files in the account (`.claude.json`,
`.credentials.json`, the model catalog) and the Codex lookup files read by
`read_or_empty` or the new-worktree role mirror are still read whole with
`read_to_string`, a link followed and, on Unix, a FIFO waited on; each holds
only the thread it runs on and writes nothing

### B5-S8. Git run for worktree classification

Tonarius builds that directory under its private core directory, with Tonarius's
config and an empty index and object directory. Only bounded data from the
checked common directory's `info/exclude` and the user's global excludes is
copied. Worktree `.gitignore` files supply per-directory rules. The query has
private home paths even on older Git and reads only Tonarius's config. A separate
global-only lookup parses checked copies of personal config files with Git's
include processing disabled. It follows bounded unconditional include edges
and skips repository-conditional targets. The lookup follows checked personal
exclude links outside the worktree. Relative settings and absolute paths below
the worktree are read without following links within the checkout. An empty
`GIT_ALLOW_PROTOCOL` and `GIT_NO_LAZY_FETCH=1` add defense in depth. A tracked
path in an ignored directory counts as ignored. An absent sparse `.gitignore`
from the index is not seen.

A repository override of `core.ignoreCase` can differ from Tonarius's platform
default. The query uses the user's global excludes in place of the
repository's core.excludesFile and any repository includes. Missing Git, an
error, stderr, a deadline, or indeterminate excludes fall back to the
checkout. The core sweeps private probe directories left by an earlier core
after acquiring its instance lock.

Tests compare the isolated and ordinary Git answers and verify that the
ordinary probe runs a fixture FSMonitor hook while the isolated probe does
not.

Residual: R13.

### B5-S9. Temporary folders

Tonarius makes these folders and can delete them with all they hold
([temporary folders](../../architecture/temporary-folders.md)). No MCP tool makes, lists or deletes
one; an admitted same-user process can call the core's commands, which gives it
no more than it has (R3).

- **Which folder.** A record counts only with a plain name and an absolute parent whose last
  name is one Tonarius gives (`tonarius-temp`, `tonarius-chats`); in an environment only with
  the one parent Tonarius uses there. One that names a share is passed over before the host is
  asked for anything. The folder at that parent must have the recorded identity: on Windows
  a file id that is given out once, elsewhere the inode with the time of birth, on the
  parent's device. Only a path with nothing at it counts as gone; anything else there, or an error,
  leaves the record and deletes nothing. The record is a private file in the data folder, where
  no helper of this PC may work.
- **Links.** The way to the parent is opened part by part from the drive, each as itself,
  so a link put there is refused. In the folder each entry is opened as itself: a link or
  junction is removed as such, a mount is refused.
- **Use.** Chats, sessions and helpers are compared by the identity of each folder from
  theirs upward, so one opened through another path counts. So are Tonarius's own folders as
  Settings has them at that moment: with the data folder, the accounts folder, a session's
  account or the Library in it, the folder stays, and so it does while the settings cannot be read.
  The window says with its chats that they are all there are, and the core refuses without
  that word: a list still loading, unread or read in part is not "no chats". While a
  deletion runs, no session starts in the folder. A program that works in it or runs
  from it, a file held open or a worktree elsewhere that belongs to a repository in it
  stops the deletion before anything goes, as far as
  [the look can tell](../../architecture/temporary-folders.md#programs-that-use-it).
- **What was shown.** The path the person saw has to be the folder's path still.
- **Replies of a guest** are held to shape and bounds (`TempFolders::plain`), and its
  folders are deleted by the guest's own core, never by this PC's.

Residuals: in an environment an agent runs as the user that owns the record, so it can
put another folder of `~/projects/tonarius-temp` on record, which it could delete itself; the
person is still shown the path. A program that opens a file after the look, or that the look does
not see (on Windows one whose own file is read-only), leaves the folder
deleted in part, which is said. On Linux files go from under a library that is loaded and no
longer open, and from under another user's process. A chat that is on another window's list alone and does not run
is not seen; its folder can be deleted, with its path shown. Nor is a session that passed
its look at the folder in the instant before the deletion began and does not run yet: it
then fails to start, or its program stops the deletion.

Tests: `temp_folders/tests.rs`, `held.rs` (`a_tree_with_a_mount_inside_is_left_whole`,
`a_folder_without_a_time_of_birth_has_no_lasting_identity`), `agents/admission.rs`
`helpers_work_in_temporary_folders_as_anywhere`, and in the window crate
`panels/tests/disk.rs` and `dialogs/tests/temp_folders.rs`.
