# Docker environments

An environment is a Linux box of its own in Docker, with its own Claude Code
and Codex, its own accounts and its own projects. Chats in it run beside those
on **This PC**.

Environments are offered on supported builds for Windows x64. They need Docker
Desktop installed for all users in Program Files, with Linux containers on
Docker VMM or WSL 2. Tonarius does not use a per-user Docker Desktop
installation. Release builds do not offer environments until Tonarius ships a
verified baseline for the production image channel.

Open **Menu → Environments** in the title bar. On the left is the list, each
environment with a line on how it stands. On the right is the page of the one
you chose: a sentence that says how it is, what you can do about it, and what
is in it. In a narrow window the list and the page take turns, and **List**
leads back. Esc and the close button close an open menu first, then the panel.

Other screens lead here: **Open** in New chat, Accounts and Library for an
environment in trouble, and **Open in Environments** in the sidebar. New chat
waits as you left it and is back when you close the panel.

## Making one

Click **New environment…**, give it a name and choose **Create**. With none
yet, the panel asks for the name itself. A name has small letters a to z,
digits and hyphens, and starts with a letter.

The page shows the steps: the image is downloaded, the environment is made, and
it starts. The first download is large and may take several minutes; it has up
to an hour. **Cancel the download** stops it while it runs. You can close the
panel meanwhile, and Tonarius sends a notice when the environment is ready.

If it does not work out, the page says why. Where nothing of it is left,
**Try again** makes it under the same name, and **Take off the list** lets go
of it. One that is **only half made** goes on with **Try again** too.

An environment starts without accounts. **Add account…** opens Accounts there.

## What an environment holds

Each environment keeps its own sign-ins and account settings in its home
volume and its projects in a separate volume. While it runs, its page shows:

- **Accounts**, with those that are not signed in. **Open Accounts** leads to
  them.
