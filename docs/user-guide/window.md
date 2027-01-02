# The window and panes

Tonarius stays connected to **This PC** and all running Docker environments.
A single board can hold panes from several targets. A disconnected
environment can still have running sessions. Only This PC can open files on the desktop,
install app updates or control power.

Notices above the board name the target they belong to. If Tonarius cannot
read an environment's chat list, restore the file and click **Retry**
on that line. You can do this while working in another pane.

Tonarius's native window has a sidebar of chats, a board of terminal panes and a
status bar. The title bar holds the board controls, Menu and the theme switch. Drag it
to move the window or double-click it to maximize. In a maximized window, close
answers up to the very top right corner of the screen. The window uses Cascadia
Mono and offers light, dark and system themes. On Windows and macOS Tonarius
follows the system preference for reduced motion. Screen readers are unsupported.

**Size.** The window follows the display's scaling (Windows' "Scale" for each
monitor, including a move to a monitor with another), and on Windows its
"Text size" (Settings, Accessibility) as well. On
top of both, **Size of everything** in Settings (80% to 250%, 100% to start)
makes everything in the window bigger or smaller, the terminals included:
Ctrl+= (or Ctrl++) and Ctrl+- step it, Ctrl+0 puts it back to 100% (Cmd on
macOS). The
choice is kept with the chat list and applies at once; each terminal
measures its cells again and the CLI is told its new size. A change to
Windows' text size applies the next time the window is brought to the front.
At 100% the window's text is 12 px and the terminal's 14 px, times both. A
window too small for the scale is drawn at the largest one that leaves every
control in reach (as much room as a 683x400 window at 100%), and grows to
the full scale as the window does; Settings says so while it is held back.

Closing the window hides it to the tray while the core and its sessions keep
running. The tray menu offers **Open**, **Restart window** and **Quit**.
Starting Tonarius again from the same data folder opens its existing window. Tonarius
remembers the window's placement, including which monitor it was on. If the
window cannot open, for example when no usable graphics device is available,
Tonarius reports the error and where to find its log. An existing core keeps
running its sessions.

## G-SYNC and other variable refresh

Tonarius draws only when something changes. On a monitor with variable refresh (NVIDIA G-SYNC, AMD FreeSync)
that follows a window's frames, the whole monitor would then slow down to
Tonarius's pace, its lowest refresh, and everything on it would stutter, most of
all with Tonarius maximized. So, on Windows with an NVIDIA driver, Tonarius turns
G-SYNC off for its own `tonarius.exe` in NVIDIA's settings the first time
it starts, as NVIDIA does for browsers and Windows Terminal: it adds a
profile of its own, "tonarius native window (G-SYNC off)" with a short code
after it, holding `tonarius.exe` from the folder Tonarius runs from and one
setting, "G-SYNC - Application State" at Force Off. It changes no other profile,
not even one that has a program named `tonarius.exe`, unless you say so (below).
If you change the setting there afterwards, Tonarius leaves your choice alone.
A clean install of an NVIDIA driver removes the profile; Tonarius makes it again
the next time it starts. It cannot tell that from a profile you deleted, so
that one comes back too: if you want G-SYNC for Tonarius, set it in the profile
rather than deleting it.
If you move a portable Tonarius, it adds the new folder's exe to the same
profile. Uninstalling Tonarius removes the profile, or, if you added settings or
programs of your own to it, only Tonarius's part. If NVIDIA's driver does not
let the uninstaller do that (it may want administrator rights), or the
uninstaller cannot tell that Tonarius has closed or that it removed all of
Tonarius's part, it says so; the profile then does nothing without Tonarius's exe,
and you can remove it in the NVIDIA Control Panel. Tonarius run as
administrator, and its uninstaller run that way, leave NVIDIA's settings as
they are. While you type, click or scroll, Tonarius also keeps
drawing at the monitor's full rate for a second after each input, on any
graphics card.

