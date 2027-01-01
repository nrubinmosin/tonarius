//! docs/user-guide/context.md tells the person how much of a model's context
//! each fixed text of Tonarius's takes. Its "Measured sizes" table is checked here
//! against the texts themselves, so a change that grows or cuts one fails
//! until the page says so: the page is where the cost is shown in full, and a
//! number nobody keeps is a hidden cost again. Where the cost is said once more,
//! in round numbers (the README, the guide to agents, New chat and Settings by
//! `tonarius_window::tools_cost`), it is held to that table. The pages are
//! compiled into the tests alone, never into the core (fingerprint.rs `INPUTS`).

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tonarius_window::tools_cost::{self, written};

    const PAGE: &str = include_str!("../../docs/user-guide/context.md");
    const AGENTS: &str = include_str!("../../docs/user-guide/agents-and-tools.md");
    const README: &str = include_str!("../../README.md");

    /// How far the page's count may be from the text's, in percent of the
    /// text, and at least in characters: an edit of a few words need not touch
    /// the page.
    const SLACK_PCT: usize = 5;
    const SLACK_CHARS: usize = 20;

    /// The page's table: each row's name with the characters and tokens it states.
    fn stated() -> BTreeMap<String, (usize, usize)> {
        let number = |cell: &str| cell.trim().replace(',', "").parse::<usize>().ok();
        let table = PAGE.split("\n## Measured sizes").nth(1).unwrap_or_default();
        let table = table.split("\n## ").next().unwrap_or_default();
        let mut rows = BTreeMap::new();
        for line in table.lines() {
            let cells: Vec<&str> = line.trim().trim_matches('|').split('|').collect();
            let [name, chars, tokens, ..] = cells[..] else { continue };
            let Some(name) = name.trim().strip_prefix('`').and_then(|n| n.strip_suffix('`')) else { continue };
            if let (Some(chars), Some(tokens)) = (number(chars), number(tokens)) {
                rows.insert(name.to_string(), (chars, tokens));
            }
        }
        rows
    }

    /// Every text the table measures, by its name there, in characters; and
    /// what each role carries with every request, from them.
    fn measured() -> BTreeMap<String, usize> {
        let mut texts: Vec<(String, String)> = Vec::new();
        texts.extend(crate::mcp::context_texts());
        texts.extend(crate::library::context_texts());
        texts.push(("notice-tag".into(), format!("{} ", crate::agents::NOTICE_TAG)));
        let mut out: BTreeMap<String, usize> = texts.into_iter().map(|(name, text)| (name, text.chars().count())).collect();
        let sum = |names: &[&str]| names.iter().map(|n| out[*n]).sum::<usize>();
        let chat = sum(&["instructions", "tools"]);
        let lead = sum(&["instructions", "tools-lead", "role-lead"]);
        let guest_chat = sum(&["instructions", "tools-guest"]);
        let guest_lead = sum(&["instructions", "tools-guest-lead", "role-lead"]);
        let helper = sum(&["role-helper"]);
        out.insert("per-request-chat".into(), chat);
        out.insert("per-request-lead".into(), lead);
        out.insert("per-request-guest-chat".into(), guest_chat);
        out.insert("per-request-guest-lead".into(), guest_lead);
        out.insert("per-request-helper".into(), helper);
        out
    }

    #[test]
    fn the_context_page_states_each_text_as_it_is() {
        let page = stated();
        let texts = measured();
        let mut wrong = Vec::new();
        for (name, &n) in &texts {
            match page.get(name) {
                None => wrong.push(format!("`{name}`: {n} characters, not on the page")),
                Some(&(chars, tokens)) => {
                    if chars.abs_diff(n) > (n * SLACK_PCT / 100).max(SLACK_CHARS) {
                        wrong.push(format!("`{name}`: the page says {chars} characters, the text has {n}"));
                    }
                    // Tokens are the page's characters over four, rounded.
                    if tokens != (chars + 2) / 4 {
                        wrong.push(format!("`{name}`: {chars} characters are {} tokens, not {tokens}", (chars + 2) / 4));
                    }
                }
            }
        }
        for name in page.keys().filter(|name| !texts.contains_key(*name)) {
            wrong.push(format!("`{name}`: on the page, measured nowhere"));
        }
        assert!(wrong.is_empty(), "docs/user-guide/context.md, Measured sizes, is out of date:\n{}", wrong.join("\n"));
    }

    /// What the table says each role costs with every request is what every
    /// other place says of it, which rounds it to hundreds.
    #[test]
    fn every_place_that_says_the_cost_says_the_tables() {
        let page = stated();
        let exact = |row: &str| page[row].1;
        let round = |row: &str| (exact(row) + 50) / 100 * 100;
        assert_eq!(tools_cost::THIS_PC, round("per-request-chat"), "tools_cost::THIS_PC");
        assert_eq!(tools_cost::ENVIRONMENT, round("per-request-guest-chat"), "tools_cost::ENVIRONMENT");

        let [chat, guest, lead, helper] =
            ["per-request-chat", "per-request-guest-chat", "per-request-lead", "per-request-helper"].map(|row| written(round(row)));
        let totals = ["chat", "lead"].map(|role| {
            let guest = if role == "chat" { "per-request-guest-chat" } else { "per-request-guest-lead" };
            (written(exact(&format!("per-request-{role}"))), written(exact(guest)))
        });
        let mut due = vec![
            ("README.md", README, format!("**A chat with Tonarius tools:** about {chat} tokens on This PC")),
            ("README.md", README, format!("In an environment it is about {guest},")),
            ("README.md", README, format!("**A helper Tonarius starts:** about {helper} tokens")),
            ("README.md", README, format!("start helpers of its own: about {lead} on This PC")),
            ("agents-and-tools.md", AGENTS, format!("about {chat} tokens on This PC and {guest} in an environment")),
            ("context.md", PAGE, format!("| Helper | ~{}: its role text", written(exact("per-request-helper")))),
        ];
        for ((here, there), row) in totals.into_iter().zip(["| Chat with **Tonarius tools** |", "| Lead |"]) {
            due.push(("context.md", PAGE, format!("{row} ~{here} on This PC with ")));
            due.push(("context.md", PAGE, format!(" tools, ~{there} in a guest with ")));
        }
        for (name, text, words) in due {
            // The docs wrap their lines anywhere.
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(text.contains(&words), "{name} does not say \"{words}\"");
        }
    }
}
