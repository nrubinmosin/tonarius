# B2-S21. Question pages from an environment

Part of [B2](b2-environment-links.md). The window takes the environment from
the inspected guest UI attachment. It refuses an offer with extra fields,
including an environment or a path. A ticket identifies the tool call alone.
The host derives the page ID from the environment, chat, conversation and
`requestKey`, as for [the local store](b2-window-commands.md#b2-s20-question-pages).

Before any chat lookup or store access the host limits the offered JSON to
4 MiB and admits one worker per environment and three guest workers out of the
window's eight shared page workers. It allows a burst of four offers per
environment and refills one every 10 seconds across reconnections. The budget
keeps at most 128 recent environment IDs. A busy reply uses the budget and
goes back without a worker. An offer over budget starts no worker and gets no
reply. A repeat of the ticket under way gets no reply and uses no budget.
The guest core offers one page at a time with a burst of two, waiting up to
20 seconds for its turn before telling the chat when to try again.

The window requires a chat on the list it has published for that environment.
An unpublished or unreadable list produces a retry. An absent chat produces a
refusal. The offered conversation must have the form accepted when sending
answers.

The window pulls numbered 512 KiB pieces, at most eight, on the connection
and binding that delivered the offer. Each command has up to 5 seconds and
the whole offer at most 60 seconds. If the window has neither asked for the
first piece nor given a verdict after 10 seconds, the guest ends the call and
tells the chat to retry in 10 seconds. A piece has exactly the length due. The
byte count and SHA-256 must match before the window parses, checks and redraws
the whole page. It then asks the guest whether the call still stands and
checks the chat list again before saving. The
guest serves the original UI socket alone, in order, while the ticket is live
and the call has not been canceled. Neither endpoint resumes an old ticket on
a replacement reader. An older environment core offers no question page tool.

The store sees only a whole page. A broken link before the final permit leaves
no page from that attempt. Once the window begins a save, the store can
finish even if the outcome is lost. A retry of the same content under the
same `requestKey` returns the same page. The window never opens a page on an
offer. Its toast shares the guest notice budget in
[B2-S11](b2-environment-links.md#b2-s11-queue-and-output-limits).
A retry checks which held pages are still present and unopened. The notice
comes after chat waits, and retries also run when chat polling stops.

**Residual.** A process of the same UID can claim another listed chat and
conversation in its own environment. It can exhaust that environment's
offer budget and block pages from its own chats. Other environments have
their own budgets. The digest checks transfer integrity. It does not
authenticate the guest's account of who asked.
A core that repeats a ticket after its transfer can make its own call hear
that nothing was kept even though the page was kept. The effect stays within
that environment.
[B10](b10-guest-core.md) describes the scope of this trust.

Tests with prefix `question_guest_` in `question_pages/wire/guest.rs`,
`questions/handover/guest.rs`, `native/question_pages/guest.rs`,
`corecmd.rs`, and the window's `board_tests.rs`.
