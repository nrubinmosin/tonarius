# ADR-0053: A request to the person outlives its call

- **Status:** Accepted
- **Date:** 2026-12-29

## Context

Three of Tonarius's tools may need the person's yes: a spawn that would run
unrestricted, an `allow` for a helper's permission, and a change to Tonarius's
settings that gives more. Each held its call open until the answer, two
minutes at most, and the session stood still for it.

What the CLIs do with a call that takes long was measured
([CLI compatibility](../cli-compatibility.md)). Claude Code moves a chat's call
to the background after 120 s, which is when Tonarius's two minutes end; a
helper's and a subagent's it never moves. Codex never does: the turn stands
still, and a script in its code mode goes on after 30 s without the call's
answer, which then reaches nobody. The person is to get more time to read a
request, and every session would stand still for all of it.

Two ways were open. Keeping the call and only shortening the wait makes the
model ask again and again. Ending the call and leaving the model to poll costs
turns, and a yes would do nothing until the model came back.

## Decision

The call waits 20 seconds for an answer and then returns `status: "asked"`: the
person is being asked, nothing has been done, a notice brings the outcome. The
request is Tonarius's from then on. It has a thread of its own, which does the
thing itself on a yes, once, and tells the session what was done, not only what
was said (`agents/late.rs`; `run` is the entry for any tool that asks).

**Whose rights.** A call's rights go by its token, and a helper has a new one
each turn. A request stands on a record instead: the session, with Tonarius's
tools, handed over as often as when it asked. Every check of the caller's
rights in its thread asks that record under the registry's lock, and once more
as the thing is about to be done, which then goes through the same checks
against what the person was shown as before. A CLI started again is the same
session; a hand-over, a deletion, the tools turned off or a stop, by a session
above it or by the person, ends the request. One that is being done by then is
done, and its outcome waits for the next turn the session is given. An `allow`
for a helper's permission is passed on in the same way: once, to the very ask,
with the session's rights over the helper looked at in the same hold.

A chat whose CLI has ended and which was not deleted still gets what the person
allows: the request names the chat, and they allowed it knowing whose it was.
The chat hears of it once it is opened again.

**One place for the outcome.** One hold of the registry decides whether the
call or a notice has it. The call returns with the outcome if it came first,
and otherwise only once the record says that a notice is owed. A session whose CLI
went while its call waited has nobody to read the result, so a notice brings
it. A cancel takes the request back while the call waits, and nothing after it
has returned. An equal request that was told to wait for that one then hears
that nothing was done, and one made after the cancel asks anew.

**No longer than what waits for it.** A helper's CLI holds its permission for 30
minutes. Sessions above it may each have it to themselves for a while first,
and a request may be taken back and put up again. A sum of those times does not
hold, so each request ends a few seconds before the helper's own wait does, and
the person is asked at the latest while their whole time is left of it.

**The time stands still while the person reads.** Two minutes are enough to
answer and too few to read a long command or a list of changes, and a longer time
for every request would only keep a session waiting where nobody is there. So the
clock goes by what the person does: a move of the mouse, a turn of the wheel or a
key in the open dialog, with Tonarius's window in front, stops it. Two minutes after
the last of these it runs on from what was left, 30 seconds at least. 25 minutes
after the request was put to them it ends all the same, and sooner where the
helper's own wait does. That the dialog is open and has the focus counts for
nothing: a PC left with a dialog up must not hold a session. The clock belongs to
who holds the request, the core for its own, and the window only sends the word
(`helper_approval_reading`). The window keeps a clock beside it with the same
limits, so that a guest's core cannot say more. A request taken back and put up
again for the same ask goes on with the time and the end it had. A held Docker
request goes by the same rule from its ten minutes. Its proxy may be older than the
core and would end the request over a word it does not know, so only one that is
marked as knowing it is told
([Docker proxy](../architecture/docker-proxy.md#approval-protocol)).

**An edit in Library Review.** `tonarius_library_incoming_decide` asks for a decision
on one edit. It gives nothing itself: only the person's click in Review decides
([ADR-0040](0040-one-window-for-all-targets.md)). Its call used to return at once
and the session never learned what they did. It goes the same way now, for the
outcome alone: decided as asked, decided the other way, or the edit gone from
Review. The person may click long after the request, as the edit waits without it,
so no answer in time is no no: the session hears that the edit still waits. The time
stands still while they read that edit in Review.

**Work in progress.** A session with an open request is not done: a helper that
asked and ended its turn is told to its parent as such, and the core's exit,
its replacement and "turn off when done" wait for the answer. A core that goes
all the same leaves its successor a line for the session: nothing was done, or,
where the thing was under way, what to check.

*A tool to take a request back was left out: the person can say no, and a
canceled call within the 20 s does it. A retry with the same `requestKey` gets
what the person's answer came to: the thing done, their no, or that they did not
answer, as asking them again is not a retry's to do. What failed for another
reason (no place free, something changed meanwhile) frees the key. Where Tonarius
itself failed while it was doing the thing, the key is kept, and the session is
told to look first.*

## Consequences

- No session stands still for more than 20 s for the person, on either CLI. A
  helper at its own permission prompt still does: its CLI holds that call.
- A yes may come after the turn that asked. The model hears of it in a notice, a
  turn of its own, and a subagent's request is told to the main session, since
  the CLIs do not say which of the two called.
- What a request is allowed to outlive is now a list to keep: a new way for a
  session to lose its rights has to end its requests as well (`late::fallen`).
- The limits (4 requests a session, 16 a core) count requests without a call
  too, so a session cannot collect more by letting its calls return.
- A request's time is bounded by what is left of the helper's own wait
  (`escalate::ends`), however long it is read.
- A person who reads holds one of a session's four places, and a helper at its own
  prompt, for up to 25 minutes.
- This replaces what [ADR-0050](0050-a-chat-gives-nothing-without-a-click.md)
  says of the call that waits two minutes.
