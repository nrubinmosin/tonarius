# Sessions and cleanup

## Closing, quitting, restarting

- Closing the window hides Tonarius to the tray; sessions keep running. A click
  on the tray icon, or its **Open**, brings the window back.
- One Tonarius window runs per Tonarius folder: starting Tonarius again (from the Start
  menu, a shortcut) brings the running window up instead
  of opening a second one. A copy of Tonarius in another folder is another Tonarius,
  with its own window.
- **Quit** from the tray ends chats and helper turns in connected Docker
  environments first and on This PC last. Containers keep running.
  Check `tonarius.log` for each result. An unreachable guest or an older guest
  without Quit support may still have sessions running. Tonarius retries a
  busy Quit for up to 16 seconds and then tries to stop This PC alone.
  A notification names unconfirmed guests and warns if sessions on
  This PC may still be running. With Docker Desktop off,
  an environment that Tonarius has not seen running is not among them.
  Try Quit again after a long update. Claude
  Code is asked by a signal, which runs its exit hooks and keeps a chat's
  worktree for it to resume in (deleting the chat is what lets Claude Code
  remove a clean one); Codex gets the keys a delete sends. Where Claude Code is
  removing a worktree (a chat just deleted, or your own `/exit`), Tonarius is not
  gone until that is done. Tonarius allows extra time for the guest replies.
- **Restart window** in the tray starts only the window over (terminals drawing
  garbage, say): the core and its sessions keep running, turns in progress
  included, and the new window picks them up.

## The core

Sessions run in Tonarius's **core**, a second process from the same exe
(`tonarius-core.exe`, started from a copy under the data folder on Windows so an
update can replace the exe), not in the window.

- A window that crashes, hangs or is killed takes nothing with it: the CLIs
  carry on and the next window reattaches. A window that falls behind on output
  is let go by the core and comes straight back, terminals redrawn from the
  scrollback.
- The hooks' listener, the agents' MCP server, activity and power run there too,
  so an agent's `tonarius_session_wait` keeps working with no window open.
- Settings → Updates shows the core, as **What runs your sessions**, and can
  restart it. If it does not restart, that row says why. It leaves by itself
  after ten minutes with no window and no session (a background helper in a
  turn counts, and so does one with what its turns left still running).
- If the core stops, its sessions end: a banner says so, and **Restart the
  core** brings the chats back from their transcripts. It is never restarted
  behind your back.
- What you have typed into a chat but not sent is lost when the core restarts:
  that text lives in the CLI, which ends with it. Send it or copy it first.

