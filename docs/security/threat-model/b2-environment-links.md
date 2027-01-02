# B2. Window to core: the links to environments

Part of the [threat model](../threat-model.md), which has the assets, the
actors with the trust contract, and the list of all parts. What crosses the
window's links to environments, and what a guest can reach through them. The
other parts of B2: [the endpoint](b2-endpoint.md), [the window's own
commands](b2-window-commands.md).

`project_folder_create` uses the Call lane and requires the matching
guest UI handshake. It has no MCP entry. A bounded absolute parent
path and directory identity come from the folder browser. The core
admits creation only in the projects mount and walks each component
through held directories without following links. It checks the
parent identity and creates one new component with `mkdirat`, which
refuses an occupied name. Renaming a held parent within the mount does
not redirect the write. A post-create identity check catches a moved
parent before the window uses the returned success. The admitted
same-user peer limit in R3 also applies to the guest UI role.

The Library editor and shared settings bind to This PC. The guest UI Call
lane admits `library_folder_overview`, `library_set_folder`,
`library_set_folder_skill`, and `library_widen_folder` for its own folder choices.
`library_move_folder_rules` carries confirmed skill renames to a guest
without changing its account rules.
Only the selected target's captured attachment can receive its folder writes.
The relay checks a bounded, typed overview or widen reply, including the
shape of guest folder paths. A stale attachment cannot use a delayed reply
or picker choice. Guest replies are displayed as text and guest paths
stay on the guest. The desktop and guest command allowlists keep shared
Library writes on This PC. Guest sessions use their local MCP tools to
read or propose changes. The separate control link stages proposals for
Review under B10, where the native window owns the decision. Where an item
runs (`library_set_runs_on`) is one of the shared writes a guest refuses.

