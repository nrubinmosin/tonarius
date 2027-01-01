//! A helper whose CLI no longer has its conversation. Tonarius resumes by the id
//! the CLI names as a turn opens, and what the CLI writes under it can be lost
//! all the same: a PC that loses power keeps a transcript's length and zeroes
//! its bytes, and a file can be deleted. Every later turn would then end on
//! the same refusal, with nothing the helper was given left to it.
//!
//! So Tonarius keeps what a conversation was given (`Entry::given`) until a turn
//! has ended with the conversation on disk, and a refused resume begins a new
//! one on that, whether it came of Tonarius's own resume or of a send. Two signs
//! have to agree: the CLI's own words, and a disk that holds nothing of the
//! conversation. Any other end is left as it was. The process that follows
//! resumes nothing, so it cannot be refused the same way: one new start, no
//! loop. Whoever is owed an answer hears of it as of any loss
//! (`Observed::losses`): in the next notice, the helper still at work, or with
//! the answer where they wait for that. Recorded as not begun, and as begun
//! only once a turn has started on it (`opened`): one that waits for a place
//! can still be stopped, or go with its core.
//!
//! Not one that opened on a command to its CLI (`runs`): that would run again
//! by itself. Its turn ends on an error that says so.
//!
//! A Codex server says so within the turn, and starts the new thread itself
//! (appserver.rs `start_fresh`). It runs no text as a command.

use super::*;

/// What a helper that begins again is told beside what it was given.
const TOLD: &str =
    "Your earlier conversation is no longer on disk, so you begin again here, knowing only what this message holds. You may \
                    have done part of it already, and some of that may have gone out: pushes, posts, messages, helpers you started, \
                    commands with an effect elsewhere. Look before you do any of it again: at the files, git status and log, and at the \
                    place it would have gone to. Say in your answer what you are missing from before rather than guess it.";

/// The error of a turn refused its conversation with nothing left to begin
/// again on.
pub(super) const NOTHING_LEFT: &str =
    "its earlier conversation is no longer on disk, and Tonarius has nothing it was given to begin again on: \
                                       send it its task, and it starts a new conversation";

/// The error of a turn refused its conversation where that opened on a command.
const COMMAND: &str =
    "its earlier conversation is no longer on disk. It opened on a command to its CLI, which may have run in part, so Tonarius \
                       did not run it again: look at what it did, in its folder and outside it, then send what is still to be done, and \
                       it starts a new conversation";