A profile that holds an exe's name lets no other profile have a program of that
name. NVIDIA ships such profiles for games, though none for `tonarius.exe` that we
know of, and you may have made one. Where Tonarius runs under a name such a
profile holds (a copy you renamed to a game's exe, say), it cannot have a profile
of its own and asks in a line at the top of the window: that profile holds the
exe's name, so Tonarius can't turn G-SYNC off for itself alone; turn it off in
that profile? That setting applies to every program in the named NVIDIA
profile, including programs with other exe names.

- **Turn off** sets "G-SYNC - Application State" to Force Off in that
  profile, and nothing else: no other setting, no program added or removed.
  Tonarius remembers the change and leaves later choices in the NVIDIA Control
  Panel alone. If the profile goes back to its default, as after a clean
  driver install, Tonarius asks again.
  Uninstall leaves the shared profile as it is. To change it
  again, use the NVIDIA Control Panel's **Program Settings** for that profile.
- **Not now** asks again the next time Tonarius starts.
- **Don't ask again** hides the notice on future starts. You can still
  turn G-SYNC off in **Settings → Window**.

The **NVIDIA G-SYNC** row reads the current setting for Tonarius. If you changed
Tonarius's own profile, **Turn off** can reapply Force Off there; if the profile
is gone, it makes it again. A change may count only from the window's next
start: **Restart window** in the tray does that and keeps the chats. When the driver
uses a shared profile, the row tells you which profile the change affects.
If Tonarius already changed that shared profile and G-SYNC was turned back on
there, Settings gives the manual
Fixed Refresh steps.
Tonarius hides the row when there is no NVIDIA driver. A test build or a Tonarius
running as administrator can show the status.

If NVIDIA's driver does not let Tonarius change the setting at all, Tonarius says so
in Settings and may show a notice at the top of the window. Then,
or if you would rather leave the shared NVIDIA profile alone, or if the screen
still stutters while Tonarius is open, set it yourself: in the NVIDIA Control Panel, open **Manage 3D
settings**, **Program Settings**, add Tonarius's exe from the folder Tonarius is
installed in (`tonarius.exe`, or the name the window's line gives), set
**Monitor Technology** to **Fixed Refresh**, click **Apply**, and restart
Tonarius. If the Control Panel then shows a profile of NVIDIA's for it, the
setting applies to every program in that profile. Choosing "Enable for
full screen mode" instead of "windowed and full screen mode" under **Set up
G-SYNC** helps too. With another graphics card or driver, turn variable
refresh off for `tonarius.exe` in its own settings (AMD Software: a profile
for `tonarius.exe` with FreeSync off), or give the monitor a fixed refresh rate in
Windows' display settings (no "Dynamic" rate).

## Chats and boards

**The list is kept safe.** The window keeps it in `window\chats.json` in
Tonarius's data folder. It is the only copy of your chats, so the window
never writes over a list it could not read: if `chats.json` is there but
cannot be read (another program holds it, say), a line says so and nothing
is saved until **Retry** (or the next start) reads it. A list that reads
only in part (one from a newer Tonarius, or with a chat of a CLI this Tonarius does
not know) is used for what can be read, and the file as it was is kept
beside it as `chats.kept-<time>.json`; a file that is not a list at all is
put aside as `chats.unreadable-<time>.json`. A line names the file either
way. If a save fails, a line says so and Tonarius keeps trying until it works.
A list grown past 64 MB, which Tonarius could not load again, is not saved
either: the line says so, and deleting chats or folders you no longer need
makes room.
Tonarius does not quit while the list is not saved: Quit (from the tray, an
update, or closing the window where there is no tray) waits for the save,
and where it fails the window comes up with a line saying so, **Retry** and
**Quit anyway** (which quits without what was not saved). Signing out or
shutting Windows down does not wait: Tonarius tries once more and notes it in
its log. The window's size and place have a file of their own
(`window-state.json`), so a resize never touches the list; a file there
that is not a window's place is put aside as
`window-state.unreadable-<time>.json`, not written over, and one that
cannot be read at all is left alone and the window's place not saved that
run. After a power cut the window comes back where it last was.

**Shared boards.** The five boards and their dividers belong to the
window. Open a chat from any target in the sidebar. If it opens over the
board, use **Show here** or **To board** to give it a pane. Switching focus leaves the
other terminals running. Stopping an environment leaves its places on
the board. Removing the environment clears just its places in every layout.

**Title bar.** Five fixed boards, I to V, the layouts 1 to 4 (panes), **Clear board** (empties the
board's panes and evens out its dividers, every chat stays listed), **Auto-tile** (on: a new chat with
no free pane grows the board by one pane, up to four, and taking a chat off
the board shrinks it), and the theme. In a window narrower than 1050 px the
captions "Board" and "Panes" go and Auto-tile and the theme button say less
(Auto-tile is pressed in while on), so every button stays in reach at the
smallest size. **Menu** opens Accounts, Library, [Shortcuts](#every-key-there-is), and Settings. In a window narrower than 800 px, Clear board
and Auto-tile move into Menu too. A board's or a layout's button names itself (and the layout's
key) when the pointer rests on it. You can click any board's button, including
one whose sidebar is empty.

**Sidebar.** The current board's chats are grouped by target, then launch
folder. Use the arrow beside a target to fold its list. A stopped
environment has a **Start** button, and one in trouble **Open in
Environments**, which leads to [its page](environments.md). Click a folder header to fold it or open it. Its **+** starts a
new chat in that folder on that target. **+ New chat** lets you
[choose the target](chats.md#creating-a-chat) and start a stopped
environment. The pin beside it keeps the list
open. Unpin it for a narrow strip of status dots, with a marker on the
selected chat. Hover over the strip to open the list across the board,
then move away to close it. A steady green dot marks a working chat.
Yellow (amber in the light theme) means waiting for you, aqua means busy in the background, and a
hollow ring means resting. A smaller ring means Tonarius cannot tell, because the
chat's core is not running.

A chat row shows its account, any draft in its composer, and its pane
number. With one pane, the number is its place in the focused target's list (what
**Ctrl+digit** reaches). Folded groups and folders have no row shortcuts. On the selected row or the row under the pointer,
the pencil and bin take the place of the account. Use them to rename a
chat or open the delete confirmation. The right-click menu also offers
**Copy Tonarius ID** and **Copy session ID**, each with an ID hint. The second
item copies the full Claude Code session ID or Codex thread ID and is
disabled until Tonarius knows that ID. [Tonarius's tools](agents-and-tools.md#talking-to-sessions)
can use either full ID to find the chat. Rest the
pointer on a row or dot for the full chat name, account, and any draft
badge, or on a folder header for its path.

Press **F6** to focus the sidebar, then **Tab** to move through rows and
their buttons. On a row, **Enter** opens the chat, **F2** renames it, and
**Delete** opens the confirmation. **Shift+F10** or the **Menu** key opens
the row menu. Use the arrow keys to choose an item and **Enter** to run it.
Press **F6** again to return to the board.

The row menu's **Pane** buttons send the chat to a pane of the board on
screen. A chat that is not on the board takes the pane; the chat that was there
leaves the board, runs on and stays listed. A chat already in another pane
swaps places with the one there. The pane it is in now is marked. **+** adds a
pane for it, up to four. **Left** and **Right** move along the buttons.

**Dragging.** Drag a chat's row onto a pane to put it there by the same rules,
or a pane's title bar onto another pane to swap the two. The pane it would land
in is marked. **Esc**, letting go anywhere else, switching to another window or
a dialog opening cancels the move.

**A chat whose CLI has exited.** While it stays on screen, its pane says so,
also after it swaps places. Once it has been off screen, bringing it back
starts its CLI again, whether you click its row, use a **Pane** button or drag
it onto a pane.

**Panes.** The title bar shows the status, draft indicator, name, helper
counts, launch folder, model, effort, provider-colored account and context
use. Click a helper count to open the Working or Waiting tab for that chat.
The model and effort are those of the chat's last answer, so they follow a
`/model` or `/effort` typed in the chat once it has answered again (in Codex,
as its next turn starts). Until the first answer they are what you picked, or
the default the new-chat dialog showed; with neither known there is no chip.
Hover for which of these it is, and for what you picked where that differs.
The chat still starts again on what you picked. The chip leaves out the
`claude-` of a model's id; hovering and the **…** menu show it whole. After an
answer that names no effort there is no effort chip; a Codex chat in an
environment whose Tonarius is older has none after its first turn.
Click the folder chip to open the launch folder, or hover for its label and
full path. A Git folder's chip
shows its repository name, with ⎇ for a worktree.

The **…** menu always offers **Copy Tonarius ID**, **Copy session ID**,
**Rename** and **Delete**. Use
**Move to pane N** and **Swap with pane N** to arrange chats on the board, or
drag the title bar onto another pane.
**–** (Minimize) takes the chat off the board. It, **…** and **✕** (Close) stay
in the header however narrow the pane is. As a pane narrows, the helper
counts shorten and effort, context and then model move into **…**; where a
header has more to show than room, the draft indicator, the account and the
folder follow.
The name, draft indicator, folder, model, effort, account and context are shown
whole while the bar has room for them, and shorten with an ellipsis where it has
not, the name first. The menu offers
**Open folder** when its chip is hidden. Header **Close** and menu
**Delete** open the same confirmation as the sidebar's **Delete**.
Press **Shift+F6** to focus the pane controls, **Tab** to move between them,
and **Enter** or **Space** to use them. A bottom pane's menu opens over its title bar
where there is no room for it below, and scrolls where the window is too
low for all of it. The panes sit on the board, Gruvbox's warm tan in the
light theme and a near-black a step lighter than the terminals in the dark one,
which shows in the gaps between them as their separator. The
dividers between panes are: drag one to give the panes on either side more or
less room (each keeps at least 15% of its row or column). Each layout of each
board keeps where its dividers were left, across restarts too. A click
on a pane puts the keyboard in it. A pane whose core is being found or
replaced waits and says so; it never fails for it.

**Peek.** A click on another chat in the list opens it full size over the
board, which stays as it was, with one pane as with several. **Show here**, or a
double click in the list, puts it in the pane you last worked in, and the chat
there leaves the board and runs on. **To board** gives it a pane beside the others (a free
one, a new one by auto-tile, or else the pane you last worked in), the menu puts it in
a pane of your choice or deletes it (**Delete**, the same dialog as a pane's
**×**: nothing goes until you confirm), and **Close** puts the board back. A
chat in another pane is held up over the board the same way (**Back** puts it
back), and a double click goes to its pane. Alt+1 to Alt+4 does that for the
chat in that pane: the same key, Esc or **Back** puts it back, and another
pane's Alt+digit holds that one up instead. A click on the chat of the pane
you work in takes the keyboard back there, and one on the chat that is up puts
the board back.

Esc closes the peek, whether or not its terminal has the keyboard. To
interrupt the peeked chat, turn its prompt down or close a menu of its CLI,
press **Shift+Esc**: the CLI gets an Esc for each press, and none while a dialog or a
window such as Settings is open over the peek. So where the CLI says "esc to interrupt",
that is Shift+Esc in a peek. Right after Esc has closed a peek, further Esc
presses do nothing until you have pressed none for half a second, so that they
do not interrupt the chat underneath. A peek opens without giving its
terminal the keyboard; click in it or start typing, and what you type goes to
the CLI, the first key included. Enter is the exception: the first one only gives the
terminal the keyboard, so that pressing it twice in the list does not answer a
request you have not read.

**Keys.** The main ones; **Menu** → **Shortcuts** has [all of them](#every-key-there-is), the CLIs' too.

| Keys | Action |
| --- | --- |
| Ctrl+N / Ctrl+Shift+N | new chat / quick chat |
| Ctrl+Shift+1..4 (Cmd+Option+1..4 on macOS) | layout |
| Ctrl+1..4 | the keyboard into that pane; with one pane, that chat of the list |
| Alt+1..4 | hold the chat in that pane up over the board (the peek); the same key again puts it back |
| Ctrl+Shift+W | the next chat waiting for you |
| Ctrl+Shift+L | the dialog of the [request](#requests-in-the-corner) in the corner, or of one you put aside |
| Ctrl+Tab | the next board with chats on any target, wrapping from V to I. Chats in folded folders count. If no other board has chats, stay on the current board. |
| Ctrl+Shift+Tab | the board with chats before this one, the same way round |
| Esc | close what is open, one thing for each press: a menu, a rename, a window such as Settings, the file viewer, the peek; with nothing open it goes to the CLI |
| Shift+Esc | in a peek, an Esc for its CLI; otherwise as Esc, but it closes no dialog, no window such as Settings, and no title bar or list menu |
| Ctrl+= or Ctrl++ / Ctrl+- / Ctrl+0 (Cmd on macOS) | window scale a step up / a step down / back to 100% |
| Alt+F4 / Alt+Space (Windows) | close the window / open its menu, as in any program |

On Windows the digits are the keys of the digit row (or the keypad) whatever your
keyboard layout prints on them: on a French keyboard, Ctrl+1 is Ctrl with
the `&` key. A key that means nothing at the moment (Ctrl+3 with two panes,
Alt+2 with one pane or an empty second pane, Esc with nothing up) goes to
the CLI as typed. Ctrl+C and Ctrl+V are the terminal's. Neither CLI binds
Alt+digit or Ctrl+0. The terminal sends nothing for Ctrl+=, Ctrl+- or
Ctrl+0, so the window takes them wherever the keyboard is, also after the
Ctrl+X with which Claude Code has chords of its own on Ctrl+= and Ctrl+-.
Claude Code's undo is Ctrl+_ (Ctrl+Shift+-), which goes to it; Ctrl+- is
the window's, as it is Windows Terminal's. In Codex Ctrl+Shift+- is the same
key as Ctrl+/, which opens and closes its side conversation.

With Library, Shortcuts, Settings, Accounts or a chat's properties open, Ctrl+Tab and
Ctrl+Shift+Tab change the board behind, and what you type stays in front.

When Library, Shortcuts, Settings, Accounts, a chat's properties or a dialog closes, by
Esc, its ✕ or a button, the keyboard goes back to the active pane. A dialog
closed over one of those windows gives it back to that window.

While a target's core is unavailable, its chats show **no core** and
Ctrl+Shift+W skips them. Chats on other targets keep working.

A chat that starts waiting sends a desktop notification if enabled in Settings.
With multiple targets the notification names the target. Click it to open that chat.

### Every key there is

**Menu** → **Shortcuts** lists every key of Tonarius, of Claude Code and of
Codex: the key, what it does, where it holds, and a note. It only shows keys:
Tonarius's are fixed, and a CLI's are changed in the CLI or its file.

- **Tonarius** has the keys of the window, a chat's terminal, the panels and the
  text fields.
- **Claude Code** and **Codex** have each CLI's defaults with your own bindings
  over them. Yours come first, marked **Your binding**, or **Unbound** for a key
  or an action your file leaves without one. A binding Tonarius cannot
  make out is shown as it is written, marked **Not known**. **Your bindings** and **Clashes** narrow the
  list.

Two marks say that a key does not do in a chat what the CLI has it for:

| Mark | What happens |
| --- | --- |
| **Taken by Tonarius** | Tonarius acts on the key and the CLI never gets it: Ctrl+N starts a new chat |
| **Unavailable here** | a terminal has no code of its own for the key. It arrives as another (Ctrl+Shift+B as Ctrl+B), or not at all |

The note says which, and the keys that do the same and come through. Beside
**Send the message** it names the keys that start a new line instead.

Your own Codex bindings can share a key with one of Codex's. Where Codex's gives way, the
page leaves it out. Where it does not, the note says whether Codex refuses the file
for it or asks one of the two first. It also says so where the keys of your `leader` and the
shortcuts written with it make more than the 1,024 chords Codex takes.

**Find a key.** Type in the search: a part of a key's name, of what it does or
of where it holds. Or choose **Press a key…** and press it: the page shows what
Tonarius, Claude Code and Codex each do with it. What you press does nothing
else then, so Ctrl+N starts no chat. For a shortcut of two keys press both, one after the
other. Esc ends this, and Tab goes to **Cancel**: to look those two
up, type `Esc` or `Tab` in the search. Any key can be typed so, as `Ctrl+Shift+W`
or `ctrl-shift-w`. Alt+F4 and Alt+Space stay Windows' own.

**By the keyboard.** Tab goes round the page's controls and to the page itself: with
the ring round it, Up, Down, PageUp, PageDown, Home and End scroll it.

**Whose bindings.** The page reads `keybindings.json` of a Claude Code account
or `config.toml` of a Codex account, and never writes either. It starts with the account of the chat
you opened it over; choose another at the top right, one in a Docker environment
too. **Open file** opens the file in your editor, and the page reads it again when you come back to the window.
If a file cannot be used (it does not parse, is too large, is a link or has a second hard link), the page
says why and shows the defaults. It also shows the defaults for an environment
that is not connected. For Codex it reads only the account's file: a project's own
config, a profile or a launch option can change keys too.

**Which version.** The line at the top names the CLI version the defaults are of, and
the version the chat runs. When they differ, some defaults may too.

### Chats that ask you something

A chat can end its turn with a question in its report. If the report's last
line says so, Tonarius shows the chat as waiting for you, in the list, in its pane
and in the status bar, and Ctrl+Shift+W goes to it. By default it looks for
`AWAITING OPERATOR` and for `QUESTIONS: 1` or more, at the start of that line,
after `STATUS:`, or after a ` · ` in it. Change the texts or turn this off in
**Settings → New chats**. Ask your agents to end their reports
that way, for example in your instructions file.

- A chat that works on with a question open (`STATUS: WORKING · QUESTIONS: 1`)
  stays **working**, with a yellow **1 question** beside it.
- The status bar counts the questions of all chats in a pill of their own, those
  that wait for the answer and those that work on.
- The notification says with how many questions, and whether the chat waits or
  goes on, where the report says either: `STATUS: SESSION COMPLETE · QUESTIONS: 1`,
  or `QUESTIONS: 1` alone, says neither. A chat that waits notifies you each
  time. Any other does when it has more questions than before, or the first
  since you last wrote; so a bare `QUESTIONS: 1` in one report after another
  notifies you once.
- It ends when you write to the chat, a command file or a skill
  (`/review`, `$review` in Codex) included, when a newer report has a status line
  without a question (`STATUS: WORKING`, `STATUS: SESSION COMPLETE`), or with
  **Clear question** in the chat's menu, in the list or the pane. Tonarius's own
  notices typed into the chat do not end it, nor does a message from another
  session, a command such as `/model`, or a report with no status line. After a clear, the same question repeated by a chat that goes on
  stays away.
- It stays when the chat's CLI ends and when Tonarius restarts, without a second
  notification, whether you open the chat again or not. A fork of the
  conversation keeps it too.
- Helpers are not marked: their parent chat hears their questions. A chat whose
  helpers still work is.
- It keeps neither the PC awake nor
  [an action set for when every session is done](power.md) waiting.

#### Answering them

Click the question mark, in the list or the pane, or choose **Answer questions…**
in the row's menu. The pane's **…** menu always has it, also once the mark is out. A sheet shows the questions of the chat's last report as they were
written, a field under each. Answer the ones you want to and press **Send**: the
answers go into the chat as one message of yours, in the order of the questions.
The unanswered ones stay out of it, and the question mark goes out as after
any message. Enter writes a new line; Tab goes to the next field.

- The line at the top says which chat, on which account, the message goes to.
  **Read the message** shows all of it before you send it.
- A report that could not be split into questions is shown whole, with one field
  for a reply. Which line the questions stand under is set in
  [Settings](settings.md#new-chats).
- The message never interrupts a turn and never answers a dialog of the CLI's. Where the chat
  is at work, or shows a dialog, it waits and the sheet says for what.
  **Take back** stops it until it is typed. In Claude Code a text of
  yours in the prompt is put aside and comes back; in Codex the message waits until that text is
  sent or deleted. A chat that is not running gets a minute to come back; after that
  nothing is sent, and the answers stay in the sheet.
- Nothing you write is taken as a command or a key: `/clear` in an answer arrives as
  the word.
- The answers go to the conversation that asked. After `/clear`, or once the chat is
  deleted, nothing is sent and the answers stay in the sheet.
- What you write is kept as you type, per report: when you close the sheet or Tonarius,
  when a send fails, and when a newer report comes. **Unsent answers to earlier
  reports** has the older ones. They go once they are sent, when you clear the fields, or with the
  chat. Tonarius keeps the answers to 200 reports, 8 MB in all: past that, the ones you wrote
  longest ago go. If it cannot read some of them, the sheet says so and the file stays.
- You can close the sheet after **Send**. If the answers do not go in, a notification
  says so, also after Tonarius was restarted in between. If Tonarius cannot tell whether they arrived, look into the chat, then press
  **They arrived** or **Send again**: it sends nothing twice by itself.
- If the answers stand in the chat's prompt unsent, press Enter there or delete them. The
  next message that Tonarius puts into the chat sends them along.

#### Question pages

A question page is a longer list of questions that an agent lays out, with
options, recommendations and pictures. A chat with Tonarius tools can make one on This PC
or in a Docker environment, where it has more to ask than fits a message well. You can also
ask for one. Tonarius keeps and opens the page on This PC.

A new page is marked as a question is: a yellow **1 page** at the chat in the list, **1 new page** in its
header, and one notification. A chat at rest counts as waiting until you have opened the page. Nothing
opens by itself and nothing takes the keyboard from you.
Several unopened pages from the same environment may share a notification.

- **Pages** in a chat's header, there once it has made a page, lists that chat's, and so does
  **Question pages…** in its menu. **Question pages** in the title bar's **Menu** lists those of all chats.
- The list says how far each page is: **Unanswered**, **In progress**, **Sent**, **Waiting to go in** while
  the chat has yet to take your answers, and **Did they arrive?** where only you can tell: open the page to say. **Cannot be read** is a page whose file is damaged.
- **Open** or **Continue** opens the page. Answer as far as you like and come back another day.
- A page's **…** menu has the rest. **Save a copy to Downloads** makes one file with the questions, the pictures and your
  answers, which any browser shows and prints. It never replaces a file. Of a page that cannot be read you get your
  answers alone.
- A page goes 90 days after you last opened it. **Pin** keeps it. One with answers that were not sent stays too.
  **Remove** takes it away for good, and asks first where there are such answers, also where you gave them a moment ago.
- A page outlives its chat. It stays in the list of all pages, where you can read, answer and copy it. The
  list says why its answers cannot be sent any more.

A page opens when you click it, never by itself, in a window of Microsoft Edge or Google
Chrome without tabs or an address bar. That window has none of your cookies,
sign-ins or extensions. With neither browser on the PC, Tonarius says so each time and can use your
default browser instead, whose extensions can read the page. On macOS it is
always the default browser. While Tonarius runs as administrator it opens no page.

- The line under the buttons says which chat and account the answers go to, and which
  Docker environment the chat is in. These words are Tonarius's. The title, the questions and
  the captions of the two buttons are the agent's, in the chat's language.
- Choose an option, write a comment, or both. **Clear** takes an option back.
  **Next unanswered** goes to the next question that is open; in a wide window all
  of them are listed at the side. A click makes a large picture larger.
- Each answer is saved as you give it. The line at the bottom says when it is. You can
  close the window and go on another day.
- The first button saves. The second saves and sends your answers into the chat as one message of
  yours, which waits while the chat is at work, as the sheet's does; **Take back**
  stops it until then. You can answer more and send again: the message says that it takes the place of the
  one before.
- What is sent is what the page showed as you pressed. A word you write after that is saved, and goes with
  the next send.
- If a chat is not connected or gone, nothing is sent and your answers stay saved. The line under the
  buttons says so before you press. If a send fails, the page says it and offers **Send again**.
- Tonarius looks for your answers in the chat for some seconds. If it cannot tell whether they arrived, look into
  the chat, then press **They arrived** or **They did not arrive**.
- If Tonarius does not answer, the page says so, keeps what you write and saves it once Tonarius is back. It asks for some
  seconds.
- A page is open in one window. Open it again, and the older window says that you go on
  in the newer one. A page that lost Tonarius, because it was closed or the connection
  broke, says so too. Open it again from Tonarius; if a last change was not saved, the page
  says that, and you can copy it from there.

## The status bar

The row along the foot of the native window says what Tonarius is doing and what
needs you, and nothing in it moves: it changes only when something happens.
In a window narrower than 800 px the chat counts say `work`, `wait`, and `bg`.
Idle and background counts appear there only when positive. The update's
and the CLIs' chips gather under a **...** button.

- **Working, waiting, idle, and background chats**: each dot is the one the
  chat list marks that state with, and gray while the count is zero. A chat
  counts as background when its turn has ended and its CLI still has a
  background job running. The counts follow the core:
  a session whose state is unknown (such as a shell with no hooks) counts as
  working, as it keeps the PC awake. A chat whose CLI starts with a prompt of
  its own (folder trust, a review of hooks, a sign-in) counts as waiting, and
  a Codex chat ready for its first prompt as idle, though it keeps the PC
  awake. **Waiting** counts chats across all
  connected targets. Click it or press Ctrl+Shift+W to go to the next one,
  even on another target. The other chat counts follow the focused target
  and show zero while it is disconnected.
- **Helpers**: the aqua **N helpers** pill counts the helpers with a turn
  running and opens the list for all chats. The yellow **waiting for you**
  pill appears when a helper needs an answer or permission. Click it to
  open the Waiting tab. The status bar keeps both labels at narrow widths
  and moves account pills into **+N** as needed.
- **What waits for you**, such as **Hook changed**, **Review 3** or
  **2 to settle**: see [below](#what-waits-for-you).
- With multiple targets the bar names the focused target.
- **Accounts**: each Claude Code account has an orange pill and each Codex
  account has a gray pill. A red dot signals an account agents are blocked
  from using. A hollow dot and muted pill signal a signed-out account.
  The meter shows the most-used window, including when several windows
  share a reset. It is green below 70%, yellow from 70% to 89%, and red
  from 90%. The percentage rounds down. The reset time rounds down to days,
  hours, or minutes. Hover for the full name, every reported usage window,
  and each reset's remaining time and local clock time. Click **+N** to
  see the accounts that did not fit. Tonarius refreshes the numbers about
  once a minute when the providers are reachable, and takes a Refresh
  or completed sign-in in the Accounts window right away. Open Accounts
  from the title bar's menu. The bar's account area is empty when there
  are zero accounts.
- **A new Tonarius** (`update 1.2.0`): click for the release notes and what the
  update does to your sessions (the ones it stops, by name, those at work
  first), then **Download and install**, or **Later** to close the panel. The
  chip then says `downloading 25%`, `stopping sessions…` and `installing…`.
  While the sessions are being stopped the panel offers **Call off**, which
  resumes the chats and leaves the update on offer. Tonarius closes to
  install and starts again. If it cannot first write what it holds (the chat
  list, the theme, the window's place) it does not install, the chip says
  `update: not saved`, and the panel says why:
  **Retry**, **Install anyway** (what could not be written is lost), or
  **Cancel** (sessions stopped for the update start again in their panes,
  resumed from their transcripts). Tonarius holds to what the panel said when you
  clicked, and stops no session it did not count: if its core has changed
  since (it restarted, say), a session started meanwhile (a chat you opened,
  a helper an agent spawned), or the installer turns out to need to stop
  sessions the panel said keep running, nothing is stopped or installed, and
  the panel shows again with what an install would do now; **Retry** and
  **Install anyway** do the same once the core is not the one the sessions
  were stopped, or kept running, in. While Tonarius's core is not connected the
  panel cannot tell which sessions run: it says so and offers no install
  until it can. From the
  last save until Tonarius closes for
  the installer, or the update is called off, the chat list takes no
  changes: a notice above the board says so.
- **The CLIs** have one chip, there while one has a version to offer or is being
  installed, on this PC or in an environment that is up: `CLI update`,
  `2 CLI updates`, `CLI to download` for one you never had, `Installing CLI…`. A
  click opens a panel with a line for each CLI and place, and **Install** with
  the version: that click is for this version, in this place alone. The panel shows how
  far a download is, and **Open Updates** leads to the whole page. One that failed
  stays in the open panel with the reason, and is among [what waits for you](#what-waits-for-you).
- **Power**: **Power** opens the panel. *Keep the PC awake while sessions
  work* is the switch; *when every session is done* arms a shutdown (or, on
  Windows, a restart, hibernate or sleep) once nothing has run for the quiet
  time you pick, with the option that agents start nothing new meanwhile.
  The chip says `awake · 2` while sessions hold the PC, `shutdown when done`
  while armed (adding `· draining` while agents start nothing new, and
  `· 2 waiting for you` while sessions wait for you, which holds the rule) and, for the last minute, `shutdown in 42s` with a **Cancel**.
  A Cancel that does not reach Tonarius's core says `cancel failed` with
  **Retry**: until it goes through, the shutdown is still on. While the core
  cannot be reached the chip says `power: no core` and shows no countdown,
  as none is known. While sessions hold the PC, the tray icon carries a dot
  and its tooltip says so as the chip does (`Tonarius — awake · 2`); the chip's
  panel names them.

Above it, **N orphan sessions** appears only while a session runs that no chat
reaches (a chat lost to a damaged list, say). **Show** lists them, each with
its title, folder, CLI, status and process: **Adopt** makes it a chat again,
seated on the board on screen, its running terminal and scrollback with it
(the session goes on; nothing is started again), offered for a session on an
account Tonarius lists, and **Kill** ends that one after one more question. **Kill all** ends them all after one more question;
their transcripts stay on disk. Only the sessions it asked about are ended: if
they changed meanwhile it asks again, and one a chat has taken over since is
left alone. Esc closes a panel.

### Requests in the corner

When a [helper](agents-and-tools.md#unrestricted-helpers), a chat that wants to
change Tonarius's settings, or a [Docker command in an
environment](settings.md#docker-commands-in-an-environment) needs your answer,
a small card says so in the bottom right corner of the board. So does a chat in an
environment that has [a file for this PC](environments.md#a-file-for-this-pc) or
wants one. Its first line names the chat and the board it is on, with the
environment if it runs in one. Below are who asks and for what, and at the top the
time left. A Docker command's names the environment alone. What somebody else wrote stands in a box, cut
to one line.

- **Look at it**, or Ctrl+Shift+L from anywhere in Tonarius, opens the request with
  all it covers. Only there can you allow or deny it.
- **Later** puts it aside without an answer. The card goes, the request waits
  [in the status bar](#what-waits-for-you), and its time runs on: with no answer
  it is denied. A new request shows a card of its own.
- Of several requests the card shows the first, and says how many more wait. This
  PC's and Docker's come before those of an environment's helpers, and of each the
  one with the least time left. If one of the others has less time than the one
  shown, the card says how much.
- **Later** also covers the other waiting requests of helpers and chats of the same
  place: This PC, or that one environment. Those of another place, and Docker's,
  show their own card next. At a Docker request it covers that one alone.

The card never takes the keyboard: go on typing. For half a second after it
comes, moves or changes to another request, a click on it goes to what is under
it, so one that was meant for your chat opens nothing. A request stays on the card
for two seconds at least before another takes its place. It stands above a prompt
it would cover, and moves only when you have not typed for a second, or when it
would cover the very line you type in. After a move it stays for two seconds. In
a small window with four panes there may be no such place; then it can cover the
prompt of another pane. If a panel or a dialog is open, a yellow line over it
says what waits. Its **Show it** opens one request, and after your answer the
line leads to the next. Close the panel to have the card with its **Later**.
**Shift+F6** and **Tab** reach the card's buttons too.

### What waits for you

Some things wait for you on a page you may not have open. The status bar has one
button for them, whichever pane has focus. It is amber, or red when something
does not run, and is not there when nothing waits.

- One thing says what it is, and a click goes straight to it. **2 to settle**
  opens the list: what each one is, what it means while you leave it, and
  **Look at it**, which takes you there. No click there approves or changes
  anything.
- It goes once the thing is settled, not once you have seen it.
- A click, there or on a notification, closes the panel you have open, but not
  while something in it is unfinished: a sign-in, a question that waits for your
  answer, a form or a field you have typed in, or text not saved. Then the panel
  stays as it is. Finish that, and click again.

It tells you of:

- **a [request](#requests-in-the-corner)** of a helper, of a chat that wants to
  change Tonarius's settings, or of Docker in an [environment](environments.md). It is
  here with its card and once you put it aside, and goes when it is answered or
  its time is over: two minutes, for Docker ten.
  [While you read a request](agents-and-tools.md#when-a-request-waits-or-is-denied)
  its time stands still;
- **a [shared hook](library.md#shared-hooks)** that you have not approved yet, that
  was changed in or is gone from the Library folder, or that does not run in an
  account you ticked. An environment where it does not run has a line of its own;
- **Library edits to review**;
- **an [environment](environments.md#when-something-is-wrong) you
  cannot use as you set it up**: nothing starts in it, Tonarius cannot reach it, it
  runs another version of Tonarius, your settings, skills or hooks do not get there,
  or Docker or hooks do not work in it. Also a list of environments that cannot
  be read, one that was not made, and updates that are ready;
- **Docker Desktop not answering**, if you have environments: one line for all
  of them;
- **a CLI** that does not work, was not updated, or went back to an older version
  ([updates](updates.md)), on This PC or in an environment, whichever pane has
  focus;
- **a Tonarius update to finish**: your chats still run on the Tonarius from before it;
- **the Library**: its folder cannot be read, it asks before it takes copies out
  or replaces them, or there is [something to fix](library.md);
- **an account its provider refuses**. Tonarius can read that of Claude Code; Codex
  reports no such thing in a way Tonarius can tell from any other error;
- **[shared settings](accounts.md#shared-settings)** that did not reach an
  account, or whose source account is gone;
- **hooks a chat runs without**: a project's that Codex was not to run, or your
  library's that could not be checked as the chat started. The chat's
  **Properties** say why;
- **the PC not being kept awake**, because Windows refused;
- **settings Tonarius cannot save**, after a minute of trying;
- **helpers or messages Tonarius cannot read** from before its core started
  ([sessions](sessions.md#helpers-across-a-core-restart));
- **sessions that cannot reach Tonarius**, because its core could not open its
  listener.

What mostly passes by itself, such as a dropped connection or a failed download,
is told only once it has lasted 30 seconds to a minute, and Docker Desktop
has five minutes to start, also after the PC wakes from sleep. A stopped
environment is not told at all.

If Tonarius is in the background, you also get one desktop notification: at once for
a request, for the rest once it has waited 30 seconds. If you leave Tonarius with a
Docker request on its card that you neither opened nor put aside, its notification
comes then. You get no second
one until the thing is settled and comes up anew, also after Tonarius starts again,
none for what you have already seen unless it got worse since, and one in 30
minutes at most for each environment, its CLIs and the shared hooks in it. What
does not stop work has the button alone: a hook that no account is to run,
copies and fixes in the Library, shared settings, settings that cannot be saved,
sessions that cannot reach Tonarius, updates, a CLI that was not updated or went
back, and an environment that starts and lost neither a chat at work nor a hook.
Several at once share a notification, and a click on it opens the list.

## The terminal

Each chat's pane shows its CLI in the native window's terminal and takes its
input.

Tonarius adjusts low-contrast 24-bit and 256-color terminal text against the
cell's background in either theme. The minimum is 7:1 for ordinary text
and 4.5:1 for text the CLI marks as dim. Text that nearly matches the theme's
background uses the theme's text color, with dimming applied when requested.
With reverse video, Tonarius checks the swapped colors and can adjust the
displayed foreground even when it comes from the theme. Concealed text
stays hidden. Block graphics and matching colors set explicitly for both
foreground and background keep their colors.

When Tonarius turns from light to dark or back, a running Claude Code chat in an
environment, or on This PC under Linux or macOS, changes its own colors with
it, if its theme (`/theme`) is set to auto. On Windows, a Claude Code chat on
This PC cannot see Tonarius's colors for itself, so with the theme at auto, or at
**Tonarius**, Tonarius keeps a small theme file in the account for it ([what Tonarius writes](accounts.md#what-tonarius-passes-at-every-start)).
Codex takes its colors as it starts and keeps them.

- **Ctrl+Backspace** deletes the word before the cursor, on This PC and in a
  Docker environment alike.
- **Tab:** Tab and Shift+Tab go to the CLI when its terminal has the keyboard,
  including in the peek. To move through the pane controls, press Shift+F6
  first, then use Tab or Shift+Tab.
- **Copy:** select with the mouse (drag; a double-click takes a word, a
  triple-click a line). Ctrl+C over a selection copies it and clears it; with
  nothing selected it interrupts the CLI. Ctrl+Shift+C and Ctrl+Insert copy and
  clear it too. Where the CLI takes the mouse, as both do in a chat, a plain drag
  selects in the CLI and Shift+drag in Tonarius's terminal. To copy a command,
  drag without Shift: the CLI knows which line breaks it only drew, and a
  command it wrapped over several rows comes out as one line. Shift+drag
  copies the rows as you see them, each on a line of its own, and says so
  when there is more than one. Selecting with Shift alone copies nothing;
  whether a plain drag copies by itself is
  [Copy on select](settings.md#new-chats), and Ctrl+C copies it otherwise (in
  a Docker chat, see [Terminal input and clipboard](chats.md#terminal-input-and-clipboard)).
- **Paste:** Ctrl+V, Ctrl+Shift+V or Shift+Insert (Cmd+V on macOS). Text goes
  in as a paste the CLI can tell from typing, without the control characters
  it may hold (all but tabs and line breaks), so a pasted text never acts as
  keys. What you type while the clipboard is being read goes in after it. If the
  clipboard does not answer within 5 seconds the paste is dropped, the
  terminal says `[paste dropped: …]`, and what you typed goes on.
- **While you wait:** the chats on your boards that you have opened, and the
  last few others, stay ready in the background, up to 16 at once, and open at
  once. Any other chat is fetched when you open it. So is one whose session
  has ended, and every chat out of sight once Tonarius's core or the environment's
  connection has started anew. Until it is there the
  terminal says `Connecting to the running session...` if the chat runs
  already, `Starting the session...` if it is really being started, and
  `Opening the session...` if Tonarius cannot tell yet. While
  the terminal is coming back to a running chat it says
  `Reattaching to the session...` and takes no keys until it has caught up;
  if that takes too long, or output went missing on the way, it starts the
  chat over.
- **Files on This PC:** files copied in Explorer and pasted, or dropped on a terminal from
  outside the window, are typed in as their paths, each in quotes, the way
  the CLI attaches them. The paths point to the original files. A path with a
  control character in it (or, on Windows, a `"`) cannot be typed whole, and
  the files are not pasted.
- **Images on This PC:** a screenshot or another picture on the clipboard, with no text
  and no file beside it, presses the CLI's own image-paste key (Alt+V for
  Claude Code, Ctrl+V for Codex), which reads the clipboard itself; so does a
  paste when the window can read no clipboard format.
- **Files and pictures in Docker chats:** paste a picture or copied files,
  or drop files on the terminal. Tonarius copies the selected files into the
  environment and pastes their guest paths into the original pane. If the CLI recognizes a path
  as an image, it attaches the picture. You can keep typing while the
  transfer runs, and text pastes still work. You can switch focus or open a
  dialog while it runs. The chat leaving the board, ending or restarting,
  or the environment connection closing or changing stops the transfer.
  Leaving the board shows a Tonarius notice and leaves a message in that chat
  when it is shown again. **Cancel** closes the progress strip immediately
  and stops the paste before Tonarius sends it. You can send up to 20 files at
  a time, 32 MiB each and
  100 MiB total. Put folders in `projects` or clone them there. Deleting the
  chat removes its copies. Each environment keeps up to 1 GiB and 1,024
  published batches, removing the oldest first when a batch is published.
  Active transfers can temporarily use extra space.
- **Scrolling:** the wheel, or Shift+PageUp and Shift+PageDown, go through the
  lines above the screen; typing goes back to the bottom. Where the CLI takes
  the mouse, the wheel is its. Shift with the wheel scrolls a CLI's fullscreen
  view just as the wheel alone does, and elsewhere Tonarius's own scrollback.
- **Look:** the window's font (Cascadia Mono), at the window's scale, and its light or dark theme;
  the cursor never blinks, and is hollow while the terminal does not have the
  keyboard. Box drawing and block characters are drawn as shapes, so frames
  join up at any size.
- **Web links:** in an environment's chat, hold **Ctrl** (**Cmd** on macOS) and
  click an address to [open it in this PC's
  browser](chats.md#opening-a-web-link-from-an-environments-chat). On This PC
  Claude Code and Codex open their links themselves.
- **The core:** while Tonarius's core is being found or replaced the terminal
  says it is waiting for it, and starts or resumes the chat once it is up;
  so it does when the core closed every chat for a shutdown of the PC that
  you then called off.
- **A flood of output:** if a CLI writes faster than the terminal can show
  for long, the terminal drops the excess rather than eat memory, and says
  `[dropped … of output: the pane fell behind]`.
  When a chat ends, the terminal says `[session exited]`; keys the CLI did not
  take are said there too.

![Four chats in one window](../screenshots/panes.png)

![The dark theme, two panes](../screenshots/dark.png)
