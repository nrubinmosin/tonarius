# B11. Native core to Docker proxy sidecar

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts.

Host path-policy refusals use the same unresolved reply on the sidecar link.
The proxy words it by the text of the path alone
([B11-I1](#b11-i1-what-a-refused-bind-tells-the-guest)). The native folder
picker and Tonarius's log on the PC alone have the protected folder category.

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, E | Guest code supplies an approval or misrepresents an exception | The proxy checks the control peer UID on a private tmpfs socket outside the shared directory and supplies its own field descriptions, image, target, command and environment ID. Classic builds, uploads and imports need no approval. Foreign destinations block admission. Loads require manifest.json and forbid repositories. The native core opens a separate exec pipe to the verified sidecar by ID. It checks the environment on every listing and supplies the registered name to the window. Guest links cannot send these events or answers. |
| T, R | An answer authorizes different bytes or a later retry | The proxy binds the answer to the listing link, random ID and deadline, revalidates the prepared request and consumes approval once. The native core takes an answer only before its own deadline, which is over before the proxy's, and rechecks the receipt, request ID and originating native window before sending one over the same pipe. A same-user client with native window authority remains trusted. After a client leaves, a late approval permits one matching request in the next ten minutes. Bind SHA-256 of the canonical input, path, query and prepared request including resolved IDs to the environment and peer UID and GID. Sort object keys and query pairs for the hash. At 128 approvals the oldest is evicted. Processes sharing that Unix identity could race to consume the identical retry. Neither provider receives a Docker hook in layout 3. Provider permissions remain separate. |
| S, E | A guest or session adds to an environment's host-read grants | **Implemented.** Grants are stored by environment ID in the host's environment registry. Only the window's Environments command and an operator's Remember answer on a read-only question write them; the folders saved are the ones the host resolved for that request, not the sidecar's list. The control link only reads them. Removing the environment removes its grants. Pre-existing hard links inside a granted folder expose their content; a file bind with more than one link is refused. |
| S, E | A guest or session adds to an environment's network grants | **Implemented.** The native core inspects the full network ID on the verified engine and caches the eligible targets for the matching held request. Only an approval from the window that received that request saves those IDs under the environment and engine. There a yes takes a click or a key only once the request has been up for 500 ms and in view to its end, and no key typed for something else (`dialogs/held.rs`, `dialogs/keys.rs`, B3). The environment's page in Environments takes grants back, also from one whose removal broke off, and removing the environment removes them. The core publishes a short-lived discovery snapshot over the private control link and rechecks the registry for each join. |
| D | Questions accumulate or survive a disconnect | The proxy admits one hold per environment with a five-second interval, a ten-minute deadline (up to 25 while the person reads, [B11-D2](#b11-d2-a-question-that-is-read)) and per-peer-UID denial backoff up to five minutes. Client disconnect releases the request bytes and leaves the question open with its age and waiting state. Known short-timeout SDKs receive retry instructions after 45 seconds. User-Agent changes wait duration only. Denial, expiry, proxy exit or loss of the claiming link grants nothing. The native core caps claims at 16 overall and one per environment. Losing the window, changing a receipt or stalling the control pipe closes the claim. A new worker cannot reuse an old answer. Checks on the host run beside the link ([B11-D1](#b11-d1-a-check-on-the-host-that-is-slow-or-never-ends)). |
| I | A guest learns from refused binds which Windows user or protected folder the PC has, or whether a path exists | user names and protected folders: mitigated, two texts chosen without a look at the PC. Whether a path that can be mounted exists: it can show. [B11-I1, with a residual](#b11-i1-what-a-refused-bind-tells-the-guest) |
| R, D | A guest has binds refused in a loop to push older lines out of `tonarius.log`, or writes a line of its own through a path | mitigated: 20 lines an hour for a link, the path cut at 300 bytes after the characters that do not show are spelled out (`refused_line` in `approvals.rs`, `clipped` in `host_read.rs`) |

B11 does not prompt for the default build network. Access from
BuildKit to services on `docker0` is an accepted risk, in the same class as `host.docker.internal` (B8).
Build operations generated by a frontend inside the engine are also
outside the approval path, accepted too (B8).

## B11-I1. What a refused bind tells the guest

**User names and protected folders: mitigated.** `host_bind::protected_as_written`
calls a path protected when its text names a whole drive or lies in `C:\Users`,
whoever the profile there belongs to and whether it exists. `C:\Users\Public` is
left out: it can be mounted, and every PC has it. Every other path refused at its
check has one text: missing, not checkable or protected. So the words for a
guessed user name, a short name, another letter case or a verbatim prefix are
those for the real one, and do not say that profiles are kept in another place.
The reason stays in the log of the PC and off the link. That line has no text of
Docker or the registry, which can hold what belongs to others. Tests:
`host_bind_words_tell_a_guessed_profile_from_the_real_one_in_no_spelling`,
`host_bind_refusals_are_one_of_two_texts_by_the_path_as_written`,
`host_read_a_guessed_profile_is_refused_as_the_real_one_and_only_the_log_knows_which`,
`host_read_the_log_gets_no_text_of_docker_or_the_registry` and
`why_a_bind_was_refused_goes_into_the_log_and_not_to_the_guest`.

**Residual: whether a path exists that can be mounted.** The answers after the
check differ from those of the check, so they show the guest that the path passed
and is there. That takes a question to the person, but not always: with another
question open, within the rate limit or with a full registry of reservations the
request is refused with that reason and nobody sees it. A folder on the
environment's host-read list needs no question at all. The time a check takes is
not evened out either. All this was so before the two texts and has not changed.

## B11-D1. A check on the host that is slow or never ends

A question lives as long as its link, and all environments share the Docker
engine and the registry of reservations. **Mitigated.** `environments/check.rs`
runs each check on a thread of its own while the link goes on:

- A check is refused after its 6.5 seconds, and one refused before it recorded
  its reservation records none. An environment has one thread of a kind at
  most, also across reconnects. A hung one refuses the later checks of its own
  environment only.
- The lock around the reservations (`ADMISSION` in `host_read.rs`) is not held
  while Docker or a folder is looked at. A row that came or was confirmed after
  that look is not judged by it, and a container whose row went after it counts
  with what the row held, so an overlapping writable bind is refused all the
  same.
- The core returns success for a yes only once the proxy took it, else an
  error. One that was not sent in time is taken back before the core says that
  nothing was allowed: the link ends, and neither it nor a no follows. The
  window keeps the dialog of any yes up until that word is in and shows the
  error there. Where it cannot be known whether the yes took effect, neither
  the core nor the window says that it did not. A question that ends while its
  dialog is up says that it ended and that nothing was allowed.
- The guest is told that a check ran out of time or lost its link, and
  nothing of what was found.

## B11-D2. A question that is read

While the person reads a question its time stands still
([ADR-0053](../../adr/0053-a-request-outlives-its-call.md)), and as long as it is up
its environment gets no other. **Mitigated.** The word for it is taken only from the
window connection that got the question, by environment and ID, while it has no
answer (`open` in `approvals.rs`), and by the proxy only on the link that claimed the
question. No tool and no guest link carries it, and the window sends it only for an
act in the open dialog (B4-S22). It approves nothing and brings back nothing that is
over. The proxy ends the question 25 minutes after it put it up, whatever the core
says (`LONGEST` in `control.rs`). The time in which an approval lets the command be
retried stays ten minutes. A proxy that does not know the word is not sent it.
Tests: `a_question_that_is_read_outlasts_ten_minutes_and_ends_after_twenty_five`,
`only_the_claiming_link_gives_its_own_question_more_time`,
`a_yes_after_ten_minutes_of_reading_sends_the_request_and_a_retry_keeps_its_ten`,
`a_request_that_is_read_has_longer_here_and_at_the_proxy`,
`an_unmarked_proxy_is_never_sent_that_its_request_is_read_and_keeps_ten_minutes` and
`a_docker_request_that_is_read_ends_twenty_five_minutes_after_it_was_put`.
