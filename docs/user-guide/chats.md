# Chats

A board can show chats from **This PC** and Docker environments side by
side. When you have more than one target, each pane shows the target name
before the chat title. Click a pane to work in that target. Quick chat
and [Accounts](accounts.md) start on the focused pane's target. With no
target in focus they use **This PC**. You can switch targets inside Accounts. If the window is still loading a saved
environment pane, wait for that target or select a connected pane.
If quick chat opens a dialog after you switch panes, the dialog still
uses the folder and accounts of the target where you started it.
If the account of the last chat is no longer there, quick chat opens **New
chat** and asks for one. If that target is offline, it opens **New chat** there
too. You can
start a stopped environment or wait for the connection.

The sidebar lists **This PC** first, then environments in the order you
added them. Each group shows its connection state and the current board's
folders and chats. Click the arrow beside a target to fold or expand it.
Tonarius remembers each group separately. **Start** beside a stopped
environment starts it and shows progress. Opening the group or a saved
chat leaves the environment stopped.

To start your first chat on a target, click its name in the sidebar. If
there is no pane for it on the board yet, Tonarius opens an empty pane over
the board. Choose **New chat** or **Accounts** there. Press **Esc** to go
back. Each target has its own chats and accounts, even when names match.

If a target becomes unavailable, its listed chats stay visible. Its
panes block input until the connection returns. Point to a dimmed control
to see why it needs a connection. Typing in a disconnected
pane never sends text to a neighboring chat. Other targets keep working.

When a pane reconnects to a running chat, you can scroll back through up
to 5,000 lines of earlier output still in the core's buffer. The CLI can
clear or redraw that history when it resizes.

With multiple targets, waiting notifications name the target. Each
environment can send one per 30 seconds. Click to open the chat on its
board, even after reconnecting. If Tonarius is still reading the board or
chat list, the last click wins across all targets. Removing the environment or the chat
disables that shortcut. Use **Retry** in a group if its chat list could
not be read. New chats also need the board on This PC to finish loading.
Docker approval questions show their target too. Switching panes leaves
the question and your answer with the connection that asked it.

## Session Properties

Choose **Properties…** from the pane's **…** menu or the chat row's context
menu. Open the row menu by right-clicking or using Shift+F10. The panel reads
the session when you open it. Its Tonarius ID identifies the chat on its target.
Its conversation ID is the one Claude Code or Codex uses to resume.

Select any field to copy its text. IDs and paths also have copy buttons.
**Launch** includes the redacted command and **What Tonarius applied**, which
explains each setting. Launch details from before the current core may be unavailable.
Unrecognized launch models and effort levels show their length. A Codex
reroute appears under **Current turn** while the last answered model stays
visible.

On **This PC**, choose **Open in viewer** in **State** to read the
reported transcript in the board's read-only file viewer. A guest's
Library receipt does not open a same-named entry on This PC.

**MCP** shows when Tonarius last received an authenticated request for the
session. Open the panel again to refresh the reading. For a terminal chat,
use `/mcp` in Claude Code or `/mcp verbose` in Codex to see other servers.

**Library** records instructions and skills Tonarius verified at launch, including
skills it hid and why. Use **Open** by an entry to select it in Library.
Hand-edited account files have no Library entry.

![The new-chat dialog](../screenshots/new-chat.png)

## Creating a chat

**New chat** (Ctrl+N) is one page. At its top a sentence says what the chat
will be: where it works, on which account, on which model and at what
effort, and what it may do without asking you. It never holds the chat
tighter than the CLI will: folders and network that Codex's
`[sandbox_workspace_write]` adds are named, so is a permission profile of your
`config.toml`, and rules that allow something, Claude Code's
`permissions.allow` or Codex's `rules/*.rules`, are said to let some things go
unasked. Where a settings file did not read, it says so instead of giving
another file's mode. In a folder Codex has yet to ask about it holds until the
folder is trusted in the chat, which brings in the project's own settings and
rules, and it says that. It does not cover MCP tools set to approve, hooks that
approve by themselves, or policy from the registry or a server.
Below it are the folders and
the accounts side by side, then a line for each setting with its value, what
the value means, and at the end where it comes from. The model, the effort
and the permissions are always in view, also before you choose a folder.
Whatever is in the way of the chat, or would surprise you in it, is said
under the sentence, with a button for what can be done about it.

With environments the page starts with **Where**: This PC and each
environment, with how one that is not running stands. Tonarius selects the
place of the focused pane. With none in focus it uses the last one where you
created a chat, or **This PC** for your first chat. A folder's **+** opens
on that folder and its place. Tonarius keeps the opening folder or the folder
you chose in the list or browser if that place reconnects. Choosing another
place loads its folders, accounts and models. Check the settings again and
confirm any trust choices for that place.

Choosing a stopped environment starts nothing: its page says that it is
stopped, and **Start** there starts it. Wait for the connection, choose a
folder and account, then click **Start chat**. If you already chose
**Start** elsewhere, the page follows that start. The
sidebar shows **Starting…** whichever control you used. If the start fails,
the page says why and offers **Try again** and **Open**, which leads to its
page in [Environments](environments.md). An environment in trouble offers
**Open** too. New chat waits as you left it and is back when you close that
panel, or Accounts where you opened it from here. Canceling leaves no chat, even if the environment
finishes starting.

