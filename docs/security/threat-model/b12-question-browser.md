# B12. A question page's browser to the window process

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. The form and the
store of a page are [B2-S20](b2-window-commands.md#b2-s20-question-pages), and what
a core does with the message is B2's `submission` ([the endpoint](b2-endpoint.md)).

The window process shows a question page in a browser
([ADR-0057](../../adr/0057-question-page-window.md)) and takes the person's answers
from it over HTTP on loopback. What is at stake: the answers go into a chat as the
person's own word, so whoever speaks as the page tells an agent what to do.
Code: `questions/serve.rs` (the listener), `pages.rs` (ticket, secret, who writes),
`browser.rs` (the program, its job and profile), `deliver.rs` (the send),
`questions/web/` (the page), `native/question_pages.rs` (the window's command).
The same browser path serves pages that arrived over an environment link.
See [B2-S21](b2-question-page-offers.md).

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, E | A web page in any browser on this PC reads a question page or answers it | mitigated (`serve.rs` `admit`): exact `Host` in numbers, which a name rebound to 127.0.0.1 is not; a `POST` with this `Origin`, a JSON body and the secret in a header, which needs a preflight that is refused; the empty document only as a page of its own, never in a frame. [B12-S1](#b12-s1-who-is-let-in) |
| S, E | A program on this PC, of this or another user, finds the port and speaks as the page | mitigated for the browser that Tonarius starts (`browser.rs` `Running::made`): a connection whose other end is no process of that browser's job is closed unread. Not for the default browser, where the ticket and the secret alone hold. [B12-S1, with residuals (R3)](#b12-s1-who-is-let-in) |
| I | The ticket or the secret is read on a command line, in a log, a history or an address | mitigated, with a residual for the default browser: the browser's arguments are a port and a folder, the document hands the ticket to that browser alone, and the secret is in a header only. [B12-S1](#b12-s1-who-is-let-in) |
| T, E | What an agent wrote runs in the page, loads something, leads elsewhere or reads as Tonarius's | mitigated: set as text, a policy that lets nothing but the one script run, no link, and who gets the answers said in a bar of Tonarius's own. [B12-S2, with a residual](#b12-s2-what-the-agent-wrote) |
| T, R | Answers go to another chat than the one shown, go twice, or are written over by a forgotten window | mitigated: one window writes, a send names the chat and account shown, has its name on disk first and is handed over once. [B12-S3, with a residual](#b12-s3-answers-saved-and-sent) |
| D | A client holds the listener, sends without end or fills the drive | mitigated: 16 connections, 5 s for a head, 10 s for a body, bodies bounded, eight open pages, and the store's own bounds. A full drive is said on the page, which keeps the answers and tries again. A program of this PC can take all 16 for five seconds at a time where its connections are not told apart (default browser) |
| S, E, T | Another program is started in the browser's place, or takes something from Tonarius with it | mitigated: [B12-S4, with residuals](#b12-s4-the-program-and-its-profile) |

## B12-S1. Who is let in

A page's listener is made by the person's click and is there only while the page is. It serves
one visit, and no path of it leads to the hub, a command, a file or another page. In this order:

1. **The process.** Windows names the process at the other end of the connection
   (`GetExtendedTcpTable`), and it has to be in the job that the browser was put into
   before it ran. Nothing is read of any other connection, and where Windows does not
   say, the answer is no.
2. **The head.** One `Host`, in numbers with the port. The document: `GET /`, and where the
   browser says so, gone to by nobody's link and as a page. All else: `POST` with one
   `Origin`, this one, and `application/json`. There is no CORS header, and `OPTIONS` is refused.
3. **The ticket.** 256 bits, good for one visit, once and for 60 seconds, traded for the secret.
4. **The secret.** 256 bits in `x-tonarius-page`, compared in constant time and good for its visit alone.

The ticket is in the document where the process is known, so it is on no command line.
Nothing of a request, a ticket, an address or a text is logged.

Tests: `another_origins_request_is_refused_whatever_it_asks`,
`the_document_is_given_to_who_comes_by_its_address_alone`,
`what_is_not_what_the_page_says_is_refused`, `a_ticket_is_good_once_and_for_a_minute`,
`slow_and_endless_clients_are_let_go`, `a_shut_door_is_no_listener`,
`a_browser_is_told_a_port_and_a_folder_and_no_more`, and with the real Edge and Chrome
`a_page_is_answered_and_sent_in_the_real_browsers`, where the test's own process is turned away.

Residuals, all within R3:

- **A program of the same user that gets into the browser**: by a debugger, by writing into
  its process or profile, by another command line on the same profile, or through its window as
  the person would, with the mouse, the keyboard or the accessibility interface. A session with an
  unrestricted shell on this PC is such a program. It can write the store's files too.
- **The default browser.** Its address, with the ticket in the fragment, is an argument of the
  browser's process for that moment, and may stay in its history until the page takes it
  out. Who reads it has to be faster than the browser: a ticket that was used brings that page
  up as one that opens once, and the person sees theirs fail. Extensions of that browser read the
  page. So it is used only where the person agreed to it
  (`defaultBrowser`; without it the command answers that there is no browser).
- **A port that was given up** may become another program's. Once a request of the page's breaks, or
  gets a status without the body that Tonarius sends with it, the page sends no answers, by its timer, a button
  or as it loses the focus, until a `/look` is answered as Tonarius answers one. It asks with its secret alone, which is good for nothing by then, for some seconds
  and then never again, and says meanwhile that Tonarius does not answer and that its text is kept. The one
  request that finds the port given up may be a save, so what was written last can reach
  whoever took the port in that moment.
- **A program that answers in Tonarius's place on purpose** (R3), as `/look` is answered, gets what is written in
  the page from then on. It has to run on this PC, take that very port in those seconds and know the form.
  The page cannot tell it from Tonarius, and there is no cipher against it: under the person's account it could
  write the store's files as well. One of another user's account that is as quick reads what is written too.

## B12-S2. What the agent wrote

A page's texts come from an agent that a web page or a repository may have talked into them.
They come as JSON after the claim and are set with `textContent`, never as markup.
The document's policy allows its one script and its one style by digest, connections to itself
and pictures the script made, and nothing else: no form, frame, base or navigation by it, and
`require-trusted-types-for` with no policy at all refuses markup even to the page's own script.
Pictures are the store's PNGs, drawn anew (B2-S20). Nothing an agent wrote is a link, and the
person's answers are text in the same way.

Characters that turn the direction of the text round them, and control characters, are
left out (`pages.rs` `shown`), and each text has its own direction (`dir="auto"`), so a
text cannot reorder what stands beside it. Where the answers go stands in a bar that
does not scroll, above everything of the agent's, with the chat's name, account and environment as
the window has them, never as the page's file says. That is the window's own list at that moment, or, until
the window has read it in this run, the one on disk as it was last saved. An open page asks for it every four
seconds, and once more as it sends. A list that cannot be read is not a deleted chat: the page keeps
the place last known, and one that never knew it says so and sends nothing. The two buttons have the agent's captions,
cut to one line, and a description of Tonarius's own each, which says what it does.

Tests: `a_hostile_pages_words_stay_words`, `the_document_runs_its_own_script_and_nothing_else`,
`the_page_says_where_its_answers_go_and_what_was_given`.

Residual: **words can still mislead.** A question may ask for a password, look-alike letters are
kept, and a caption may say "Save" on the button that sends. The place of a button, its description and
the bar are what is Tonarius's.

## B12-S3. Answers, saved and sent

- **One window writes.** A claim ends every other window of the page before it reads the
  answers, both under one lock, and an ended one saves nothing. A claim that nobody waits for any more, as its time
  ran out or its browser ended, ends no other window. Edits carry a number, and one
  older than the last that came is refused. An edit that another revision came before is refused by the
  store, and the page is over. The page says "saved" only of what was answered for.
- **The send is what the page showed.** At the press the page takes the answers, the chat and the account
  it shows, and the request names them. Where the chat or the account is another by now, nothing goes. What is written
  after the press is saved after it and is not in the message. A chat that is not in the list, or whose
  core does not answer, gets nothing. The account is what the person is shown, and not an address: the message goes to
  the chat, and the core types it only into the conversation the page was asked in or one that went on from it (a fork
  holds the questions too).
- **Nothing goes twice.** `mark_sending` puts a name for the send on disk, the core takes one
  message under it once, and everything after is a question by that name, in the next run too. What the
  core cannot tell, it is asked about ten times, a second apart, as the chat's conversation may have the message a moment later;
  then the person says it after a look into the chat. A revision that was sent is not sent again.
- **A word is about one send.** **Take back**, **They arrived** and **They did not arrive** name the send they
  were shown with, and do nothing to another.
- **There is room for another send only once the one before is void.** After a refusal or **They did not arrive** the
  core is told to give it up, which holds for an id it does not know too, and only its word on that lets another go.
  Where the chat's environment was removed no core can type it any more, and the person settles it alone.
- **The core's last word is kept.** It may not remember it after a restart. So where the store cannot take it
  down, only the store is tried again, and the page says that. One thread settles a send, the person's word being
  noted for it, and that a send arrived is held above any other end the store does not have yet.
- **A removed page is over**, and one whose answers another changed: a page that is open learns of it
  within four seconds and not by its next save. A browser that is still on its way to a removed page is not let in, also
  where the chat made another page of the same name by then (test
  `a_browser_on_its_way_to_a_removed_page_gets_no_later_one`).
- **The message** (`submission.rs` `page_answers`) has the page's id, the items' and options' ids and the
  person's words, and none of the page's texts, so no text of an agent's comes back as the person's.
- **A PC that slept** finds its page open: time is counted in turns of the process.

Tests: `a_page_opened_again_goes_on_in_the_newer_window`, `edits_are_saved_in_their_order_and_once`,
`a_save_on_a_full_drive_is_said_and_made_good`, `answers_changed_or_a_page_removed_behind_its_back_end_it`,
`nothing_goes_where_it_should_not`, `answers_are_saved_handed_over_once_and_marked_as_sent`,
`a_send_without_a_word_is_asked_after_and_never_made_again`, `what_only_the_person_can_tell_is_asked_of_them`,
`a_word_settles_the_send_it_was_shown_with_and_no_other`, `a_send_is_void_before_there_is_room_for_the_next`,
`the_cores_last_word_is_kept_until_the_drive_has_it`, `a_send_has_one_that_settles_it_and_its_arrival_wins`,
`a_claim_that_comes_too_late_ends_no_other_window`, `a_send_to_an_environment_that_is_gone_is_the_persons_to_settle`,
`an_open_page_is_told_within_a_turn_that_it_was_removed_or_changed`, `a_list_that_cannot_be_read_is_no_deleted_chat`, and in
the real browsers `the_page_loses_nothing_and_says_what_it_sent_when_things_go_wrong`.

Residuals:

- **The person may say that a message did not arrive which did.** It then goes again when they
  send it again, and names the revision, by which the agent can tell.
- **A restart of the window forgets an end that the store did not take.** The send is then asked after by its name
  again. Where the core no longer knows of the refusal either, the person may be asked whether a refused send
  arrived, or read that it was taken back. Nothing is typed by that.

## B12-S4. The program and its profile

- **Which program.** `msedge.exe` or `chrome.exe` at the vendor's own place under the system's known
  folders, never by PATH, the registry or a setting, with a valid Authenticode signature of that
  vendor. The file is open to readers alone from that check until it runs. Test:
  `a_program_of_another_signer_is_no_browser`.
- **What it is given.** No shell. A port, a folder and fixed switches, none of which turns a protection of the
  browser off. Nothing of an agent's. Its environment is without Tonarius's and the sessions' variables. Tonarius that runs as
  administrator opens no page, as the browser would run so too.
- **Its profile** is a new folder in `<data>/question-browser`, which has to be this user's alone. It goes once
  the job is empty, and what an ended run left at the next start, unless a browser still has it. It is renamed
  before it is emptied, so none goes in part. Test: `what_an_ended_run_left_goes_and_what_is_in_use_stays`.
- **What is ended.** Only the job, and only where no page came up in it, or where Tonarius has no thread left to look
  after it. A browser whose ticket was traded is waited for while the page is read. Tests:
  `a_page_that_is_still_being_read_has_not_failed_to_come`,
  `opening_a_page_waits_for_it_and_says_what_became_of_it`, `a_page_that_nobody_looks_after_is_closed`.

Residuals:

- **The browser is its maker's.** It may speak to its maker, and Edge may sign a new profile in with the
  Windows account. The page's texts go to neither by anything Tonarius does; translation is off.
- **Chrome may be in the person's own folder** (`%LOCALAPPDATA%`), where any program of theirs can put another file
  signed by Google, an old version among them (R3).
- **The profile holds what a browser keeps**: a cache, which the page's headers forbid for its content, and
  crash reports, which may have a page's text in memory. Both are gone with it.
