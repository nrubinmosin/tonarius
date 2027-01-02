# Capability map

What Tonarius can do, and how a person and an agent reach it: every command of
the core, every command of the window's own and every field of
`settings.json`, each with its control in the window and its MCP tool.

`capability_map.rs` reads the three tables below and the two lists above them,
and a test fails when a command or a settings field has no row, when a row
names one that is gone, when a cell is empty or does not follow this page, or
when a list and its rows disagree. Add the row in the change that adds the
command or field. The test does not check that what a cell says is true:
whoever changes a control or a tool updates its row. The table under [The two
CLIs](#the-two-clis) is kept by hand.

## Reading the tables

- **In the window**: the control, by the names a person sees, in **bold**. `→`
  leads from one to the next. Settings, Library and Accounts are pages of the
  title bar's **Menu**.
- **MCP tool**: the `tonarius_*` tools that do the same. Brackets say where a
  tool does less than the control.
- In both, `gap` means nothing reaches it and no decision says why.
  `none:` means it is left out, with the reason and where that is from. A
  cell that names a control or a tool may add `gap:` for what it does not
  reach.
- A command Tonarius's window sends on its own, with no control, is
  `none: automatic`, with the code that sends it.
- **Where**: where what it reads or changes applies: `This PC`, `environments`
  (the Docker environments) or `both`. `from This PC`: the window changes it on
  This PC, and environments are sent the result.
- The test does not see a window command behind a `cfg` that no test run sets:
  add its row by hand.

"Threat model" below is [the threat model](../security/threat-model.md); §3 is
its trust contract, by which a chat the window runs is the person's, and no
agent interrupts, stops, deletes or approves for it.

[ADR-0050](../adr/0050-a-chat-gives-nothing-without-a-click.md) decides which
settings a chat reads, which it changes and which stay the person's.

## Gaps in the window

The rows below whose **In the window** cell says `gap`. There is none now.

## To be removed

Rows that say `to be removed`, which nothing reaches: none.

## Core commands

The commands the window passes to a core (`corecmd.rs` `COMMANDS`).

| Command | What it does | In the window | MCP tool | Where |
| --- | --- | --- | --- | --- |
| `environment_acceptance` | Reads what an environment's core sees, for a Linux test build | none: in test builds only (`corecmd.rs` `COMMANDS`) | none: in test builds only (`corecmd.rs` `COMMANDS`) | environments |
| `ensure_claude_session` | Starts a Claude Code chat or sign-in, or attaches to it | **New chat** → **Start chat**; opening or resuming a chat; **New chat in this folder**; Accounts → **Sign in** | `tonarius_session_spawn` (starts helpers only: a chat is the person's, threat model §3) | both |
| `ensure_codex_session` | Starts a Codex chat or sign-in, or attaches to it | **New chat** and the other controls of `ensure_claude_session` | `tonarius_session_spawn` (starts helpers only: a chat is the person's, threat model §3) | both |
| `write_session` | Sends input to a session's terminal | typing and pasting in a chat's **terminal** | `tonarius_session_send`, `tonarius_session_answer` | both |
| `resize_session` | Resizes a session's terminal | none: automatic with the pane's size (window crate `term/`) | none: it sizes the window's own pane (window crate `term/`) | both |
| `follow_theme` | Tells the core whether the window is light or dark, for Claude Code's theme file on Windows | none: automatic as a core comes up and as the theme changes (window crate `models.rs`) | none: it says what the window itself shows (window crate `models.rs`) | This PC |
| `kill_session` | Stops a session's CLI and keeps the chat | closing the **Sign in** window (window crate `accounts/login.rs`); a chat has **Close chat**, which deletes it | `tonarius_session_stop` (a helper's turn only: threat model §3) | both |
| `delete_session` | Stops a chat and removes it | **Close chat** (✕) or **Delete…** in a pane's or the sidebar's menu, then **Delete** | `tonarius_session_delete` (helpers only: threat model §3) | both |
| `guest_attachment` | Copies pasted or dropped files into an environment chat | an environment chat's **terminal**: paste or drop a file on it | none: it carries the person's own paste or drop (window crate `term/attachment.rs`) | environments |
| `stop_all_sessions` | Stops every session so that an update can install | the update's **Download and install** | none: it stops the person's chats (threat model §3) | This PC |
| `update_called_off` | Says the update the sessions were stopped for will not install | **Call off** while the sessions stop | none: part of the window's update (threat model §3) | This PC |
| `settings_unread` | Says whether the core has never been able to read Tonarius's settings, and why | the core banner's **Try again**; automatic when a core comes up (window crate `models.rs`) | none: `tonarius_session_spawn` and `tonarius_account_list` say it in their errors (`starts.rs` `settings_known`) | This PC |
| `settings_defaults` | Starts with the defaults where the settings file could not be read and is gone | the core banner's **Start with the defaults** | none: it lifts every limit the person set (threat model B3) | This PC |
| `orphan_sessions` | Finds sessions no chat row reaches | the orphan line above the status bar, **Show** (the look itself is automatic) | none: which sessions have no row only the window knows; `tonarius_session_list` with scope all has them among the others (ADR-0050) | both |
| `kill_orphan` | Stops an orphan | the orphan line's **Kill** and **Kill all** | none: an orphan is a chat of the person's that lost its row (user guide, sessions; threat model §3) | both |
| `orphan_live` | Asks whether an orphan still runs before taking it back | the orphan line's **Adopt** | none: an orphan is a chat of the person's that lost its row (user guide, sessions; threat model §3) | both |
| `sessions_meta` | Reads titles, models and states of the chats | none: automatic poll (window crate `workspace.rs`) | `tonarius_session_list`, `tonarius_session_get` | both |
| `clear_question` | Puts away what a chat's last report asks its person | **Clear question** in a pane's or the sidebar's menu | none: it is the person's word that they have dealt with it (`agents/question.rs`) | both |
| `report_questions` | Reads the questions of the report a chat's question mark stands for, as a list | the chat's question mark; its menu → **Answer questions…** | none: one chat's words to its person, for the window alone (threat model, `b2-endpoint.md`) | both |
| `submission` | Puts the person's answers to a report into its chat as their own message, says what became of them, and takes them back while they wait | the question sheet's **Send** and **Take back** | none: it is typed unsigned, as the person's own word, for the window alone (threat model, `b2-endpoint.md`) | both |
| `question_page_kept` | Tells the core what became of a question page a chat handed over | none: automatic (`native/question_pages.rs`) | `tonarius_question_page_create` | This PC |
| `guest_question_page` | Pulls one piece of an offered question page, checks that the call still stands, or returns the outcome | none: automatic (`native/question_pages/guest.rs`) | `tonarius_question_page_create` | environments |
| `session_modes` | Restores terminal modes after a pane reattaches | none: automatic on reattach (window crate `term/mod.rs`) | none: it sets up the window's own terminal (`pty/screen.rs` `Modes`) | both |
| `session_properties` | Reads one session's details | **Properties…** in a pane's or the sidebar's menu | `tonarius_session_get` | both |
| `background_helpers` | Lists the helpers | the status bar's helper counts → **Background helpers** (**Working**, **Waiting**, **Idle**) | `tonarius_session_list` | both |
| `worktree_removals` | Lists the chats whose worktrees Claude Code is removing | none: automatic when a core comes up (window crate `workspace.rs` `ask_removals`) | none: it feeds the window's own notice (`pty/mod.rs` `REMOVING_EVENT`) | both |
| `background_promote` | Opens a helper as a chat of the person's | Background helpers → **Open as chat** | none: only the person takes a helper over (ADR-0017, ADR-0028) | both |
| `background_promoted` | Reports how that opening went | none: automatic after **Open as chat** (window crate `dialogs/helpers.rs`) | none: only the person takes a helper over (ADR-0017, ADR-0028) | both |
| `background_kill` | Stops a helper | Background helpers → **Stop** | `tonarius_session_stop` | both |
| `background_delete` | Deletes a helper | Background helpers → **Delete**; the helper boxes in a chat's delete dialog | `tonarius_session_delete` | both |
| `background_at_stake` | Says which helpers deleting a chat would stop | none: automatic in the delete dialog (window crate `dialogs/`) | none: the delete dialog's own check; `tonarius_session_list` shows each helper's state | both |
| `helper_approval_answer` | Answers a helper's request that only the operator may allow | **A helper needs your approval** → **Allow…** or **Deny** | none: a window command no tool offers (threat model B4) | both |
| `guest_file_copy` | Answers a chat's request to save a file in Downloads or to have a copy of one of This PC, and takes or gives the file | the request's dialog → **Save to Downloads**, **Give a copy** or **Deny** | `tonarius_file_copy` asks; the answer is the person's alone (ADR-0051) | environments |
| `helper_approval_reading` | Lets a request's time stand still while the person reads it | none: automatic in the dialog of a request (window crate `dialogs/approval.rs`) | none: a window command no tool offers (threat model B4) | both |
| `background_transcript` | Reads a helper's transcript | Background helpers → **Watch** | `tonarius_message_list`, `tonarius_report_get` | both |
| `chat_names` | Tells the core the chats' names and boards | none: automatic (window crate `workspace.rs`) | none: it is how `tonarius_session_list` learns the names and boards | both |
| `account_usage` | Tells the core each account's usage | none: automatic (window crate `status/vitals.rs`) | none: it is how `tonarius_account_list` and `tonarius_account_get` learn usage (`agents/list.rs`) | both |
| `power_state` | Reads keep-awake and the armed action | the status bar's **Power** | `tonarius_settings_get` | This PC |
| `set_keep_awake` | Keeps the PC awake while sessions work | Power → **Keep the PC awake while sessions work**; Settings → This PC → **Stay awake while sessions work** | `tonarius_setting_set` (ADR-0050) | This PC |
| `arm_power_off` | Arms shut down, restart, hibernate or sleep for when all is quiet | Power → the action, **Once quiet for**, **Drain**, **Arm: … when done** | `tonarius_power_set` | This PC |
| `disarm_power_off` | Cancels it | Power → **Disarm**; the countdown's **Cancel** | `tonarius_power_set` (`cancel`) | This PC |
| `library_overview` | Reads the library and where it stands | opening **Library** | `tonarius_library_list` | This PC |
| `library_folder_overview` | Reads an environment's folder rules | automatic as **Library** opens and as an environment connects; **Try again** | none: an environment's own rules (ADR-0050) | environments |
| `library_move_folder_rules` | Moves an environment's folder rules to a skill's new name | none: automatic after **Rename** (window crate `library/mod.rs` `move_guest_folder_rules`) | none: a step of the window's rename (ADR-0050) | environments |
| `library_sync` | Lays the library's copies into accounts | automatic when copies are missing or behind; **Try again**, **Take them out…**, **Replace them…** | none: each start and change makes the same pass, and what it asks first is the person's (ADR-0050) | This PC |
| `library_set_source` | Chooses the library's folder | Library → **Library folder** → **Choose another…** or **Use Tonarius's default**; Settings → This PC → **Library** → **Change…**, **Use Tonarius's own** | none: another folder replaces every reviewed text without Review (ADR-0050) | This PC |
| `library_choose_instructions` | Chooses which instructions file accounts get | Library → a main file's page → **Accounts** | none: they are the rules that bind the session that asks (ADR-0050) | both, from This PC |
| `library_set_instructions` | Sets which accounts an instructions file goes into | Library → the page of a file for some sessions → **Accounts** | none: they are the rules that bind the session that asks (ADR-0050) | both, from This PC |
| `library_set_accounts` | Sets which accounts a skill goes into | Library → a skill's page → **Accounts** | `tonarius_setting_set`, at once for what takes away; what gives more waits for the person's click (ADR-0050) | both, from This PC |
| `library_set_audience` | Sets whose sessions an entry is for | Library → an item's page → **Sessions** | `tonarius_setting_set` for skills, at once for what takes away; what gives more waits for the person's click (ADR-0050); none for instructions | both, from This PC |
| `library_set_runs_on` | Sets whether an entry runs on This PC, in environments or both | Library → an item's page → **Places** | none: no MCP tool carries a place (ADR-0047; threat model B5) | both, from This PC |
| `library_set_folder` | Adds or removes a folder with rules of its own | Library → **Library folder** → **Project folders…** → **Add a folder…**, **Remove** | none: what a folder and its accounts pass on is hard to judge and to show (ADR-0050) | both |
| `library_widen_folder` | Uses a folder's rules for its whole parent | Library → **Library folder** → **Project folders…** → **Use for all of …** | none: as `library_set_folder` (ADR-0050) | both |
| `library_set_folder_skill` | Sets who gets a skill in a folder | Library → a skill's page → **Folders** → **Change**, **Set apart**, **Same as …** | none: as `library_set_folder` (ADR-0050) | both |
| `library_read` | Reads an entry's text | opening an entry in **Library** | `tonarius_library_get` | This PC |
| `library_write_checked` | Saves an entry | the editor's **Save** or **Overwrite** | `tonarius_library_propose` (a suggestion the operator accepts) | both, from This PC |
| `library_check_system` | Says why a changed system text would not be served | none: automatic in the editor (window crate `library/`) | `tonarius_library_propose` (makes the same check) | This PC |
| `library_system_compare` | Shows Tonarius's own version of a system text | Library → **Tonarius's texts** → **Show Tonarius's version** | `tonarius_library_get` (a changed text comes with Tonarius's own) | This PC |
| `library_system_reset` | Returns a system text to Tonarius's | Library → **Tonarius's texts** → **Go back to Tonarius's version…** | `tonarius_library_propose` (`delete` on a `system/…` item; a suggestion the operator accepts) | both, from This PC |
| `library_new_skill` | Makes a skill | Library → **New** → **Skill…** | `tonarius_library_propose` (a suggestion the operator accepts) | both, from This PC |
| `library_rename_skill` | Renames a skill | Library → **More** → **Rename…** | none: a chat changes the Library through Review alone, where it can propose the item under the new name and the old one's deletion (ADR-0050) | both, from This PC |
| `library_delete_skill` | Deletes a skill | Library → **More** → **Delete…** | `tonarius_library_propose` (a suggestion the operator accepts) | both, from This PC |
| `library_new_instructions` | Makes an instructions file | Library → **New** → **Instructions…** | `tonarius_library_propose` (a suggestion the operator accepts) | both, from This PC |
| `library_rename_instructions` | Renames an instructions file | Library → **More** → **Rename…** | none: a chat changes the Library through Review alone, where it can propose the item under the new name and the old one's deletion (ADR-0050) | both, from This PC |
| `library_delete_instructions` | Deletes an instructions file | Library → **More** → **Delete…** | `tonarius_library_propose` (a suggestion the operator accepts) | both, from This PC |
| `library_hooks` | Lists the Library's hooks and how each stands in each account | Library → **Hooks** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_view` | Shows what a yes to a hook would be given to, and the command each CLI gets | **New** → **Shared hook…**, a shared hook's page → **Edit…**, then **Look at it…** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_approve` | Approves one version of a hook, for the accounts ticked | **Let it run**, at the end of what **Look at it…** shows | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_accounts` | Sets which accounts a hook goes into | a shared hook's page → the boxes under **Accounts**, for This PC and for each environment | none: no session sees or changes them (ADR-0049) | This PC, for both |
| `library_hook_settle` | Puts back, leaves, takes out or updates a hook that waits for the person on one account | a shared hook's page → **Put back…**, **Keep as its own**, **Take it out…**, **Update…** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_look` | Reads a hook from the Library's folder | a shared hook's page → **Look at it…** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_put_back` | Puts the approved version back into the Library's folder | a shared hook's page → **Put it back** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_rename` | Gives a hook another name | a shared hook's page → **More** → **Rename…** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_reach` | Shows what deleting a hook would do in each account | a shared hook's page → **More** → **Delete…**, before it asks | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_delete` | Takes a hook out of every account and into the backups | a shared hook's page → **More** → **Delete…** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_script` | Reads a script the person picked | a shared hook's form → **Choose a file…** | none: no session sees or changes them (ADR-0049) | This PC |
| `library_hook_share` | Reads an account's own hook as one of the Library's, with the accounts that have it too | the page of an account's own hook → **Share…** | none: no session sees or changes them (ADR-0049) | This PC |
| `get_accounts_root` | Reads the folder that holds the account folders | Settings → This PC → **Accounts**; Accounts → **Accounts folder** (This PC; an environment's folder is fixed, `core_volume.rs`) | `tonarius_settings_get` | both |
| `set_accounts_root` | Changes that folder | Settings → This PC → Accounts → **Change…**, **Use Tonarius's own**; Accounts → **Accounts folder** → **Choose another…**, **Use Tonarius's own** | none: another folder brings other sign-ins, hooks and permission rules at one stroke (ADR-0050) | This PC |
| `helper_settings` | Reads the helper limits | Settings → **Helpers** | `tonarius_settings_get` | both, from This PC |
| `set_max_helpers` | Sets the helpers a chat may have | Settings → Helpers → **Helpers at work in one chat** | `tonarius_setting_set`, at once for what takes away; what gives more waits for the person's click (ADR-0050) | both, from This PC |
| `set_delegate_auto_compact_tokens` | Sets the helpers' auto-compaction | Settings → Helpers → **Shorten long conversations** | `tonarius_setting_set` (ADR-0050) | both, from This PC |
| `set_agent_settings` | Lets chats read and change Tonarius's settings, or not | Settings → Helpers → **Let chats read and change Tonarius's settings** | none: a chat does not let itself in (ADR-0050) | This PC |
| `agent_blocked_accounts` | Reads the accounts agents may not spawn on | **Accounts**, Settings → Helpers → **Accounts helpers may not use** and the status bar's accounts | `tonarius_account_list` (lists only the accounts agents may use) | both |
| `set_agent_account` | Lets or stops agents spawning on an account | Accounts → **Helpers and leads may use it**; **Let them use the name** | `tonarius_setting_set`, at once for what takes away; what gives more waits for the person's click (ADR-0050); it is the operator's denylist over `tonarius_session_spawn` (threat model §5) | both, from This PC |
| `codex_trusted_roots` | Reads Codex's trusted folders | Settings → **Trusted folders** | `tonarius_settings_get` (asked for by name, ADR-0050) | both |
| `edit_codex_trusted_root` | Adds or removes a trusted folder | Trusted folders → **Add a folder…**, **Remove** | none: a trusted project's settings and hooks run (ADR-0050) | both |
| `trust_codex_hooks` | Reads whether trusted folders' hooks are trusted | Settings → **Trusted folders** | `tonarius_settings_get` | both |
| `set_trust_codex_hooks` | Sets it | Trusted folders → **Run shared hooks and the hooks of these projects without review** | none: it lets project hooks run (ADR-0050) | both |
| `copy_on_select` | Reads the copy-on-select choice | Settings → New chats → **Copy text as you select it** | `tonarius_settings_get` | both, from This PC |
| `set_copy_on_select` | Sets it | New chats → Copy text as you select it: **Off**, **On**, **As set** | `tonarius_setting_set` (ADR-0050) | both, from This PC |
| `waiting_texts` | Reads the texts a report ends on when it waits for the person | Settings → New chats → **Texts to look for** | `tonarius_settings_get` | both, from This PC |
| `set_waiting_texts` | Turns them off or on, and changes them | New chats → **Show chats that ask you something**, **Texts to look for** → **Save** | none: a chat that turns them off hides that chats wait for the person (ADR-0050) | both, from This PC |
| `cli_status` | Reads each CLI's update state | Settings → **Updates**, for This PC and each environment; the **status bar** | `tonarius_settings_get` | both |
| `cli_versions` | Reads each CLI's installed versions | Settings → **Updates**, for This PC and each environment; an environment's page in **Environments** | `tonarius_settings_get` | both |
| `update_settings` | Reads who says when a CLI version is installed, and when Tonarius looks for a newer one of itself | Settings → Updates → **CLI updates**, **Check for Tonarius updates** | `tonarius_settings_get` | This PC |
| `set_cli_updates` | Sets the first: ask, or automatic | Settings → Updates → **CLI updates**: **Ask me**, **Automatic** | none: the person's alone, like the yes itself (ADR-0054) | both, from This PC |
| `set_app_updates` | Sets the second: at start, or never | Settings → Updates → **Check for Tonarius updates**: **At start**, **Never** | none: the person's alone (ADR-0054) | This PC |
| `cli_update_now` | Looks for a CLI update now; with automatic, installs it | Settings → Updates → **Check** and **Check all**; and a chat pane's **Try again** where nothing is on offer | none: Tonarius looks by itself (ADR-0050) | both |
| `cli_install` | The person's yes to one CLI version, which installs it | Settings → Updates → **Install** and the version; the same in the panel of the status bar's CLI chip; a chat pane's **Download** and the version; the first start's card → **Download** | none: only the person says yes to a download (ADR-0054) | both |
| `cli_roll_back` | Goes back to the earlier CLI version | Settings → Updates → **Back to** the version before | none: it changes what every session runs and may bring back a fixed flaw (ADR-0050) | both |
| `create_account` | Makes an account folder | Accounts → **Add account…** | none: of no use before a sign-in, which only the person can do (ADR-0050) | both |
| `account_identity` | Reads which folder an account is, so that it is the one changed | none: automatic with **Rename…** and **Delete…** (window crate `accounts/place.rs`) | none: a check of the window's own action (window crate `accounts/place.rs`) | both |
| `edit_account_identity` | The same before an account's files are edited | none: automatic with **Edit…**, **Copy from another account** and a hook's change (window crate `accounts/`, `library/hooks.rs`) | none: a check of the window's own action (window crate `accounts/`) | both |
| `account_selectors` | Finds agent blocks and library reaches that name an account | none: automatic while renaming (window crate `accounts/`) | none: part of renaming, see `rename_account` | both, from This PC |
| `move_account_selectors` | Moves them to the account's new name | the question **Rename…** asks | none: part of renaming, see `rename_account` | both, from This PC |
| `rename_account` | Renames an account | Accounts → More → **Rename…** | none: it moves a sign-in, and whether blocks and Library rules go along is the person's to say (ADR-0050) | both |
| `read_account_config` | Reads an account's settings file | Accounts → Settings → **Edit…** | none: the file can hold keys and tokens (ADR-0050) | both |
| `account_settings_paste` | Copies settings from another account | Accounts → **Copy from another account**; the offer to copy settings around a **Sign in** in an environment | none: the file holds hooks and permission rules (ADR-0050) | both |
| `check_account_config` | Checks a settings file's syntax | Edit settings → **Check** | none: the file holds hooks and permission rules (ADR-0050) | both |
| `format_account_config` | Formats a settings file | Edit settings → **Format** | none: the file holds hooks and permission rules (ADR-0050) | both |
| `cli_keybindings` | Reads the key bindings an account's own file gives its CLI | **Menu** → **Shortcuts** | none: the keys are a person's, and no agent presses them (`cli_keys.rs`) | both |
| `account_hooks` | Lists an account's hooks | Library → **Hooks**; Accounts → **Hooks** | none: a hook's command can hold a secret (ADR-0050) | both |
| `account_hook_effects` | Says what a change to a hook would do to the others | none: automatic before a hook change (window crate `library/hooks.rs`) | none: a preview of the window's own change (window crate `library/hooks.rs`) | both |
| `change_account_hook` | Adds, edits or removes a hook | Library → **New** → **Hook…**; a hook's page → **Edit…**, **Remove…**, **Add to another account…** | none: only the person approves a hook (ADR-0049, ADR-0050) | both |
| `delete_account_checked` | Deletes an account folder | Accounts → More → **Delete…** → **Delete** | none: it destroys a sign-in for good (ADR-0050) | both |
| `account_limits` | Reads a Claude Code account's limits | Accounts → **Refresh**; the status bar's usage | `tonarius_account_get` (the figures the window last reported; nothing asks again) | both |
| `codex_limits` | Reads a Codex account's limits | Accounts → **Refresh**; the status bar's usage | `tonarius_account_get` (the figures the window last reported; nothing asks again) | both |
| `settings_sync_state` | Reads how shared settings stand | Accounts → **Shared settings**, and each account's page (automatic) | `tonarius_settings_get` | both |
| `core_troubles` | Says what the core knows to be wrong with itself: accounts refused, shared settings not copied, hooks a chat runs without, files it cannot save or read | none: automatic, for the status bar's list of what waits (window crate `waits/within.rs`) | none: it is for the person, and an agent is told of its own (`tonarius_account_list`, the spawn's skips) | This PC |
| `set_settings_parent` | Chooses the account the others copy settings from | Accounts → **Shared settings** → the account the others copy | none: it carries one account's hooks and permission rules to the others (ADR-0050) | both |
| `set_settings_sync_on_start` | Sets whether they are copied at every start | Accounts → Shared settings → **Copy at every start** | none: it carries one account's hooks and permission rules to the others (ADR-0050) | both |
| `claude_defaults` | Reads what a Claude Code start would use | none: automatic in **New chat** (window crate `dialogs/`) | `tonarius_account_get` (a helper's defaults) | both |
| `claude_models` | Reads Claude Code's models | none: automatic in New chat (window crate `dialogs/`) | `tonarius_account_get` | both |
| `codex_defaults` | Reads what a Codex start would use | none: automatic in New chat (window crate `dialogs/`) | `tonarius_account_get` (a helper's defaults) | both |
| `codex_models` | Reads Codex's models | none: automatic in New chat (window crate `dialogs/`) | `tonarius_account_get` | both |
| `chat_folder_check` | Says why a folder would not do before **Start chat** | none: automatic in New chat (window crate `dialogs/new_chat.rs`) | none: the dialog's own check (`pty/folder.rs`) | both |
| `temporary_folders` | Lists the folders Tonarius made for chats, where the window's chat list is whole, and where new ones go | none: automatic in New chat, in **Delete…** of a chat and on Settings → **Disk space** (window crate `temp_folders.rs`) | none: which of them have no chat is told by the window's own list of chats (`temp_folders.rs`) | both |
| `temporary_folder_make` | Makes one | New chat → **Temporary folder** → **Start chat** | none: it has no MCP entry (threat model B2) | both |
| `temporary_folder_size` | Says how much is in one | none: automatic on Settings → Disk space (window crate `settings/disk.rs`) | none: the page's own read (window crate `settings/disk.rs`) | both |
| `temporary_folder_delete` | Deletes one and all in it | Settings → Disk space → **Delete…** → **Delete folder**; Delete… of its chat → **Delete chat and folder** | none: it deletes a person's files (threat model B2) | both |
| `claude_folder_trusted` | Reads whether an account trusts a folder | none: automatic in New chat (window crate `dialogs/`) | none: the dialog's own check (window crate `dialogs/`) | both |
| `claude_trusted_folders` | Lists the folders a Claude Code account trusts, and what the CLI does in each without its mark | Accounts → a Claude Code account → **Trusted folders** | `tonarius_settings_get` (the folders marked as trusted, on This PC, for one account asked for by name and open to agents, ADR-0050) | both |
| `list_accounts` | Lists the accounts | **Accounts** and every account picker (automatic) | `tonarius_account_list` (only accounts agents may use) | both |
| `folder_children` | Lists an environment's folders | New chat → **Browse…** in an environment; Trusted folders → **Add folder...** for an environment | none: the folder browser's own read (window crate `dialogs/`) | environments |
| `project_folder_create` | Makes a project folder in an environment | the folder browser's **New folder** → **Create folder** | none: it has no MCP entry (threat model B2) | environments |
| `read_guest_text_file` | Reads an environment's file for the viewer | **Ctrl**+click (**Cmd** on macOS) on a file path in an environment chat; the viewer's **Reload** | none: the window's own viewer, and a session there reads its files itself | environments |
| `list_guest_folder` | Lists an environment's folder for the viewer | **Ctrl**+click (**Cmd** on macOS) on a folder path in an environment chat; the list's folders, **Up** and **Back** | none: the window's own viewer, and a session there lists its folders itself | environments |
| `guest_text_file_modified` | Says whether the viewed file changed | none: automatic while the viewer is open (window crate `viewer.rs`) | none: the window's own viewer | environments |
| `saved_title` | Reads the title of a chat that is not running | none: automatic (window crate `workspace.rs`) | none: it titles the window's own rows; `tonarius_session_list` gives names | both |
| `sync_settings_now` | Copies shared settings now | Accounts → Shared settings → **Copy now** | none: it carries one account's hooks and permission rules to the others (ADR-0050) | both |
| `save_account_config` | Saves an account's settings file | Edit settings → **Save** or **Overwrite** | none: the file holds hooks and permission rules (ADR-0050) | both |
| `codex_folder_trusted` | Reads whether Codex trusts a project | none: automatic in New chat (window crate `dialogs/`) | none: the dialog's own check (window crate `dialogs/`) | both |
| `claude_trust_folder` | Marks a folder trusted for a Claude Code account | New chat → **Trust it on** the account | none: a trusted project's hooks run (ADR-0050) | both |
| `claude_untrust_folder` | Takes back a Claude Code account's trust in a folder | Accounts → Trusted folders → **Remove** | none: which folders are trusted is the person's own step in the window (ADR-0050) | both |

## Window-only commands

The commands the window's host answers itself (`native.rs` and `native/`).

| Command | What it does | In the window | MCP tool | Where |
| --- | --- | --- | --- | --- |
| `core_state` | Reads how the link to the core stands | the core banner and Settings → Updates → **What runs your sessions** (automatic) | none: the window's own link to its core (`native.rs`) | both |
| `core_restart` | Replaces the core; its sessions quit and resume | Tonarius core → **Restart** or **Start**; the banner's **Restart the core** | none: it stops the person's chats (threat model §3) | This PC |
| `window_state` | Reads the saved panes and boards and acknowledges a chat list loss notice | automatic at start, **OK** on the notice (window crate) | none: the window's own state (`native.rs`) | both |
| `flush_window_state` | Writes them out before the window goes | none: automatic (window crate) | none: the window's own layout (`native.rs`) | both |
| `save_window_state` | Saves them as they change | none: automatic (window crate) | none: the window's own layout (`native.rs`) | both |
| `read_text_file` | Reads a file for the viewer | **Ctrl**+click (**Cmd** on macOS) on a file path in a chat; the viewer's **Reload** | none: the window's own viewer (`native/target.rs` `owns_desktop`) | This PC |
| `open_session_folder` | Opens a session's folder in the file manager | Properties → **Open**; Settings → Disk space → **Open** | none: desktop launchers are not endpoint commands (threat model B2) | This PC |
| `open_linked_folder` | Opens a folder a terminal names in the file manager | **Ctrl**+click (**Cmd** on macOS) on a folder path in a chat | none: desktop launchers are not endpoint commands (threat model B2) | This PC |
| `open_text_file_folder` | Opens the viewed file's folder | the viewer's **Open folder** | none: desktop launchers are not endpoint commands (threat model B2) | This PC |
| `open_text_file_editor` | Opens the viewed file in the editor | the viewer's **Open in editor**; the core banner's **Open the file** (Tonarius's settings file) | none: desktop launchers are not endpoint commands (threat model B2) | This PC |
| `pane_repository` | Reads the repository a pane's folder is in | none: automatic in the pane header (window crate `board/`) | none: it labels the window's own pane (window crate `board/`) | This PC |
| `open_pane_folder` | Opens a pane's folder | a pane's menu → **Open folder** | none: desktop launchers are not endpoint commands (threat model B2) | This PC |
| `open_question_page` | Opens a question page in a browser window of its own, where it is answered and sent | Menu → **Question pages**, or **Pages** in a chat's header → **Open**, **Continue** | none: a page opens on the person's click alone (ADR-0057) | This PC |
| `list_question_pages` | Reads the question pages, how far each is and how its chat stands | Menu → **Question pages**; **Pages** in a chat's header; automatic as the window starts and when one changes (window crate `dialogs/pages.rs`) | none: no tool reads a page's answers, and the page comes back to its chat as the person's message (ADR-0055) | This PC |
| `pin_question_page` | Keeps a page from going after 90 days, or no longer | the list of question pages, a page's **…** → **Pin**, **Unpin** | none: what stays is the person's choice (ADR-0055) | This PC |
| `copy_question_page` | Saves a page with its answers as a file in Downloads | the list of question pages, a page's **…** → **Save a copy to Downloads** | none: no tool reads a page's answers (ADR-0055) | This PC |
| `remove_question_page` | Takes a page and its answers away, or says which unsent answers the person has to agree to first | the list of question pages, a page's **…** → **Remove** | none: the answers are the person's (ADR-0055) | This PC |
| `update_check` | Looks for a Tonarius update | Settings → Updates → **Check now** and **Check all** | none: the window looks and keeps the answer, and the core is not told (ADR-0050) | This PC |
| `update_download` | Downloads it | **Update…** → **Download and install** | none: the window's updater, whose next step stops the person's chats (ADR-0050) | This PC |
| `update_install` | Installs it and restarts | **Download and install**, **Retry**, **Install anyway** | none: it stops the person's chats (threat model §3) | This PC |
| `gsync_status` | Reads whether G-SYNC is on for Tonarius | Settings → Window → **NVIDIA G-SYNC** (automatic) | none: how the driver shows Tonarius's own window, on which nothing a session does depends (ADR-0050) | This PC |
| `gsync_turn_off` | Turns G-SYNC off for Tonarius | NVIDIA G-SYNC → **Turn off**; the G-SYNC notice's **Turn off** | none: it writes the display driver's profile, a setting of the PC (ADR-0050) | This PC |
| `set_window_theme` | Sets the window's theme | the title bar's **Theme:** button | none: the window's own, kept in its process (ADR-0050) | This PC |
| `tray_awake` | Shows keep-awake on the tray icon | none: automatic (window crate) | none: the window's own tray icon (`native.rs`) | This PC |
| `quit_refused` | Says the window will not quit yet | none: automatic (window crate) | none: the window's own quitting (`native.rs`) | This PC |
| `library_draft` | Reads an entry's unsaved text | Library → **Restore** | none: private window drafts are not endpoint commands (threat model B2) | This PC |
| `set_library_draft` | Keeps or drops that text | automatic while typing; **Throw away** | none: private window drafts are not endpoint commands (threat model B2) | This PC |
| `library_open` | Opens a library file or folder | Library → **Library folder** → **Open it**; **More** → **Open its folder** | none: desktop launchers are not endpoint commands (threat model B2) | This PC |
| `window_prefs` | Reads the window's own preferences | **Settings** (automatic) | none: the window's own, kept in its process (ADR-0050) | both |
| `set_window_prefs` | Saves them | Settings → Window → **Editor**, **Sound with notifications**; New chats → **Start in a git worktree**, **Give Tonarius tools**, **Heading above the questions** → **Save**; the first start's card → **Download**, **Not now** | none: the window's own, kept in its process (ADR-0050) | both |
| `question_answers` | Reads the answers written under a chat's questions and not yet sent, or those on their way into any chat | **Answer questions…** (automatic); the window's start | none: private window drafts are not endpoint commands (threat model B2) | both |
| `keep_question_answers` | Keeps or drops them | none: automatic while typing (window crate `dialogs/questions.rs`) | none: private window drafts are not endpoint commands (threat model B2) | both |
| `app_version` | Reads Tonarius's version | Settings → **Updates** | `tonarius_settings_get` | This PC |
| `account_config_draft` | Reads an unsaved account settings text | restoring it in **Edit settings** | none: private window drafts are not endpoint commands (threat model B2) | both |
| `set_account_config_draft` | Keeps that text | none: automatic while typing (window crate `accounts/editor.rs`) | none: private window drafts are not endpoint commands (threat model B2) | both |
| `review_account_config_draft` | Shows a kept draft to copy or discard | **Edit settings**, a kept draft | none: private window drafts are not endpoint commands (threat model B2) | both |
| `discard_account_config_draft` | Drops it | **Discard draft** | none: private window drafts are not endpoint commands (threat model B2) | both |
| `write_account_config_checked` | The window's side of `save_account_config` | Edit settings → **Save** or **Overwrite** | none: as `save_account_config` (ADR-0050) | both |
| `crash_report` | Reads what made the window start over | none: automatic, it fills the recovery dialog (window crate `dialogs/crash.rs`) | none: recovery of the window itself (`native/dialogs.rs`) | This PC |
| `restart_window` | Starts the window over | the recovery dialog → **Restart window** | none: recovery of the window itself (`native/dialogs.rs`) | This PC |
| `library_inbox` | Lists Library changes awaiting review: environments' edits and agents' proposals | Library → **Review** | `tonarius_library_incoming_list` | both |
| `library_review` | Accepts or rejects one, or sets an unfinished write's record aside | the review's **Accept**, **Confirm layout**, **Reject**, **Set aside** | `tonarius_library_incoming_decide` (an edit alone, never the record of an unfinished write; asks; only the operator's click decides, ADR-0040) | both |
| `library_reading` | Lets a session's request about an edit stand still while the person reads that edit | none: automatic in Review (window crate `library/view/incoming.rs`) | none: a window command no tool offers (threat model B5) | This PC |
| `library_pending` | Counts what waits for review | the count on **Review** (automatic) | `tonarius_library_incoming_list` | both |
| `library_batch` | Accepts many at once | the review's **Accept N simple edits…** | `tonarius_library_incoming_decide` (one a call; only the operator's click decides, ADR-0040) | both |
| `environment_held_answer` | Answers a held Docker request | the held request's **Deny**, **Allow once**, **Allow and save network access**, **Remember for this environment** | none: only the operator answers and remembers (threat model B8) | environments |
| `environment_held_reading` | Lets a held Docker request's time stand still while the person reads it | none: automatic in the dialog of a held request (window crate `dialogs/held.rs`) | none: a window command no tool offers (threat model B11) | environments |
| `environment_open_terminal` | Opens a terminal in an environment | **Environments** → **Open terminal** | none: it has no MCP entry (threat model B2) | environments |
| `environment_work` | Reads environment work under way | progress in **Environments**; a notice when a job ends | none: the work snapshot has no MCP entry (threat model B2) | environments |
| `environment_cancel_create` | Cancels a create's download | **Cancel the download** | none: it has no MCP entry (threat model B2) | environments |
| `environment_list` | Lists the environments | **Environments**, Settings and the sidebar (automatic) | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_create` | Makes an environment | **Environments** → **New environment…** → **Create**; **Try again** | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_host_read` | Reads or changes the host folders it may read | **Environments** → **Folders of This PC it may read** → **Add a folder…**, **Remove** | none: only the window and the operator's answer write grants (threat model B8) | environments |
| `environment_revoke_network` | Takes back an approved network join | **Environments** → **Docker networks it may join** → **Take back** | none: only the window and the operator's answer write grants (threat model B8) | environments |
| `environment_attach` | Attaches the window to an environment | **Environments** → **Connect again** | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_start` | Starts one | **Start**, in Environments, the sidebar, New chat, Accounts, Library and Settings | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_stop` | Stops one | **Environments** → **Stop…** | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_remove` | Removes one | **Environments** → **More** → **Remove…**; **Finish removing…** | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_forget` | Drops one Tonarius can no longer remove | **Environments** → **More** → **Forget…** | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_update` | Updates one, its image or its core alone | **Environments** → **Update…** | none: no MCP tool exposes environment operations (threat model B8) | environments |
| `environment_recover` | Finishes an update that broke off | **Environments** → **Finish the update** | none: no MCP tool exposes environment operations (threat model B8) | environments |

## Settings fields

The fields of `<data>/settings.json` (`settings.rs` `Settings`); each core has
its own file. A field that holds a struct or records has a row for each member.
"From This PC" says an environment is sent This PC's value, over
whatever it held (`environments/seed.rs` `Shared`).

| Field | What it is | In the window | MCP tool | Where |
| --- | --- | --- | --- | --- |
| `accountsRoot` | The folder holding the account folders | Accounts → **Accounts folder** → **Choose another…**, **Use Tonarius's own** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | This PC |
| `keepAwake` | Keep the PC awake while sessions work | Power → **Keep the PC awake while sessions work**; Settings → This PC → **Stay awake while sessions work** | `tonarius_settings_get`, `tonarius_setting_set` (ADR-0050) | This PC |
| `quietWindowS` | How long all must be quiet before an armed action | Power → **Once quiet for** (saved on arming) | `tonarius_power_set` (`quietSec`, saved on arming) | This PC |
| `powerAction` | The last action armed | **Power** → the action (saved on arming) | `tonarius_power_set` (`action`) | This PC |
| `agentBlockedAccounts` | Accounts agents may not spawn on | Accounts → **Helpers and leads may use it**; **Let them use the name** | `tonarius_settings_get`, `tonarius_setting_set` (giving more waits for the person's click, ADR-0050) | both, from This PC |
| `providerAccountHealth[].at` | When a CLI's refusal or answer on an account was seen | none: Tonarius records it from the CLI (`account_blocks.rs` `observe`) | none: Tonarius's own record (`account_blocks.rs` `observe`) | both, each its own |
| `providerAccountHealth[].blocked` | Why the provider refuses the account, if it does | none: Tonarius records it, said on the account's page (`account_blocks.rs` `observe`) | `tonarius_account_list`, `tonarius_account_get` (read, as `blocked`) | both, each its own |
| `providerAccountHealth[].root` | The accounts folder it was seen under | none: Tonarius's own, to drop records of accounts that are gone (`account_blocks.rs` `prune`) | none: Tonarius's own record (`account_blocks.rs` `RecordedHealth`) | both, each its own |
| `maxHelpers` | Helpers a chat may have | Settings → Helpers → **Helpers at work in one chat** | `tonarius_settings_get`, `tonarius_setting_set` (giving more waits for the person's click, ADR-0050) | both, from This PC |
| `delegateAutoCompactTokens` | The helpers' auto-compaction | Settings → Helpers → **Shorten long conversations** | `tonarius_settings_get`, `tonarius_setting_set` (ADR-0050) | both, from This PC |
| `agentSettings` | Whether chats may read and change Tonarius's settings | Settings → Helpers → **Let chats read and change Tonarius's settings** | `tonarius_settings_get` (reads it; a chat does not let itself in, ADR-0050) | This PC |
| `settingsParents.claude` | The Claude Code account whose `settings.json` the others copy | Accounts → **Shared settings, Claude Code** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, each its own |
| `settingsParents.codex` | The Codex account whose `config.toml` the others copy | Accounts → **Shared settings, Codex** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, each its own |
| `settingsSyncOnStart` | Copy them at every start | Accounts → Shared settings → **Copy at every start** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, each its own |
| `codexTrustedRoots` | Folders whose projects Codex starts trusted | Settings → **Trusted folders** → Codex on This PC or an environment → **Add a folder…**, **Remove** | `tonarius_settings_get` (reads it when asked by name; changing it is the person's, ADR-0050) | both, each its own |
| `trustCodexHooks` | Trust those projects' hooks and the Library's at each start | Trusted folders → **Run shared hooks and the hooks of these projects without review** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, each its own |
| `copyOnSelect` | Whether a selection is copied as it is made | Settings → New chats → **Copy text as you select it** | `tonarius_settings_get`, `tonarius_setting_set` (ADR-0050) | both, from This PC |
| `waitingTexts.on` | Whether a report's last line can show its chat waiting | Settings → New chats → **Show chats that ask you something** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, from This PC |
| `waitingTexts.texts` | The texts that line is held against | Settings → New chats → **Texts to look for** → **Save** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, from This PC |
| `cliUpdates` | Whether a new CLI version waits for the person's yes | Settings → Updates → **CLI updates** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0054) | both, from This PC |
| `appUpdates` | Whether the window looks for a newer Tonarius, and a newer environment image, by itself | Settings → Updates → **Check for Tonarius updates** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0054) | This PC |
| `library.source` | The library's folder on This PC; environments are sent its items, not the path | Library → **Library folder** → **Choose another…** or **Use Tonarius's default**; Settings → This PC → **Library** → **Change…**, **Use Tonarius's own** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | This PC |
| `library.instructions` | Which accounts each instructions file goes into | Library → an instructions file's page → **Accounts** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, from This PC |
| `library.noInstructions` | Accounts that get no instructions | Library → an instructions file's page → **Accounts**, a box cleared | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, from This PC |
| `library.skills` | Which accounts each skill goes into | Library → a skill's page → **Accounts** | `tonarius_settings_get`, `tonarius_setting_set` (giving more waits for the person's click, ADR-0050) | both, from This PC |
| `library.folders[].path` | A folder with rules of its own | Library → **Library folder** → **Project folders…** | `tonarius_settings_get` (reads it when asked by name; changing it is the person's, ADR-0050) | both, each its own |
| `library.folders[].skills` | Who gets a skill in that folder | Library → a skill's page → **Folders** | `tonarius_settings_get` (reads it when asked by name; changing it is the person's, ADR-0050) | both, each its own |
| `library.folders[].slug` | The name the folder's skills wait under | none: Tonarius gives it and keeps it (`settings.rs` `LibraryFolder`) | none: Tonarius's own name, not a choice (`settings.rs` `LibraryFolder`) | both, each its own |
| `library.audience.instructions` | Whose sessions an instructions file is for | Library → an item's page → **Sessions** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) | both, from This PC |
| `library.audience.skills` | Whose sessions a skill is for | Library → an item's page → **Sessions** | `tonarius_settings_get`, `tonarius_setting_set` (giving more waits for the person's click, ADR-0050) | both, from This PC |
| `library.runsOn.instructions` | Where an instructions file runs: This PC, environments or both | Library → an item's page → **Places** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0047) | both, from This PC |
| `library.runsOn.skills` | Where a skill runs | Library → an item's page → **Places** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0047) | both, from This PC |

## The two CLIs

What Tonarius reads and writes of each CLI's own settings. The fields above that
name one CLI are Tonarius's; these are the CLI's files, or what Tonarius passes it at
a start.

| What | CLI | Where it is | In the window | MCP tool |
| --- | --- | --- | --- | --- |
| Trusted folders | Claude Code | each account's `.claude.json`, marked before a start | **New chat** → **Trust it on** the account; Accounts → **Trusted folders** | `tonarius_settings_get` (reads the marks of one account open to agents; changing them is the person's, as a trusted project's hooks run, ADR-0050) |
| Trusted folders | Codex | `codexTrustedRoots` and the chat's own grant, passed at each start; the account's `config.toml` is read, never written ([accounts](accounts.md#trust)) | Settings → **Trusted folders**; New chat → **Trust it for this chat** | `tonarius_settings_get` (reads the list; changing it is the person's, ADR-0050) |
| Project hook trust | Claude Code | the CLI's own: it loads a trusted project's hooks ([compatibility notes](../cli-compatibility.md), 2.1.346) | none: there is no setting apart from the folder's trust | none: there is nothing to set apart from the folder's trust |
| Project hook trust | Codex | `trustCodexHooks`, passed at each start | Trusted folders → **Run shared hooks and the hooks of these projects without review** | `tonarius_settings_get` (reads it; changing it is the person's, ADR-0050) |
| Account hooks | Claude Code | `settings.json` | Library → **Hooks** | none: only the person approves a hook (ADR-0049, ADR-0050) |
| Account hooks | Codex | `config.toml` and `hooks.json` | Library → **Hooks** | none: only the person approves a hook (ADR-0049, ADR-0050) |
| The Library's hooks | Claude Code | an entry in `settings.json`, whose script Tonarius keeps | Library → **Hooks**, a shared hook's page | none: no session sees or changes them (ADR-0049) |
| The Library's hooks | Codex | an entry in `config.toml` or `hooks.json`, whose script Tonarius keeps; its trust is passed at each start, by `trustCodexHooks` | Library → **Hooks**, a shared hook's page | none: no session sees or changes them (ADR-0049) |
| Account settings | Claude Code | `settings.json` | Accounts → **Edit…**, **Copy from another account**, **Copy now** | none: the file holds hooks and permission rules (ADR-0050) |
| Account settings | Codex | `config.toml` (login, trusted projects and hook trust stay each account's) | Accounts → **Edit…**, **Copy from another account**, **Copy now** | none: the file holds hooks and permission rules (ADR-0050) |
| Theme | Claude Code, on Windows | `themes/tonarius.json`, written before a chat starts and as Tonarius's theme changes, where the account's theme is `auto` or `custom:tonarius` | the title bar's **Theme:** button; any other pick of `/theme` in a chat goes before it | none: it follows the window's own theme, which the core does not choose (ADR-0050) |
| Copy on select | Claude Code | `.claude.json`, written before a chat starts | Settings → New chats → **Copy text as you select it** | `tonarius_settings_get`, `tonarius_setting_set` (ADR-0050) |
| Copy on select | Codex | a `-c` override at each start, the file untouched | Settings → New chats → **Copy text as you select it** | `tonarius_settings_get`, `tonarius_setting_set` (ADR-0050) |
