# B2. Window to core: the window's own commands

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. Files, folders, the
editor, account settings, the Library's hooks and Session Properties. The
other parts of B2: [the endpoint](b2-endpoint.md), [environment
links](b2-environment-links.md).

The pane header's `pane_repository` and `open_pane_folder` are window-owned
calls (`native/pane_folder.rs`). A call supplies a chat ID. The host resolves
the saved launch folder and any CLI-reported worktree from that chat's
launch record. Unknown IDs and path arguments are refused. The host uses
a reported worktree only after verifying its registration to the saved
folder's own repository under B5's local-drive and link policy. The lookup
returns the display label, launch path and worktree flag. The window keeps
at most two lookups in flight, including across board switches.
Opening repeats the resolution and the derived path check and passes a
directory to the desktop file manager as one path. The host returns the
resolved description so the tooltip can show the same target. A user-selected saved
folder can be opened as chosen, through a link or on a share, held only to the
folder names of [B2-S14](#b2-s14-file-links-in-the-terminal). The file
manager opens by pathname after the check, so a process able to replace a
component can race that open (B5). These calls are outside the core and MCP command sets.

| STRIDE | Threat | Status |
| --- | --- | --- |
| I, T | The window's read-only view of a helper (`background_transcript`) names a file to read, or reads without bound | mitigated: the window names only the helper's id; the file is the one the helper's own record leads to (`background/rows.rs:468`, `background::transcript`), and a `file` the window passes back only says whether its cursor still applies. [B2-S13](#b2-s13-the-read-only-view-of-a-helper) |
| I, E, T, D | Terminal text becomes a file path at the native window's host boundary | mitigated (`native/files.rs`, `crates/window/src/term/links.rs`). Hover parses terminal cells and touches no filesystem. A folder goes to the file manager only by a click, after the reader's walk and a check of its names. [B2-S14, with a residual (R16)](#b2-s14-file-links-in-the-terminal) |
| S | A CLI's or an environment's text in the strip over a pane, which tells of a failed session (`lastOutput`), reads as Tonarius's own words | mitigated (`crates/window/src/term/mod.rs` `failure_strip`, `spelled`). The strip is Tonarius's red bar, so the line opens with Tonarius's own `Last run failed` and the exit code, and the CLI's text follows the colon on that one line, cut at its end, with Tonarius's buttons outside it. [B2-S15, with a residual](#b2-s15-the-strip-over-a-failed-session) |
| I, E, T | The native window launches an operator-configured editor on an agent-chosen path | mitigated (`native/files.rs` `open_text_file_editor`, `native/files/editor.rs`). Only an explicit click calls this window-owned command: Open in editor, whose only input is the viewed absolute path, or the core banner's Open the file, whose path is Tonarius's own `settings.json` as the core names it (`settings/unread.rs` `settings_unread`). [B2-S16, with a residual (R16)](#b2-s16-open-in-editor) |
| T, E, D | A question page, which an agent fills, brings markup or a file of another kind to the person, makes the window decode something huge, or fills the drive | mitigated (`questions/page.rs`, `questions/picture.rs`). The form is closed and of plain text, every bound is checked before anything is kept, and a picture is drawn anew. [B2-S20](#b2-s20-question-pages) |
| T, I, R, D | A question page or the person's answers are lost, changed, mixed up between chats or read by another user | mitigated, with residuals (`questions/store.rs`): an owner-only folder reached by handle, a digest in each file, a revision for each edit, room refused to the new page and never taken from an old one. [B2-S20](#b2-s20-question-pages) |

`temporary_folders`, `temporary_folder_make`, `temporary_folder_size` and
`temporary_folder_delete` are core commands on the Call lane. None takes a path to act
on: the delete names a folder by its id on record, and the path beside it only
has to match, and nothing goes unless the window says that the chats it names are all it has
([B5-S9](b5-account-and-project-folders.md#b5-s9-temporary-folders)). The core
makes and deletes one over a window connection alone (`corecmd.rs` `by_a_window`, test
`a_temporary_folder_is_made_and_deleted_over_a_window_connection_alone`).

The account settings editor uses `native/panels.rs` to adapt Read, Check,
Format and Save to the core's Call lane and standard endpoint admission.
A same-user admitted peer can
make the same bounded save, consistent with R3. No MCP route exposes it.
The core bounds the decoded text to 4 MiB, checks the provider, account
name and folder identity, and reports syntax errors without excerpts.
See B5 for file access.

The list of an account's hooks adds three calls to the same lane,
`account_hooks`, `account_hook_effects` and `change_account_hook`, with the
same checks of provider, name and folder identity. The last writes a command that the CLI runs
later, which the settings editor's save already could, so an admitted peer
gains no reach (R3). No MCP tool calls any of them. A change names one of the
CLI's fixed files, an event Tonarius knows or the hook's own, and text of one line
within bounds. The core writes the text as a JSON or TOML string and reads the
result back, so it cannot become other settings (test
`text_of_a_hook_never_becomes_syntax`). Tonarius never runs a hook's command and
never writes Codex's approval of one. Codex keeps approvals and "off" by a
hook's place, so a removal could turn off a guard behind it. The core works out
those effects, and makes the change only if the person was told of the same
ones, each by name (tests
`a_change_tells_what_codex_does_to_the_hooks_that_take_other_places`,
`every_hook_that_changes_is_told_or_the_change_is_refused`). That includes a
new hook that runs without a review, since Codex still trusts its hash at that
place. A file
made to exhaust the core is refused by a count of its brackets before it is
parsed, for the sync warning too (test
`a_crowded_parent_or_child_is_not_parsed_for_the_sync_warning`), and rows, matcher hashing and key checks are bounded (test
`a_hostile_file_is_listed_and_changed_in_little_time`). A listing from a guest
core is held to its shape and bounds (`account_hooks.rs` `valid_listing`,
`valid_outlook`). The window escapes control and invisible characters in the
list and in questions. The form's fields hold the text as it is, for editing,
with the escaped text below a field that has such characters.

The Library's hooks ([ADR-0049](../../adr/0049-shared-hooks-run-only-what-the-person-approved.md))
add twelve calls to that lane, `library_hooks` and `library_hook_*`. A core in an
environment refuses all of them, and the window sends none to one
(`corecmd.rs` `shared_account_command`). `library_hook_approve` carries the
form, the digest that `library_hook_view` answered, the interpreter's path and
what the view said of each account. The core works out all of it again and
refuses the yes where any differs. So the yes holds for just the bytes, the
program and the accounts it names, whatever changed since the view (tests
`a_yes_is_to_what_was_shown_and_nothing_else`,
`a_yes_and_a_deletion_name_every_account_they_reach`).
`library_hook_delete` is held to `library_hook_reach` in the same way. That a person saw
them is the window's to see to: **Let it run** opens at the script's end, and
keys typed for something else neither bring it there nor press it
(`dialogs/keys.rs`, B3). The core does not know whether a view was asked
for, and an admitted window can work out the digest itself. An account that is
not there cannot be ticked. `library_hook_accounts` can name an environment
instead of This PC: then it changes only which accounts of that one the hook is
ticked for, by names the environment itself told (B10). A yes and a deletion name
those accounts too, and are refused where they are others by then (test
`a_yes_or_a_deletion_that_another_environment_joined_is_refused`).
`library_hook_script` and `library_hook_share` read one
script of at most 64 KiB, a plain file on a local drive with no link on the
way, and answer its text to the window. An admitted peer of the same user can
approve a hook of its own, as it can write the account's file itself (R3).

Session Properties adds the read-only `session_properties` call to B2.
It takes a bounded Tonarius ID, resolves only known sessions, and supplies no
raw argv, credentials, or environment. Git HEAD is read through the
bounded, no-follow checkout marker reader. The reader checks ancestor
directories and then opens the marker by pathname. A same-user writer
that swaps an ancestor between those steps can redirect the read. The
returned value remains limited to a validated HEAD marker. The window-local
`open_session_folder` command takes a checked `AbsPath`, walks plain local
directories through held handles, refuses the folder names of
[B2-S14](#b2-s14-file-links-in-the-terminal), and passes the validated path
to the platform file manager as one shell item on Windows or one argument
on macOS and Linux, with a separator at its end.
As with other user-invoked file manager opens, the final pathname is subject to replacement by a same-user writer.
Values are drawn as plain text in read-only inputs. Copy uses the redacted
record on the desktop clipboard when the person asks.
Launch model and effort values must match the launch account's catalog to
be shown verbatim. Other requested values show only their byte length, and
the command copy omits them. Provider-reported answer and reroute models
come from the provider's observation stream. The window preserves exact
Library entry names and the user's MCP server and plugin names where
shown. These config table keys are treated as labels. A secret put into a
name can be displayed or copied. Credential values and provider error
details remain subject to redaction.

The window's account settings draft commands stay in the window. This PC uses
`<data>/account-settings-draft.json` and each guest attachment uses its own
file named by the SHA-256 of the stable target ID. Each file is
read as a bounded private regular file and replaced with the private
writer. Automatic restoration binds the draft's original revision to
the same provider, account folder identity, and path. An explicit review
can display and copy the occupied slot even after its account goes away.
Discard is bound to the reviewed draft contents. Save still checks file
identity, revision, and syntax.
The draft may hold the config's secrets and is private like the file it copies.

What the person wrote under a report's questions is kept the same way
(`native/panels/question_drafts.rs`), in `<data>/question-answers.json` and one
file for each environment. An entry names its chat and its report by
conversation, cursor and digest, so it is offered under no other report. The file is bounded by reports and by bytes, and one entry over the bound is refused.
A file that does not all read is moved aside before the first write, never
written over, and a folder at its place is left alone. The report's words in it
are an agent's: the sheet draws them as plain text, without control and
direction-changing characters, next to Tonarius's own line on where the
message goes, which stands outside what scrolls (`dialogs/questions.rs` `written`,
`heading`). An agent can still word a question so that a person gives away what they should
not; the sheet adds no answer of its own and makes no option into a button.
Tests: `answers_belong_to_their_report`, `it_says_which_chat_on_which_account`,
`the_message_sent_is_the_one_shown`,
`a_file_that_does_not_all_read_is_set_aside_before_the_first_write`,
`answers_too_long_to_be_read_again_are_refused`,
`a_folder_at_their_place_stays_and_is_said`

## Evidence

Each text goes on where its table row stops.

### B2-S13. The read-only view of a helper

A look returns at most the newest 200 messages, each cut at 20,000 characters
(`VIEW_MESSAGES`); the window draws it as text (`crates/window`
`dialogs/helpers.rs`). The person's helper delete is held in the core too: a
helper at work goes only with a yes of its own (`delete_by_user`,
`agents/teardown.rs`); its folder is not looked at, as Tonarius removes no
worktree (B5); from a chat's Delete dialog it is refused for a
helper that hangs from another chat by then (`of_chat`).

Tests: `the_view_of_a_helper_tails_its_conversation_read_only`,
`the_persons_delete_spares_a_working_helper_unless_told`

### B2-S14. File links in the terminal

Local file URIs have strictly checked components. An OSC 8 address can also be
a drive's path, only where the files are a Windows machine's, held to the
rules for a printed one: no network name, stream, parent step or control
character. A refused address is no link, never the text it covers. The window
wraps the escaped resolved target. A modified press and release on the same
target runs one off-thread `read_text_file` call, or `open_linked_folder` for
a path written as a folder's. The viewer shows the
resulting text or read error. The same window-owned call serves an explicit
click on a supported local Markdown link, outside the core and MCP command
sets. The Markdown renderer disables raw HTML and image loading, replaces its
URL launcher, and accepts only local file URIs and paths. It refuses network
authorities, decoded separators, and a climb above the filesystem root. It
strips fragments, resolves parent segments lexically within the root, and
passes the normalized path to the held reader.

The host refuses special namespaces, streams, parent traversal, UNC and
nonfixed or mapped Windows drives. It suppresses Windows drive dialogs. On
Unix it refuses known automount roots and refuses automount and network mounts
where the filesystem type or flags identify them. Directory and regular-file
lookups are relative to held folders, with symlinks and reparse points refused
and Windows delete sharing enabled. The reader displays at most 2 MiB and can
probe one extra byte through the checked handle to reject a file that grows
during the read. It rejects NUL after recognizing UTF-16 BOMs and returns only
to the window. The viewer polls modification time by looking up the admitted
file name in the parent handle retained by the click-time read, without
resolving the path again or reading content. Reload repeats the explicit
click-time admission.

`open_text_file_folder` checks the parent of the named file through the held
directory walk on an explicit click, and its names as below, then passes that
parent alone as a pathname to the desktop file manager. The file manager
resolves the pathname again (B5). The window test
`rendered_links_only_dispatch_left_clicks_and_rendering_fetches_no_images`
checks the real Markdown click handler and spies on URL opens, file reads, and
image fetches. Other tests cover no host calls on hover, click refusal, full
escaped previews, literal and ambiguous URIs, misleading labels, refused
addresses over a path (`terminal_file_links_take_a_drive_path_as_an_address`),
invisible characters, wrapped viewport cuts and history eviction, name refusals
and junctions, delete sharing, and text size and encodings. See R16 for the
Windows drive-letter race.

`open_linked_folder` takes one absolute path, from a click on a path written as
a folder's or on one that the reader found to be a folder. It makes the
reader's checks of the spelling and its held walk down to the folder itself:
no share, device, stream, mapped or nonfixed drive, link or junction, and no
file, so no program or shortcut. `name:/path` is never a path of This PC. On
macOS, where an application is a folder, this command, `open_session_folder`
and `open_text_file_folder` have the Finder show the folder in its parent and
open nothing (`desktop/mod.rs` `show_directory`).

Those three (`native/files.rs` `hold_shown`), the pane's `open_pane_folder` and
the Library's `library_open` (`desktop/mod.rs` `open_chosen_directory`) share
one check of the folder's names on Windows: none on its path may end in a class
id, which Explorer opens as what is registered under it. It reads the path as
spelled and, from the opened folder, every name as the volume keeps it, past
any link. Names that cannot be read refuse the folder. Every folder Tonarius gives
a file manager goes as one path with a separator at its end, which only a
folder's path has (`desktop/mod.rs` `as_folder`); Windows gets it as a shell
item under the verb `explore`. The file manager resolves the pathname again and
reads what the folder holds, `desktop.ini` included (B5). The tests end at what
the file manager is given: what Explorer, the Finder or a Linux file manager
does with it has not been tried.

Tests: `a_linked_folder_opens_only_where_it_is_a_plain_one`,
`the_file_manager_gets_no_class_id_folder_by_any_name`,
`a_chosen_folder_opens_by_plain_names_only`,
`a_folder_a_program_may_have_named_is_shown_and_not_opened_on_macos`,
`the_file_manager_is_given_one_path_that_only_a_folder_has`,
`a_folder_clicked_on_this_pc_opens_in_the_file_manager`,
`terminal_folder_links_are_told_by_the_separator_at_their_end`,
`a_path_in_a_container_is_a_link_only_in_its_own_environment`,
`a_link_says_what_its_click_does`

### B2-S15. The strip over a failed session

The rest shows only on a click, under the bar on a ground of its own. The core
draws it to plain text at no more than 16 KiB (`pty/spawn.rs` `failure_of`),
and the window refuses an environment's answer with more
(`valid_guest_attachment`). Control, invisible and direction-changing
characters are spelled out by the window itself (`kit::text::visible`),
whichever core sent them; a no-break space becomes a plain one. It is drawn as
text alone: no link, no markup, and nothing in it reaches the grid or a CLI.

**Residual:** the words are the CLI's to choose, and right-to-left letters
keep the system's order.

Tests: `the_strip_spells_out_what_a_cli_hides_in_its_last_output`,
`a_guests_last_output_is_bounded`, `a_failed_sessions_last_screen_is_bounded`

### B2-S16. Open in editor

The host repeats the reader's local held walk through the regular file,
refuses elevated launch, and takes the executable and extra arguments only
from window preferences in a private file owned by the operator. The re-check
carries R16's drive-letter race. Other settings are read from a file that is not private
too, but neither a load nor an unrelated save adopts an editor command from
one. The path is one final argument and leaves the working directory
alone. On Windows, a blank or privately unreadable editor setting selects
Notepad from System32, else the Store's by its execution alias under the known
folder LocalAppData, neither through PATH. With no Notepad in System32 a blank
setting starts what stands at the alias in the user's own LocalAppData, which
a program of the same user could replace, as it could the setting or PATH.

Windows resolves other bare names through PATH and PATHEXT and starts the
editor suspended with breakaway required and resumes its primary thread only
after confirming the process has left every job. One exception: Windows puts a
Store program into a job of its own, which does not close with Tonarius's, so a
process with a package identity is resumed if the list of Tonarius's own job does
not have it; where the identity or the list cannot be read, it is refused. The
list is of the innermost job Tonarius is in, so an outer one goes unseen: at worst
the editor closes with Tonarius. The previous suspend count must be one, or Tonarius
terminates the child and reports a startup error. Rust std escapes batch
arguments for cmd.exe and returns a spawn error when it cannot. Tonarius refuses
percent signs and carets in the resolved batch launcher pathname before
handing it to the pinned standard library.

Tonarius otherwise passes the argument vector to the OS process API and strips
Tonarius environment variables and the inherited CLI session variables stripped at
CLI launch. Unix uses posix_spawn with the resolved executable pathname to
avoid execvp's shell fallback. The operator chooses what program processes the
file and how it treats its arguments. An ANSI editor can best-fit map
fullwidth quotes in a Unicode filename to ASCII quotes, changing how that
editor parses the argument. The residual pathname race is in B5.

Tests: `file_viewer_bounds_reads_and_preserves_non_utf8_bytes`,
`file_viewer_refuses_devices_and_network_names`,
`editor_argv_puts_file_last_as_one_argument`,
`editor_starts_without_tonarius_variables`,
`editor_windows_resolves_batch_and_preserves_its_file_argument`,
`editor_windows_refused_job_never_runs_the_child`,
`editor_windows_in_a_job_is_free_only_if_packaged_and_not_in_tonarius`,
`editor_windows_store_notepad_outlives_tonarius_in_a_job_of_its_own`,
`notepad_is_system32s_else_the_stores_else_none`,
`editor_windows_primary_thread_requires_one_suspension`,
`editor_windows_refuses_percent_and_caret_in_batch_programs`,
`editor_unix_returns_exec_format_error_without_a_shell`,
`editor_setting_never_loads_from_or_preserves_a_shared_file`,
`editor_button_defaults_on_windows_and_dispatches_only_on_click`, and
`editor_opens_binary_from_both_actions_and_reports_host_refusal`.

### B2-S20. Question pages

The form and the store ([ADR-0055](../../adr/0055-question-pages.md)). What shows a
page and takes its answers is [B12](b12-question-browser.md), and who may hand one over
is [B3](b3-hub.md). The window takes pages from an environment by a bounded pull on
its own link, as described in [B2-S21](b2-question-page-offers.md).

**How it gets here.** This PC's core gives a page to one native window by an event and names the chat and its
conversation from its own record of the session (`questions/handover.rs`). The window's process checks the page as if
nothing had looked at it, and answers by `question_page_kept`, which the core takes from a native window's connection alone
and for a page it waits for (test `word_of_a_question_page_requires_a_window`). Four pages are on their way at most, and the window has eight threads
for them at most, those that nobody waits for any more among them (tests
`the_window_takes_as_many_pages_as_it_is_at_and_no_more`, `a_page_too_many_is_answered_at_once_and_without_a_thread`).

**What the list shows and does.** None of its texts turns the text round it. A title goes through `text::title` in the
window (`kit/text.rs`), which spells out what hides, but for no-break spaces, shown as spaces, and the two selectors
of a sign's look, left out. The names of chats, accounts and environments are cleaned in the host as it makes the rows
(`questions/pages.rs` `shown`), which takes control characters and those that turn text out of them. Opening, pinning, copying and removing are commands of the window's own process with a page's id and
nothing else: no tool and no core names one. A page opens on the person's click, and `Remove` asks where answers
would go that were not sent: by what the store has under its lock, not by the list (tests
`a_removal_takes_no_more_than_was_agreed_to`, `a_removal_by_an_old_list_asks_by_what_is_kept`). A page whose answers
the core may still type in stays, also where only its state on the drive tells of that (test
`a_send_that_only_the_drive_tells_of_keeps_its_page`).

**What an agent hands over.** `questions/page.rs` `read` takes five strings and a
list of rows, each a JSON array of strings, and refuses any other field, kind, number
of strings or order. Counts and lengths are bounded, and all of it is checked
before the store is asked. Texts are plain text with no control characters but a
line feed and a tab in the long ones; a title, label or caption has no line break of
Unicode's either, and a text with nothing in it that shows is refused as empty. A refusal has the row's number and a fixed
reason, so neither a log nor the chat's answer repeats what was sent.

A picture is strict base64 of a PNG of at most 512 KiB. Its header's size is held to
2048 pixels a side and the page's to 8 million together before the decoder is
made, and the decoder gets the chunks `IHDR`, `PLTE`, `tRNS`, `IDAT` and `IEND` alone:
no text or profile to unpack, no animation. A palette is held to 1 to 256 whole
colors first, as the decoder (`png` 0.18.1) panics on any other. The pixels may take no more than four
bytes for each pixel counted, and rows that are more than the size says are refused,
not cut off. What is kept is a new PNG of them, at most 1 MiB.

**What is kept.** The folder is opened itself, no link, and has to be of a trusted
owner and open to nobody else (`secret::private_folder`), or no call works. What is in it is
reached through the folder's handle. A file that is a link, has a second name or is
open to others is not read. A page's folder is named by a digest of the
environment, the chat, its conversation and the `requestKey`, each with its length: no part of it can
be given so as to name another chat's page. Only 32 hex digits are taken as an id.
Nothing of Tonarius's form is no reason to delete: other files stay, and the page's
folder with them.

The store logs how many pages went, and no id, title or answer. What the system says
of a failure, which may have a path or an access list in it, goes to the log and not
into the error's text. The copy
in Downloads (`questions/copy.rs`) names neither the chat nor the environment. It is one HTML file whose texts are
escaped, with no script and no link, and a policy that loads nothing but the pictures in it. It is written over no file
and is marked as come from outside (tests `a_copy_is_written_over_no_file`, `a_copy_is_inert_and_says_nothing_of_where_it_is_from`).

Residuals:

- **The caller says which chat asks.** The store cannot check it. It is the core's word, from the hub's
  record of the session. A program of the same user that speaks to the window as its core can name any chat (R3).
- **A second `Store` on one folder** is not kept out. The lock is one process's: there is one
  window for a data folder, and nothing else may make a `Store`. With two, no edit would
  be written over, but a pin or the word of a send could be lost.
- **Another program of the same user** can change or delete all of it (R3). The
  digests find damage, not a forger, who can write them anew.
- **A page's text may mislead.** Right-to-left marks, look-alike letters and words
  that pose as Tonarius's are kept as they are; what shows a page has to spell them
  out and frame them.
- **A chat on This PC can take all the room**, 256 MiB, and then no chat can hand
  over a page until the person removes some or their time is over.
- **A clock set 90 days ahead** lets pages go that are neither pinned nor unsent.
  One that was opened under such a clock stays until that time is past.
- **On Windows a power cut may undo the last rename**: an edit, a pin or the word of a
  send is then taken up from the file beside its name, but a page that was just
  removed may be there again.
- **A state damaged while a send is open** loses, after eight more edits, the copy of the
  answers that were being sent; the page then counts as unsent, and no newer answers are lost.
- **A page's folder with a file of somebody else's in it** stays when the page goes, with that
  file alone. An uninstall leaves the folder with all that is in it, and names it
  ([installer](installer.md)).

Tests: `questions/tests/form.rs` and `questions/tests/keeping.rs`, and the fuzz
target `question_page`.