**By the keyboard:** Tab and Shift+Tab go round the page's controls, with a
ring on the one the keyboard is on. Up and Down go through the folders, the
accounts or an open list. Enter is for the control with the ring; after a
click with the mouse, and as the page opens, it starts the chat. Esc closes
an open list or the folder browser first, then the page.

A chat needs a folder and an account. **Tonarius tools** asks for Tonarius's MCP
tools at the chat's launch ([agents](agents-and-tools.md)), which it gets where Tonarius
can set them up then; a chat without them can still be typed into, and have
its model's questions answered, by another of your chats that has them
([Talking to sessions](agents-and-tools.md#talking-to-sessions)). **Git worktree** and
**Tonarius tools** start as Settings has them (worktree off, tools on) or as kept
for the folder. Flipping one is for that chat only: **Back** undoes it, and
**Keep for** the folder makes that box start so there from then on, leaving
the other as it was. Kept as Settings has both anyway, the folder goes back
to following Settings. Picking another folder starts the boxes the way that
one does, and a chat made with Ctrl+Shift+N takes that start.
The first row, **Temporary folder**, gives the chat a new empty folder
([below](#a-chat-in-a-temporary-folder)). Under **Recent folders** are the folders
Tonarius knows, by name in alphabetical order, each with where it is
and how many chats it holds, the selected one highlighted where it stands.
New chat selects the folder you opened it on, the last folder you made a
chat in there, or the only listed folder. With none selected the page says
**Choose a folder** beside the disabled **Start chat**. The **✕** of a
folder that holds no chats takes it off the list; the folder itself stays.
Taking the selected one off clears the selection.

In an environment, **Browse…** opens over the page in the selected folder, or in
`~/projects` (`/home/agent/projects`) when you have yet to choose one.
Choose **Use this folder** to select it, or browse elsewhere. The browser
accepts absolute Linux paths, `~`, and paths
starting with `~/`. To make a project
folder, open its parent under `~/projects`, choose **New folder**, enter
its name, and choose **Create folder**. Tonarius selects the new folder.

The window uses `~` for `/home/agent`. Hover over a shortened path to
see the full path. The pane menu's **Copy folder path** copies the full
working directory Claude Code or Codex reports. Docker approval always
shows the full working directory.

The account decides which CLI runs, and the settings follow. Beside each
account stands how much of its fullest limit is used, as the status bar
knows it, and under the list when that limit starts over. On a small window
it is only the share, and hovering over the account says of which limit. An
account that is
not signed in says so, and one that has used up a limit says when it can work
again. Either can still be chosen: a chat on a signed-out account opens on
the CLI's own sign-in, and **Sign in** leads to Accounts instead, as **Add
account** does. Both close the page, and what you picked on it is not kept.
Renaming the account the page last opened on keeps it the one it opens on.
An account whose folder was deleted, renamed or moved elsewhere is not offered.
Where that happens while the page is open, starting the chat says so, and
the page asks for another account. While the accounts folder as a whole cannot
be reached, as with its drive unplugged, the accounts stay on the page, and a
start says that instead. If it could not be reached since Tonarius started, the
page says so and shows the accounts once it can. Neither takes a chat or a
setting away: a chat on an account that is back starts when you click it or
show it again.

A folder a chat could not start in, such as one that no longer exists, is
said under the sentence, and **Start chat** waits until another is picked. A
chat whose folder has gone since says so in its pane instead of starting.

**Git worktree** is offered only for a folder in a git repository: both CLIs
make their worktree with git, so outside one the line says so in place of the box
and the chat starts in the folder itself. Ticked, it is a flag passed to the CLI
(`claude --worktree`, `codex --worktree`) and nothing more: **Tonarius does not
create or remove worktrees.** The CLI makes the worktree, and what becomes of it
is the CLI's:

- **Quit, an update, a core restart, the PC shutting down:** the worktree and
  everything in it stay, worktrees nested in it and their uncommitted files
  included, and the chat resumes in it at the next start. Tonarius ends Claude Code
  with a signal rather than its quit keys, so it runs its exit hooks and leaves
  its worktree alone.
- **Deleting a running chat:** The dialog closes immediately and the chat
  leaves the list and every board while the CLI quits in the background. If
  deletion fails, Tonarius shows a notice. Claude Code leaves as it would on your
  own Ctrl+C. A worktree git sees as clean (no change to a tracked file, no new
  file git would add, no commit) in a session you never named is removed, its
  branch with it, and what git ignores in it goes too: nested worktrees under
  its `.claude/worktrees/` among them. Anything else is kept: its "Exiting
  worktree session" question is answered Keep. To keep a clean worktree,
  commit to it, or leave a file git would add in it, before you delete the
  chat. Tonarius lets the removal finish and shows a notice naming the chat while
  Claude Code works. Tonarius waits for the removal before it quits or installs
  an update.
- **Deleting a chat that is not running:** nothing is removed. No Claude Code
  runs to leave, and Tonarius does not start one only to delete its worktree:
  remove it yourself with `git worktree remove` if you no longer want it.
- **Codex** keeps its worktree whichever way the chat ends: Codex removes one
  only when you pick Remove in its own worktree picker.

To isolate work some other way, create a worktree yourself with `git worktree
add`, open the chat in it as its folder, and remove it when you are done.

**A folder without git** is a folder like any other. Nothing in Tonarius needs a
repository: chats, helpers and leads run there on both CLIs, the Git worktree
box is not offered, and a chat started without the dialog (Ctrl+Shift+N)
in a folder whose kept start asks for a worktree starts in the folder itself.

Under the folders the page says whether the account trusts the one chosen, and
through which other folder where Claude Code goes by that one's trust. Where it
does not, or Tonarius cannot tell, a box there gives that trust, and only when you
tick it:

- **Trust it on** the account saves Claude Code's `hasTrustDialogAccepted`
  decision in the account's `.claude.json`. Leave it unchecked to decide in
  the chat. Claude Code requires this choice before it can start in a new Git
  worktree: the page then asks to trust the folder or do without the worktree.
- **Trust it for this chat** (Codex) lasts until you delete the chat.
  Deleting the chat clears its grant. What is trusted is the project: the Git
  checkout root, the main repository for a verified linked worktree, or the
  folder you chose outside Git. The page shows the project folder when it
  differs from your choice. Tonarius passes the grant on start and resume while
  the approved directory still matches. If it changes, or you leave the box
  unchecked, Codex handles consent. Accepting Codex's own prompt can still
  save an account-wide decision. Existing entries in `config.toml` still apply.

**Ctrl+Shift+N** opens the dialog instead when the folder is not trusted in the
account, since whether to trust it is yours to say.

At the end of each setting's line the page says where its value comes from: the
account's settings, the project's, the CLI's own default. Hover it for the
file and the key. Where no file names a model, the page names the one the CLI
runs on by itself, where the CLI says which, and lights the effort that model
starts on, where Tonarius knows it. Tonarius passes only what you pick on the page, for
this chat alone; the line then reads **Just for this chat** with the way back.
The rest is the CLI's own, as in a terminal: a new chat goes by its files, and a
resumed one comes back in the mode the CLI saved with the conversation (Claude
Code does not bring back `bypassPermissions` or `default`, and goes by its files
there). Modes are named as in the CLI's settings files.
Ticking or clearing **Trust it for this chat** reads them again,
since Codex takes a project's `config.toml` only where it trusts the project.
**Start chat** waits until the files have answered. A file Tonarius cannot read is
named under the sentence. A setting no other file gives then reads **not
known**, and the chat goes by that file all the same.

The model and effort controls dim while the catalog says **Asking…**.
Settings the CLI has saved, including Codex's model and effort, can appear
while the list is still loading. **Start chat** can go ahead during the ask.
If the catalog is unavailable, the dialog says so and asks again after the
CLI is installed or you finish signing in. It gives the reason where the CLI is
not installed on this PC or in the environment, or is too old to run: a list
Tonarius still had from before is shown then and may be out of date. Clicking a checked setting
keeps it as it was.

A model your files name that the CLI no longer lists is said to be **not in**
its list: the CLI may refuse it or run another in its place, and Tonarius cannot
tell which. Pick one from the list to be sure. Where Codex lists the model but means to
replace it, the page names the model Codex may offer as the chat starts.

**Claude Code:**

- Model: a drop-down of the models Claude Code offers this account, as its own
  `/model` does, older versions under **Older**. The first line passes no
  model and names the one your settings files give. **Default** leaves the
  choice to Claude Code. A model you
  pick is passed by its full id, such as `claude-opus-5-6`, so the chat stays on
  that version. To follow a family, set its alias (`opus`) in Claude Code's
  settings. Tonarius reads the list from the account's own Claude Code cache or
  asks Claude Code in the background for a signed-in account.
- Effort: `low/medium/high/xhigh/max` and `ultracode`, each with the hint
  Claude Code gives it, if any, as a tooltip. The level lit is the one the
  settings files keep for the model, else the model's default; hover the end of
  the line for the file and key. With an alias or when Tonarius cannot
  determine the level, Claude Code picks by its own settings (what
  `/effort` saved for the model) or the model's default. For a full id the dialog offers the levels Claude
  Code lists for it, none for one that takes no effort, such as Haiku 4.5. The
  account's top-level `effortLevel` counts only for older models, as in Claude
  Code; a project's or a managed one counts for every model.
  A level you pick is passed as it is and stays when you pick another model.
  Whether the model takes it is up to Claude Code: 2.1.354 ignores a level it
  does not know and runs at the default.
- Permissions (`permissions.defaultMode`): `default` (asks before edits and
  commands that do more than read), `acceptEdits` (changes files by itself,
  also with commands such as `mv` and `rm`), `plan`, `auto`, `dontAsk` (refuses what is not allowed
  already) and `bypassPermissions`. In `auto` Claude Code decides
  for itself, with its own review of risky actions. Where that review cannot
  run at all, it starts in its Manual mode, which asks first; where it cannot
  judge one action later on, it refuses that action ("Auto mode could not
  evaluate this action and is blocking it for safety"). With no mode set,
  Claude Code picks: 2.1.354 starts a chat in auto mode. `auto` and
  `bypassPermissions` count only in the account's settings and in managed
  ones. Claude Code ignores them in a project's own files, trusted or not,
  and goes by the account's mode; the page shows that one. A value that is
  no mode is dropped too, and the mode of the file below it counts.

Isolation runs `claude --worktree` (Claude Code 2.1.325's `-w, --worktree
[name]`), which makes `<folder>/.claude/worktrees/<name>` on a
`worktree-<name>` branch. Claude Code branches it off origin's default branch as
last fetched, and fetches itself only once a day: Tonarius does not fetch first.

**Codex:**

- Model: a drop-down from Codex's own catalog, in Codex's order: the list it
  caches for the account (`models_cache.json`), or `codex debug models`
  directly for an account that has never run; never another account's, since
  what an account may run follows its plan. The first line passes no model and
  names the one `config.toml` gives, or Codex's own default, the first model
  of its catalog, such as **Default · GPT-6**.
- Reasoning effort as that model takes it (`low … ultra`, each level's
  description as a tooltip). The level lit is the one a settings file names,
  else the model's default. With neither known, none is lit and Codex picks.
- Asking (`approval_policy`): `on-request` or `never`.
- Who answers (`approvals_reviewer`): `user` (you answer what Codex asks) or `auto_review`
  (a reviewer model approves or declines, and the turn goes on). It matters
  only where Codex asks.
- Sandbox (`sandbox_mode`): `read-only`, `workspace-write` or `danger-full-access`. With
  `read-only` picked, `network.enabled` gives its commands the network. Tonarius
  passes that pair as a permission profile of its own for the run, since
  Codex has no `sandbox_mode` for it.
- Each of the three is picked and passed by itself. What Codex's
  `--approve-for-me` turns on is `on-request`, `auto_review` and
  `workspace-write` together. `never` with `danger-full-access` is passed as
  `--dangerously-bypass-approvals-and-sandbox`.
- A value of `config.toml` the page has no choice for, such as a `granular`
  policy or a profile in `default_permissions`, is shown as it is written. A
  config saying `approval_policy = "untrusted"`, which Codex 0.169 refuses to
  start on, is named in an error and the chat is not started, unless a
  project's own config may say otherwise, when Codex decides.
- What a sandbox holds is Codex's own, not Tonarius's. Seen on Windows with Codex
  0.169.0: `read-only` writes nothing, `workspace-write` only the folder and
  temp (not `.git`); both read what you can, and their "no network" stops
  only tools that follow proxy variables (see
  [CLI compatibility](../cli-compatibility.md)). Where your account names no
  `windows.sandbox`, Tonarius passes `unelevated` so Codex can run commands at
  all; one you name is left as it is.
- Isolation runs `codex --worktree` (Codex 0.169.0): Codex checks the current commit out into
  `<account>/worktrees/<4 hex>/<repo>` on a detached HEAD. A resumed chat goes
  back into that checkout.
- **Settings → Trusted folders → Run shared hooks and the hooks of these
  projects without review** is on by default. When you start or resume a chat or helper, Tonarius approves new
  and edited hooks in the project's `.codex/hooks.json` and
  `.codex/config.toml` for that run. This applies to project layers Codex
  loads. For account trust, Codex checks the folder, then its project
  root, then its repository root. The first saved decision wins. A
  nested clone does not inherit the outer repository's trust. A trusted
  folder in Tonarius's Settings separately covers its subfolders. Sending
  another turn to a helper starts a new process too.
  **A hook an agent writes in a trusted folder can run outside Codex's
  sandbox in the next session or on resume without asking you.** Tonarius
  leaves plugin hooks, and the account's own, to Codex.
- The same switch covers the [shared hooks](library.md#shared-hooks) of your
  library, in every folder: each chat and helper Tonarius starts on a ticked account
  has the version you approved, without Codex's review. With the switch off
  Codex asks about them in a chat. A helper then runs without them, and its
  spawn result names them as `skippedLibraryHooks`, each with the reason.
- When you start an isolated chat from a main checkout under a trusted
  root, Tonarius approves eligible hooks from that checkout. Codex can run
  them in the worktree it creates under the account, even outside the
  trusted root. A command that uses a relative path can run a different
  copy of a script there.
- On resume, the requested folder must match the one saved by Codex.
  A registered worktree with its own `.codex` directory uses hook
  declarations from the main checkout. The directory can be empty.
  For trust granted only through Settings, both locations need
  to be under trusted roots, except when an isolated chat resumes in its
  saved worktree under that account, still registered to the same trusted
  main checkout.
- With the switch on, a hook of the project that Tonarius could not approve does not
  run in the chat. The status bar [tells you](window.md#what-waits-for-you), and
  the chat's **Properties** list how many and why. Type `/hooks` in the chat to
  review them, then start the chat again: until then both still say so.
- Codex can prompt for hook review in a chat. A helper skips
  untrusted hooks and its spawn result lists up to 64 of them as
  `skippedProjectHooks` with their event, command and `reason`. Long commands
  are shortened. For `folder outside codexTrustedRoots`, start the helper
  in a folder inside a trusted root, including when you create a worktree
  for it. For `.codex directory outside codexTrustedRoots`, check the main
  checkout's location too. Other reasons include `project layer not trusted
  by Codex` and `hook launch state exceeds 8192 bytes`. A hook with a field
  that Tonarius does not know is never approved for you. The reason names the
  field, and you can review the hook in Codex with `/hooks`. The same goes for
  an MCP tool hook whose `input` has a number with a fraction or an exponent,
  one beyond 64 bits or a negative zero.
  If the list of
  size omissions was truncated, a later skip can say `not granted at
  session start (launch state limit reached)`. A reason alone means
  Tonarius could not inspect a path, file or declaration. Later skips appear
  when `tonarius_session_get` includes `settings`. Tonarius leaves the account's
  saved decisions in place.
- With the switch off, only the trusted roots in Settings qualify: Tonarius
  grants eligible hooks at the first launch and keeps only matching original
  grants on resume. Later changes can show
  as `added after the session started` or `changed since the session started`.
  Elsewhere, Codex handles review. A running process can keep hooks in
  memory. The declaration hash covers the command text, so a script it
  invokes can change independently.
- Tonarius's New Chat creates a new session and checks its hook declarations
  again. Codex's `/new` opens another thread inside the running process and
  keeps the pane's existing grant set.

**What the dialog shows is read from the CLI's files** for that account in that
folder.
Claude Code: the account's `settings.json`, the project's
`.claude/settings.json` and `.claude/settings.local.json`, then the machine-wide
managed file and its `managed-settings.d` drop-ins. Claude Code
also has registry and server-managed settings, which Tonarius does not read or
show.
Codex: its machine-wide `config.toml`, the account's, then the
project's `.codex/config.toml` where Codex trusts it, then the managed ones.
What you pick belongs to that chat and is never remembered as a default.

**Ctrl+Shift+N** takes the folder and account of the chat on screen.
If there is no chat on screen or its folder is gone, it uses the folder
and account New chat would select on that target. It opens the dialog
when you need to choose a folder or account. Quick chat passes no setting, so
the CLI goes by its own files, and uses the folder's saved choices for worktree and Tonarius tools. A new
chat opens in a free pane or grows the board when **Auto-tile** is on. If
there is no room to add a pane, the chat opens full size over the board.

### A chat in a temporary folder

For a question or a trial that belongs to no project, choose **Temporary folder**,
the first row of the list. Tonarius makes an empty folder as you click **Start chat**,
not before: a page you cancel leaves none. It is named for the day, as in
`chat-2027-01-02-3fa94c`, and no name is used twice.

The chat in it is a chat like any other. It has the same tools, settings and
skills, writes to your other chats and is written to, and starts helpers, which
work in the same folder unless it names another.

**Where it is.** Under the lists the page says where new ones go:

| Accounts folder | Temporary folders |
| --- | --- |
| Tonarius's own, in Documents | `tonarius-temp` in Documents, beside it |
| one you chose, such as `D:\work\accounts` | `temp\tonarius-chats` beside it: `D:\work\temp\tonarius-chats` |
| one you chose at the top of a drive, such as `D:\accounts` | `D:\tonarius-temp` |
| in an environment | `~/projects/tonarius-temp`, in its volume |

Changing the accounts folder later moves none: those you have stay where they are, and
Tonarius still knows them. It makes none inside its own data folder, the accounts
folder or the Library, nor on a drive where it could not tell the folder from a later one
(FAT, exFAT, a network share), and says why.
If Documents is kept in OneDrive, so are they.

**Trust.** Neither CLI has seen the folder, and each treats it as any other new one.
The box on the page gives the trust ahead:

- **Claude Code** asks "Trust this folder?" as the chat opens, unless the account
  already trusts a folder above it; the page then says which. The tick trusts the new
  folder alone, on that account.
- **Codex** goes by its trust for the folder itself; that of a folder above does
  not count, but for the [trusted folders](settings.md#trusted-folders) in Settings, as
  `~/projects` is in an environment at first. Codex 0.180.0 asks "Trust this folder?"
  only where a folder has a `.codex/config.toml` of its own, so in an empty one it
  asked nothing. Older versions asked in every new folder. The tick trusts the new
  folder alone, for this chat.

**Deleting the chat** asks what becomes of the folder, with its whole path:

- **Delete chat, keep folder** leaves the folder and its files where they are.
- **Delete chat and folder** deletes both. There is no way back, and the files do not
  go through the Recycle Bin. In a folder that OneDrive or another cloud keeps in step
  they go from the cloud too.

The second is not offered while another chat works in the folder, or a helper that
stays. If the folder cannot be deleted, the chat is gone all the same, and Tonarius says why the
folder is still there.

**A folder left without a chat** stays until you delete it: Tonarius deletes none by
itself and does not remind you. They are listed in New chat under **Temporary folders
without a chat**, where choosing one starts a chat in it with its files, and in
Settings under [Disk space](settings.md#disk-space), where you can delete them. While your
chat list is still loading or could not be read, neither lists any: Tonarius cannot tell
then which have a chat.

Tonarius knows a folder by the record of having made it, not by its name. One
you rename where it is stays known by its new name. One you move elsewhere is yours
alone: Tonarius neither lists nor deletes it, until you move it back. So is a copy of one,
and one you bring back from a backup.

## The pane title bar

The title bar shows the chat's status, name, helper counts, launch folder,
model, effort, account and context use. Click the folder chip to open the
launch folder in the file manager, or hover for its label and full path. The chip
shows the repository name for a folder in Git. For a worktree it shows the
main repository's name with ⎇.

Open **…** for **Copy Tonarius ID**, **Copy session ID**, **Rename**,
**Delete**, and the details and controls that do not fit. The copy items
copy the full IDs and show hints where space permits. **Copy session ID** is disabled
until the Claude Code session ID or Codex thread ID is known.
**Minimize** takes the chat off the board.
**Close** asks before deleting the chat.
See [The window and panes](window.md#chats-and-boards) for board controls.

## Status

A chat shows **working**, **waiting** (for you), **background** or **resting**,
and **no core** while Tonarius's core is not running.
Tonarius reads status from the CLI's own signals, including Claude Code's hooks
and session files or Codex's hooks and rollout. Background means work such as
a shell or scheduled task is still active between turns; a chat whose own
turn is over while a helper of it still works on its answer reads background
too ([helpers](agents-and-tools.md#helpers)). See
[what counts as active](power.md#what-active-means).

A chat entering **waiting for you** raises a desktop notification when enabled.
Clicking it opens the chat. Configure the notification sound in Settings.

### A chat whose CLI failed

If a chat's CLI ended with an error, on the screen or off it, a strip above
its terminal says so the next time you open the chat, however you open it: the
exit code and the last line on the CLI's screen that is not empty. **Show
output** unfolds the last screen it left, opened at its end, and **Dismiss**
puts the strip away. Characters that would be invisible or turn the text
around are shown by their code, such as `\u{202e}`. The chat itself
starts again as always, and what the strip shows is not sent to the CLI. A CLI
that you or Tonarius stopped, or that ended without an error, leaves no strip.
Tonarius keeps this until the chat next starts, but not over a restart of its core
or the PC.

### A chat whose conversation was lost

If the PC loses power while Claude Code writes a chat's conversation, its file
can come back with nothing readable in it. The chat then opens as a new one, and
a strip above its terminal says so: the conversation could not be read, a new
one is open, and the old file is still there. Tonarius's log names that file.
**Dismiss** puts the strip away. Tonarius leaves a Codex chat to Codex, which opens it
or says why it cannot.

## Titles

Titles are the CLI's own. Claude Code names a session from its opening exchange
(the title it puts on a terminal tab) and writes it to the transcript; a
`/rename` wins over it. Codex threads use their name from
`session_index.jsonl`. The opening prompt stands in until a title exists. Rename
with the pencil on a sidebar row, **Rename…** in its right-click menu, or **Rename** in the pane's **…** menu.
Tonarius keeps the name you set.

## Going on with a chat on another account

Tonarius moves no chat between accounts. To carry on with one on another
account, say when its account nears a limit, do it by hand. A chat with Tonarius tools knows these steps: `tonarius_guide_get` gives them under the
topic `moving`.

1. Have the old chat write down where the work stands, in a file in the
   project, with the paths of what the new chat will need, its own
   scratchpad included (Claude Code keeps one per session, under the system's
   temp folder). If the old chat runs in a worktree its Claude Code made, the
   file and anything else the new chat needs go outside that worktree (see
   step 2).
2. Start a new chat on the other account in the same project, and point it at
   that file. If the old one is a Claude Code chat running in a worktree its
   CLI made, start the new one outside that worktree: deleting the old chat
   lets Claude Code remove it when git sees it clean ([Creating a chat](#creating-a-chat)).
3. Let the old chat's helpers finish, or stop them, then delete the old chat
   with them: in its Delete dialog, tick **Also delete the N helpers its
   agent runs**.

If the old chat cannot write the file (its account is blocked), another chat
of yours with Tonarius tools can: it reads the old chat and its helpers with
`scope: "all"`.

What does not come along:

- **Helpers.** They stay on their own accounts and answer only the old chat.
  The new chat, given Tonarius tools, can read them and wait on them with
  `scope: "all"`, but cannot send to, answer, stop or delete them. Their
  transcripts stay in their accounts' folders.
- **The scratchpad** (Claude Code). It stays where it was, under the old
  session's id, and nothing deletes it with the chat; the new chat has a
  scratchpad of its own and finds the old one only at the path it is given.

## Terminal input and clipboard

[The terminal](window.md#the-terminal) covers selection, copy, paste and
scrollback. **Shift+Enter** and **Alt+Enter** start a new line in the prompt
of both CLIs; in nano or vim in the terminal they are Enter, unless the CLI
asks you something meanwhile. Alt with an arrow
key goes to the CLI as it is (on macOS, Option+Left and Option+Right go as the
word keys). In both, Alt+Left and Alt+Right move a word. In Codex, with
nothing typed, they switch between its agents, and Alt+Up takes a queued
message back to edit it. In a Docker chat, Tonarius copies pictures and files into the
environment and pastes absolute paths such as
`/home/agent/pasted/2ad319/Meeting-Notes.txt`. Spaces and shell-special
characters become hyphens, and duplicate names get a number. Ordinary
paths need no quotes. The window and the environment core must match.
Tonarius deletes environment attachment copies after five days,
even if the chat still exists. Expiry leaves unrelated files beside
them. The CLI's own transcript may still contain what it read.
See [The terminal](window.md#the-terminal) for transfer progress and limits.

In a Docker chat, drag to select in the CLI's fullscreen view. If the CLI
copies on selection, Tonarius puts up to 100,000 UTF-8 bytes on your clipboard.
After a reported selection and before other input, you can also press
**Ctrl+C** to copy what you selected. Moving the pointer or turning the wheel in
between is fine; a click anywhere in the window is not, and the key then only
reaches the CLI. To select more than the pane shows, turn the wheel while you
hold the button, move the pointer a little, and let go.
In Codex, **Ctrl+O** copies its whole latest reply instead. Keep the pane
focused until the copy completes.

Guest output can substitute the text during that brief copy window. The
pane shows the character and line counts and a clipped first line of what
reached the clipboard. A character you could not see there, such as a soft
hyphen, is spelled out by its number: `\u{ad}`. Check the strip before pasting.

If the CLI answers your drag or the copy key and the text does not reach your
clipboard, the strip says so and why. If it still shows an earlier copy, that
one stays on the first line, as it is what you would paste. The reasons:

- The text is over 100,000 bytes. Copy it in parts.
- It has hidden characters, such as a zero-width space, marks that turn the
  direction of the text or tags, which could change what you paste. Those that
  are part of an emoji, a flag or a form of a letter are fine.
- The CLI's answer came too late, could not be read, or got mixed with other
  output.
- You pressed the key without a selection just before it, or clicked, typed or
  left the pane before the copy was done.
- You pressed **Ctrl+Shift+C**, **Ctrl+Insert** or **Cmd+C**, which copy only
  what you selected with **Shift**. Press **Ctrl+C**.
- The clipboard did not take the text, or not in time.

When the CLI sends nothing, as when **Ctrl+C** interrupts it, the strip says
nothing. Tonarius does not take a copy the CLI makes by a command, such as `/copy`,
and says nothing of it either.

To copy a command, drag without **Shift**, then press **Ctrl+C**, on This PC
and in a Docker chat alike. With [Copy on select](settings.md#new-chats) on,
the drag alone copies; it is off by default. Both CLIs break a long line
into rows to fit the pane, and only they know which breaks are theirs: their
own copy gives the command back as one line. In a Docker chat, read the
strip before you paste it into a shell.

When a CLI copy does not arrive, or to copy exactly the rows you see, hold
**Shift** while dragging to select in Tonarius's terminal, then press **Ctrl+C**
(**Cmd+C** on macOS). Every row becomes a line of its own, so a command that
was wrapped pastes as several: join them before you run it. Tonarius says so in
the pane when it copies more than one row. Such a selection holds only the rows
in sight. If the text under it moves or changes after you turn the wheel over a
CLI's fullscreen view, with **Shift** held or not, Tonarius drops the selection and
says so in the pane: **Ctrl+C** then goes to the CLI, which can take it as an
interrupt. If the CLI had nothing to scroll, the selection stays.

When the chat runs on Linux or macOS, **Ctrl+Z** and **Ctrl+Shift+Z** use
the CLI's composer undo shortcut when Tonarius can verify it. Claude Code uses
Ctrl+_ and supported Codex versions use Alt+Z. Both chords do nothing when
the CLI's version or keybindings leave the undo shortcut uncertain. This
applies to Docker chats even when the Tonarius window runs on Windows. Windows
chats and sign-in terminals use the CLI's native keys.

In a chat on This PC, **Ctrl+G** opens the whole prompt you are writing, pasted
parts included, in the [editor you set](settings.md#window), or in Notepad on
Windows if you set none (on a PC without Notepad, set one). Save and close it,
and the text is back in the prompt.
Both CLIs do this themselves: Tonarius gives them the editor as `VISUAL`. If
`VISUAL` or `EDITOR` is already set where Tonarius was started, in the `env` of
Claude Code's settings or in the `.env` file of a Codex account's folder, that
one stays; if Tonarius cannot read those files, it gives none. On macOS and Linux
with no editor set, Codex says that none is. Until the editor is closed,
messages from agents wait, as they do for a draft, and Claude Code leaves its
terminal blank.

In a Docker chat, **Ctrl+G** opens the prompt in nano, a small editor that runs
in the pane itself. **Ctrl+X**, then **Y** and **Enter**, saves it and puts the
text back in the prompt; **Ctrl+X**, then **N**, leaves the prompt as it was.
**Alt+U** undoes; **Ctrl+Z** does nothing there, nor after any editor until the
CLI shows its prompt again and Tonarius can read it. The editor in Settings is a
program of This PC and does not count here. To use another one that the
environment has, set `VISUAL` in the `env` of Claude Code's settings, or in the
`.env` file of the Codex account's folder. In a `.env` file a command with
spaces needs quotes, `VISUAL="code --wait"`: Codex skips the line without them,
and Tonarius does too. An environment whose image has no
nano yet goes by what is set there alone, and with nothing set the CLI says that
no editor is; [update its image](updates.md) to get nano.

## Opening a web link from an environment's chat

A program in an environment has no browser, so Tonarius opens its links in yours.
Hold **Ctrl** (**Cmd** on macOS) and point to a web address or a link in the
terminal. Tonarius underlines it and shows the site and the whole address in a strip
over the pane. Read it, then click with the key still held: the page opens in
this PC's default browser. If you click before the address has been there for a
moment, Tonarius asks you to click again. If the address is too long for the strip,
turn the wheel over the link with the key held; the site stays in sight.

The address shown is where the link leads, whatever its text says. Letters of
other alphabets in a site's name show as `xn--…`, so that a look-alike name
stands out. The end of the site's name is bold: the name that somebody registered.
On a host that many people share, such as `github.io`, the bold part is the
host's, and the part before it names the page's owner: in `name.github.io`,
`name`. Where a name or an address takes more than one row, a `…` marks each cut.
A pane too narrow for the name says so and opens nothing: widen it.

Tonarius opens `http` and `https` addresses only. It does not open:

- An address inside this PC, its network or the environment, such as
  `localhost`, `192.168.1.10` or `printer.local`. The strip says so. For a public
  address in numbers that is this PC's or on its network, the pane says so after
  the click. To reach a server that runs in the environment, type its address in
  your browser yourself.
- An address with a user name or password in it, or one longer than 2,048
  characters.
- An address Tonarius cannot read whole, such as one that a table or the edge of the
  pane cuts. Widen the pane, or copy the address.

These last two are not underlined. While Tonarius runs as administrator it opens no
browser.

A click without the key goes to the CLI. In a chat on This PC,
Claude Code and Codex open their links themselves.

## Opening a file or folder from a chat

Hold **Ctrl** (**Cmd** on macOS) and point to a path in the terminal.
Tonarius underlines a recognized path, shows a hand cursor, and displays the
resolved target in the pane, with what a click does: **Open folder** or
**List folder** for a path that ends in a slash, **File** for one with a line
number, and **File or folder** for any other, since Tonarius looks at the disk only
when you click. Long targets wrap. If the preview takes more
lines than fit, scroll the wheel over the link while holding the key.
Relative paths use the session's start folder, including a worktree known at launch,
regardless of a later `cd`.
A token counts as a path if it contains a slash or backslash, has a file
name extension, is a dotfile like `.env`, or is a local `file://` URI.
Plain words and dotted version numbers are not links. Nor is a site's name
written without `https://`: a token whose part before the first `/`, `?` or `#`
is a name ending in `.ai`, `.com`, `.dev`, `.edu`, `.gov`, `.io`, `.net` or
`.org`, such as `example.org` or `example.com/a/page.html`. A file or folder
named like that is a link only as `./name` or by its full path. A name whose
part before the first dot ends in `file`, such as `Dockerfile.dev` or
`Procfile.dev`, stays a link. A git remote such as
`git@example.com:user/repo.git` is not one, nor is a site's name in bold's
asterisks or in quotes, or written as `*.example.com`. In a Docker chat the
paths are the environment's own, and its files open from there.
A path after a name and a colon, such as `shop:/srv/app`, as `docker cp` and
`scp` write it, is a link only in a chat of that environment: where the name is
the environment's, its container's, or the container's ID (whole, or its first
12 digits or more). Any other path of this form is on a machine Tonarius does not
open files from.
A path with spaces is a link as a whole only inside quotes that are on the
screen. Claude Code and Codex show a path written in backticks without them, so
`E:\work\my files\one.txt` in a reply links only up to its first space: read
the target Tonarius shows before you click. Tonarius recognizes `path:line:column` and
terminal hyperlinks to local files. For a hyperlink it shows and opens the
address behind the text, not the text. Brackets around a `file://` address
on one line are not part of it.

Click while holding the key to open the file in a read-only panel over the
board. Text files show line numbers. If the link includes a line number,
Tonarius scrolls to it and highlights it. Markdown opens rendered unless the
link names a line, and you can switch between Rendered and Source.

A link in rendered Markdown can open another local text file in the same
panel. Relative links use the displayed file's folder. Tonarius shows a message
for unsupported links and for files it can't read, including missing files,
binary files, and files over 2 MiB.

Source wraps long lines and lets you select and copy text. **Ctrl+F**
(**Cmd+F** on macOS) opens Find when the viewer has keyboard focus and no
panel or dialog is in front. Find switches rendered Markdown to Source.
The terminal keeps the shortcut while it has keyboard focus.
**Open folder** opens the file's parent in the file manager. On macOS the Finder
shows it in the folder it is in, as it does for a folder in the terminal.
**Open in editor** opens the file in the [editor you set](settings.md#window),
including files the viewer can't preview. Windows uses Notepad for files on
This PC when the setting is blank, and the viewer says so if the PC has none.
If the editor can't start or the file fails the local-file check, the
viewer shows a message.
If the file changes on disk, **Reload** refreshes the displayed snapshot.
If Tonarius's core restarts or the connection to an environment is interrupted,
the text stays, and the viewer says that later changes don't show. Use
**Reload** then too. When a reload fails, the viewer says why and keeps the
text it has.

For a file in a Docker environment there is no **Open folder** or **Open in
editor**: programs on This PC can't reach it. **Copy path** copies its path
in the environment. Links in its Markdown open files in the same
environment. If the environment is stopped or doesn't answer when you open
or reload a file, the viewer says so.

A folder's path on This PC opens in the file manager. On macOS the Finder shows
the folder in the one it is in, since opening an app's folder would start the
app. Tonarius opens plain folders on this PC's own drives only: for a link, a
junction, a network folder or a name that stands for a part of Windows, and for
a folder that is gone, it says why instead.

A folder of a Docker environment is listed in the panel, since the file manager
can't reach it: folders first, then files with their sizes. Click a folder to
go into it, **Up** for the one above, a file to open it, and **Back** for where
you were; or go through them with **Tab** and press **Enter**. Links are shown
and not followed. A name shows its hidden characters spelled out, such as
`\u{202e}`. The list has up to 1,000 entries and says when there are more. It
is read when you open it, and only read: nothing in it can be changed from
there.

The terminal keeps the keyboard when the panel opens. Click inside the
panel to focus it, or use Escape or the close button to dismiss it.