The Windows test build's opt-in background ProviderProbe exposes one
operator sign-in prompt at a time in a private local directory. Only the
test driver can request it, for the focused, identity-bound login of a
named disposable account on the expected guest. The test parser bounds
OSC payloads at 64 KiB, retains the latest challenge across redraws and
stops before submitting a reply. It reports overflow after 128 KiB of PTY
output without a challenge. The app
checks Claude's exact HTTPS origin and authorize path on the OSC 8
destination or Codex's device page and code. It keeps prompt text out
of the driver and log, creates
`out.txt` exclusively and accepts one bounded, private, single-line
`in.txt` for the same Claude challenge (`native/probe.rs`,
`term/probe.rs`). No endpoint or MCP command exposes these operations.
The operator must verify the provider and intended guest. Same-user
processes can read the handoff and a killed harness can leave files
behind. See [the probe procedure](../../testing.md#background-probe-on-windows).

[ADR-0040](../../adr/0040-one-window-for-all-targets.md) describes simultaneous
links. The Library panel uses This PC. A guest launch receipt cannot
select an entry there. Guest processes still use their own local socket.

The window keeps its native link and a separate UI link to each running
environment. The receiving link chooses the destination model.
The Call-only `coordinate_environment` protocol operation requires an
admitted `ui` peer with matching version and fingerprint on a supported
native core. The window checks both fields too. As with other B2 commands,
an admitted local peer can claim that role and build. The endpoint
refuses stop-only and guest UI connections. The core parses a closed
operation enum, checks the build gate and looks up target IDs in its
registry. Neither generic window dispatch nor MCP exposes the operation.
B8 covers the receipt and confirmation checks.

The coordinator exposes an in-memory work snapshot and cancellation of an
active Create download through the same Call-only operation and matching
native UI admission. Cancellation names a core-issued serial on the
current connection. The core checks that the serial belongs to a Create
still pulling its image. It can stop only that operation's bounded Docker
child, before any provisioning writes. The snapshot contains environment
names, phases and command outcomes. It carries no process handles,
credentials or Docker arguments and has no MCP entry.
The same native admission lets the window acknowledge a settled work serial.
Acknowledgment only records whether the outcome has been presented.

The window's `environment_open_terminal` command has no endpoint or MCP
entry. The native command accepts only the registry ID, full container ID
and coordinator revision. The driver checks the committed running receipt,
engine and pinned volumes again, and checks the receipt under the relay
gate before launch. The Docker executable, config and engine come from the
driver. Arguments select a fixed non-root guest user, directory and shell.
Windows Terminal gets individual arguments, and paths with its action
separator use the direct console path. The launch uses no session secrets.
An allowlist of standard Windows system and profile directories supports the
Windows Terminal app alias. An early launcher error falls back to a console.

Each guest host adapter refuses local file reads, local openers,
native pickers, app updates and power actions before calling a desktop
handler. Guest output does not share the native output sinks. The desktop
starts a file or image transfer only after a person's paste or drop into a
terminal pane. The window reads only the selected inputs and sends bytes over
that pane's existing guest UI attachment.
What a guest can start is a request to save one file of its own in Downloads or to
get a copy of one of This PC's, which does nothing without the person's yes
([B2-S18](#b2-s18-a-file-from-an-environment-into-downloads), [B2-S19](#b2-s19-a-file-of-this-pc-into-an-environment)).
The host chooses this policy from the inspected attachment, not from an
event or a path sent by the guest. An old NVIDIA sync offer cannot turn
off the host's setting through a guest adapter.

| STRIDE | Guest UI attachment threat | Status |
| --- | --- | --- |
| S, E, I | A guest initiates a desktop clipboard or file read | The terminal's local paste and drop handlers are the entry points. The command is Call-only and direction remains window to guest. It requires a matching guest UI hello, and the core refuses it on ordinary and shutdown-only connections. MCP has no tool that reads the clipboard. `tonarius_file_copy` can ask for one file of This PC, which goes only by the person's yes to that file ([B2-S19, with residuals (R20)](#b2-s19-a-file-of-this-pc-into-an-environment)). A same-UID guest process able to claim the guest UI role can store its own bytes in its guest. It gains no desktop read. |
| S, T, E, D | A guest puts a file on This PC without the person, another than they were shown, in another place or over one that is there, poses as another chat, or floods the person or the disk | **Mitigated** ([ADR-0051](../../adr/0051-files-between-an-environment-and-this-pc.md)). Each file needs a click on a dialog that says name, type, size and folder in the host's own words. The host asks for each piece, holds it all to the size and SHA-256 that were shown, and picks folder and name itself. [B2-S18, with residuals](#b2-s18-a-file-from-an-environment-into-downloads) |
| T, E, I | Guest output replaces the desktop clipboard or asks for its contents through OSC 52 | The focused environment pane grants one write for 250 ms on a reported selection release or on one press of a copy key after that release and before other local input, the wheel aside. A refused answer is told of in Tonarius's words. [B2-S6, with a residual (R17)](#b2-s6-clipboard-writes-and-the-copy-gesture) |
| T, E | A reply inserts a false path or control sequence, or a stale action goes into a different chat | The window checks the request binding and every path against its expected chat, batch and sanitized filename. Its transfer belongs to the chat on the board and that live process generation through focus changes. The core publishes only the batch whose declared bytes arrived. The window sends the verified paths through the ordered input lane with the original generation, which the core checks at the PTY. No filename can supply a terminal control character. Provider image recognition is the CLI's. Tests reject a forged path, a traversal name and an old generation, and fence a late answer after reconnect. |
| T, I, D | A path redirects writes, an upload fills storage or failed chunks leave partial files | The core refuses link and mount traversal and creates private directories and files. [B2-S7, with a residual (an accepted risk)](#b2-s7-storage-of-pasted-and-dropped-files) |

The host checks ownership against the registry and local engine before
starting the relay. The guest hello's environment ID, revision, platform,
flavor, version and fingerprint are consistency checks, not authorization.
The two sides refuse work on mismatch. The host can close and reap only
its own Docker CLI child. No reported guest PID reaches a host process
lookup, termination, or native installer hold.

The window accepts only typed terminal, helper, removal, CLI, account health,
file copy, question page offers and Docker approval question events from a guest. It accepts a
question only for the receiving environment and stamps the relay revision
itself. An answer cannot go to a different or reconnected relay and never
runs the command on the host. Notifications, file opens, update events,
power events and lifecycle events are not accepted. The reader bounds the
frame, the event and terminal output sizes. The mailbox bounds queued
events by bytes and count, and checks their attachment again at delivery.
PTY sinks belong to their attachment. Replies must correspond to pending
requests, whose count is bounded and whose original transport is closed
on replacement. Native and guest dispatch do not fall back to each other's
connection. A window workflow keeps the attachment that supplied its
inputs through checks, writes, confirmations and delayed retries. An
explicit recovery can act on durable rows read from a new attachment,
but a delayed action cannot inherit that attachment. Account permission
and shared-settings controls use the attachment that supplied their rows.
An app update can stop or release only the core named by its confirmation,
even when that core reconnects. Only This PC may request or issue desktop
toasts. For a guest chat the window derives a waiting notice from its own
catalog and an admitted session poll. A guest `ui://notify` is refused.
The label comes from the registered target and grants no routing authority.
The Windows worker checks both desktop and source bindings before display.
Activation and delivery check that the target remains registered.
A click conveys only navigation to a chat still in that catalog, so
replacing the reader cannot redirect it to a different target. Sidebar Start uses the native coordinator's status,
revision and fingerprint after a workspace flush. A helper's request names
the incoming target and keeps that binding through a focus change. Checks cover wrong-version hello, a
stalled or dead relay, a queued request on an old attachment, forged
desktop events and reuse of a session ID in another workspace.

The Linux guest relay is a stdio transport for an already authorized
guest exec. It opens no listener and uses no discovery credential. Its
guest-local socket is held to the same server PID check as the native window
(`corelink::connect_verified`). Before connecting, the relay validates the
endpoint name and matches the live process's kernel boot ID and start ticks
against private, bounded discovery. Readable evidence of a reused PID
counts as stale even if signaling that process would be refused. A missing
or unreadable live identity or a wrong server PID sends no bytes and does
not trigger a replacement. A stale record or no record allows
a seeded start under the singleton lock through the coordinator's
`relay-seeded` (B10). In a guest volume, `relay`, `relay-ui` and
`relay-control` are attach-only. The server checks the connecting
process's OS facts before reading the hello. That process is the
relay, not the host client. A process confined inside the guest does not
become less confined by invoking the relay directly. An actor already able
to launch an admitted guest exec with its own stdio can speak the core
protocol through the relay, just as an admitted local peer can (R3). Host-side
selection and handling of guest data are outside this entry point.

The host provisioner (B8) chooses the installed relay path from the
volume and checks the engine and container first. Its probe keeps relay
stdin open until one bounded Welcome arrives. It does not process guest
events or dispatch any other request.

The core's existing first-frame bound and admission deadline still apply.
The relay adds bounded startup and first-response deadlines and fixed-size
buffers in both directions. It refuses an invalid first response header
without writing any of it. On EOF it drains readable bytes in both
directions with a deadline and checks for unfinished frame boundaries,
even when only one side closed. A failed write stops reads only in that
direction and reports the error after draining the other direction within
the same deadline. An unfinished drain or incomplete frame reports
truncation on stderr and exits unsuccessfully. Tests cover invalid
discovery and endpoint names, missing
identity, PID reuse across UIDs, wrong server PID, invalid and partial
hello headers, and drain success and truncation under backpressure. The
Linux process test holds two contenders before startup, checks one core
and EOF on both detached stdout pipes, and reattaches to the same live
session.

| STRIDE | Threat | Status |
| --- | --- | --- |
| S, E | A guest claims This PC authority while the native link is also live | **Mitigated.** The inspected UI link supplies the origin. Guest routing labels are refused. Desktop commands and notifications remain restricted to This PC. The focused board never determines a frame's authority. |
| S, T, E | What waits for the person (`crates/window/src/waits.rs`: the status bar's chip, its list, the desktop notification) carries text that passes for Tonarius's own, a guest puts something on the list as This PC's, or a click there gives a yes | **Mitigated.** The list and the notification say a hook's, an environment's or an account's name, a CLI's version, the file name of a missing program out of the approved version, and Tonarius's own words, never a script, an image or a command. [B2-S8, with a residual](#b2-s8-what-waits-for-the-person) |
| S, T, I | Identical account or session IDs, delayed events or consent cross targets or survive reconnect | **Mitigated.** Pending requests stay on their original connection. Mixed-board places, focus requests, terminal caches, PTY routes, helper openings and usage generations include the target. [B2-S9](#b2-s9-targets-kept-apart-across-links-and-reconnects) |
| T, I, E | A source environment substitutes a setting or gets a command or policy installed on This PC without consent | **Mitigated.** The window binds both attachments and account directory identities. [B2-S10, with a residual](#b2-s10-settings-copied-between-targets) |
| D | One guest exhausts the window queue | **Mitigated.** The mailbox serves ready links in turn. This PC has an independent 256 events and 4 MiB. [B2-S11](#b2-s11-queue-and-output-limits) |
| S, T, D | A guest forges or floods question page offers | [Bound and checked](b2-question-page-offers.md). |
| T, I, E, D | A file or folder link in an environment's pane, or the environment's answer to it, reaches This PC's files, programs or memory | mitigated (`corecmd/guest_file.rs`, `native.rs` `read_text_file`, `native/target.rs`, `crates/window/src/viewer.rs` `valid_guest_file`, `viewer/folder.rs` `valid_guest_folder`). The path goes only to the environment whose pane was clicked, on the link it has at the click, and a failure there is the answer: This PC's reader is never tried with it. [B2-S12, with a residual (an accepted risk)](#b2-s12-files-of-an-environment-in-the-viewer) |
| S, T, I, E | A web link in an environment's pane opens another page than the one the person read, reaches a service inside This PC or its network through the browser, starts something other than the browser, or opens pages without the person | **Mitigated** (`crates/window/src/web_address.rs`, `term/web.rs`, `desktop/web.rs`). One strict reading of the address is what is shown and what is opened. Only a click with the link key held opens it, once a strip in Tonarius's own colors, over all else in the window, has shown it for a moment. [B2-S17, with residuals](#b2-s17-web-links-in-an-environments-pane) |

Image maintenance adds a host-only Settings request tied to the native
connection revision, original container ID and the authenticated digest.
It is not a guest command, event, or MCP operation. The existing guest
peer check runs before the dedicated maintenance hello is read. An idle
maintenance request closes guest command admission, drains starts, and
holds the singleton until the container exits. The probe hello accepts
no session commands and restores no work. Progress is a host reply bound
to the originating target. A Welcome's session count does not authorize
container replacement.

## Evidence

Each text goes on where its table row stops.

### B2-S6. Clipboard writes and the copy gesture

The copy keys are Ctrl+C in both CLIs and Ctrl+O in Codex. Ctrl+C is also the
interrupt, so the press counts only by what Tonarius saw itself: a drag or
multiple click reported from this pane. A press with none, a second press, a
key repeat, and a press after other input or a loss of the keyboard reach the
CLI and grant nothing. Such input is also any mouse button pressed anywhere
in the window, and any motion with a button held since elsewhere, whether or
not the CLI's mouse mode reports it: the pane hears them before the part of
the window they are for, a board divider included
(`a_gesture_elsewhere_in_the_window_takes_the_copy_keys_grant_back`).

Motion of the pointer with no button held is not such input, nor is a turn of
the wheel: they grant nothing and take nothing back
(`osc_copy_ctrl_c_grants_once_and_only_straight_after_a_selection`). Both CLIs
ask for every motion and keep their selection under it, and both keep it while
the wheel turns, during the drag, where that selects more, and after it
([seen](../../cli-compatibility.md#the-wheel-and-a-selection)). That holds for
the wheel over another pane or the board too: such a turn never reaches this
CLI, so it changes its selection even less than one over the pane, and the
grant still needs a copy key in the focused pane. A wheel sent as arrow keys,
to a program that does not take the mouse, is typed input and takes the
evidence back. A press, a wheel and a release on one cell select nothing in
either CLI and are no evidence. Once the wheel has turned under the button, any
motion reported after it makes a drag of the press, even one that ends on the
cell it began on: the text has moved from under that cell. A wheel that had
nothing to scroll looks the same, so such a press can count with nothing
selected (R17).

Ctrl+Shift+C, Ctrl+Insert and Cmd+C copy Tonarius's own selections alone. Over one
of the CLI's they grant nothing, reach no CLI and keep the evidence; the strip
names Ctrl+C
(`osc_copy_a_key_for_tonarius_selections_names_the_clis_and_keeps_its_own`).

A clipboard write that answers a gesture and is refused is told of in the
pane's strip, by one of a fixed set of sentences of Tonarius's (`Refusal` in
`term/osc_copy.rs`): the guest chooses at most which one. One gesture, a
selection's release or one press of a copy key, tells of one write, which must
come within two seconds of a grant, or within 250 ms of a copy key pressed with
no selection. A write that answers no gesture raises nothing
(`osc_copy_unasked_or_unanswered_says_nothing`), and nothing is said where no
write came, as Ctrl+C is the interrupt too. PTY bytes name no sender, so a guest
that writes all the time can have its write taken for the answer: that costs
one of these sentences per gesture.

A refusal never takes the summary of a copy that landed off the strip: while
that stands, the refusal goes on a line under it, and both go together
(`osc_copy_a_refusal_leaves_the_copy_that_landed_on_the_strip`). Codex keeps its
selection and sends it again on every Ctrl+C. Where its copy landed, no other
did after it and nothing since took the evidence back, the same key again grants
nothing and says nothing
(`osc_copy_a_codex_selection_sent_again_is_not_told_of`). Its reply, copied
since by Ctrl+O, is another text: the selection's refusal is told of then
(`osc_copy_a_codex_reply_copied_since_leaves_no_selection_landed`).

The words on a copy of several rows of Tonarius's own wait for the environment's
core, which picks when it answers. They are dropped once another copy from any
pane has landed, so a guest cannot put them over a later copy's summary
(`osc_copy_the_notice_of_tonarius_own_copy_gives_way_to_a_later_copy`).

Tonarius refuses a text with a character no reader sees: every control but tab and
line feed, and what Unicode calls default ignorable, with U+2028, U+2029 and
U+FFF9 to U+FFFB, checked against Unicode 18's data. The bidi controls, the
zero-width characters, the fillers and the tags are among them. These pass
where they belong to a sign that is seen, and only there
(`osc_copy_takes_selectors_and_tags_only_where_they_belong`,
`osc_copy_takes_the_joiner_between_two_emoji_alone`):

- the joiner U+200D between two emoji, right after the first, or its skin tone
  or emoji style, and right before the second;
- one variation selector after a visible character: U+E0100 to U+E01EF only
  after a unified ideograph, Mongolian's only after a Mongolian letter;
- the tags after U+1F3F4 that name a region's flag: two letters, one to four
  letters or digits, and the end tag.

The soft hyphen, spaces of other widths, the blank braille pattern and
private-use characters pass anywhere. In its first 48 characters the strip's
summary spells out by number each character that passes and cannot be seen, or
not be told from another; only the joiner and the style of an emoji stay as
they are (`osc_copy_the_preview_spells_out_what_cannot_be_seen`).

A drag that begins in the pane and ends outside it counts, reported to the CLI
as ending at the last cell: a selection dragged past the edge is the person's
own. The live sink carries unfinished escape framing across reattach and
consumes the grant even for an invalid clipboard request. The worker checks
attachment before opening the clipboard, then checks focus evidence,
revocation and expiry at publication. This PC and replay output are
ineligible, and queries receive no reply. See R17 for substitution, focus and
relay races.

### B2-S7. Storage of pasted and dropped files

It checks the original directory and file handles before and after a
no-replace move, and records the directory inode in a private index before
publication. Cleanup checks the inode and current home mount. The window
verifies every returned path against the ticket and ordered sanitized names.
One chunk per window transfer is outstanding, and one worker with a bounded
queue isolates disk work from keystrokes. Begin has a deadline and rejects an
unsafe destination before upload. Cancel, disconnect, expiry and startup sweep
staging. Published copies in both layouts expire after five days. The core
sweeps at startup and about hourly. It records pending short-batch removals
before unlinking, and retains the record while the public root is unavailable.
Expiry in the numbered layout deletes the files it recognizes and leaves
foreign ones.
The CLI's transcript can retain anything the CLI read. The 1 GiB and
1,024-batch quotas account for both layouts.

Unreadable entries count at measured size, or zero when measurement fails.
They cannot veto a paste or eviction of other batches and are logged once per
scan.

**Accepted residual:** expiry can remove a replacement put in Tonarius's private
attachment storage by the same guest UID if the replacement has the numbered
layout, reuses the recorded inode, or is empty and swapped in after the
identity check. That process could itself delete what it placed there.

A file for This PC is stored nowhere in between. The environment's core holds the
chat's own file open from the call to its end, ten minutes for the yes, 25 while the
person reads the request, and at most
150 s without a word from the window after it, one a chat and four a core, and
closes it when the chat gives up or is gone before the yes. On This PC it is a `.part` in Downloads
that is only there while the copy runs (B2-S18).

A copy of a file of This PC (B2-S19) is stored as a paste is, under the same quotas, but
not for five days (`guest_attachment/copies.rs`): it goes two minutes after its chat came
to rest, an hour after the first turn that ended with it there, ten minutes after an
answer no turn followed, and with the chat's process or the core. Those times begin once
no notice for the chat is still to go out, an hour after the copy came at most, and a notice
that waits after such a turn does not begin them anew. It carries a mark
(`.copied`) by which the next core removes it as it starts; that core tells of no path the
last one had still to tell. This is to leave none lying
about and guards nothing: a process there can copy it, and one that has it open keeps it.

Tests exercise replaced entries, device renumbering, interrupted removal,
missing public storage, malformed records, quotas, expiry, cancellation and
relay input during uploads.

### B2-S8. What waits for the person

A project is named by the last part of its folder's path, and for a Library
that cannot be read the core's reason follows, cut to 200 characters
(`waits::sentence`); the project's hooks are counted, and only their events
and Tonarius's own reasons reach the chat's Properties. Names and versions are cut
to 60 characters (`waits::named`), and in all of them characters that show as
nothing or turn the line round are spelled out. Hooks, Review, the Library's
overview and what the core knows of itself (`core_troubles`,
`window://unsaved`) are asked of This PC's core alone; their events and a held
Docker request's are refused from a guest, by `guest_wire::valid_event` and where the
window takes them. A hook in an environment is told by what This PC's core
lists of it: one of its fixed codes, in Tonarius's words, in a row of its own that
holds the environment's id (`Key::HookIn`).

The requests of a core's helpers are on the list too, a guest's among them, at
most 16 of each target and after This PC's. Their rows say what kind of request
it is in Tonarius's words. The name of who asks stands apart from those, cut, in a
box of its own (`Key::Asks`), and the environment is named as This PC registered
it. How long a guest's request is up is not the guest's to say: the window takes 2
minutes at most as it comes, and lets its time stand still by the person's own acts
in the dialog, never past 25 minutes (`dialogs/approval.rs`, `reading.rs`; test
`a_guests_longer_time_is_cut`). A row and the card of a request
([B4-S16](b4-helpers-and-approvals.md#b4-s16-who-answers-the-operators-request))
lead to its dialog and give no answer. A chat's request for a file
(B2-S18) is there in the same way, at most four of an environment, one a chat,
each named by the chat's name on the window's own list and never by the file. The list sends no notification for these:
the request's own is sent as it comes, with a fixed text, a guest's at most once
in 30 s an environment.

The window also asks about one file to or from a chat in an environment (B2-S18,
B2-S19; `dialogs/file.rs`, `file_copy.rs`). What holds on the window's side: a request is taken only from
an environment, on the link it came on, for a chat on the window's own list of that
environment, whose name is the window's and not the request's; one open of a
chat and four of an environment, a copy among them until the host says how it
ended; 10 s between two requests of an environment, on whatever link, so that one
taken back and asked anew brings no flood of cards or of log lines; after a no it
waits, 30 s to 5 minutes; an id is not taken twice while anything goes by it, so what
the host keeps under it stays what was shown; at most eight of an environment are
looked at or being refused at a time, each until the host's call for it is over,
whether or not it was taken back (`OFFERS`). A copy, whose pace the environment sets,
does not hold the window: another request can be taken up meanwhile. A chat's reason, a file's name and a path are bounded, spelled
out and in boxes, and what is too long to show whole is refused and not cut. The
notifications name no file. The one of how a copy ended is This PC's, with the
environment's name in its title, so that it is shown with the link gone too. The log leaves the reason out. That any process of a
guest can pose as any chat there is not seen here: the yes is the guard.

Tests: `only_a_known_chat_of_a_linked_environment_may_ask`,
`a_chat_has_one_open_and_an_environment_four`,
`after_a_no_the_environment_waits_longer_each_time`,
`an_environment_asks_no_faster_than_the_gap`,
`an_id_is_taken_till_nothing_goes_by_it`,
`a_copy_without_an_end_keeps_its_place`,
`a_flood_of_offers_is_bounded`,
`a_request_that_ended_holds_nothing_of_the_hosts`,
`a_copy_under_way_holds_nobody`,
`how_a_copy_ended_is_told_though_its_environment_is_gone`,
`only_a_whole_request_of_a_bounded_length_is_one`,
`what_the_guest_says_is_not_among_tonarius_words`,
`the_log_has_the_file_and_not_the_reason`

A guest says itself how much time its request has left (`LEFT_MAX_MS`), so This
PC's stand before all of a guest's, the held Docker requests among them, whose time
This PC's core counts. No flood of a guest's keeps them off the card, or the card
from taking clicks, and **Later** at a guest's request puts none of This PC's aside
(`Waiting::order`, `Asked::goes_with`, `STAYS`; tests
`a_flood_of_ever_shorter_ones_keeps_the_card_usable`,
`later_at_an_environments_request_leaves_this_pcs`). Nor does output: a program that
moves its caret to and fro under the card moves that once in 2 s at most
(`a_caret_to_and_fro_does_not_keep_the_card_moving`). Residual: a guest's request
that is on the card keeps its place for 2 s as one of This PC's comes, or while the
person's pointer or keyboard is on it. Of several environments, one can have its
requests stand before another's by the time it says they have left.

What of an environment itself waits (`environments/signal.rs`,
`settings/signal.rs`) is told by This PC's list and lines to it and by the
window's own link. What the guest answers there (its link's state, whether its
hooks are off, how its CLIs stand) only picks one of Tonarius's sentences for rows
that hold the id its attachment is bound to, never an id it sends: one for
itself, four for its CLIs, and one for each shared hook on an account there.
Of its text only a CLI's version is said. It can neither put nor clear a row
of This PC or of another environment, nor make one louder, but for the one row
on a Docker that does not answer, which notifies, once, where an environment
had chats at work; in the row of a shared hook itself its word decides only
whether that reads that the approved version keeps running. Its rows go with
it, and all of them together set off one notification in 30 minutes at most,
counted anew as Tonarius starts.

One that never answers, or stays in another version, holds back its own keys
alone (`waits::put_some`), so a fault of This PC that was mended and comes
back is told again. A click only opens a page, a panel or the request's
dialog, each of which asks as it always did, and takes down nothing that is
unfinished.

**Residual:** whoever can write to the Library folder can put a hook there and
so cause a mark and one notification for each name; those due together share
one; a project's hooks in a folder that is not trusted cause one for each
project. A guest that says it is well when it is not hides its own rows alone.

Tests in `panels/tests/waits.rs`, `panels/tests/waits/within.rs`,
`panels/tests/waits/environments.rs`
(`an_environment_cannot_flood_the_list_or_the_desktop` among them; for its
requests `an_environments_request_has_its_card_and_its_row` in
`dialogs/tests/cards.rs`; for its
hooks `a_hook_in_an_environment_cannot_flood_the_desktop` and
`a_hooks_fault_in_an_environment_hides_none_of_this_pcs`),
`panels/tests/waits/updates.rs`
(`an_environment_has_a_say_over_its_own_clis_alone`,
`an_environment_that_never_answers_silences_nothing_of_this_pcs`),
`dialogs/tests.rs`.

### B2-S9. Targets kept apart across links and reconnects

Guest layouts can supply only IDs in their own catalog. A malformed guest
place never falls back to a local chat. Missing guest models block New chat
and Accounts. The Accounts selector replaces the panel entity. Rename
questions retain the selected and native bindings, delete and editor requests
retain the selected binding. `account_selectors` and `move_account_selectors`
use the Call lane only on This PC. The guest route and guest dispatch reject
these commands.

Tests include `a_selector_answer_cannot_follow_either_link_to_a_replacement`
and `guest_account_editor_and_delete_do_not_follow_a_switch`. A pending quick
chat keeps the target that checked trust. Switching New chat targets replaces
the dialog entity and all consent. Only This PC receives Start after checking
a fresh receipt.

Tests include
`changing_target_discards_consent_models_and_late_answers_even_on_a_round_trip`
and `closing_before_a_fresh_receipt_cancels_the_start`. Keyboard input
requires the active place. An unreadable guest list cannot authorize
pruning.
Regression tests include
`cold_guest_pane_cannot_type_into_the_visible_native_terminal`,
`quick_fallback_keeps_the_catalog_that_checked_trust`,
`mixed_board_keeps_colliding_terminals_separate_through_loss_and_removal` and
`damaged_slots_do_not_discard_neighbors_or_route_a_guest_as_local`. Calls and
events check the attachment generation, process incarnation and connection
revision. Each target has separate workspace models and polling. Guest
bindings include the coordinator incarnation and target generation. A new
coordinator can reconcile a healthy UI reader without transferring old
consent.

At delivery, queued events take the current coordinator stamp only on the same
guest reader. Replaced readers lose their events. PTY generations and offsets
remain in force. Requests already in the dialog layer, helpers' and those for a
file, picker results and consent keep their original binding. A yes to a file goes
to the link its request came on, and the environment gives pieces on that link
alone. A window that connects anew is asked under a new id, and one asked after a
yes is not asked again. A lost removal reply keeps writes
frozen until a fresh registry snapshot confirms the outcome.

### B2-S10. Settings copied between targets

The guest relay checks reply shapes against the operation. The window
classifies the inventory and parses the exact selected payload locally. It
requests the destination values by selected key and revision, then classifies
those values under the same policy. The destination receives the payload only
after confirmation and checks the manifest, portability, protected fields,
inbound secret policy and revision before writing. Guest-to-PC review shows
the whole new key and value, except for a fixed list of plain scalar
credentials. Other suspected secrets are refused in that direction.
Credential-like keys are refused in every direction and stay out of select,
current and apply requests. In other directions, suspected secret values stay
hidden whole and start unchecked. The preview bounds rows and values, escapes
invisible Unicode classes, and shows an ASCII spelling for executable or
unknown settings containing non-ASCII text. Secret and path recognition is
heuristic.

The initial guest inventory describes what the guest claims to have, and a
guest controls what it does with a confirmed write sent to its own core. The
same-user endpoint and external edits retain the limits of B2 and B5. Payloads
and raw parse errors stay out of logs, drafts and notices. No MCP
authorization row changes.

### B2-S11. Queue and output limits

Guests share 1,024 events and 16 MiB, capped at 256 events and 4 MiB each.
Each target can queue up to 16 requests of helpers. Of an environment's requests for a
file at most 8 are looked at or refused at a time, the rest dropped unanswered, one
in 10 s is looked at, and four can be open or under way (B2-S18). Event overflow clears only
the requesting reader’s queue before resync. Output is limited to 256 MiB and
65,536 pieces per target through parsing, including across reconnects.
Together guests can hold at most 1 GiB and 262,144 pieces. Neither guest
aggregate includes This PC. Excess output is dropped and counted by the pane.
Host link state bypasses the budget. Each guest catalog can produce at most
one waiting toast per 30 seconds across reconnects. Chat names in these
notices are stripped of control characters and limited to 80 characters. The
three-link workspace test checks isolation during overflow and recovery.

### B2-S12. Files of an environment in the viewer

Reload and a link in the text are clicks of their own: they take the link the
same environment has by then, and are refused once the window shows another
target. The window reads the path by Linux rules on every host, so no spelling
of it becomes a drive, a share or a file of This PC, and a link in rendered
Markdown resolves by the same rules within the same environment.
`read_guest_text_file`, `guest_text_file_modified` and `list_guest_folder` take
the Call lane, have no MCP entry, and need the matching guest UI handshake and
a core with an
environment volume, so the core of This PC refuses them. The guest uses the
reader of [B2-S14](b2-window-commands.md#b2-s14-file-links-in-the-terminal): a regular file reached through no link on a local
filesystem, text only, 2 MiB. That is not a boundary inside the environment:
the core reads what its user can, which the sessions there can read already,
and the scope is not narrowed to `~/projects`. The core answers four of these
calls at once, and one at a time for the same file and question.

The window waits 15 seconds for a file and 5 for a check, asks again after a
failed check at twice the interval each time, up to a minute, takes only the
reader's own fields with a size within the limit, text no longer than that
size can decode to in the encoding it names, a line count that fits the text,
a time and a known encoding, and shortens an error to 512 characters. The text
is displayed and never run: raw HTML, images and URL opening stay off as in
[B2-S14](b2-window-commands.md#b2-s14-file-links-in-the-terminal). Open folder and Open in editor are not offered for such a file, the
viewer sends neither, and the host refuses both for an environment. A guest
process of the same user can impersonate its core (B10, R3), so what the
viewer shows is the environment's word for the file.

A folder is reached by the same walk and listed without opening what is in it:
a link is named as one, not followed, and has no target in the answer. The core
looks at 16,384 entries and answers 1,000. The window waits 15 seconds and takes
only names, one of four kinds, a file's size, the number looked at and whether
there are more: a name of at most 765 bytes with no separator or NUL that is
not `.` or `..`, and as many entries as that number calls for. Names are drawn
with hidden, direction-changing and right-to-left characters spelled out, and
cut at 160 characters. A clicked name joins the folder's path as one more
component and goes back to the same environment; no path of the answer's is
taken, and no opener of This PC gets one. `name:/path` opens only where the name
is the environment's own container's by the registry of This PC, never by the
guest's word. A container that an environment runs inside itself can carry the
same name: the strip shows the path, and what opens is the environment's own.

**Accepted residual:** the filesystem is checked once the file is open, so an
open that hangs (a share that stopped answering) keeps its thread and slot in
the guest core until it returns or that core restarts. Its sessions go on, but
an image update of that environment is refused as busy meanwhile. One file
holds two slots at most; two such files hold all four, and the viewer then
shows no file of that environment. A folder holds one slot more for its list.

Tests: `only_an_environments_window_asks_for_its_files`,
`a_guest_file_is_read_with_the_viewers_limits`,
`reads_beyond_the_cap_are_refused_until_one_ends`,
`a_stuck_file_never_takes_every_slot`,
`a_guest_check_that_fails_is_asked_again_ever_later`,
`a_file_outlives_the_link_it_was_read_on`,
`the_viewer_of_an_environment_reads_and_checks_over_its_own_link`,
`an_answer_too_long_for_the_link_is_refused_in_words`,
`guest_files_are_read_only_over_the_bound_relay_and_not_for_ever`,
`guest_paths_never_reach_local_openers`,
`a_guest_file_has_the_shape_and_size_the_viewer_reads`,
`terminal_file_links_follow_the_rules_of_the_machine_with_the_file`,
`markdown_links_stay_on_the_machine_with_the_file`,
`a_guest_files_links_and_actions_stay_in_the_guest`,
`a_guest_file_shows_no_button_of_this_pc`,
`a_guest_panes_file_links_are_read_by_the_guest`,
`a_guest_folder_is_listed_within_bounds_and_through_no_link`,
`a_guest_folder_has_the_shape_and_size_the_viewer_lists`,
`a_folder_clicked_in_an_environment_is_listed_by_it`,
`a_guest_folder_is_walked_by_clicks`,
`a_path_in_a_container_is_a_link_only_in_its_own_environment`,
`an_environments_container_goes_by_its_names_and_its_id`

### B2-S17. Web links in an environment's pane

A program in an environment has no browser to open, so the window opens the
address in This PC's. The grid it stands in is a guest's.

**What is read.** `web_address::read` takes `http` and `https` only, up to
2,048 characters as written and as Tonarius writes it: Windows' shell cuts one off
after 2,083. It refuses a user name or password, control characters, blanks,
backslashes, quotes and angle brackets, a broken `%` escape (Windows has taken
such an address for a file's name before), an empty host, a port outside
1–65535, and a name that the mapping of international names would turn into
another ASCII name. The address is then written out again in printable ASCII:
other scripts and look-alikes in a name show as punycode, invisible and
non-ASCII characters elsewhere as `%` escapes. Only `read` makes a
`WebAddress`, and `Desktop::open_web` takes nothing else, so the guest's own
bytes reach neither the strip nor the browser.

**What cannot be read whole is no link**, never a shorter one. Of an OSC 8 link
the address counts and never the text. It is refused where cells next to one
another have another address or id, where one id has two addresses in the
viewport, and with more `;` than the parser keeps the parts of. Plain text is
refused where it is joined to something, ends in an ellipsis, or may go on in
the row below; on the alternate screen, also where it takes more than one row.

**Inside.** An address of This PC, a private network or the environment is
shown with the words that it is not opened: `localhost`, a name with no dot or
with a private ending (`.local`, `.internal`, `.lan` and others), This PC's own
full names, and every IPv4 or IPv6 address outside the public ranges, whichever
way it is spelled (decimal, octal, hex, short, with a dot at its end, IPv4
within IPv6, NAT64, 6to4, Teredo). An address in the public ranges can be This
PC's too, as most IPv6 ones are. So for one in numbers the host reads the
addresses of the network adapters at the click, off the window's thread, and
refuses This PC's own and those on the same network (the IPv6 /64, the IPv4
prefix), saying so in the pane; where they, or the mask of one, cannot be read
it opens nothing.

**What is read is what is there** (`term/strip.rs`). The program in the pane
draws its cells in any color and sets the terminal's default ones (OSC 10 and
11), and Tonarius has notices of its own. So the strip takes its colors from the
window's theme alone, reaches past the grid to the pane's frame, where no cell
is, and is painted after every element of the window, over the pane's notices,
the request card and any panel. The strip's own paint is the one place that
counts an address as shown, and only where all of the strip is inside the pane,
the window and what shows of both, with the pointer on the link and no drag or
prompt up: those, and the tip of what the pointer is on, are all that gpui paints
later. No list of what may lie over it has to be kept.

**The name.** The program also knows how wide the pane is. The site has rows of
its own that stay, and the whole address follows, which the wheel turns where it
is long. Tonarius's words are broken between words, and every cut in a site or an
address has a `…` on both of its sides, which no address can hold. The end of
the site, the name that was registered with its port, is bold and never cut, in
the address too. A strip of fewer than 20 columns opens nothing, since a site is
a column of pieces there, and neither does one in which that end does not fit on
one row, or that has no row left for the address: the pane says it is too small.
The rest of the site is dimmed in the address only, not in the site's own rows:
on a shared host it is what names the page's owner.

**The click.** The address has to have been shown so, unchanged, for 400 ms
before the button goes down; an earlier click says to read it and click again.
Press and release each read the grid anew and must find the same link, so a
screen that changes between the look and the click opens nothing. Addresses open
at least a second apart over all panes, so a double click opens one page.
Nothing of the click goes to the CLI or the selection.

**The start.** The host opens an address only for an environment's pane whose
link is still the one it was drawn on. Windows gets it as the file of a
`ShellExecuteExW` call with the default verb, no parameters and no folder;
macOS and Linux as the one argument of `open` or `xdg-open`, whose exit code is
read for five seconds, so that a failure is told in the pane. No shell and no
command line of Tonarius's is involved. A Tonarius running as administrator refuses,
since the browser would run as one. Tonarius's log says that a link was opened, not
which.

**Residuals.** A public name can resolve to an address inside, one under the
suffix a router gives out (`printer.home.example`) among them: Tonarius looks up no
name, as the answer could be another one when the browser asks, and leaves
that to the browser's own rules. The router's own public address, and a
neighbor's on another prefix of the same line, look like any other. What is bold
goes by a count of the name's parts, not by a list of what is registered under
what: of a page on a shared host, or under a country's ending that Tonarius does not
know, it is the host's name or the ending, and the part before it, in full color,
says whose page it is. Another program's window
can cover Tonarius's. The page is whatever the guest chose, and the
address can carry what the guest knows, which it could send itself where its
network is open: the person's click is the yes to both. Which program opens is
the system's setting for web addresses. The person may click without turning
the wheel to the end of a long address; its host was in sight.

Tests: `a_web_address_` and `a_web_link_` in `web_address.rs`, `term/web.rs` and
`term/tests.rs`,
`a_long_web_address_keeps_its_site_in_sight`,
`a_web_links_strip_has_no_color_of_the_terminals_and_reaches_past_its_cells`,
`a_web_links_strip_is_over_the_panes_notices`,
`the_card_never_stands_over_the_address_of_a_web_link`,
`a_strip_that_reaches_out_of_its_room_is_not_whole`,
`a_name_is_never_cut_without_a_mark_nor_within_its_domain`,
`the_end_of_a_web_addresss_site_is_the_name_that_was_registered`,
`a_public_address_of_this_pc_or_a_neighbor_opens_no_browser`,
`this_pcs_addresses_are_read_from_the_system`,
`a_network_mask_is_read_without_its_family`,
`an_opener_that_fails_is_told_of_and_one_at_work_holds_nothing`,
`the_browser_is_given_the_address_alone`,
`no_browser_is_started_as_administrator`,
`an_address_inside_this_pc_is_none_to_open`

### B2-S18. A file from an environment into Downloads

`tonarius_file_copy` ([ADR-0051](../../adr/0051-files-between-an-environment-and-this-pc.md)).
Any process of an environment can say what its core says (R3), so what the host
does rests on none of it.

**The request** (`file_copy/wire.rs`, `dialogs/file.rs`, `native/file_copy.rs`). A
guest's event is dropped unless it is whole and within its bounds: a chat's id, a
name without a separator, 100 MiB, a SHA-256, 500 characters of reason, 25 minutes.
The window then refuses a chat that is not on its own list of that environment, an
id that is known, a second request of a chat, a fifth of an environment, and any for
30 s to 5 minutes after a no. Two within 10 s wait for each other. Only then does it
look at Downloads. The dialog's name, type, folder and warning are the host's; the
chat's reason stands in a box under them. Only a click there is a yes
([B4-S16](b4-helpers-and-approvals.md#b4-s16-who-answers-the-operators-request)).

**The copy.** The window asks for each piece by number, once and in turn, and takes
no other: a piece of another length, one more, a shape of its own or a sentence of
the guest's ends it with nothing saved. A yes is good for one copy of what was
shown, on the link the request came on. The yes is said before anything is begun, so
that every failure after it is heard. Each answer has 20 s, for 512 KiB, and the
whole has no time of its own, so that no copy that moves is cut off: an environment
that sends as slowly as it can keeps a thread, its own place and Downloads against a
rename for 67 minutes at most. What the chat hears of a failure on This PC are Tonarius's words, without a path or
Windows' text.

**Who judges.** Whether Downloads lies in Tonarius's data, an account folder or the Library is asked
of This PC's core, over the window's own connection
(`Operation::JudgeDownloads`, refused to a guest by `allowed_on`). No answer, no
copy.

**In the environment** (`src/file_copy.rs`). The core runs as its sessions' user and
opens the path through no link, so it gives nothing the chat could not read. It is
opened at the call: a path turned after that gives the file that was hashed. Words
about a file count only on a guest UI connection, and pieces on the one the yes
came on. The request outlives its call
([B4-S21](b4-helpers-and-approvals.md#b4-s21-a-yes-that-comes-after-the-call)). At the
yes the chat has to be the same person's chat still, and the copy is marked as begun
before the window's `allowed` is answered: else that is refused, and nothing is written.

What the writer (`environments/host_file/downloads.rs`, `names.rs`) holds to
whoever calls it:

- The name is the last part of what the guest says. Separators, stream colons,
  control, invisible and direction characters become `_`, a device name gets one
  in front, dots and spaces at the ends go. What is shown is what is judged and
  saved. Nothing existing is replaced or written into, a link included.
- The folder is held open from the question to the rename and its real path is
  shown, so a link turned meanwhile sends the file nowhere else. One inside Tonarius's
  data or an account folder, or not on a drive of this PC, is refused.
- Types that act without being opened, or change a program beside them, are
  refused. Every other type not known as plain is warned of, what
  `AssocIsDangerous` names among them, and refused where the drive keeps no
  `Zone.Identifier`. That mark is on the file before its first byte.
- Another size or SHA-256 than promised, a lost link, a full drive or a crash of
  Tonarius leaves no file. The bytes are bounded by the promised size, that by
  100 MiB and the free space.

**Residuals.** The name of the chat is only as good as its environment: a program
there can ask in the name of any chat of it. The type goes by the name: Tonarius does not
look inside. A person can run a marked program against the warnings
([accepted](accepted-risks.md#r19)). The chat learns the name the file got, so also
that one of that name was there. If Windows itself goes down a
`Tonarius-<random>.part` can stay, half written and marked.

Tests: `host_file_` in `names.rs` and `downloads.rs`, those of `file_copy/wire.rs`,
`native/file_copy.rs` (`a_guest_that_lies_or_stops_saves_nothing`,
`a_link_lost_on_the_way_saves_nothing`, `a_copy_that_cannot_begin_is_told_at_once`,
all against the environment's own end) and `src/file_copy.rs`, and in
`dialogs/tests/files.rs` `a_chat_is_told_why_the_person_was_not_asked` and
`a_flood_of_offers_is_bounded`.

### B2-S19. A file of This PC into an environment

The same tool, request and dialog, with a path of This PC's as the chat wrote it. What
[B2-S18](#b2-s18-a-file-from-an-environment-into-downloads) says of who may ask, how
often, on which link and of the one yes holds here too.

- **Judged first.** This PC's core says which file it is (`Operation::JudgeFile`,
  refused to a guest by `allowed_on`): its real path, size, times and identity, never a
  byte. Only one that passed is shown, by its real path whole, with the named one under
  it where a link led on, below the warning that the copy can leave This PC.
- **Copied after.** The window opens it only after the yes was answered, and the core
  takes nothing of it before the copy is marked as begun, as in B2-S18. The pieces go on that link
  in turn, and are a file there only once the window said that it was all. Before the first
  one goes the reader has found the file unchanged to its end and closed it: an environment
  that takes each piece slowly holds memory of Tonarius's, 256 MiB for all of them together
  (`native/file_copy.rs` `Room`), and nobody's file. The name that goes is the one the chat
  wrote, not that of a link's target.
- **What a chat learns.** Two texts go by its own words alone, the name and "protected".
  All else has one, a failed or late check too, and so has whatever comes in between once
  the look has passed. Five of those in ten minutes, and the environment's next ones are
  not looked at until fewer lie within ten (`dialogs/file.rs` `rests`). A request that came
  before the person says that its file is there, so it counts as one of the five however it
  ends without their yes or no: by its time, taken back or with its link
  (`gone_unanswered`). One with less than 30 s left is refused before the look. Tests
  `every_end_without_the_persons_word_is_a_miss`,
  `a_time_too_short_to_read_in_is_refused_before_a_look`,
  `an_environment_that_looks_for_files_rests`.

What `environments/host_file/places.rs` and `reader.rs` hold to:

- Refused whatever the person would say, by the path as written and by the real
  one: Tonarius's data and the account folders; in any profile `AppData`, every name at
  its top with a dot in front and `NTUSER*`; other people's profiles; Windows' own
  folders; anywhere `.git`, the CLIs' and tools' folders (but not what is in a worktree
  of Claude Code's, `.claude\worktrees\<name>`, a checkout of the project whose path
  below that is judged like any), every name that begins or
  ends with `.env` in whatever case, credential files
  and key files by name, and a file with a private key's header in its first
  64 KiB. Also more than one hard link, network paths, devices, streams, links but
  to a local drive, and over 32 MiB. A file of a Library kept outside Tonarius's data is
  not among them: it holds no sign-in, and the yes is to that file by its real path.
- What a guest may hear is `Answer`, a type with no value of this PC in it.
  "Protected" is said only of what the names in the written path show, which is
  the same for every user name and for a path with nothing at it. All else before
  the yes has one text. The reasons go to the log on This PC, the path clipped to 300
  bytes; "protected" and what is no name cost an environment nothing, so one line a minute
  stands for all of those.
- The question leaves nothing open. The copy opens the real path, follows no link
  and compares path, identity, size and both times, on the handle it reads from;
  writers, renames and deletion are shut out until it has read the file to its end, and one
  that has the
  file open or mapped for writing already keeps the copy from starting. The
  folders on the way are held against a rename and a deletion, and cannot be
  made links as they are not empty; others still put files into them. The
  provider of a file kept online is not shut out and can bring a newer version
  when it is fetched: size and write time are compared once more after the first
  read and after the last, and the copy fails if either moved.
- What a person moved out of the profile behind a link stays refused where it is:
  the real places of `AppData`, its `Local`, `LocalLow` and `Roaming`, and of each
  link with a dot in front at the profile's top. One that leads to a share, a
  removable drive or a letter with no drive needs no rule, as no file comes from
  there. One that leads through a `subst` letter or a volume's own name, or cannot
  be followed for another reason, has every file refused.
- The bind checks (B8, B11) protect the same folders, the whole profile and the
  Library among them. What OneDrive keeps they refuse only where Windows shows it to Tonarius
  as reparse points. There, an accounts folder in a directory backed by OneDrive
  is found and refused, and a bind outside the protected folders passes. On
  Windows 11 (build 26100) Tonarius is not shown them: a folder in OneDrive
  outside the profile can be bound like any other, and an accounts folder there
  is refused.

**Residuals.** An allowed file can leave This PC ([accepted](accepted-risks.md#r20)).
That a request waits for the person shows the chat that the file is there. A secret in a
file with a harmless name and no such header goes if
the person allows it. A file kept online is looked through only after the yes, and
its change time is not compared, so a change of the same length with the write time
set back is not seen in one; in any other file only one within the 16 ms or so of
the clock tick of the change before the question. A link deeper in
the profile than those above is not looked for: what it leads to is judged by its
own path alone. The account folders of sessions are known to the core alone:
whoever judges a path has to be the core.

Tests: `host_file_` in `places.rs` and `reader.rs`, one of them on files kept
online that it makes itself with Windows' Cloud Files API; `native/file_copy.rs`
(`an_allowed_file_that_is_another_by_now_is_not_given`,
`a_chat_hears_one_text_of_a_file_it_cannot_have`), `src/file_copy.rs`
(`a_file_of_this_pcs_that_does_not_come_whole_is_not_there`), `copies.rs`, and
`dialogs/tests/files.rs` (`an_environment_that_looks_for_files_rests`).
