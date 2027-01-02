# ADR-0057: A question page is answered in a browser window of its own

- **Status:** Accepted
- **Date:** 2027-01-02

## Context

A question page ([ADR-0055](0055-question-pages.md)) has to be shown, answered and
sent. It is long, has pictures and is in the chat's language, right-to-left ones
among them, and the person may want it beside Tonarius on a second screen for an
hour. The native window draws no such page, and a web view inside Tonarius would
bring a browser engine into the process that holds the link to the core.

A page shown by a browser needs a way to get its content and to bring the answers
back. Files would leave the answers with the browser, and a browser extension or a
native messaging host would be an installation. What is left is a listener on
loopback, which every program on the PC and every web page in any browser can try
to speak to.

What goes back is typed into a chat as the person's own word. So whoever can
answer a page can tell an agent what to do.

## Decision

**A page opens on the person's click**, never by itself, in Edge or Chrome as
installed, in app mode, with a new profile for each opening
(`questions/browser.rs`). With neither, or off Windows, it opens in the default
browser, and only where the person was told first. No code is compared and a send
is not confirmed a second time. Instead the page always shows, in Tonarius's own
words and apart from the agent's, which chat, account and environment the
answers go to, and a send goes only to the name and account that were shown.

**One listener for one page** (`questions/serve.rs`), on `127.0.0.1` and a port
of the system's choice, there as long as the page is. It is not the hub and
reaches no command, no file and no other page. A ticket, good once and for a
minute, is traded for a secret that every later request shows in a header. `Host`
and `Origin` have to be exact, and no other origin is ever allowed. The document
may run its own script and nothing else; what the agent wrote comes as JSON and is
set as text.

**Windows says who connects.** Tonarius starts the browser suspended, in a job that
all its processes are born into, and for each connection asks the system which
process has the other end. One outside the job gets no answer. That also keeps
the ticket off the command line, where every program of the person's could read
it: the document has it, and only that browser gets the document. The default
browser cannot be told so, and has the ticket in its address's fragment.

**One window writes.** A page opened again is over in the window before. Every
answer is saved as it is given and called saved only once it is on disk.

**One way into a chat.** The answers go as one message through the core's
`submission`, as those to a report do ([agents/submit.rs](../../src-tauri/src/agents/submit.rs)).
The send has its name on disk first and is handed over once; after that it is
only asked after (`questions/deliver.rs`). Where the core cannot say what became
of it, the person does, of that send by its name. Before another can go, the core gives
up one that did not arrive, for good.

**No new dependency.** The page asks for news with a request that waits, over the
parser the hub has. A WebSocket would have needed a library and a second protocol
to check.

## Consequences

- The boundary has a part of its own in the threat model,
  [B12](../security/threat-model/b12-question-browser.md). The check of the job stops
  a program that finds the port. It does not stop one of the same user that gets
  into the browser, or writes the store's files: a session with a shell on this PC
  can do both (R3).
- Tonarius's own words on the page are English, as in its window, and marked so for
  a screen reader. The agent's are in the page's language.
- What Edge and Chrome do with their switches, jobs and profiles is theirs to change.
  The tests start the real ones on GitHub's Windows runners, and a browser that no
  longer comes up so is an error the person sees, not a fall back to a weaker way.
- The browser comes with no cookies, sign-ins or extensions of the person's. A password
  manager, a dictionary or a reader that is an extension is not there either.
- A browser outlives Tonarius: its page says that Tonarius was closed, and its
  profile goes at the next start. It is not ended, as an unsaved word may be in it.
- A page is lost to its window after a while without a request, and is opened again
  from Tonarius. One that gets no answer asks on for some seconds, with its secret and none of the
  answers, as the port may be another program's by then.
