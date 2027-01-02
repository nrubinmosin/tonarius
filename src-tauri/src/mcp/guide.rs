//! `tonarius_guide_get`: the guide a topic at a time. Its topics are the tools'
//! names and a few that are no tool's (notices, restart, helpers, moving), fixed, so a
//! caller names the one it needs rather than guessing at a title's words; with
//! none, a short index. Nobody is asked to read the whole guide. Every session
//! with Tonarius's tools reads the same guide, but for the tools it is not
//! offered, a lead or in an environment: its index names no such tool, and its
//! sections drop the lines that do (`guide_for_target`). A lead that asks how to
//! move to another account gets a text of its own (`MOVING_LEAD`).

use super::tools::offered;

/// The guide: an opening, then `## ` sections, each the answer to some topics.
pub(super) const GUIDE: &str = include_str!("../tonarius_guide.md");

/// Each topic `tonarius_guide_get` takes, and the title of the section of the guide
/// that answers it.
pub(super) const TOPICS: [(&str, &str); 29] = [
    ("tonarius_session_list", "Sessions"),
    ("tonarius_session_get", "Sessions"),
    ("tonarius_session_stop", "Sessions"),
    ("tonarius_session_delete", "Sessions"),
    ("tonarius_account_list", "Accounts and models"),
    ("tonarius_account_get", "Accounts and models"),
    ("tonarius_session_spawn", "Spawning"),
    ("notices", "Getting the answer"),
    ("tonarius_session_wait", "Getting the answer"),
    ("tonarius_report_get", "Getting the answer"),
    ("tonarius_message_list", "Getting the answer"),
    ("tonarius_session_send", "Answering and steering"),
    ("tonarius_session_answer", "Answering and steering"),
    ("restart", "Restart"),
    ("helpers", "Working with helpers"),
    ("tonarius_run_list", "Working with helpers"),
    ("tonarius_notification_send", "Working with helpers"),
    ("tonarius_power_set", "Working with helpers"),
    ("tonarius_guide_get", "Working with helpers"),
    ("tonarius_library_list", "The Library"),
    ("tonarius_library_get", "The Library"),
    ("tonarius_library_propose", "The Library"),
    ("tonarius_library_incoming_list", "The Library"),
    ("tonarius_library_incoming_decide", "The Library"),
    ("tonarius_file_copy", "Files to and from the user's PC"),
    ("tonarius_question_page_create", "Question pages"),
    ("tonarius_settings_get", "Settings"),
    ("tonarius_setting_set", "Settings"),
    ("moving", "Moving to another account"),
];

/// What `moving` says to a lead. The guide's section is the procedure of a
/// person's chat, which alone can carry it out: a lead's work goes on elsewhere
/// only through its parent.
pub(super) const MOVING_LEAD: &str = "\
## Moving to another account
- You cannot move to another account: Tonarius starts each session on its account's own folder, and its
  conversation stays there. Whether your work goes on elsewhere is for the user to decide, through
  your parent.
- When your account nears a limit (`tonarius_account_list`), finish if little is left. Otherwise start
  nothing new, wait for your helpers or stop them, and end your turn with a report that opens with
  `BLOCKED:`, says that the account is the reason and gives its usage.
- Write the report so that another session can go on from it alone: the task and its limits, the
  decisions made, what is done and what is left, each branch and worktree with its full path and
  state, each helper's id, task and result, and the next steps in order. Mark what you inferred.";

/// The guide's sections, by title, each with its text (its `## ` line included).
pub(super) fn sections() -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    let mut starts: Vec<usize> = GUIDE.match_indices("\n## ").map(|(i, _)| i + 1).collect();
    starts.push(GUIDE.len());
    for pair in starts.windows(2) {
        let text = &GUIDE[pair[0]..pair[1]];
        let title = text.lines().next().unwrap_or_default().trim_start_matches("## ").trim();
        out.push((title, text.trim_end()));
    }
    out
}

/// What `tonarius_guide_get` says of `topic` to a person's chat (`guide_text_as`),
/// as the tests and the context page read it.
#[cfg(test)]
pub(super) fn guide_text(topic: Option<&str>) -> Result<String, String> {
    guide_text_as(topic, true)
}

/// The topic's section, or the offered topics by section with none. A caller only
/// sees topics and guidance for tools it is offered.
pub(super) fn guide_text_as(topic: Option<&str>, persons: bool) -> Result<String, String> {
    guide_for_target(topic, persons, crate::core_volume::root().is_some())
}

pub(super) fn guide_for_target(topic: Option<&str>, persons: bool, guest: bool) -> Result<String, String> {
    let offered: Vec<&str> = TOPICS.iter().map(|(topic, _)| *topic).filter(|t| offered(t, persons, guest)).collect();
    let sections = sections();
    let Some(topic) = topic.map(str::trim).filter(|t| !t.is_empty()) else {
        let groups: Vec<String> = sections
            .iter()
            .filter_map(|(title, _)| {
                let topics: Vec<&str> =
                    TOPICS.iter().filter(|(topic, section)| section == title && offered.contains(topic)).map(|(topic, _)| *topic).collect();
                (!topics.is_empty()).then(|| format!("{title}: {}", topics.join(", ")))
            })
            .collect();
        return Ok(format!("Pick a topic:\n{}", groups.join("\n")));
    };
    let title = TOPICS.iter().find(|(t, _)| *t == topic && offered.contains(t)).map(|(_, title)| *title);
    let text = title.and_then(|title| sections.iter().find(|(t, _)| *t == title).map(|(_, text)| *text));
    let text = text.ok_or_else(|| format!("no topic {topic:?}; the topics: {}", offered.join(", ")))?;
    let text = if topic == "moving" && !persons { MOVING_LEAD } else { text };
    Ok(without_unoffered(text, persons, guest))
}

/// Words of what only a person's chat is offered beside the tools: its bullets
/// are left out of what a lead reads, which would follow them into a refusal.
const PERSONS_WORDS: [&str; 2] = ["`board: \"mine\"`", "`scope: \"all\"` adds"];

/// A section less each of its bullets (a `- ` line and the indented lines
/// under it) that names a tool the caller is not offered (tools.rs `offered`),
/// or, for a lead, what its tools do not take (`PERSONS_WORDS`).
fn without_unoffered(section: &'static str, persons: bool, guest: bool) -> String {
    let not_offered: Vec<&str> =
        TOPICS.iter().map(|(topic, _)| *topic).filter(|t| t.starts_with("tonarius_") && !offered(t, persons, guest)).collect();
    let chats_alone = |line: &str| !persons && PERSONS_WORDS.iter().any(|words| line.contains(words));
    let keep = |bullet: &mut Vec<&'static str>, out: &mut Vec<&'static str>| {
        if !bullet.iter().any(|line| chats_alone(line) || not_offered.iter().any(|tool| line.contains(tool))) {
            out.append(bullet);
        }
        bullet.clear();
    };
    let mut out: Vec<&'static str> = Vec::new();
    let mut bullet: Vec<&'static str> = Vec::new();
    for line in section.lines() {
        if line.starts_with("  ") {
            bullet.push(line);
            continue;
        }
        keep(&mut bullet, &mut out);
        if line.starts_with("- ") {
            bullet.push(line);
        } else {
            out.push(line);
        }
    }
    keep(&mut bullet, &mut out);
    out.join("\n").trim_end().to_owned()
}
