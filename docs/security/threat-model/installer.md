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

Residuals:

- **Hard links and link targets.** A hard link inside a folder made private is
  the file itself, so its other name gets the same permissions, in the core's
  pass at a start too: to skip such a file would leave it open to others in
  Tonarius's folder. What a link or junction in kept data leads to keeps its own,
  open to others as it may be.
- **A single file or empty folder moved out as it is set.** The pass holds each
  folder it is in, not the entry between its opening and the setting of its
  permissions: one moved out at that moment gets Tonarius's permissions where it now
  is. Only a process that may delete it in Tonarius's folder can do that.
