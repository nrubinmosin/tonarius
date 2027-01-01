# Updates

## Tonarius

- On startup Tonarius checks `latest.json` from GitHub Releases. A release found there
  lights a chip in the status bar and waits to be clicked, rather than putting up
  a modal over whatever is mid-turn. Nothing installs without that click.
- A release whose Rust side is the same as the running core's restarts only the
  window: sessions keep running in the core and the new window picks them up.
- Any other release stops them: the dialog lists them, and once the installer is
  downloaded every one is asked to quit, each with its exit hooks; the chats
  resume from their transcripts afterwards, a Claude Code chat in the worktree
  it ran in, kept with everything in it.
  While Claude Code is removing a deleted chat's worktree, or a chat just deleted is still quitting, an update is refused before it
  stops anything, naming the chat: install it once the notice is gone. Text typed into a chat but
  not sent is lost with the CLI that held it: send it or copy it first.
  Background helpers' turns are stopped too, and on Windows what their turns left running (a shell, a
  watcher, a build) is ended, so the updated Tonarius replaces the old core at
  once; on Linux and macOS Tonarius ends what it finds of them through its keeper,
  and one it cannot be sure it ended stays unknown. From the moment the stop begins until the updated Tonarius takes over,
  nothing new starts: a chat opened then says "Tonarius is updating", text sent
  to a helper waits (the updated Tonarius tells its sender it was not
  delivered), and Tonarius keeps its notices and messages waiting too. You can
  still type in a chat. If the install fails, everything can start again
  at once, and a setup that stops part way starts Tonarius again once its
  window is closed, or says to start it. If the PC restarts first, open the same Tonarius again. Releases
  offer only a Windows setup to the desktop updater. The separate Linux core
  is for Docker environments, not a Linux desktop update. Only
  a session that would not stop in time has the updated Tonarius ask before it
  restarts the core.
