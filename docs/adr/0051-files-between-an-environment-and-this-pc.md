# ADR-0051: One file goes between an environment and This PC on the person's yes

- **Status:** Accepted
- **Date:** 2026-12-29

## Context

A chat in a Docker environment makes files the person wants on This PC: a report,
a build, an archive. The ways out were the file viewer, for text, a folder mounted
into the environment, and `docker cp` by hand. A chat could only say where the file
is.

[ADR-0042](0042-window-link-carries-environment-attachments.md) carries files the
other way, from a paste or a drop, and says that neither the guest protocol nor MCP
has a clipboard request or a desktop file reader.
[ADR-0043](0043-environments-share-images-not-objects.md) opens folders of This PC
by grant, for binds. For a file of This PC a chat could only ask the person to paste
it, also where it knows the path.

Every process in an environment runs as the same user as Tonarius's core there, so any
of them can say whatever that core could. A design that rests on what the guest
says has no boundary.

Ways considered for the bytes: the window's link to the environment's core; the
control link; `docker cp`, which reads as root and leaves Tonarius's own engine rules;
and a shared folder, which is open in both directions the whole time.

## Decision

A person's chat with Tonarius tools in an environment has a tool, `tonarius_file_copy`, that
offers one file for the person's Downloads, or asks for a copy of one of This PC's.
Each file needs a yes in Tonarius's own dialog. There is no "always allow".

- **The route is the window's link.** The environment's core sends an event, with the
  name, size and SHA-256 of the file it has open or the path its chat wrote, and from
  then on only answers. After the yes the window asks for one 512 KiB piece at a time,
  or puts it there, on that link alone (`src-tauri/src/file_copy.rs`, `src-tauri/src/native/file_copy.rs`, the words
  in `src-tauri/crates/window/src/file_copy/wire.rs`).
- **The host believes nothing but the bytes, and those by the hash that was offered.**
  It takes the chat's name from its own list, cleans the file's name, judges the
  type, picks the folder and a free name, and bounds how much, how often and how
  long.
- **The core of This PC judges Downloads**, as it knows where Tonarius's data and the
  account folders are. The window asks it over its own connection.
- **A file of This PC is judged before anybody is asked**, by the core of This PC and
  by its real path. Keys, `.env` files (any name that begins or ends so), account
  folders, Tonarius's data, settings in a profile
  and another person's profile are refused whatever the person would say. The dialog
  shows the real path whole. After the yes the window reads that very file, or none, and
  all of it before the first piece goes, so that no environment says how long it is held.
- **What is refused tells nothing of This PC.** "Protected" is said by the path as
  written alone, all else is one text, no folder is listed, and after five misses in
  ten minutes the environment waits. A request whose file is there and that ends without
  the person's yes or no is a miss too, and one with less than 30 s left is refused
  before anybody looks.
- **The copy is for the work at hand.** It lies among the pasted files of its chat,
  never in a project, and goes two minutes after the chat came to rest, an hour after
  its first turn at most, and with the chat's process or the core. That time begins once the notice
  with its path has gone out, an hour at most.
- **The file always goes to Downloads**, under a new name if one is taken, with
  Windows' mark for a file from the internet. The guest names no folder. Nothing is
  replaced, and nothing is opened.
- **A chat asks, nobody else.** Helpers and leads say in their report what they made,
  and the chat above them asks. On This PC the tool does not exist.

This amends ADR-0042: the guest protocol now has a request that starts a copy, out of
the environment or into it, and only by a yes. Its rule that no guest reads the
desktop's files is now: not without the person's yes to that one file. It amends ADR-0043: Downloads is the one place on This PC an environment's
file can reach without a grant. No rule for binds changes.

## Consequences

**Easier.** The person gets a file with one click and sees first what it is. Nothing
has to be mounted for it.

**Harder.**

- **The yes is the guard.** Any program in the environment can ask in the name of any
  chat there. The name on the dialog is only as good as the environment.
- **A yes to a program is a yes to a program.** The dialog and Windows warn; a person
  can run it all the same. Tonarius does not look into a file, it goes by its name.
- **What was allowed is out.** A copy in an environment can be read by everything in
  it, sent on and kept, and the CLI's transcript and the model's provider keep what the
  chat read. Tonarius deletes its own copy only.
- **A request that is asked shows that the file exists**, and so does a slow answer.
- **It costs context.** The tool's text is about 135 tokens for each chat with Tonarius
  tools in an environment, loaded on demand where the CLI defers tools.
- **The answer can come after the call.** The call returns after 20 s and a notice
  brings the outcome ([ADR-0053](0053-a-request-outlives-its-call.md)). Until then the
  chat may not say that the file is there.
- The file is held open in the environment until the person has answered and the copy
  is over, four at most.

**Not chosen.** A folder the chat names, a remembered yes, several files in one
request (an archive is one file), `docker cp`, and a list of a folder for the chat to
choose from.