- **Claude Code and Codex**, the versions it has. A new environment has neither
  until you install them, unless new versions come by themselves. They are updated apart from
  those on This PC, in Settings under **Updates**
  ([how](updates.md#the-clis-of-a-docker-environment)).
- **Folders Codex trusts**, which you change in Settings under **Trusted
  folders**.
- **Settings and Library from This PC**: whether the shared settings and the
  Library arrived, and what did not.

A chat in a [temporary folder](chats.md#a-chat-in-a-temporary-folder) works there in
`~/projects/tonarius-temp`, in the projects volume. Removing the environment removes
these folders with it. In a volume you restored from a backup Tonarius does not know
them any more: they stay there as folders like any other, and Disk space does not list
them.

The shared Library has an editable copy in every environment. Changes from an
environment reach This PC after you accept them in
[Library Review](library.md#edits-from-docker-environments). Edit an
environment's local skill rules in Library, under **Folders** on the skill's
page, by choosing a folder in its `~/projects` directory. When you rename a
This PC account, Tonarius names the environments whose own folder rules may need
review. Use
[Copy from another account in Accounts](accounts.md#copy-settings-from-another-account) for
a one-time copy of Claude Code or Codex settings.

A container that a chat starts in an environment keeps the last 3 files of
10 MB of its output, so older lines of `docker logs` are gone after about
30 MB. A container or a Compose file can ask for less with the `json-file`
driver and its options `max-size` (such as `10m`) and `max-file` (such as `3`).
Other log options, and drivers that send the output elsewhere, such as `syslog`,
are refused. If it asks for more than 30 MB in all, for
more than 10 files or for no limit, it gets the 3 files of 10 MB, and Docker
prints a warning that says so. Write output you want to keep to a file in
`~/projects`.

**Folders of This PC it may read** and **Docker networks it may join** list
what you allowed it. You can take that back however the environment stands,
also when it cannot be used or removed. See [Docker commands in an
environment](settings.md#docker-commands-in-an-environment).

## A file for This PC

Ask a chat in an environment, one with **Tonarius tools**, to put a file in your
**Downloads**. Tonarius asks you first, for each file. A card in the window's corner and
the status bar say that a request waits, and its dialog shows the chat and its board,
the file's name, type and size, the folder, the name it gets there and the chat's reason. **Save to
Downloads** copies it. A file that is there already stays, and the new one gets a number.

- The file can have 100 MB at most. Several go in one archive.
- Tonarius goes by the file's name to say what it is, and does not look inside. It warns
  you of a program, an installer, a script, a document that can hold macros, a web
  page, a disk image and any type it does not know. Windows marks the file as one from
  the internet. Tonarius never opens it; **Show in folder** opens the folder.
- A few types that act without being opened, `desktop.ini` among them, are refused.
  So is every type Tonarius would warn of where the drive of your Downloads cannot keep
  the mark (exFAT).
- A request waits ten minutes. They stand still
  [while you read it](agents-and-tools.md#when-a-request-waits-or-is-denied), for
  25 minutes in all. The chat goes on meanwhile, and a notice tells it what
  came of the file. **Deny** and no answer copy nothing. After a **Deny** Tonarius refuses that environment's requests for
  30 seconds, longer after each next one, 5 minutes at most.
- If the file changed since you were asked, or the environment is lost on the way,
  nothing is saved.

The dialog names the chat that asks, but any program in the environment could ask in
its name. Go by the file, and by whether you asked for it.

A chat on This PC has no need of this, and a helper has no such tool: it tells the
chat above it what it made.

## A file of This PC for a chat

A chat in an environment, one with **Tonarius tools**, can ask for a copy of one file of
This PC. Tell it the full path, or the name in **Downloads**, **Desktop** or
**Documents**. The dialog shows where the file really is, its size and when it was last
changed, and only **Give a copy** copies it. To paste or drop the file yourself does the
same without a question.

- **The copy can leave your PC.** Everything in the environment can read it, the
  model's provider gets what the chat reads, and the chat's history keeps that. Tonarius
  cannot take it back.
- One file of 32 MB at most, from a drive of this PC.
- Tonarius never copies some files, whatever you would say: keys, `.env` files (every name
  that begins or ends with `.env`, such as `.envrc` and `prod.env`), the
  folders of Windows, of your CLI accounts and of Tonarius, and the settings in your user
  folder (`AppData` and what begins with a dot). Nor does it copy anything in a folder
  named `.git`, `.ssh`, `.docker`, `.claude` or `.codex`, or one like them, in a project
  too: tokens and keys lie there. A worktree in a project's `.claude\worktrees` counts as
  the project does. Tonarius goes by place and name, and looks for a private key only at
  the beginning of a file. Read the path before you say yes.
- The chat cannot look through your folders. Where Tonarius cannot copy a file, the chat
  hears no reason. After five such files in ten minutes the environment has to wait. A
  request that ends without your yes or no counts as one of them.
- If the file changed since you were asked, or a program has it open for writing,
  nothing is copied.
- Tonarius deletes the copy two minutes after the chat, its helpers and its background work
  are at rest, one hour after its turn at the latest, and at once when the chat ends or
  Tonarius's core restarts. It counts from when the chat was told of the copy.
  What the chat copied elsewhere stays.

## Starting, stopping and the terminal

Tonarius connects to running environments by itself. A stopped one stays stopped
until you choose **Start** here, in the sidebar, in Accounts, in Library or in
[New chat](chats.md#creating-a-chat). **Start** starts the container and checks
the core in it without switching windows. A start takes up to a minute.
It goes by how the environment is now, also when you stopped it in Docker
Desktop meanwhile.

**Stop…** closes its terminals, with all that was started in them, and deletes
nothing. It works only while no chat is open in the environment, whether of
Claude Code or Codex. An idle chat counts too, as its CLI may still have work of
its own: end each with `/exit`. Let sign-ins, helpers and pending removals
finish. A helper that waits between turns does not count. If the core in it
exited normally, Tonarius can check the container and stop it without reopening
your chats. If the check fails, Tonarius leaves the container running. The same
check applies to **Update** and **Remove**.

On Windows x64, **Open terminal** opens a login shell as `agent` in
`~/projects` in the running environment. Tonarius verifies the recorded container
again when you click. It uses Windows Terminal when available and opens a
console window otherwise. **Stop**, **Remove** and **Update** close open
environment terminals and the work launched from them. End any unrelated process
named in a refusal before trying the action again. What stands in quotes in such
a message, a program's name or a reason, is what the environment says, not Tonarius.
Outside processes can block
these actions, except an `ssh-agent`: it ends with the container, and the keys
loaded in it are gone. Tonarius's idle status, power checks, and **Quit** follow Tonarius's
sessions, helpers, removals, and pending starts.

When Tonarius starts, it checks running containers and starts missing cores in them
so helpers can resume. One that exits normally stays down until needed or
until the next time Tonarius starts. After tray **Quit**, even a fresh Tonarius waits
until you choose **Connect again** or **Start** for an environment that
confirmed its exit. After an unexpected loss Tonarius tries one start by itself.
Tonarius connects to a replacement container automatically.

## Updating

When there is something newer for an environment, the list says **update
ready** and its page has **Update…**. An update replaces the container. It
keeps the home and projects volumes, with account sign-ins, trusted folders and
transferred files; tools you installed outside the home folder are gone after
it. End its open chats, idle ones too, and let sign-ins, helpers and pending
removals finish first: an update does not close them for you. A stopped
environment can be updated as it is, and runs after the update.

There is one **Update**, whatever is newer: the environment's image, or only
the core in it, as after you updated Tonarius or went back to an earlier version.
An environment whose core is of another version cannot be used from this window
until it is updated; the page says so, and what runs in it goes on. Chats left
open in it hold the update, and this window cannot open them to end them: stop
the environment's container in Docker Desktop, which ends what runs in it, then
choose **Update…**, which stays on its page while it is stopped. It runs after
the update, with its chats still in the list.
Where Tonarius has found no update for it yet, **Check again** looks for one.

Replacing the container ends the connection on purpose. The page and the
sidebar say **Updating…** meanwhile, then **Connecting…** for up to a minute
while the core starts. If it is still not connected then, its page says how it
stands. An update's download has five minutes, and an update waits up to 30
seconds for an environment that is in other use, then reports it as busy.

After an update Tonarius removes the image the environment was made of before, unless
something may still need it: another environment, any container on that Docker,
stopped ones too, or an environment of another Tonarius it cannot tell about.
tonarius.log says which. Tonarius looks at a kept one again every few hours and removes it
once nothing needs it.

If something interrupts an update, the page says that it **broke off halfway**
and has **Finish the update**. The environment can be used again after that.
Its accounts and projects are safe. If another container has the name the update
needs, remove or rename that container in Docker Desktop first; then **Finish the
update** goes on. **Forget…** is under **More**, for when you do not want to.

Tonarius looks for updates as it starts, once a day after that, and each time you
open the panel. The status bar [says so](window.md#what-waits-for-you) when one
is ready. If a look is refused because another environment is being made or
updated, **Check again** asks once that is done.

With [**Check for Tonarius updates**](updates.md#tonarius) set to **Never** it looks for none by
itself, for an environment of another version neither. The panel says so and has
**Check now**, and the page of such an environment has **Check again**. Only these
ask, and what installs an image: **Update…**, and making an environment.

## Removing and forgetting

**Remove…**, under **More**, permanently deletes the environment's containers
and volumes with its accounts, projects and Tonarius data, and its chat list and
unsaved editor text on this PC. It names the Docker volume and cannot be undone. The shared image
stays. Tonarius first saves the environment's pending Library edits on This PC for
your review. If that fails, the removal stops: repair it and try again, or tick
**Remove it without saving its Library edits**. While Tonarius is still writing the
Library there, it says so and removes nothing: try again in a moment. A removal
that broke off says so, and **Finish removing…** goes on with it; where Tonarius can no longer tell
that what is left is its own, the page has **Forget…** instead. If the
container was deleted in Docker Desktop, **Remove…** is still there when Tonarius
verifies the remaining volume and confirms the container is gone.

**Forget…** takes an environment off Tonarius's list and deletes its chat list
and unsaved editor text here. What it has in Docker stays, and the question names it. Tonarius cannot take
it back in. Tonarius offers this where it may not remove the environment itself:

- What Docker has under its name is not what Tonarius made, and the engine confirms
  that the container and any replacement are stopped or gone. One that runs or
  is paused stays on the list. An update or a removal that broke off can be
  let go of so too.
- It is in another Docker engine than the one that answers now. Tonarius cannot
  check whether anything runs there.
- Docker does not answer, and Tonarius has no record that anything of the
  environment was made.

## When something is wrong

The page says what is wrong in one sentence, with the reason under it, and its
first button is what helps. The list marks such an environment with **!**.

| The page says | What to do |
| --- | --- |
| it runs, but Tonarius has no contact with it | Tonarius keeps trying by itself. **Connect again** tries now, and starts a missing core in a running container. It never updates one. A Tonarius of this very version that refused the window, or is not the one expected there, is told so under the sentence, and is not tried again by itself. |
| it runs another version of Tonarius | **Update…**. If chats are open in it, stop its container in Docker Desktop first ([why](#updating)). |
| it did not start | **Try again**; the reason is under the sentence |
| it cannot be used now, and the line over the panel says that Docker Desktop does not answer | Start Docker Desktop. The environments stay listed, and Tonarius looks again by itself; **Check now** looks at once. |
| it starts and stops again and again | Look at its log in Docker Desktop, then **Check again** |
| it was made by another version of Tonarius | Copy what you want to keep out of it, **Remove…** it, and make it again. One that runs can be stopped first. |
| part of it is missing in Docker | It cannot be used as it is: **Remove…** or **Forget…**, whichever is offered |
| what Docker has for it is not what Tonarius made | Tonarius touches nothing it cannot tell is its own. **Forget…** leaves Docker as it is. |

While Docker Desktop starts, the panel says that it does not answer yet. A
check that still finds no engine after 30 seconds says so and is repeated at
longer and longer waits. Each environment is checked on its own, so one that
takes long does not hold up the others.

Tonarius can check an older core that crashed without starting helpers. Signs of
unfinished sessions or unexpected processes still prevent an update, a stop and
a removal.

You can close the panel or use another environment while Tonarius works. A notice
tells you when something you started has ended, and the page keeps the last
result. A stop or a removal that failed is kept until it succeeds or you try
again. One refused because work still runs goes from the page once that work
has ended, the environment has stopped, Docker stops answering, or you ask for
something else. Tonarius does not see a sign-in or a process of your own end, so
after a refusal for one of those, end it and try again.

## What This PC sends

Before resuming work, each environment checks the settings it receives from
**This PC**. Changes to helper limits, delegate compaction, blocked agent
accounts, copy-on-select and shared library choices also reach running
environments. Account locations, trust, folder paths and power settings stay
local.

**This PC** owns what it sends. In an environment's `settings.json`
(`/home/agent/.tonarius/settings.json`), these are overwritten by every delivery,
so change them on **This PC**:

- `agentBlockedAccounts`, `maxHelpers`, `delegateAutoCompactTokens` and
  `copyOnSelect`
- in `library`: `skills` (which accounts get each skill), `instructions`,
  `noInstructions`, `audience` and `runsOn`
- `keepAwake`, which is always off in an environment

The rest stays as the environment has it, its folder rules
(`library.folders`), `accountsRoot` and `codexTrustedRoots` among them.
Nothing written by hand is combined with what **This PC** sends: a skill
placed in the environment's own `library.skills` is removed, or takes This
PC's accounts. When a delivery drops or changes a value set in the
environment, its log (`/home/agent/.tonarius/tonarius.log`) gets one line naming the
settings and entries, such as `library.skills "deploy"`, without their
values. A change made on **This PC** writes no such line. `keepAwake` is not
reported.