- On Windows, start Tonarius and Setup normally. An elevated Tonarius refuses to
  begin the update before any sessions are stopped. Setup also refuses
  an elevated launch. An administrator account without a filtered token,
  such as with UAC turned off or the default built-in Administrator,
  cannot install this way. Use a standard Windows account, or restore
  [UAC Admin Approval Mode](https://learn.microsoft.com/windows/security/application-security/application-control/user-account-control/settings-and-configuration)
  and restart Windows before signing in to an account with a filtered token.
- On a fresh Windows install, Setup offers `%LOCALAPPDATA%\Tonarius`. Updates and
  reinstalls check the recorded install folder and the Windows uninstall
  entry. Setup picks the first
  folder reached without links or junctions that contains both install
  executables, identifies itself as Tonarius, and matches the recorded uninstall
  version if that entry exists. An entry that names the folder is enough where
  the uninstaller is lost or the versions differ. With no Tonarius installed,
  Setup goes back to the folder the last one was uninstalled from if its data
  is still there, and makes that folder private to you again. A folder passed
  with `/D=` takes precedence.
- If Setup finds files that are not Tonarius's, **Install** stays disabled on the folder page until you choose a usable
  folder. Passive Setup (`/P`) skips that page and stops with a dialog
  explaining the refusal. Silent Setup (`/S`) exits with code 2 and
  reports the reason to the caller's console if it can attach.
- The updater installs into the folder Tonarius was installed in, where it keeps its
  data. Only the installed Tonarius updates itself: a copy run from another folder
  says where the installed one is, and one with no install on Windows' record
  asks you to run the new version's setup, both before anything is downloaded
  or stopped. Its installer never puts an older Tonarius over a newer
  one: such an update stops with a message instead. A
  release candidate counts as older than its release, and an earlier
  candidate (rc.1) as older than a later one (rc.2). A setup that cannot
  write all of Tonarius's files (another program holds one), or Windows' record
  of the install, stops with a message saying so and does not start Tonarius
  again: close what holds the files and run it again.
- The update's setup is downloaded into the `updates` folder in Tonarius's data
  folder, with a small record beside it that Tonarius put it there. Tonarius
  deletes the setups earlier updates left there, and their records, as it
  starts, once they are an hour old; anything else in that folder stays,
  a setup you saved there yourself included.

### Docker environment cores

Tonarius uses the Linux x86-64 core from its own release for a Docker environment.
It verifies the signature before copying the executable into the guest and
checks the version and build again when the guest connects. If Tonarius cannot
verify that exact core, it does not substitute a different release or use
an unsigned download.

An update stops the sessions of This PC, not those in environments. While a
chat is open in an environment, the core from before the update stays, and a bar
at the top of the updated Tonarius says so. Choose **Restart the core** there:
chats in environments keep running, and Environments shows its list after it.
Then [update each environment](environments.md#updating). While Tonarius works on
an environment, the core does not restart, and the bar says so: let that finish
and press it again.

An update that changes the window alone keeps the core as well, with no bar. The
[status bar](window.md#what-waits-for-you) says that your chats still run on the
Tonarius from before; restarting the core, in Settings → **Updates**, finishes it.
If Environments then says that it needs this version of the core, finish your
sessions, choose **Quit** on **This PC**, then reopen Tonarius.
If you open a different build during an environment operation, Tonarius
leaves the busy core running. The version mismatch stays on screen after
the operation finishes. Close and reopen the window to check again.

An environment is updated apart from the app installer, with **Update** on its
page in [Environments](environments.md#updating). It uses the exact digest in
the verified image offer; where only the Linux core differs, it replaces that
and leaves the image at its digest. Connecting never updates anything. A build
without an environment image signing key does not offer an image update.

An update requires an idle guest. If a running guest cannot answer the
maintenance check, Tonarius will not assume it is idle. After a failed
replacement, Tonarius restores the original container when it can verify it.
If the engine is unavailable or the replacement cannot be identified, the
page offers **Finish the update**. An update keeps the projects and data
volumes, including the guest accounts, sign-ins, and Tonarius settings.

## Tonarius on a Mac (experimental)

macOS on Apple silicon is experimental: Tonarius is made for Windows, and the Mac
build is only tried on GitHub. [Releases](https://github.com/nrubinmosin/tonarius/releases)
have no file for it. The app comes from a run of the
[macOS workflow](https://github.com/nrubinmosin/tonarius/actions/workflows/gpui.yml):
open a run of the `master` branch that passed, as other branches' runs hold
unfinished work, and download its `Tonarius-macos-arm64` artifact. GitHub asks
you to be signed in, and keeps a run's artifacts for a limited time.
Unpack the download, and the zip inside it, then move `Tonarius.app` to
**Applications**.

The app has no signature of a developer Apple knows, so macOS does not open
it at first. Try to open it, then, as
[Apple describes](https://support.apple.com/guide/mac-help/open-a-mac-app-from-an-unknown-developer-mh40616/mac):

1. Choose **Apple menu → System Settings** and click **Privacy & Security** in
   the sidebar.
2. Scroll down to **Security** and click **Open Anyway**. The button is there
   for about an hour after you tried to open the app.
3. Enter your login password and click **OK**.

macOS keeps the exception: from then on the app opens by a double-click.

Tonarius does not update itself on a Mac. Once a newer release is out, a check you
ask for reports that it failed, as releases list Windows alone. To update,
finish your chats, quit Tonarius, and replace `Tonarius.app` with one from a later
run; what Tonarius keeps is in `~/Library/Application Support/tonarius-data`, not in the
app. [Docker environments](environments.md) are for Windows.

No chat can start where the path of your home folder is very long, over 35
characters or so: macOS limits the path of the socket Tonarius's processes talk
through, which is in that folder. Tonarius's window says so. Tonarius has no setting
to keep its data anywhere else on a Mac, so only an account with a shorter
home folder path helps. Over 55 characters or so, opening Tonarius a second time
does not bring up the open window either.

## Uninstalling Tonarius on Windows

The uninstaller removes the Tonarius it belongs to. Tonarius's entry in Installed apps,
the folder the next setup goes to and a pending start after a restart stay where
they name another copy.

Uninstall as the Windows user who installed Tonarius. Started as administrator, the
uninstaller refuses: it could not tell where Tonarius keeps its data. Where the
account has no other rights, as with UAC turned off, it removes only the Tonarius in
that account's own Installed apps.

If Tonarius's folder was moved and a link or junction left in its place, the
uninstaller removes nothing and says where the folder really is. Run
`uninstall.exe` there: it takes Tonarius's entry and shortcuts too.

Your chats, settings and logs stay in the install folder. To get back to the data, run the setup again: it goes to the
folder the last setup went to, or
choose the folder if Tonarius has been in another one since. The setup makes the
folder and everything in it private to you again, and refuses, naming the first
one, if a file in it cannot be. What a link or junction in it leads to keeps its
permissions.

A Tonarius that cannot write its own folder keeps its data in
`%LOCALAPPDATA%\tonarius-data`, which other copies may use too. Each notes its folder
there, in `used-by.txt`, when it starts, and an uninstall takes its own line out.
Unless that file names the Tonarius being
uninstalled and no other, or if a Tonarius is installed there or a link leads
there, the uninstaller leaves the folder as it is and tells you so: a Tonarius core
running from it keeps running with its sessions, and Tonarius's G-SYNC profile in
NVIDIA's settings stays, as do shared hooks that run from there. If no other Tonarius uses the folder and
you do not need the chats and settings in it, restart Windows, then delete it
yourself. A Tonarius installed in that very folder treats
it as its own unless the file names another copy.

The uninstaller deletes nothing through a link or junction. What it leaves in
place, such as a file still in use, it names at the end.

If accounts still have [shared hooks](library.md#shared-hooks) from Tonarius's
library, or ones you kept as an account's own, the uninstaller says so before it
closes or removes anything. The hooks stay in the accounts and go on running,
and their scripts stay in Tonarius's data folder, `library-hooks`. To stop them,
choose **Cancel**, take them out of your accounts in Library and uninstall
again. If you delete that folder later, the hooks fail. Where the data folder
may be another Tonarius's too, so may the hooks, and the uninstaller says that
instead. A silent uninstall does not ask.

If a helper left a windowed program running, Tonarius may keep a copy of its
core executable open until that work ends. The uninstaller leaves the
job keeper and the surviving programs running. It removes the core
copies it can and names the ones it could not: delete them once the programs
have ended, or after a restart.

## The CLIs

Tonarius carries its own copies of `claude` and `codex` and keeps them current, so
nothing depends on a global install.

- Each CLI is kept at its newest release. Tonarius asks the CLI's own release
  channel as its window starts and every six hours while the window runs (or
  when you click **Check** for that CLI, or **Check all**, in Settings → Updates); a newer version installs into `<data>/claude-cli/versions/<ver>/` or
  `<data>/codex-cli/versions/<ver>/` beside the old one. A download is checked
  whole before it counts, so one cut short (Tonarius closed, the PC off) is simply
  fetched again on the next check.
- On a fresh install Tonarius downloads both CLIs as it first starts. A chat
  opened before its CLI is in says it is waiting for the download, with how
  far it has got, and starts by itself once the CLI is there. If the download
  fails, the chat says why and offers **Retry**. A helper spawned meanwhile
  waits for the download too, ten minutes at most, and is refused with the
  reason if it fails.
- Each Tonarius release names the oldest version of each CLI it runs. Nothing
  older is downloaded, used or gone back to, and Tonarius never steps down from
  the version it runs, even if the release channel goes back to an older one.
  Only a Tonarius update raises that oldest version, when an older one is found
  unsafe. When it rises past the CLI you have, no chat or helper starts on it
  (the start says why) until the next check installs a newer one, which it
  does at once.
- Before a new version is used, Tonarius runs it once offline to see that it
  still knows every flag Tonarius passes it (and, for Codex, takes the hooks Tonarius
  gives it). One that answers wrong is not used, and not tried again while it
  is the newest release. One that could not be run to its end (a virus scanner
  still holding the fresh download, say) is simply asked again at the next
  check.
- The version before is always kept, and so is any version a session still
  runs on; older ones go once nothing runs them. Running sessions keep the
  version they started with; new ones start on the current one.
- The first three sessions on a new version are watched. If two of them fail
  soon after starting, Tonarius goes back to the version before on its own, says
  so in a desktop notice, and does not take the failed version again while it
  is the newest release; a newer one installs as usual. With no
  version before to go back to (or one Tonarius cannot vouch for: older than the
  oldest it runs, or its files no longer matching their checksums), the
  notice says so and the version stays. If Tonarius is closed after the failures
  were counted but before it went back, it goes back as it next starts. A
  session you or Tonarius stopped does not count, nor one that never started, nor
  one that ended on something that was not the CLI's fault: a worktree asked
  for outside a git repository, a sign-in missing or expired, a usage limit,
  or the network or the provider's service failing, each known by the error
  the CLI ended on (for a chat, the last line it printed); the next session
  is watched in its place. If the version gone back to fails its first
  sessions too, Tonarius stays on it: the failures were then not the version's.
- **Back to** (and the version) in Settings → Updates does the same on your word: it
  goes back to the version before and does not take
  the version it left again while that is the newest release; the next
  different release installs as usual. It checks what the automatic rollback
  checks and refuses, saying why, when nothing is kept to go back to or that
  version is older than the oldest this Tonarius runs, was turned away, or has
  files that no longer match their checksums, or when the version it was to
  leave is not the one now current (a check installed a newer one since you
  looked). Running sessions keep their version.
- What Tonarius keeps of this (which version is current, the one before, the
  versions it turned away) is one file in each CLI's folder. If it is lost or
  damaged, Tonarius takes up again the newest installed version whose files still
  match their checksums; which versions it had turned away is lost with it,
  so such a version may be tried once more.
- While Tonarius runs as administrator it does not update the CLIs: the check
  before a new version is used would run it with administrator rights.
- Claude Code comes as a bare exe from the official release bucket, verified
  against its manifest's sha256, and the manifest against Anthropic's release
  signing key, which Tonarius carries. Codex comes from GitHub Releases
  (`openai/codex`, tag `rust-v<ver>`) as the package tarball, verified against
  the release's checksums, with the helpers its Windows sandbox needs. On
  Windows both are also held to their publisher's signature: a download whose
  program files (`.exe` and `.dll`) are not signed by "Anthropic, PBC" (Claude
  Code) or "OpenAI OpCo, LLC" (Codex; a runtime DLL it bundles may carry
  Microsoft's, and its bundled `rg.exe` ships unsigned and is checked only
  against the release's checksum) is refused and never becomes current.
- Claude Code sessions run with `DISABLE_AUTOUPDATER=1` and Codex sessions with
  `-c check_for_update_on_startup=false`, passed to every chat and helper turn
  and never written into an account, so Tonarius is the only thing that moves
  either binary. Codex sign-in runs `codex login` on **This PC** and
  `codex login --device-auth` inside a Docker environment.

### The CLIs of a Docker environment

Each [environment](environments.md) has copies of `claude` and `codex` of its
own, apart from those of This PC and of every other environment. All of the
above holds for them too: an environment checks for new versions as it starts
and every six hours while it runs, and keeps the version before.

- **To see them**, open **Menu → Settings → Updates**. Under **Claude Code** and
  under **Codex** there is a line for This PC and one for each environment, with
  the version it runs, those it keeps and those it skips.
- **Check** on an environment's line looks for a new version there and installs
  it there. If it has no working copy yet, the button says **Try again**. **Check
  all** covers This PC and every environment that is up.
- **Back to** on an environment's line goes back there alone, once you confirm.
  It is there only while that environment keeps a version from before: a new
  environment has just the newest, until its first update.
- **Chats and helpers running there** go on with the version they started with,
  through a check and through **Back to**. The next ones to start in that
  environment take the version it has then. Nothing changes for chats on This
  PC or in another environment.
- **A stopped environment**, or one Tonarius has no contact with, shows the reason
  instead of its versions, with **Start** or **Open**. If it stops while the page is
  open, its line changes to that within seconds. What you went back from there
  stays skipped after a restart.

## Where to see versions

Open **Menu → Settings → Updates** for Tonarius's version and last check, the
start time and restart of what runs your sessions, and each CLI's versions in
each place, with a version Tonarius skips and why. The page's first sentence says
what waits for you, if anything does. The status bar speaks up only while there is news: an
update on offer, a download running, and, with
[what waits for you](window.md#what-waits-for-you), a CLI that does not work,
could not be updated or went back to an older version.
