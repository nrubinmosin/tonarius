# 7.1 Installer (`src-tauri/windows/hooks.nsh`)

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

Setup checks its own token in `.onInit` and refuses an elevated token or a
failed token read before it creates the install folder or writes files.
A user-level manifest alone would still let a manually elevated setup write
files with Administrators as their default owner. The finish page and
updater still start Tonarius through the existing unelevated launch check (B6).

Before any page, in `.onInit`, the setup refuses (a message, exit code 2,
nothing written) an update (`/UPDATE`, an updater's) unless Tonarius's own
uninstall key and `tonarius.exe` in the install folder are there. So while no
Tonarius is installed, neither another app's updater nor a folder an uninstalled
Tonarius left in `HKCU\Software\tonarius` gets an install it did not have. Where
one is installed, the setup does not tell another app's updater from Tonarius's
own: what that one started is an update of the installed Tonarius.
`desktop::tests::the_refusals_come_before_anything_is_changed` checks the
text: the refusal sits in `.onInit`, after the read of the record and
the exe's check, and `.onInit` itself holds no write, delete, folder,
`Exec`, mutex or `SetOutPath`; `.onInit` runs before any section.

Setup checks each remembered install folder for links, junctions and both
install executables before choosing it. It checks the exe's product and
company names and matches its version against the uninstall entry when
that entry exists. The directory page and the install
section refuse a drive root or a path through a link or junction before
`SetOutPath` creates the folder, even when silent or passive setup skips the
page. The pre-install hook, which runs before any file is copied or anything
installed runs, checks again and refuses a non-empty folder without both
executables, unless the uninstall entry's `InstallLocation` is that folder (a
repair; Setup going there by itself still checks the exe's names) or it holds
data an uninstall kept: a folder on record as one Tonarius was in, with neither
executable, a file of Tonarius's, and no other copy named in `used-by.txt`. An update takes no such folder. The hook leaves
permissions and ownership in place for an existing automatic destination.
For a folder Setup creates, one with kept data or one the user explicitly
chooses, it reads the
user's SID (`whoami /user`), deletes any `core/private-verified` marker,
and by SID gives the folder a protected DACL (user,
`S-1-5-18`, `S-1-5-32-544`) and makes the user owner. Only an explicitly
chosen folder and kept data have their existing contents reset to inherit and
reowned, item by item through handles (`windows/items.nsh`), so never what a
link or junction inside leads to; `icacls /T` goes through one, `/L` or not.
Any item that cannot be made private stops the installation before a file is
written, and is named. A link at `core`, where the core's exe runs from, is taken
away.

The directory page disables **Install** for a folder that holds
files that are not Tonarius's. The pre-install hook repeats the check in
all modes and refuses with exit code 2. Passive setup shows the refusal
in a dialog. Silent mode writes the refusal to the parent console if it
can attach. Uninstall cleanup uses the uninstaller's
own install folder. Of what copies of Tonarius share it takes only what is shown to
be its own, asked again just before each step, and fails closed: the uninstall
entry, the recorded folder, the
RunOnce value and the AUMID's lists only where
the entry, record or value names its folder; the `%LOCALAPPDATA%\tonarius-data` data
fallback only where the install folder is unwritable and `used-by.txt` there
names this folder alone, no Tonarius is installed there and no link leads there.
Without that proof no core is stopped, no NVIDIA profile undone and nothing
deleted there but its own line in that file, and the person is told.

Both can meet someone who may move folders under them with fewer rights than
they have: another user of the PC, where a folder above the install is open to
all, as folders on a second drive are by default. An uninstaller run with
administrator rights would add every process of its own user, so it refuses the
elevated half of a split token; where the account has no other (UAC off, the
built-in Administrator, SYSTEM), its processes have those rights anyway, and it
goes on for the Tonarius that account's own uninstall entry names, no other.
Setup refuses both. Nothing is therefore deleted, and no permission or owner
changed, by a path checked earlier: each item is opened itself, its handle shown
to be where it is meant to be, and changed through that handle, the first folder
held open so that neither it nor one above it moves, and opened by its path again
once no link is on the way (`TonariusOpenItem`; NSIS's own `RMDir /r` follows a
junction inside). An install folder that is reached through a link,
or on a drive that does not tell where it is, is refused before anything is
stopped or removed. The refusals are run
for real by `scripts/installer-cases.ps1`; a folder moved in the middle of a run
is not, and rests on Windows' sharing rules. The uninstaller never deletes
`library-hooks`: the accounts' settings still name the
scripts there, and a hook that refuses commands must not stop doing so unsaid.

What an uninstall deletes of the data (`windows/uninstall.nsh`) is the person's
risk more than an attacker's: a file of theirs must not go with Tonarius's.

- Only names at the top of this install's own data folder that are on a closed
  list go, each with a kind: made again, asked for, or staying. `paths.rs`
  `the_uninstaller_knows_every_name_of_tonarius` holds the list to `OWN_NAMES`. A
  name with random digits (a temporary file, one put aside) counts only with the
  exact form Tonarius gives it. Everything else stays and is listed.
- A folder's name does not make its content Tonarius's: a person may have put a file
  into `updates`, or a project into `hooks`. Of a folder that goes, only the
  entries go that `tonarius --uninstall-places` lists as Tonarius's own, `core`
  included; the rest stays, named, and the folder with it.
  `uninstall/own.rs` has the form of what Tonarius writes in each, by the
  writer's own rule for the name, and by content where a person may use such a
  name too (`hooks`, `mcp`, `session-skills`, `agents`, a setup in `updates`): the
  headings Tonarius gives role layers, the name it gives a plugin. A
  link is never one. `every_place_that_reaches_these_folders_is_known` fails when
  code comes to reach a folder from one more place, and
  `all_that_the_writers_leave_in_a_data_folder_is_its_own` and
  `the_writers_give_the_forms_asked_for` when a writer changes a form; the first
  names the few forms that are written by hand. Below an entry of
  Tonarius's own nothing more is asked.
- Tonarius's folders may hold what the person chose to keep there: the accounts
  folder, the Library, a project or a worktree. `tonarius --uninstall-places`
  (`uninstall.rs`), which only reads, names those, by the path as written and by
  where its links lead; they stay, and so do the settings and the chat list, by which
  a second run would know them again. It tells nothing of them, and then
  nothing of the data is deleted, `core` included, where it cannot be sure: the settings or the
  hooks' index do not read; the chat list lost anything as it was read, or a copy
  put aside beside it did; a place is on a share whose server is this PC or has no
  address, or behind a link that leads nowhere now; the data folder itself is on
  a share; or it takes over a minute.
- What is deleted from is the folder that was asked about: the answer names it, and
  where the data is, and whose, is asked again before the first deletion and before each name.
- `uninstall.exe /UPDATE`, which Tonarius never runs, takes of the data `core` alone, and
  not where something of the person's is in it, or may be.
- The program's own files go as files: a folder named `tonarius.exe`,
  `THIRD-PARTY-NOTICES.txt` or `uninstall.exe` stays and is named.
- Nothing is deleted while a Tonarius may use it: the window has to be known closed
  and the core stopped, no core may have the lock on `core.lock`, and the exe is held open
  unshared meanwhile, so that none starts from it.
- The program goes last and the settings last before it, so a run broken off
  can be started again and knows what it knew. An exe that cannot go keeps
  `uninstall.exe`, the entry in Installed apps and the shortcuts; the last page and a
  silent run, which exits with 2, say that Tonarius is not uninstalled yet.
- Temporary folders (B5-S9) are never deleted by an uninstall, ticked box or not. The last page
  names the places that hold them. Where their record does not read, it names the place
  they would go to now.
- The last page names what stayed and never offers it for deletion: something of
  the person's may be in it.
- The person's answers to question pages (`question-pages`) are of the kind that
  is asked for, and the first page names them. Of that folder only a page's own
  goes: a folder named by 32 hex digits with nothing in it but the files
  `questions/store.rs` writes, by their names. A page's folder with any other file in it
  stays whole, the answers in it too, and the last page names it.
- A question page's browser profiles (`question-browser`) always go, as far as they
  are folders named by 32 hex digits: they hold no answer.
- The box starts unticked, only the click on **Uninstall** reads it, and a silent or passive run has
  none. A silent run deletes no data but `core`.
- No account file is written. Tonarius's own status hooks are passed to each CLI as
  it starts and are in no account; the Library's are above; a person's hook that
  names a program in the folder is only listed, by its account, event and
  program: its arguments may hold a secret.

`installer-cases.ps1` runs these for real, with a stand-in for Tonarius's exe, and
`desktop::tests::the_uninstaller_deletes_data_last_but_for_the_program` checks
the order in the text. No case covers:

- the real `tonarius --uninstall-places`, which the unit tests of `uninstall.rs`
  cover on Windows: the two are tied by the letters of its lines alone;
- one that hangs until its minute is over;
- a window or another program that has the exe open just when the data would go;
- a core or another copy of Tonarius that starts between two names;
- a volume without NTFS's ways to delete (FAT), and data on a share.

Residuals:

- **A file of the person's in Tonarius's own form.** What they put into a CLI version's
  folder or under another entry of Tonarius's own goes with it, and so does a file
  with exactly a name Tonarius gives, in a folder where the name decides.
- **An empty folder with a name a session may have**, in `hooks`, `agents` or
  `session-skills`, goes: nothing is in it.
- **A CLI's own tree is known by its shape.** All of a `versions`, `staging` or `in-use` folder
  in `claude-cli` or `codex-cli` goes, whoever made it.
- **A setup beside its `.staged` record** goes by the two names: one the person put
  in the place of the one Tonarius staged goes too.
- **Hard links and link targets.** A hard link inside a folder made private is
  the file itself, so its other name gets the same permissions, in the core's
  pass at a start too: to skip such a file would leave it open to others in
  Tonarius's folder. What a link or junction in kept data leads to keeps its own,
  open to others as it may be.
- **A single file or empty folder moved out as it is set.** The pass holds each
  folder it is in, not the entry between its opening and the setting of its
  permissions: one moved out at that moment gets Tonarius's permissions where it now
  is. Only a process that may delete it in Tonarius's folder can do that.