/// Whether Claude Code may run `text`, on a helper's stdin, as a command: a
/// `/` first and then a name (2.1.358). A path is a prompt to it, and so is a
/// `!`, a space ahead of the `/`, or a name it does not know; which it knows
/// it does not all say (its `init` leaves out aliases and the skills of
/// folders below), so any name counts here. One of a folder's skills has a `/`
/// in it, ahead of its last `:`.
fn runs(text: &str) -> bool {
    let word = text.strip_prefix('/').and_then(|rest| rest.split_whitespace().next().filter(|word| rest.starts_with(word)));
    word.and_then(|word| word.rsplit(':').next()).is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

/// Whether `line` is Claude Code's word that it has no conversation `session`
/// to resume: 2.1.358's `claude -p --resume`, on stderr and among the `errors`
/// of its `result`, for a transcript that is not there or holds nothing of one.
fn says_none(line: &str, session: &str) -> bool {
    line.trim().strip_prefix("No conversation found with session ID:").is_some_and(|id| id.trim() == session)
}

/// Takes a line of a turn's CLI, off its stderr or its `result`, for that word.
pub(super) fn note_said(e: &mut Entry, line: &str) {
    let said = e.spec.provider == Provider::Claude && e.session.as_deref().is_some_and(|session| says_none(line, session));
    if let Some(run) = e.run.as_mut().filter(|_| said) {
        run.no_conversation = true;
    }
}

/// Whether the turn whose process has gone with `code` was refused a
/// conversation that the disk has nothing of either. Reads the disk, with no
/// lock held.
pub(super) fn lost(id: &str, code: Option<i32>) -> bool {
    let refused = {
        let r = lock();
        r.entries
            .get(id)
            .filter(|e| code != Some(0) && !e.observed.acted && !stopped(e))
            .filter(|e| e.run.as_ref().is_some_and(|run| run.no_conversation && !run.tonarius_stopped))
            .and_then(|e| Some((e.spec.account_path.clone(), e.session.clone()?)))
    };
    refused.is_some_and(|(account, session)| crate::claude::session::conversation_gone(&account, &session))
}

/// The conversation of a helper `Entry::given` is still kept for, if the disk
/// holds it now. Read with no lock held.
pub(super) fn kept_on_disk(id: &str) -> Option<String> {
    let (provider, account, session) = {
        let r = lock();
        let e = r.entries.get(id).filter(|e| !e.given.is_empty())?;
        (e.spec.provider, e.spec.account_path.clone(), e.session.clone()?)
    };
    let held = match provider {
        Provider::Claude => {
            crate::claude::session::find_transcript(&account, &session).and_then(|path| crate::claude::session::holds_conversation(&path))
        }
        Provider::Codex => crate::codex::session::thread_holds_turns(&account, &session),
    };
    (held == Some(true)).then_some(session)
}

/// Another text its conversation has taken in.
pub(super) fn also_given(e: &mut Entry, q: &Queued) {
    if e.given.is_empty() || e.given.iter().any(|g| g.id == q.id) {
        return;
    }
    e.given.push(q.clone());
    bound(&mut e.given);
}

/// Past what may wait for a helper (`QUEUED_MAX`), none of it is kept: it is
/// written whole with every save, and begun on in part it would mislead.
pub(super) fn bound(given: &mut Vec<Queued>) {
    if given.iter().map(|q| q.text.len()).sum::<usize>() > QUEUED_MAX {
        given.clear();
    }
}

/// What the lost conversation was given, oldest first, as text for a new one.
/// Not what waits for its sender's word (`Entry::undelivered`): that sender
/// was told it never arrived, and may send it again.
fn take_given(e: &mut Entry) -> Vec<Queued> {
    let mut given = std::mem::take(&mut e.given);
    given.retain(|q| !e.undelivered.iter().any(|u| u.id == q.id));
    given
}

/// What went back to its sender as one that may have arrived is the sender's
/// to send again, and is not kept to begin again on.
pub(super) fn handed_back(given: &mut Vec<Queued>, undelivered: &[Queued]) {
    given.retain(|q| !undelivered.iter().any(|u| u.maybe_reached && u.id == q.id));
}

fn fresh(q: Queued) -> Queued {
    Queued { line: None, maybe_reached: false, sent: false, ..q }
}

/// The turn is over and its conversation `lost`: what that was given, and what
/// this turn brought, go ahead of what is queued, for a new conversation.
/// `owed`: whom it owes an answer, who hear of it with the senders. Returns
/// what goes again, for its senders; None with nothing to begin again on, or a
/// command that Tonarius does not run twice, which is then the turn's error.
pub(super) fn begin(e: &mut Entry, owed: Vec<String>) -> Option<Vec<Queued>> {
    e.session = None;
    e.anew = true;
    let mut again: Vec<Queued> = take_given(e).into_iter().map(|q| Queued { again: true, ..fresh(q) }).collect();
    let command = again.first().is_some_and(|q| runs(&q.text));
    for q in std::mem::take(&mut e.in_flight).into_iter().chain(std::mem::take(&mut e.fed)) {
        if !again.iter().any(|a| a.id == q.id) {
            again.push(fresh(q));
        }
    }
    if command {
        note(e, &format!("error: {COMMAND}"));
        e.error = Some(COMMAND.into());
        // Its senders decide on all of it: what waited behind was sent to a
        // helper that knew its task.
        let behind = std::mem::take(&mut e.queue);
        e.turns_ended += u32::from(!behind.is_empty());
        let held = e.undelivered.len();
        e.undelivered.extend(again.into_iter().filter(|q| !q.again).chain(behind));
        e.observed.unopened = (e.undelivered.len() > held).then_some(e.turns_ended);
        return None;
    }
    if again.is_empty() && e.queue.is_empty() {
        note(e, &format!("error: {NOTHING_LEFT}"));
        e.error = Some(NOTHING_LEFT.into());
        return None;
    }
    e.error = None;
    e.cli_error = None;
    let behind = std::mem::take(&mut e.queue);
    e.queue = [again.clone(), behind].concat();
    let senders = e.queue.iter().filter_map(|q| q.from.clone());
    let callers = owed.into_iter().chain(senders).collect();
    record_loss(&mut e.observed, e.turns_ended, StopCause::NotBegun, None, Vec::new(), callers);
    note(e, "its conversation is not on disk any more: it begins a new one");
    Some(again)
}

/// A turn has started that begins the new conversation, on its batch.
pub(super) fn opened(e: &mut Entry) {
    let whole = e.in_flight.iter().any(|q| q.again);
    if let Some(loss) = e.observed.losses.iter_mut().rev().find(|l| l.cause == StopCause::NotBegun) {
        loss.cause = if whole { StopCause::BeganAgain } else { StopCause::Forgotten };
    }
}

/// Whether the loss `l` of helper `e` can be told of: one not begun again yet
/// may be about to, and is told as it turns out.
pub(super) fn settled(e: &Entry, l: &Loss) -> bool {
    l.cause != StopCause::NotBegun || (e.run.is_none() && e.queue.is_empty() && !(e.resume_waits && e.cut_short))
}

/// The same within a Codex turn, whose server is up: `input`, with what the
/// lost thread was given ahead of it, for a new thread. None with nothing to
/// begin again on: `input` is then Tonarius's own word to carry on, no more.
pub(super) fn begin_thread(e: &mut Entry, input: &str) -> Option<String> {
    let mut given = take_given(e);
    given.retain(|q| !e.in_flight.iter().any(|f| f.id == q.id));
    if given.is_empty() && e.in_flight.is_empty() {
        return None;
    }
    let cause = if given.is_empty() { StopCause::Forgotten } else { StopCause::BeganAgain };
    let given: Vec<Queued> = given.into_iter().map(|q| Queued { again: true, ..fresh(q) }).collect();
    let callers = given.iter().chain(&e.in_flight).filter_map(|q| q.from.clone()).collect();
    record_loss(&mut e.observed, e.turns_ended + 1, cause, None, Vec::new(), callers);
    // Tonarius's own resume says to carry on, which nothing is left to do.
    let new = joined(&e.in_flight);
    let input = input.replacen(&resume_text(&e.in_flight), &new, 1);
    let (new, after) = input.strip_prefix(&new).map_or((input.as_str(), ""), |after| (new.as_str(), after));
    let text = worded(Provider::Codex, &joined(&given), new, after);
    e.given = [given, e.in_flight.clone()].concat();
    bound(&mut e.given);
    Some(text)
}

/// Said in the log with no lock held: a label takes the agent registry's.
pub(super) fn log_begun(id: &str) {
    crate::log::warn("background", &format!("{}: its conversation is not on disk any more: it begins a new one", crate::agents::label(id)));
}

/// `prompt`, made of the batch on its way, as the first of a new conversation
/// gets it.
pub(super) fn told(e: &Entry, prompt: &str) -> String {
    let batch = joined(&e.in_flight);
    let Some(after) = prompt.strip_prefix(&batch).filter(|_| !batch.is_empty()) else {
        return worded(e.spec.provider, "", prompt, "");
    };
    let (before, new): (Vec<Queued>, Vec<Queued>) = e.in_flight.iter().cloned().partition(|q| q.again);
    worded(e.spec.provider, &joined(&before), &joined(&new), after)
}

/// The opening of a conversation begun again: what the lost one was given
/// (`before`) and what is new, each under a line of Tonarius's that says which it
/// is, and `after`, Tonarius's own notes at the end. For Claude Code a text that
/// opens on a `/` or `!` stays first, with Tonarius's words behind it: one it runs
/// as a command, which none that ran before is (`begin`), goes with none at
/// all, as they would land in its arguments.
fn worded(provider: Provider, before: &str, new: &str, after: &str) -> String {
    let tag = crate::agents::NOTICE_TAG;
    let first = if before.is_empty() { new } else { before };
    let leads = provider == Provider::Claude && crate::agents::command_prefix(first).is_some();
    let text = match (leads, before.is_empty(), new.is_empty()) {
        (true, true, _) if runs(new) => new.to_string(),
        (true, true, _) => format!("{new}\n\n{tag} {TOLD}"),
        (true, false, true) => format!("{before}\n\n{tag} You had all of the above before. {TOLD}"),
        (true, false, false) => format!("{before}\n\n{tag} You had all of the above before. {TOLD} This is new:\n\n{new}"),
        (false, true, _) => format!("{tag} {TOLD}\n\n{new}"),
        (false, false, true) => format!("{tag} {TOLD} You had all of this before:\n\n{before}"),
        (false, false, false) => format!("{tag} {TOLD} You had this before:\n\n{before}\n\n{tag} This is new:\n\n{new}"),
    };
    format!("{text}{after}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SID: &str = "0a1b2c3d-0000-4000-8000-0000000000a1";

    /// An account folder of a test's own, with what `transcript` says of
    /// `SID`'s on its disk: None for none.
    fn account(tag: &str, transcript: Option<&[u8]>) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("tonarius-anew-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let project = root.join("projects").join("p");
        std::fs::create_dir_all(&project).unwrap();
        if let Some(bytes) = transcript {
            std::fs::write(project.join(format!("{SID}.jsonl")), bytes).unwrap();
        }
        root
    }

    /// As a PC that lost power left one: its first lines, then zeros.
    fn zeroed() -> Vec<u8> {
        [b"{\"type\":\"mode\"}\n".as_slice(), &[0; 4096]].concat()
    }

    fn from(id: &str, text: &str) -> Queued {
        Queued { id: id.into(), ..Queued::new(Some("anew-caller".into()), text.into()) }
    }

    /// A helper at a turn that resumes `SID`, started on `sent`.
    fn resuming(id: &str, account: &std::path::Path, given: &[Queued], sent: &[Queued]) {
        let mut e = entry(Provider::Claude);
        e.spec.account_path = account.to_string_lossy().into_owned();
        e.session = Some(SID.into());
        e.turns_ended = 1;
        e.given = given.to_vec();
        e.in_flight = sent.to_vec();
        e.run = Some(Run::claimed(None, 0));
        lock().entries.insert(id.into(), e);
    }

    fn refusal() -> String {
        format!("No conversation found with session ID: {SID}")
    }

    /// The turn's process goes; the text of the turn that starts then, if one
    /// does.
    fn over(id: &str, code: i32) -> Option<String> {
        let mut started = None;
        turn_over_with(id, Some(code), |_, text| {
            note_opening(lock().entries.get_mut(id).unwrap(), text, "line-1");
            started = Some(text.to_string());
            Ok(())
        });
        started
    }

    fn causes(id: &str) -> Vec<StopCause> {
        untold_losses(id, "anew-caller").iter().map(|l| l.cause).collect()
    }

    fn texts(of: &[Queued]) -> Vec<&str> {
        of.iter().map(|q| q.text.as_str()).collect()
    }

    /// The CLI's words and the disk have to agree, whichever stream had the
    /// words; any other end is what it was: the text goes back to its sender.
    #[test]
    fn only_a_conversation_both_the_cli_and_the_disk_lack_is_begun_again() {
        let id = "anew-signs";
        let whole = b"{\"type\":\"user\"}\n".to_vec();
        let (zeroed, empty) = (zeroed(), Vec::new());
        let other = "No conversation found with session ID: 0a1b2c3d-0000-4000-8000-0000000000ff".to_string();
        for (disk, words, code, begins) in [
            (None, refusal(), 1, true),
            (Some(&zeroed), refusal(), 1, true),
            (Some(&empty), refusal(), 1, true),
            (Some(&whole), refusal(), 1, false),
            (None, "Not logged in".to_string(), 1, false),
            (None, other, 1, false),
            (None, refusal(), 0, false),
        ] {
            for on_stderr in [true, false] {
                let root = account("signs", disk.map(Vec::as_slice));
                resuming(id, &root, &["the opening".into()], &[from("q-1", "go on")]);
                if on_stderr {
                    stderr_for_test(id, &words);
                } else {
                    let failed = json!({ "type": "result", "subtype": "error_during_execution", "is_error": true, "errors": [words] });
                    on_claude_event(lock().entries.get_mut(id).unwrap(), &failed);
                }
                let started = over(id, code);
                assert_eq!(started.as_deref(), begins.then_some("the opening\n\ngo on"), "{words}, code {code}, stderr {on_stderr}");
                let e = lock().entries.remove(id).unwrap();
                assert_eq!(e.session.is_none(), begins);
                assert_eq!(e.undelivered.len(), usize::from(!begins));
                assert_eq!(e.error.is_none(), begins || (code == 0 && on_stderr), "{:?}", e.error);
                let _ = std::fs::remove_dir_all(root);
            }
        }
        // An account folder that is not there says nothing of a conversation.
        let away = std::env::temp_dir().join("tonarius-anew-no-such-account");
        resuming(id, &away, &["the opening".into()], &[from("q-1", "go on")]);
        stderr_for_test(id, &refusal());
        assert_eq!(over(id, 1), None);
        lock().entries.remove(id);
    }

    /// From the crash to the conversation begun again: what the first turn was
    /// given outlives the core, goes in once, word for word, with the turn told
    /// that it begins again; the next loss is another conversation's.
    #[test]
    fn a_helper_cut_off_in_its_first_turn_begins_again_on_all_it_was_given() {
        let id = "anew-whole";
        let root = account("whole", Some(&zeroed()));
        let mut e = entry(Provider::Claude);
        e.spec.account_path = root.to_string_lossy().into_owned();
        e.run = Some(Run::claimed(None, 0));
        note_opening(&mut e, "the opening", "line-1");
        on_claude_event(&mut e, &json!({ "type": "system", "subtype": "init", "session_id": SID }));
        received(&mut e, &from("q-1", "a word since"));
        received(&mut e, &from("q-1", "a word since"));
        lock().entries.insert(id.into(), e);

        restart_for_test(id);
        {
            let mut r = lock();
            let e = r.entries.get_mut(id).unwrap();
            assert!(e.cut_short && e.session.is_some());
            // Tonarius's own resume has no text of anyone's on it; a send has.
            claim(e);
            (e.cut_short, e.error) = (false, None);
        }
        stderr_for_test(id, &refusal());
        assert_eq!(over(id, 1).as_deref(), Some("the opening\n\na word since"));
        {
            let mut r = lock();
            let e = r.entries.get_mut(id).unwrap();
            let stdin = stdin_with(e, "the opening\n\na word since", None);
            assert!(stdin.contains("no longer on disk") && stdin.contains("pushes, posts, messages, helpers you started"), "{stdin}");
            assert!(stdin.ends_with("You had all of this before:\n\nthe opening\n\na word since"), "{stdin}");
            // Refused in its turn, there is no conversation it could have asked
            // for: it fails as any turn does.
            note_said(e, &refusal());
            assert!(!e.run.as_ref().unwrap().no_conversation);
            on_claude_event(e, &json!({ "type": "system", "subtype": "init", "session_id": SID }));
            assert_eq!(stdin_with(e, "more", None), "more", "told once");
            assert_eq!(e.given.len(), 2, "kept until this one is on disk");
        }
        std::fs::write(root.join("projects").join("p").join(format!("{SID}.jsonl")), "{\"type\":\"user\"}\n").unwrap();
        let _ = over(id, 0);
        assert!(lock().entries[id].given.is_empty(), "on disk now, and no more of it kept");
        lock().entries.remove(id);
        let _ = std::fs::remove_dir_all(root);
    }

    /// What Claude Code runs as a command, by what it did with each (2.1.358),
    /// and a path, which it takes as a prompt.
    #[test]
    fn a_path_is_no_command() {
        for text in ["/cost", "/greet the team", "/review\nthe diff", "/ship", "/apps/web:ship now", "/team:review"] {
            assert!(runs(text), "{text}");
        }
        for text in [
            "/workspace/app: fix and push",
            "/workspace/app/main.rs is wrong",
            "/workspace/",
            "/",
            "/ cost",
            " /cost",
            "!echo hi",
            "fix /cost",
            "",
        ] {
            assert!(!runs(text), "{text}");
        }
    }

    /// Each part under its line of Tonarius's; a text that leads with a `/` keeps
    /// the lead for Claude Code alone, and a command goes as it is.
    #[test]
    fn what_was_had_before_is_told_from_what_is_new() {
        let (claude, codex) = (Provider::Claude, Provider::Codex);
        let tag = crate::agents::NOTICE_TAG;
        let ahead = format!("{tag} {TOLD}");
        assert_eq!(worded(claude, "a", "b", "\n\nnote"), format!("{ahead} You had this before:\n\na\n\n{tag} This is new:\n\nb\n\nnote"));
        assert_eq!(worded(claude, "a", "", ""), format!("{ahead} You had all of this before:\n\na"));
        assert_eq!(worded(claude, "", "b", ""), format!("{ahead}\n\nb"));
        let path = "/workspace/app: fix";
        let behind = format!("{path}\n\n{tag} You had all of the above before. {TOLD}");
        assert_eq!(worded(claude, path, "", ""), behind);
        assert_eq!(worded(claude, path, "b", ""), format!("{behind} This is new:\n\nb"));
        assert_eq!(worded(claude, "", path, ""), format!("{path}\n\n{tag} {TOLD}"));
        assert_eq!(worded(claude, "", "/review it", ""), "/review it");
        assert!(worded(codex, path, "b", "").starts_with(&ahead));
        assert!(worded(codex, "", "/review it", "").starts_with(&ahead));

        let mut e = entry(claude);
        e.in_flight = vec![Queued { again: true, ..from("q-1", "a") }, from("q-2", "b")];
        assert_eq!(told(&e, "a\n\nb\n\nnote"), worded(claude, "a", "b", "\n\nnote"));
    }

    /// A command is not run twice by Tonarius: the turn ends on an error that says
    /// what may have come of it, and what was sent since goes back. A path is
    /// begun on again.
    #[test]
    fn a_helper_that_opened_on_a_command_is_not_begun_again() {
        let id = "anew-command";
        let root = account("command", None);
        for (opening, begins) in [("/deploy the site", false), ("/workspace/app: fix and push", true)] {
            resuming(id, &root, &[opening.into(), from("q-1", "a word since")], &[from("q-2", "go on")]);
            lock().entries.get_mut(id).unwrap().queue.push(from("q-3", "and this"));
            stderr_for_test(id, &refusal());
            assert_eq!(over(id, 1).is_some(), begins, "{opening}");
            let e = lock().entries.remove(id).unwrap();
            assert!(e.session.is_none());
            if !begins {
                assert_eq!((e.error.as_deref(), e.run.is_none(), e.queue.len(), e.given.len()), (Some(COMMAND), true, 0, 0));
                assert_eq!(texts(&e.undelivered), ["go on", "and this"]);
                assert_eq!((e.turns_ended, e.observed.unopened), (3, Some(3)), "whoever queued the last waits for no more");
                assert!(e.observed.losses.is_empty(), "the error says it");
            }
        }
        let _ = std::fs::remove_dir_all(root);
    }

    /// Its new turn waits for a place as the core goes: nothing of it began, all
    /// it was given is back with the senders, and they hear just that. While it
    /// may still start they hear nothing yet.
    #[test]
    fn one_whose_core_goes_as_it_waits_for_a_place_did_not_begin_again() {
        let id = "anew-waits";
        let root = account("waits", None);
        resuming(id, &root, &["the opening".into()], &[from("q-1", "go on")]);
        {
            let mut r = lock();
            let e = r.entries.get_mut(id).unwrap();
            e.run = None;
            e.turns_ended = 2;
            assert!(begin(e, vec!["anew-caller".into()]).is_some());
            wait_for_place(e);
        }
        assert!(causes(id).is_empty() && loss_recipients().iter().all(|(_, of)| of != id));
        restart_for_test(id);
        assert_eq!(texts(&lock().entries[id].undelivered), ["the opening", "go on"]);
        assert_eq!(causes(id), [StopCause::NotBegun]);
        // Sent something, it begins on that alone, and says so.
        {
            let mut r = lock();
            let e = r.entries.get_mut(id).unwrap();
            claim(e);
            e.in_flight = vec![from("q-4", "start over")];
            note_opening(e, "start over", "line-2");
        }
        assert_eq!(causes(id), [StopCause::Forgotten]);
        lock().entries.remove(id);
        let _ = std::fs::remove_dir_all(root);
    }

    /// Handed back as one that may have arrived, a text is its sender's to send
    /// again: it does not go into a new conversation too, once the sender has
    /// been told and it is off the helper's books.
    #[test]
    fn a_text_handed_back_is_not_begun_again_on() {
        let id = "anew-handed-back";
        let line = |q: Queued| Queued { line: Some(q.id.clone()), ..q };
        let kept = |doubtful: bool| {
            let mut e = entry(Provider::Claude);
            (e.session, e.cut_short) = (Some(SID.into()), true);
            e.given = vec![from("q-0", "the opening"), from("q-1", "a word since")];
            e.undelivered = vec![line(from("q-1", "a word since"))];
            settle_stopped(&mut e, &|_| (!doubtful).then_some(false));
            lock().entries.insert(id.into(), e);
            texts(&lock().entries[id].given).len()
        };
        assert_eq!(kept(true), 1, "at that moment");
        assert_eq!(kept(false), 2, "it never got there: Tonarius may still send it");
        take_undelivered_for(id, "anew-caller", false, None);
        assert_eq!(texts(&lock().entries[id].given), ["the opening"], "until its sender has it back");
        lock().entries.remove(id);
    }

    /// With nothing kept of what it was given, a send still goes in, and the
    /// helper's callers hear that its earlier work is not known to it. Tonarius's
    /// own resume, with nothing of anyone's to say, starts nothing.
    #[test]
    fn an_older_conversation_lost_is_said_and_never_made_up() {
        let id = "anew-older";
        let root = account("older", None);
        resuming(id, &root, &[], &[from("q-1", "go on")]);
        stderr_for_test(id, &refusal());
        assert_eq!(over(id, 1).as_deref(), Some("go on"));
        let losses = untold_losses(id, "anew-caller");
        assert_eq!(losses.iter().map(|l| (l.turn, l.cause)).collect::<Vec<_>>(), [(2, StopCause::Forgotten)]);

        resuming(id, &root, &[], &[]);
        stderr_for_test(id, &refusal());
        assert_eq!(over(id, 1), None);
        let e = lock().entries.remove(id).unwrap();
        assert_eq!((e.error.as_deref(), e.session, e.anew, e.run.is_none()), (Some(NOTHING_LEFT), None, true, true));
        let _ = std::fs::remove_dir_all(root);
    }

    /// Whoever waits is owed the turn that begins again, not the one refused,
    /// and hears once that it began again.
    #[test]
    fn whoever_waits_hears_that_it_began_again() {
        let (id, caller) = ("anew-owed", "anew-caller");
        let root = account("owed", None);
        resuming(id, &root, &["the opening".into()], &[from("q-1", "go on")]);
        crate::agents::owe_for_test(caller, id, 1);
        stderr_for_test(id, &refusal());
        assert!(over(id, 1).is_some());
        assert_eq!(crate::agents::waiting_on(id).iter().map(|w| w.2).collect::<Vec<_>>(), [2], "the end of the turn after");
        let losses = untold_losses(id, caller);
        assert_eq!(losses.iter().map(|l| (l.turn, l.cause)).collect::<Vec<_>>(), [(2, StopCause::BeganAgain)]);
        let kept: Loss = serde_json::from_value(serde_json::to_value(&losses[0]).unwrap()).unwrap();
        assert_eq!(kept.cause, StopCause::BeganAgain, "across a restart");
        assert_eq!(losses_told(id, caller, &[2]), [2]);
        assert!(untold_losses(id, caller).is_empty());
        lock().entries.remove(id);
        crate::agents::forget(id);
        let _ = std::fs::remove_dir_all(root);
    }
}
