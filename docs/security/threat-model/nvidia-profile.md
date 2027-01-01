# 7.3 NVIDIA driver profile (`desktop/gsync.rs`)

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

Tonarius writes outside its data folder in one place: NVIDIA's driver settings
database, through the driver's own NVAPI, on Windows where an NVIDIA driver
is present. It writes only into a profile it makes itself, under a
name no other profile has ("tonarius native window (G-SYNC off)" and eight
random hex digits): Tonarius's running exe by its full path, and one setting,
"G-SYNC - Application State" (`VRR_APP_OVERRIDE`, 0x10A879CF) at Force Off
(1). A profile it did not make, NVIDIA's predefined ones above all (one that
has an exe by its bare name matches every exe of that name), requires consent to change because the setting reaches
every program in the profile. The profile is saved only after the session
answers that the driver would apply Tonarius's entry to the exe's full path.
What it made goes in `<data>/nvidia-profile.json` (private, as Tonarius's state
files are),
written before the save and confirmed after it. Startup leaves a
confirmed exe's setting alone, and makes the profile again where the
driver's database no longer has it. Settings can reapply Force Off with consent
and verified ownership. The uninstaller's `tonarius --nvidia-undo`, once the
window and the core are gone, removes that profile while it holds only Tonarius's
entries and setting, else only Tonarius's entries. The test build writes nothing
unless `TONARIUS_TEST_NVIDIA=write`, and then under a name of its own.

Tonarius may change one setting in a profile it did not make, a
predefined one included, on the person's yes: where the driver takes no
profile of Tonarius's because another profile holds the exe's name, the window
asks, saying the setting reaches every
program in that profile, and Turn off sets that one setting, `VRR_APP_OVERRIDE` at
Force Off, as that profile's own value. The window names the profile, but
the host acts only on the profile its own exe's full path resolves to by an
entry of the exe's bare name, and only where the setting allows G-SYNC. What the setting was before goes in
`<data>/nvidia-setting.json` (same rules as the profile's record), written
before the save. Uninstall logs the record and leaves shared profiles
untouched. NVAPI supplies no persistent identity for the profile or its
setting write, and a replacement can reproduce the same profile contents.

- **The window's word on which profile** (`gsync_turn_off`): a window, or
  anything that could drive it, can name any profile. The host sets the
  setting only in the profile that applies to its exe. The shared-profile
  action requires a bare-name match. Reapplying Force Off in Tonarius's own
  profile requires a private record, a marked full-path entry, and a
  complete list of applications belonging to Tonarius. The shared-setting
  record is used to suppress repeat writes, never to authorize an undo.
- **DLL planting**: `nvapi64.dll` is loaded with
  `LOAD_LIBRARY_SEARCH_SYSTEM32` alone, never from the exe's folder, the
  working folder or `PATH`. A library in System32 is the machine's
  administrator's to place.
- **A tampered record**: one that is not a private file of one name in the
  data folder owned by this user's own SID (not Administrators, SYSTEM,
  TrustedInstaller or another account), others may open, or a link at its
  name, is not read (`secret::read_own_private`), nor one in a data folder
  that is itself a link or junction; one of the other flavor (the test
  build's in a release, a release's in the test build) or naming a profile
  not of Tonarius's naming is refused, by the window and by the undo. One written
  by a process running as the user (who could change the driver's profiles
  through NVAPI as well) can at most have the undo remove a profile of
  Tonarius's naming that is not predefined and holds an entry of Tonarius's making
  (its marker, `Entry::marked`), or such entries in it; it cannot reach
  NVIDIA's profiles or a person's.
- **A profile in Tonarius's place**: Tonarius's authority is its entries, not the
  profile's name. A profile of the recorded name without an entry of Tonarius's
  making (Tonarius's removed and another made under its name), or a predefined
  one, is neither written into nor removed; an entry a person added to
  Tonarius's profile, one with a launcher, file, command line or flag, or one
  whose friendly name changed, is never taken for Tonarius's; a profile whose
  entries cannot all be read is not removed whole.
- **Two Tonarius processes at once**: the window's start and `--nvidia-undo` (which
  runs outside the window's single-instance claim) hold
  `<data>/nvidia-profile.lock` over the record and the database session, so
  the undo never acts on a database read from before a start's save; the
  uninstaller closes the window, then stops the core, and runs the undo only
  once it knows both, saying when it skips it. A Tonarius run as administrator
  leaves the profiles alone, the undo included: its data folder may not be
  the person's. The undo also clears Tonarius's marked entries in the profile
  its exe resolves to, where a record rolled back by a power cut does not
  name it, and exits non-zero where it cannot show it removed them all. A
  window the person starts while the uninstaller runs is out of scope.
- **What a person changed**: a value chosen in the NVIDIA Control Panel for
  Tonarius's profile stands (nothing is set again); an exe or a setting a person
  added to it outlives the undo, which then takes out only Tonarius's entries.
- **The driver's own checks**: NVAPI may refuse the save to a process that is
  not elevated (`NVAPI_INVALID_USER_PRIVILEGE`). Tonarius does not elevate for it
  (the installer runs as the user too): the window says so in one line and
  points to the manual setting; the uninstaller says the profile stays.
