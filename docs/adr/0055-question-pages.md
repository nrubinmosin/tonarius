# ADR-0055: A question page is a checked form, kept on This PC by the window

- **Status:** Accepted
- **Date:** 2027-01-02

## Context

An agent that needs many decisions of a person asks them in its chat, as one
long text or a question at a time, and the answers scroll away with it. The
person wants to go through such a list at their own time, see the options and
the recommendation beside each item, write a comment, stop, and go on
another day.

An agent could write a page of its own, in HTML. What an agent writes may come
from a web page or a repository that talked it into it, and such a page would
run with whatever the thing that shows it may reach. Its answers would lie
wherever it put them.

Answers are the person's work, an hour of it at times. They have to outlive a
crash, a power cut, an update and the chat that asked.

## Decision

**A page is data in a fixed form, never markup.** The form is `requestKey`,
`language`, `title`, the labels of the two buttons, and `rows`: sections,
items, options, recommendations and pictures, each row an array of strings
(`questions/page.rs`). All of it is plain text. The whole page is checked
before any of it is kept, and a refusal names the row and one of a fixed set of
reasons, never what was in it. A picture is a still PNG within bounds of bytes
and pixels, drawn anew before it is kept, so its texts, profile and anything
behind its end are gone (`questions/picture.rs`).

**The window's process owns the store**, in the data folder's
`question-pages` (`questions/store.rs`), for the chats of Docker environments
too. There is one window for a data folder, it keeps the person's other private
files, it is what shows a page, and the links to environments end in it. A core
may be replaced while the window runs, and an environment's core has no access
to this PC's files; its volume goes with the environment.

**A page never changes, and the answers are revisions beside it.** An edit is
a new file with all the answers, on disk before the call returns. It names the
revision it was made from, and is refused where another came since, one that is
damaged included, so neither
of two editors writes over the other unseen. Every file is written beside its
name and renamed. One that does not read after that, whatever the drive did, is
never taken for an empty one: the answers before it are given, with word that
newer ones are lost.

**A send is marked before it and after it.** The revision being sent stays as it is
until the sender says that it reached the chat or was given up, so a run that
ended in between leaves a send that is known to be open, with the very answers
that went.

**A page is known by its chat, that chat's conversation and `requestKey`.** The same content under the
same key is the same page, so a call whose answer got lost can be made again.
Other content under it is refused.

**Room is refused to the new, not taken from the old.** All pages together have
256 MiB and those of one environment's chats 64 MiB. Each page has room for its
answers counted in from the start. A page goes by itself 90 days after it was
last opened, and never while it is pinned or has answers that were not sent, those
of an open send among them. A
page outlives its chat and its environment until then, or until the person
removes it.

## Consequences

- How a page is opened, answered and sent is
  [ADR-0057](0057-question-page-window.md). The store has no state that assumes it:
  it knows when a page was opened, whether it is pinned, which revision was sent
  and which is being sent, under which name.
- A chat hands a page over with one tool, `tonarius_question_page_create`, from its core to the window's
  process, and is answered once the page is on disk. It does not wait for the person: the answers come as a
  message. No tool reads or changes a page.
- The calling core takes the chat and conversation from the hub's own record
  of the session. For an environment the window takes its identity from the
  attachment, checks that the chat is listed there, and pulls the offered bytes
  on that connection. It takes only the promised length and digest and checks
  the call still stands before saving. See
  [B2-S21](../security/threat-model/b2-question-page-offers.md).
- A call flushes its files, which takes as long as the drive does: none may be
  made on the window's thread.
- The store needs a folder that is the person's alone, and refuses one that
  others may open. On a drive that keeps no access lists (FAT32, exFAT) there
  are no question pages.
- Windows has no call that puts a rename on disk, so after a power cut the last
  one may be undone. The whole file is still there under its temporary name and
  is taken up from it, a pin or the word of a send as well as answers. A removal
  may come undone so: the page is there again, whole.
- The form is closed: a new kind of row is a new version of the page file, which
  an older Tonarius lists as one it cannot read, and keeps.
- The uninstaller leaves the answers unless the person ticks its box, like
  settings and the list of chats.