- While Tonarius's settings cannot be read, no session starts, and a banner says
  why ([settings](settings.md#when-the-settings-cannot-be-read)).

### Started as administrator

No CLI Tonarius starts ever runs with administrator rights. Started as
administrator ("Run as administrator", or from an elevated terminal), the
window starts the core with the ordinary rights of the person signed in to
the desktop, the same the desktop's own programs have, and the sessions run
with those. Where there are none to take, Tonarius starts no session and a banner
says *Tonarius is running as administrator; restart it normally*, with why:

- the desktop shell (Explorer) is not running;
- Tonarius was started with another account's credentials than the one signed in
  (it starts no session as either);
- the account has no standard-user rights at all: User Account Control is
  off, or it is the built-in Administrator.

Close Tonarius and start it the usual way. A core left running as administrator is
not used: with no session in it, it is replaced at once; with
sessions, the banner asks you to restart it, and they resume in the new one.
If Tonarius cannot stop it without administrator rights, the banner says so: a
core with no session in it leaves by itself ten minutes after its last window
closed, and then Tonarius starts normally; otherwise sign out of Windows, or run
`tonarius --stop-core` as administrator. On Linux and macOS,
Tonarius run as root (with `sudo`, `sudo -E` among it) starts no session either.

## Helpers across a core restart

Background helpers outlive the core: each is kept in `helpers.json` in the data
folder (its settings, its conversation's id, whose it is, and any message not yet
delivered to it; the conversation itself stays in the CLI's transcript), and the
next core takes them up after an update, a restart or a reboot.

- A turn the core was in the middle of is stopped with it. The agent owed the
  answer is told so once its own chat is back, along with any messages queued
  behind that turn, kept word for word; `tonarius_session_send` has the helper carry on.
- With `resumeOnRestart: true` a helper goes on by itself, those messages
  included, where Tonarius knows the old turn ended (a normal stop, or any death of
  the core). One stopped before its first turn got anywhere is reported as never
  started, with its prompt, and with `resumeOnRestart` starts afresh on it.
- What agents hold of your chats (answers owed by a chat an agent wrote to,
  messages held for your draft) is kept in `chat-ties.json` and picked up when
  each chat starts again, and so is a notice not yet given (such as the one
  telling an agent you took its helper over). So is a `tonarius_session_spawn` the core went
  in the middle of: the agent is told no helper came of it, with its prompt in a
  file, or with `resumeOnRestart` Tonarius starts it afresh and says so, with the
  account it runs on.

If Tonarius cannot read `helpers.json` or `chat-ties.json` as its core starts, because
another program holds the file or your account may not open it, it writes nothing
over it. The status bar's button for what waits for you says so, and **Settings,
This PC** names the file. Tonarius works on without those helpers or messages, keeps
new ones in a file beside it (`helpers.since.json`, `chat-ties.since.json`) and
tries again every second. Once it can read the file, the helpers and messages come
back without a restart; a chat you had let Codex trust its folder in may ask again.
A chat or a helper you deleted meanwhile stays deleted: what the file says of it is
put in the `unread-records` folder, in a file whose name begins with `deleted-`, and
Tonarius takes nothing from there. The last 10 of each kind are kept; delete them if you
do not want them. You cannot rename an account until the file is read, as a helper Tonarius
cannot see may be on it.

If it never reads, as when its access rights are gone, move the file out of Tonarius's data
folder. Tonarius stops waiting at once and saves to a new file; the helpers and messages in
the one you moved do not come back. In an environment such a file also keeps helpers
from going on by themselves, and its accounts' settings from being changed: its log
names the file, in the environment's own data folder.

If the file reads and is damaged as a whole, the status bar's button and **Settings,
This PC** say so until Tonarius's core starts again. The file is kept in the
`unread-records` folder, and nothing in it comes back.

A single record Tonarius cannot read, such as one a newer Tonarius wrote, does not cost
the others. It is kept in the `unread-records` folder in the data folder, with the
last 10 files of each kind, and taken up again by a version that can read it. As it
may be old by then, nothing in it goes on by itself: a helper comes back stopped, and
a message that was still waiting goes back to the agent that sent it.
`tonarius.log` says how many there were.

## Orphans and worktrees

- Sessions with no chat row left to reach them (lost to a half-written state
  restore, say) are counted on the orphan line above the status bar. **Show**
  lists each one with what it works on, where, its CLI, what it is doing and
  its process. **Adopt** puts it back in a chat of its own, on the board on
  screen, with its terminal and scrollback: the CLI that is running carries on,
  and none is started beside it. It is offered only for a session on an
  account Tonarius lists; one that has ended by the time you click is not
  adopted, and a notice says so. One that ends as its chat opens starts
  nothing, even after Tonarius restarts: its pane says so, and the chat resumes
  it when you open it again.
  Should its CLI ever start again, it starts
  with the modes and Tonarius tools it was started with, where Tonarius knows them,
  and otherwise with Ask permissions (Claude Code) or on-request and read-only
  (Codex). **Kill** ends that one, and **Kill all** ends them all, each after
  one more question; their transcripts stay on disk. An account's sign-in is
  not counted.
- **Tonarius does not create, inspect or remove worktrees.** A chat's **Git
  worktree** box passes `--worktree` to the CLI; what the CLI makes stays where
  it made it (under `<folder>/.claude/worktrees` for Claude Code, under the
  account's `worktrees/` for Codex). Quit, an update and a core restart keep
  it; deleting a Claude Code chat lets Claude Code remove it when it is clean
  and the session unnamed, as its own exit does ([Chats](chats.md)).
  List them with `git
  worktree list` and remove them with `git worktree remove` when you are done.

## The log

Both halves log to `tonarius.log` next to the exe. If Tonarius cannot write there,
it uses `%LOCALAPPDATA%\tonarius-data`. The log records warnings, errors and the
events a problem is read back from (each session started, exited and deleted, each helper turn,
each MCP call with who called which tool on which session, how it ended and how
long it took, each notice, the awake hold set and let go). Sessions are named by
id, and by name too where you or a caller gave one, so a deleted one can still be
told apart; a name made from a chat's first words or a helper's prompt stays out.
What is said in a chat never goes in. A helper's turn that failed is there with
the kind of failure, the exit code and Tonarius's own words; what the CLI said is in
the helper's own record. The chat above it reads that with `tonarius_message_list` and
`screen: true`, for as long as Tonarius's core runs and the helper is kept. Every
line names the version; each launch opens with a `START` line naming version and
build.

If the drive the log is on does not answer, Tonarius goes on without waiting for it
and writes the lines once it does. A warning then says how many lines are
missing, if there were more than it could hold. If Tonarius is ended before the
drive answers, the lines still waiting are lost.

If Tonarius freezes or stops responding to input, note the approximate local
time and whether the chat was on This PC or in a Docker environment. A bug
report asks for the time, the part of Tonarius and the error in general words, and
for no lines of the log: they can include names you gave to chats, account names
and local paths, and what is posted in an issue stays public. The same goes for
screenshots. What cannot be told without real names goes through
[private reporting](https://github.com/nrubinmosin/tonarius/security/advisories/new).
The log is for you to read: look around that time, in `tonarius.log.1` if it has
just rotated. Delete the log files if you would rather not keep them; Tonarius
starts new ones.

The log also says how each run ended: Tonarius's own reasons (tray Quit, an update,
Windows signing out or shutting down); a small watcher logs the exit code when
something else ends it, telling a kill from outside (Task Manager, `taskkill`,
`Stop-Process`) from a crash, and whether Task Manager was open. If even the
watcher is gone, the next launch reports when the previous run was last alive,
whether its window had frozen first, and whether the PC restarted in between.
