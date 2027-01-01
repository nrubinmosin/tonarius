# B5. Core and window to account folders: the Library

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. The Library's
source, its copies in accounts, its hooks and the edits returned to it. The
other part of B5: [account and project
folders](b5-account-and-project-folders.md).

| STRIDE | Threat | Status |
| --- | --- | --- |
| T, E | Guest content reaches host prompts or writes outside the Library | **Partial.** The list tool brings labeled untrusted guest data into This PC agents’ context without a click. [B5-S9, with a residual](#b5-s9-guest-content-in-the-librarys-review) |
| T, E, I | An environment runs, receives, changes or removes a Library item that is only for This PC, or a rule of its own brings one back | **Mitigated** ([ADR-0047](../../adr/0047-where-library-entries-run.md)). `library_set_runs_on` is a shared operation: a guest core refuses it, no exchange message carries a place and no MCP tool changes one (`tonarius_library_list` and `tonarius_settings_get` read it). [B5-S10, with residuals, R6 among them](#b5-s10-items-that-run-only-on-this-pc) |
| T, I, D, E | An MCP Library key or path escapes its item, a stale proposal overwrites a newer edit, or an agent floods or spoofs Review | **Mitigated.** The exchange validates portable names, path components, links, sizes and the whole patched item under the Library lock. [B5-S11, with a residual](#b5-s11-mcp-proposals-and-accept-all) |
| S, T | An agent substitutes items or claims the operator already approved an edit | **Implemented.** Only the matching native window can submit a decision. Bind the click to the target, operation, current source and item, diff and requester. An unanswered request ends after 120 seconds, which stand still while the person reads that edit in Review, 25 minutes at most (`library_reading`, a window command no tool offers). The item stays pending. |
| T, D | A stale acknowledgment, duplicate return, seed or removal loses edits | **Implemented.** Journal whole items by source incarnation, operation ID, base manifest and submitted hash. Compare under lock and retain pending versions through the decision. Match the acknowledged hash to the current copy before replacing it. Reconcile before seeding, preserve pending returns before Remove and bind last-item removal to guest inventory. |
| T | Library sync follows a planted symlink or junction out of the account folder | mitigated: links are refused on read and write at a copy and below it (`library/files.rs` `read_at`, `read_dir_files`; `library/folders.rs:251`), and above it. [B5-S12, with a residual (R6)](#b5-s12-links-on-the-way-to-a-library-copy) |
| T, E | A Claude Code session's folder-skills plugin — a folder Tonarius writes and hands the CLI with `--plugin-dir`, whose skills the model then follows — is changed by another user of a shared data folder, or a link or junction planted where it goes leads Tonarius's writes or removals out of the data folder | mitigated: it lies in `<data>/session-skills/<session>/` (`library/session_plugin.rs`), a name of Tonarius's own (`paths.rs` `OWN_NAMES`, so the data folder's protection covers it). [B5-S13, with a residual (an accepted risk)](#b5-s13-the-folder-skills-plugin-of-a-session) |
| T, E | A file in the Library's folder, by an editor, a session or a `git pull`, becomes a hook that runs | mitigated: the folder is only compared and shown. What runs is a version in `<data>/library-hooks/<digest>/`, private to this user, made by a yes in the window alone. A version whose bytes differ is written again only from bytes with the approved digest, else its entries come out (tests `what_the_library_folder_holds_does_not_run`, `a_version_is_only_the_files_that_were_approved`). `tonarius_library_propose` and a return from an environment know no hooks (test `neither_side_takes_what_was_not_asked_for`) |
| T, E | A skill that a session proposes, or an environment returns, carries what runs or is allowed without asking: hooks, a Claude Code plugin, `allowed-tools`, a command in its text, an MCP server for Codex | mitigated (`library/skill_runs.rs`, [ADR-0049](../../adr/0049-shared-hooks-run-only-what-the-person-approved.md#amendments)): the whole folder is compared with the copy it would replace. [B5-S14, with residuals, R3 among them](#b5-s14-skills-that-bring-something-that-runs) |
| T | A hook of the Library changes or removes a hook of the person's, or runs beside a copy of itself | mitigated: Tonarius's entry stands in a group of its own and is changed or taken out only where it is found once with just the values the index has, noted before and after each write. [B5-S15](#b5-s15-library-hooks-beside-the-persons-own) |
| D | A guard goes without a word: its entry is taken out over a file that does not read for a moment, or its script is swept while an account still names it | mitigated: an entry comes out only where its files are read and proven wrong, or for a Claude Code on record that would misread it, and the log says so. A version is swept only once the hook files of every account are read and none names it. An update that has to be asked about leaves the version before running. A script name that PowerShell would not run is refused. Tests: `a_read_that_fails_takes_no_guard_out`, `a_file_beside_an_intact_script_that_does_not_go_takes_no_guard_out`, `a_version_that_an_account_still_names_is_not_swept`, `a_version_stays_for_the_accounts_of_a_folder_before`, `codex_keeps_its_word_on_the_hooks_behind_one_that_goes` |
| E | A path in a hook's command is read by a shell as more than a path | mitigated: the command is one interpreter from a fixed list and one script, both by full paths that hold no quote, control character or anything a shell expands, and the script's name is letters, digits, `.`, `_` and `-`. Claude Code gets them as `args`, without a shell; one on record before 2.1.139, which would start the bare interpreter, gets no entry (test `each_cli_gets_one_program_and_one_script`). Residual: such a Claude Code started outside Tonarius |
| T, E | In an environment, the agent changes a hook's script, its entry or the interpreter | accepted, and said on the page: the agent's user owns every file there, so a shared hook guards against mistakes, not against the agent. Where a session of Codex is confined and cannot write there, the checks of This PC hold: Codex's grant is for the entry and script that match the version This PC sent alone (test `a_script_altered_inside_gets_no_grant_and_is_sent_again`). What is done there stays there: no hook, script or tick comes back to This PC (B10) |
| E | An account made anew under a deleted one's name runs the hooks that one had ticked | mitigated: a deletion, a rename onto the name and a creation in Tonarius each drop the name's ticks and record under the accounts' lock, and are refused where the index cannot be read (test `the_index_follows_an_account_by_its_name`) |
| T | The library's pass writes over or takes out a file that is not Tonarius's copy, or loses a person's edit of one without a trace | mitigated ([ADR-0030](../../adr/0030-scope-of-the-native-window.md): the library overwrites what Tonarius manages and leaves foreign files alone): only a destination the ledger names (`<data>/library-state.json`, written owner-only: a copy Tonarius wrote, one it adopted as byte for byte the library's, the whole folder so) is written over, put back or taken out. [B5-S16, with accepted residuals, R3 and R6 among them](#b5-s16-what-the-librarys-pass-may-write-and-remove) |
| T, D | The library panel's edits (the system texts' overrides, which tell every lead, helper and chat Tonarius starts its role, [ADR-0026](../../adr/0026-session-roles-at-memory-level.md); a skill's SKILL.md; an instructions file) are led out of the library's folder through a link, a junction or a FIFO planted in it, or lose a save to a change made meanwhile | mitigated: The window's commands for them (`library_check_system`, `library_system_compare`, `library_system_reset`, and `library_read`/`library_write_checked` with `{"system": name}`) take only a system text's name (`library/system.rs` `text_of`). [B5-S17, with a residual (R6)](#b5-s17-the-library-panels-edits) |
| T, D | A missing, replaced or unreadable library source or ownership ledger causes Tonarius to remove its account copies | mitigated: the pass reads inventories and files relative to the held source directory and rechecks its identity at the configured path. [B5-S18, with residuals, R6 among them](#b5-s18-a-library-source-or-ledger-that-is-missing) |

## Evidence

Each text goes on where its table row stops.

### B5-S9. Guest content in the Library's Review

A model may follow instructions there. This PC owns the source. Helpers edit a
guest copy outside Tonarius data. Hold directories on both ends and reject links,
invalid types, excessive sizes, Windows name hazards and case collisions.
Guest edits take effect locally at once. Stage returns outside the host source
for acceptance or rejection in Library. A single Accept or Reject takes the
target and every page of the diff on screen first. Accept all does not show
diffs: its one confirmation names each edit's target, item and files, and
reading the text is left to the person (they can open any edit first). Only
acceptance permits host layout and distribution.

### B5-S10. Items that run only on This PC

Each core takes its own place from where its volume is (`library/runs_on.rs`
`here`), never from the settings, and strips what runs elsewhere before
reaches, folder rules, audiences and the choice of an account's instructions
(`settings.rs` `LibrarySettings::at`; tests
`no_folder_rule_brings_back_what_does_not_run_here`,
`the_place_comes_before_the_choice_of_an_account_s_instructions`). This PC
does not count on that: such an item, its reach and its audience are left out
of the exchange and the shared settings (`exchange.rs`
`Manifest::for_environments`, read from the settings file at that moment, an
error offering nothing; `environments/seed.rs`), so a core that does not know
the setting is given nothing new to lay out.

Its absence in an environment is no deletion, and a returned delete, rename,
item of its name or edit that does not name This PC's current version as its
base is refused on Accept and in Accept all, not only in the window
(`exchange/host.rs` `Row::refused`; tests
`an_environment_cannot_delete_rename_or_replace_what_runs_only_on_this_pc`,
`an_edit_of_an_older_version_cannot_replace_what_runs_only_on_this_pc`). An
environment that never had the text cannot name that digest. Accept all holds
an edit that does name it, with the reason. Copies left while the last ones
wait for confirmation are hidden from sessions by what the ledger says Tonarius
laid out, so a rename or a deletion does not show them again (`left_behind`;
test `a_copy_left_of_a_skill_renamed_or_deleted_is_hidden`).

Residual: environments see such items' names in the settings, not their text.
One that is not connected keeps an earlier copy until it is, and an edit it
makes meanwhile can be accepted by itself. Until its Refresh, an environment
whose core is of another build may not hide copies that wait for confirmation,
and keeps an item with an unsent or undecided edit, which its own folder rule can still
give. An account's instructions file is read until its removal is confirmed,
and one edited by hand stays and is read after that too. Codex takes 3 KB of
hidden paths, and copies past it stay visible to its chats. A same-UID guest
process can lay out whatever it has in its own volume (R6).

### B5-S11. MCP proposals and Accept all

A stale base is refused with the current digest. The session ID comes from MCP
admission. The native proposal uses a reserved inbox source and the guest can
edit only its own working copy. Both retain proposal attribution in their
exchange journals. The window shows the connection-bound target and escapes
the untrusted session label and reason. A guest UID can misreport its own
attribution. Each session has eight pending proposals per target and still
shares the exchange's overall limits. Acceptance remains bound to the native
Review view and its operator action. Accept all (`exchange/batch.rs`) is one
operator action over a plan whose token hashes the source revision, the
settings, accounts and ledger layout goes by, and every row's view and reason;
a change to any of them refuses the batch whole.

It takes only rows a single Accept could take without a further check (no
conflict, exclusion, binary file, nothing new that runs or is allowed without
asking, pending session request, second edit of the item or a name differing
only in case), orders the writes so that the Library is within its limits
after each one, holds what has no room, and holds the edits that would make
layout stop to confirm removal, judged by the same units and ledger copies a
pass uses (`overview.rs` `LayoutCheck`). It archives the previous versions
before any write. It goes forward only: each edit is written as single Accept
writes it and its row leaves the inbox on disk before the next; a failure
stops it, names each accepted edit and leaves the rest pending, and nothing is
undone, so no write of someone else's is taken back. A failed inbox save or
layout after it adds to that report and never replaces it.

A journal written before the first edit lets recovery, which runs before every
layout and inbox update, take out of Review the rows whose edits a core exit
or failed inbox write left on This PC, matched by content and by the exact
spelling on disk, so a rename of case alone is not taken for done before it
is. While the Library is already past its limits a batch takes nothing, since
any edit could change which items fit. A write that was cut short is finished,
or its previous version put back, before the inventory is judged and only in
the source the ledger is bound to; recovery makes none of the Library's
folders. While neither works no layout runs (`exchange/recovery.rs`
`unfinished`): the accounts keep their copies of its item, and Library names
it, the reason and the way out. A record of a write to a folder that is no
longer the source is never applied to the one there now; it blocks every
decision until the person drops it in Review, by its id and the view shown
(`stranded`), which touches no file of the Library. No session is shown it or
can ask for it.

Tests cover traversal, link refusals, session admission, stale bases,
supersession, limits, control and bidirectional characters, and Accept all's
holds, layout check, limits and write order, stale token and reach, bounds,
archive, stop, report and recovery (`exchange/tests.rs` `accept_all_*`,
`layout_waits_*`, `a_cut_short_*`, `a_pause_*`).

### B5-S12. Links on the way to a library copy

Every folder between the account's folder and the copy is looked at before the
pass backs it up, writes it or takes it out (a copy no longer wanted, as
Tonarius wrote it or changed there: the note stays for a later pass). A link or
junction there is refused before anything is read through it, a link to
nothing included, a path with a `..` below its top is refused too, and either
is named in the place's problem or the log. A path in no account's folder is
never taken out (`library/files.rs` `no_link_between`, `top_of`; tests
`library::pass::tests::a_linked_folder_above_a_copy_is_neither_written_nor_emptied`,
`library::pass::tests::nothing_is_taken_out_through_a_link_on_the_way`,
`library::pass::tests::a_link_to_nothing_above_a_copy_keeps_its_note`,
each a symlink on Unix and a junction on Windows).

The account folder itself may be the person's link. Account names reject `.`
and `..` (`accounts.rs:49`). Check-then-use remains (R6)

### B5-S13. The folder-skills plugin of a session

It is made through `boundary::private_chain` from `session-skills` down (each
folder a folder, no link or junction, this user's, private; the data folder
itself is never reapplied an ACL, so a shared one keeps the person's, test
`the_data_folders_own_access_is_not_touched`) and every file through
`secret::write_private_as`, so another user can neither add to it nor change
it. Writes and every removal (a start, a start with none, a chat's or a
helper's delete, the sweep) look first at `session-skills` and the session's
folder and do nothing, logged, where either is a link or junction
(`plain_chain`; tests `a_link_at_session_skills_is_left_alone_by_every_path`
and `a_link_at_the_session_folder_is_left_alone_by_every_path`). It is made
afresh at every start and turn and never read back; a refusal starts the
session without its folder skills and says so (`library.skills-off`, to a
helper's parent too).

It holds only copies of library skills the session is given (read with no link
followed: `skill_files`, `read_dir_files`), and is taken away with the session
(`drop_plugins`). A leftover of a core that died or a refused launch is swept
once its session is neither running nor a helper and the folder is ten minutes
old (`pty/probe.rs`).

Residual, accepted: the folder is read by the CLI as the same user, so a
process running as that user can change it, as it can the library itself

### B5-S14. Skills that bring something that runs

Added or changed hooks (in any `SKILL.md` of the folder) and plugin files
(with `.claude-plugin` at its top) are refused to the session, and Review
offers only Reject for them, checked again when the person decides. The rest
is named above the diff and held from Accept all, and where the names do not
fit in the window, Accept waits until their end has been in view
(`accept_waits_until_a_long_notice_has_been_read_to_its_end`,
`accept_all_takes_no_edit_that_runs_something`). The front matter is parsed as
YAML, and what two parsers could take differently (anchors, tags, merges, a
key given twice, a line at the margin that starts no key, a comment after a
value that allows something, unusual line breaks) counts as unreadable:
refused to a session that adds or changes it, named to the person, and a
script changed beside it is named too. Nothing is cut from the list: changed
files past six are counted, and an edit with more than 64 other things is
refused.

Where the list does not say all that a file brings (a long value, one with
something in it spelled out, front matter that cannot be read, servers), the
diff shows every line of that file, those the edit left alone too
(`what_an_edit_runs_is_all_in_the_text_where_the_notice_cuts_it`). A command
keeps its lines, each drawn behind its number, so a comment cannot seem to
take in the command after it (`a_value_stands_as_it_runs_or_is_spelled_out`).
Tonarius's words, the quoted path and the skill's text are drawn apart, invisible
characters escaped, so a file name or command cannot pose as Tonarius's.

Tests: `skill_runs.rs`,
`a_session_cannot_propose_hooks_or_a_plugin_and_can_edit_beside_them`,
`a_session_in_an_environment_cannot_propose_hooks_either`,
`hooks_from_an_environment_can_only_be_rejected`,
`what_an_edit_runs_is_named_and_waits_for_a_single_accept`,
`a_script_changed_beside_front_matter_that_cannot_be_read_waits`.

Residual: a tool that allows `git`, `ls` and the like is named itself, but a
script changed later beside it is not, though unusual options of `git` can
start one; with a tool that allows any file to be run, such as `Bash(sh *)`, a
changed Markdown file or picture is not named, though a shell can be given
one; a process of this user that can write the Library folder puts them there
without Review (R3), and the skill's page then names them; text that merely
tells a model to run something is the person's to read; a later CLI may run
something this check does not know (the `cli-upgrade` skill)

### B5-S15. Library hooks beside the person's own

Anything else is left and asked about, for the file's revision that was shown.
A removal that moves other hooks to places Codex has approved or switched off
is made only once the person was told of just that. The account's own equal
hook is replaced in one write, and one with more than the form holds is left.
Shared settings and Paste leave out whatever names a script of the Library's
and keep the target's. A kept hook goes back in with all its fields, or the
copy is refused and names it. A version is one hook's alone, so no entry is
two hooks' to take out.

Tests: `ticking_again_asks_about_whatever_runs_a_script_of_the_librarys`,
`a_version_is_one_hooks_alone_and_a_rename_moves_only_its_name`,
`a_sync_spreads_no_kept_hook_and_takes_none_away`,
`a_copy_leaves_a_kept_hook_with_all_its_fields`,
`paste_over_an_events_hooks_leaves_a_kept_one_of_the_librarys`,
`an_entry_changed_by_hand_is_the_persons_to_say`,
`a_write_cut_short_leaves_no_doubt_whose_entry_it_is`,
`codex_keeps_its_word_on_the_hooks_behind_one_that_goes`,
`an_accounts_own_hook_gives_way_to_the_shared_one_and_never_runs_beside_it`,
`a_copy_of_an_accounts_settings_carries_no_shared_hook`

### B5-S16. What the library's pass may write and remove

Anything else where a copy goes is `taken` and left as it is, and a place Tonarius
marked as the person's (`disowned`) is never adopted, whatever it comes to
hold. In a skill's folder only the files Tonarius wrote and the library's are
looked at (`tonarius_part`): what a person or a tool adds beside them is never
compared, backed up or removed, and the folder goes only if that leaves it
empty. A note of a place in no account listed now is kept and nothing there
touched.

What a change there had made is written to `library-backups/` (owner-only
files; refused where that folder is a link or junction, `backups_are_tonarius`)
before the library's goes over it or it is taken out, a backup that will not
write leaving it as it is; each file of Tonarius's part is looked at again right
before its own write, rename or removal, and the copy put back as it was and
left for the next pass where one changed meanwhile or a step failed
(`write_over`, `take_out`); a link inside a copy is read past, never followed
or removed; each is logged with its path and its backup. A write that stops
partway notes as Tonarius's only what is now the library's
(`noted_after_failure`).

The 30-day sweep takes out only folders of Tonarius's own slot naming, never a
link (`sweep_backups`); a Codex plugin
manifest goes only where the ledger notes Tonarius wrote it, and neither it nor a
copy is touched through a link anywhere below the account's folder
(`codex_manifests`, `no_link_between`); a skill is deleted from the
library only where neither `skills` nor its folder is a link
(`library_delete_skill`). (`library/pass.rs` `pass`, `library/files.rs`; tests
`library::pass::tests::what_tonarius_did_not_write_is_left_alone`,
`a_copy_changed_or_deleted_there_is_the_librarys_again`,
`unwanted_skills_go_and_edited_account_instructions_stay`,
`a_changed_copy_is_not_written_over_without_its_backup`,
`what_others_put_in_a_skill_folder_is_left_alone`,
`a_copy_saved_while_the_pass_writes_it_is_left_for_the_next`,
`a_refused_rename_leaves_the_copy_as_it_was` (Windows),
`a_write_left_partway_notes_only_what_it_wrote`,
`a_link_inside_a_copy_is_read_past_and_left`,
`an_account_not_listed_keeps_its_notes`,
`a_listed_folder_inside_an_account_keeps_a_changed_copy`,
`a_folders_changed_copies_are_written_over_and_taken_out`,
`library::files::tests::backups_are_kept_and_swept_in_tonarius_own_folder_alone`,
`library::folders::tests::only_a_manifest_tonarius_wrote_is_taken_out`,
`a_manifest_behind_a_link_is_left_alone`,
`library::commands::tests::a_skill_is_deleted_only_from_the_librarys_own_folder`,
`library::audience::tests::a_chats_copy_edited_there_is_the_person_s_and_said_once`,
`a_chats_copy_in_an_account_not_listed_waits_for_it`,
`a_chats_copy_goes_with_a_session_on_its_account_and_one_saved_meanwhile_is_left`,
`a_chats_copy_held_open_goes_at_the_pass_after_it_is_let_go` (Windows),
`a_link_in_a_chats_copy_s_place_is_left_alone`).

Account instructions no longer wanted are removed only when their bytes match
the ledger's hash. An edited copy stays, including a copy of a deleted entry
or while the instructions folder fails to list. The pass drops its ownership
note and records its path as the person's (`disowned`), so later syncs leave
it there even if its bytes match what the library wants. The log records the
change once.

Residual, accepted: some editors briefly leave a path empty during an atomic
save. If a pass sees that gap at a wanted path, it clears the disowned mark
and records ownership when it lays down the library copy. If the editor then
saves its version, the next pass backs it up and replaces it. An edit of a
copy still managed by Tonarius in an account lasts until the next pass (before
every session start: Claude Code's `/memory` on the account's `CLAUDE.md` and
skill-creator's edits of a laid-out skill are undone so), kept in the backups
for 30 days; a file put in the place of Tonarius's copy while its note stands is
written over as Tonarius's, backed up too; the look again before each file narrows
a CLI's save racing the pass to the instant between it and that file's rename,
not to none (R6); a file a person adds byte for byte what the library later
adds is taken for Tonarius's; foreign content placed in Tonarius's own data folder
named as a backup is taken for Tonarius's; ownership
goes by the path, so a different account registered later at an account's old
path is managed as that one; the backups have no size cap; a same-user process
that can write the ledger can make Tonarius claim a file (R3)

### B5-S17. The library panel's edits

They reach only `<library>/system/<name>` and Tonarius's backups, refuse a link or
junction anywhere below the library's folder on the way (`system/`, the
override's folder, anything in it) or at `library-backups/` (checked a private
folder of this user's, `boundary::private_chain`, before anything moves),
check that what is there resolves inside the library (`inside`, on
`boundary::walk_down`), refuse anything but plain files and folders in a
folder they move (a FIFO there would hold the library's lock) and a save over
its kind's cap (8 KB a role's text, 4,000 bytes a note); Back to Tonarius's moves
the folder whole into the backups by a rename (across volumes: renamed aside
within its own volume, copied, removed only once the copy has the same files
and hashes, else kept aside and named in the window). The library's folder
itself may be a link of the person's choosing.

A skill's SKILL.md and an instructions file, read and saved by
`library_read`/`library_write_checked` and made by
`library_new_skill`/`library_new_instructions`, are walked down from the
library's folder the same way (`inside`), opened relative to held folders
without following a link or waiting on a FIFO (`held::Dir::open_file`) and
written over nothing but a plain file, so a `skills/` or a skill's folder
planted as a junction to an account's leads no save there
(`the_editor_reads_and_writes_nothing_through_a_link`,
`a_fifo_in_the_editor_s_place_holds_nothing_up`).

`library_write_checked`, the editor's save, goes further: it is bound to the
library's folder by its identity on its drive as read and writes through a
handle held to it, the folders below opened or made relative to that handle as
themselves, the file's revision checked through the handle before the temp
file is written and again right before it is renamed onto the name (made only
where nothing is, where nothing was read), so a library folder that is a link
retargeted, or a folder made again at its path, between the read and the save
gets nothing, Overwrite included (`held.rs`;
`a_save_holds_to_the_file_and_the_library_it_was_read_from`,
`a_save_goes_into_no_folder_but_the_one_read_from`,
`a_library_not_there_when_read_is_made_by_the_save_alone`,
`held::tests::a_held_folder_is_the_one_opened_whatever_the_link_does_after`).

The exception is Overwrite, offered once a save found the file changed: it
skips both revision checks and replaces whatever plain file is at the name, or
makes the file where nothing was read, still through the held folder and
refusing anything but a plain file (`library/commands.rs`, `force`).

Residual: a program that writes the file without Tonarius's lock can change it
between that last check and the rename and lose its change (R6). The skill
rename (`library_rename_skill`) refuses a link, a junction or anything but
plain files and folders in the skill, and moves it without replacing what is
at the new name (`rename_no_replace`; `a_skill_is_renamed_whole_or_put_back`,
`a_move_never_replaces_what_is_there`).

Tested by `no_name_but_a_system_text_s_reaches_anywhere`,
`a_link_on_the_way_is_neither_read_nor_written_through_nor_taken_out`,
`a_link_above_what_is_changed_is_refused`,
`a_fifo_in_the_way_is_refused_without_waiting` (Unix),
`an_oversized_override_is_not_saved_and_one_too_large_to_edit_not_opened`,
`back_to_tonarius_keeps_all_of_the_folder`,
`a_reset_across_volumes_loses_no_save_made_while_it_copies`.

Residual: across volumes, a write through a handle already open on a file of
the override's folder that lands after its copy is checked is lost when the
folder is taken out (a same-user program's, as in R6). `library_open` hands
the file manager the library's folder or a skill's, by a checked skill name,
and nothing else

### B5-S18. A library source or ledger that is missing

Layout pauses when a required inventory or the ownership ledger cannot be
read. The ledger binds the configured path and directory identity on selection
or layout. A mismatched path or identity pauses layout and new session content
until explicit source selection or confirmation of a replacement with a token
tied to both bindings. Launches read role and note overrides through the
confirmed root, use bundled texts while it is unconfirmed, and keep account
skill hiding in effect. Invalid account instructions reaches freeze affected
destinations and their ledger records until repaired. Confirmation of removal
of all copies of a kind uses a separate token tied to the source directory and
the set of old destinations. These tokens are deterministic: a token for the
identical state can confirm it again. The panel sends a token only for the
corresponding confirmation action. Automatic layout on opening the panel sends
no token, so the existing source and removal checks still apply.

Creation works through held folders and cannot recreate a missing tracked
inventory. A ledger that will not parse is taken from the copy kept at its own
save, never from one older than it, which could claim a file that is the
person's by now (the files' times say which is older, so a clock set back
between two saves, then a power cut, can pass an
old copy; an edit it writes over is backed up). Without such a copy a bad
plain ledger is renamed within the data folder without replacement, keeps its
access, and blocks future layouts until restored (`library/overview.rs`,
`library/commands.rs`, `library/skills.rs`, `Ledger::for_layout`).

Tests include `a_retargeted_library_is_not_the_root_that_was_read`,
`deleting_the_last_entries_removes_their_copies_only_after_confirmation`, and
`a_corrupt_ledger_is_quarantined_and_layout_stays_paused_until_it_is_restored`.

Residual under R6 applies to entries moved individually while the inventory is
read
