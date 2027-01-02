//! A conservative structural read of a report. Byte slices always point
//! into the original text, including its line endings and indentation.

use super::{ending, Ending};
use tonarius_window::dto::{ReportQuestionHeading, ReportQuestionItem, ReportQuestionKind, ReportQuestions};

pub(super) struct Extracted<'a> {
    pub text: &'a str,
    pub kind: ReportQuestionKind,
    pub items: Vec<ReportQuestionItem>,
    pub before_items: &'a str,
    pub after_items: &'a str,
}

#[derive(PartialEq, Eq)]
pub(super) enum Headings {
    Absent,
    Unique,
    Repeated,
}

pub(super) fn headings(text: &str, heading: &str, footer: Option<usize>) -> Headings {
    let heading = heading.to_lowercase();
    let mut matching = outside_blocks(text).filter(|line| matches_heading(*line, &heading, footer));
    match (matching.next(), matching.next()) {
        (None, _) => Headings::Absent,
        (Some(_), None) => Headings::Unique,
        _ => Headings::Repeated,
    }
}

fn matches_heading(line: Line<'_>, heading: &str, footer: Option<usize>) -> bool {
    Some(line.start) != footer && ReportQuestionHeading::words(line.words).to_lowercase() == heading
}

pub(super) fn extract<'a>(text: &'a str, heading: &str, count: u32, waiting: &[String], footer: Option<usize>) -> Extracted<'a> {
    let tail = || {
        let tail = &text[text.ceil_char_boundary(text.len().saturating_sub(ReportQuestions::TAIL_MAX))..];
        let kept = if text.len() <= ReportQuestions::TEXT_MAX { text } else { tail };
        one(kept, ReportQuestionKind::Tail, tail)
    };
    if text.len() > ReportQuestions::TEXT_MAX {
        return tail();
    }

    let lines: Vec<_> = outside_blocks(text).collect();
    let heading = heading.to_lowercase();
    let mut matching = lines.iter().enumerate().filter(|(_, line)| matches_heading(**line, &heading, footer));
    let Some((at, start)) = matching.next() else { return tail() };
    if matching.next().is_some() {
        return tail();
    }

    let (kind, underline) = heading_at(&lines, at);
    let body = if underline { lines[at + 1].end } else { start.end };
    let first = at + 1 + usize::from(underline);
    let hard_end = (first..lines.len())
        .map(|index| (lines[index], heading_at(&lines, index).0))
        .find(|(line, next)| {
            Some(line.start) == footer
                || line.indent <= start.indent && (kind.ends_at_markdown(*next) || ending(line.words, waiting) != Ending::Silent)
        })
        .map_or(text.len(), |(line, _)| line.start);
    let section_lines = &lines[first..lines.partition_point(|line| line.start < hard_end)];
    let end = if matches!(kind, Heading::Wrapped(..)) {
        wrapped_end(section_lines, kind, start.indent, count).unwrap_or(hard_end)
    } else {
        hard_end
    };

    let Some((before_items, items, after_items)) = split_items(text, section_lines, body, end, count) else {
        return one(text, ReportQuestionKind::Section, &text[start.start..end]);
    };
    Extracted { text, kind: ReportQuestionKind::List, items, before_items, after_items }
}

fn one<'a>(text: &'a str, kind: ReportQuestionKind, item: &str) -> Extracted<'a> {
    Extracted { text, kind, items: vec![ReportQuestionItem { marker: None, text: item.into() }], before_items: "", after_items: "" }
}

#[derive(Clone, Copy)]
struct Line<'a> {
    start: usize,
    end: usize,
    indent: usize,
    words: &'a str,
    blank_before: bool,
}

/// Visible top-level lines. Quoted paragraphs can continue without another
/// quote mark until a blank or a new Markdown block.
fn outside_blocks(text: &str) -> impl Iterator<Item = Line<'_>> {
    let mut end = 0;
    let mut fence: Option<(u8, usize, usize)> = None;
    let mut quoted = false;
    let mut blank = false;
    text.split_inclusive('\n').filter_map(move |raw| {
        let start = end;
        end += raw.len();
        let line = raw.trim_end_matches(['\r', '\n']);
        let words = line.trim_start_matches(' ');
        let indent = line.len() - words.len();
        let words = words.trim_end();
        let blank_before = std::mem::replace(&mut blank, words.is_empty());
        if let Some((mark, width, max_indent)) = fence {
            if indent <= max_indent && words.len() >= width && words.bytes().all(|b| b == mark) {
                fence = None;
            }
            return None;
        }
        if words.is_empty() {
            quoted = false;
        }
        if indent >= 4 || words.starts_with('\t') {
            return None;
        }
        if let Some(quote) = words.strip_prefix('>') {
            let quote = quote.trim_start_matches([' ', '>']);
            quoted = !quote.is_empty() && opening_fence(quote).is_none() && atx(quote).is_none();
            return None;
        }
        if let Some((mark, width)) = opening_fence(words) {
            fence = Some((mark, width, 3));
            quoted = false;
            return None;
        }
        if quoted && !words.is_empty() && atx(words).is_none() && marker(words).is_none() {
            return None;
        }
        quoted = false;
        if let Some((_, label, _)) = marker(words) {
            let content = words[label.len()..].trim_start_matches([' ', '\t']);
            if let Some((mark, width)) = opening_fence(content) {
                fence = Some((mark, width, indent + words.len() - content.len() + 3));
            }
        }
        Some(Line { start, end, indent, words, blank_before })
    })
}

fn opening_fence(words: &str) -> Option<(u8, usize)> {
    let mark = *words.as_bytes().first()?;
    let width = words.bytes().take_while(|b| *b == mark).count();
    (width >= 3 && (mark == b'~' || mark == b'`' && !words.as_bytes()[width..].contains(&mark))).then_some((mark, width))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Heading {
    Plain,
    Markdown(usize),
    Wrapped(u8, usize),
}

impl Heading {
    fn ends_at_markdown(self, next: Heading) -> bool {
        match (self, next) {
            (Self::Markdown(level), Self::Markdown(next)) => next <= level,
            (_, Self::Markdown(_)) => true,
            _ => false,
        }
    }
}

fn atx(words: &str) -> Option<usize> {
    let width = words.bytes().take_while(|b| *b == b'#').count();
    ((1..=6).contains(&width) && words[width..].starts_with([' ', '\t'])).then_some(width)
}

fn heading_at(lines: &[Line<'_>], index: usize) -> (Heading, bool) {
    let line = lines[index];
    let words = line.words;
    if let Some(level) = atx(words) {
        return (Heading::Markdown(level), false);
    }
    if !words.is_empty() && marker(words).is_none() {
        if let Some(next) = lines.get(index + 1).filter(|next| next.start == line.end) {
            if next.words.starts_with('=') && next.words.bytes().all(|b| b == b'=') {
                return (Heading::Markdown(1), true);
            }
            if next.words.starts_with('-') && next.words.bytes().all(|b| b == b'-') {
                return (Heading::Markdown(2), true);
            }
        }
    }
    (wrapped(words).map_or(Heading::Plain, |(kind, _)| kind), false)
}

fn wrapped(words: &str) -> Option<(Heading, &str)> {
    let mark @ (b'*' | b'_' | b'`') = words.bytes().next()? else { return None };
    let width = words.bytes().take_while(|b| *b == mark).count();
    if words.len() <= 2 * width || words.bytes().rev().take_while(|b| *b == mark).count() != width {
        return None;
    }
    let inner = &words[width..words.len() - width];
    let mut run = 0;
    for byte in inner.bytes() {
        run = if byte == mark { run + 1 } else { 0 };
        if run == width {
            return None;
        }
    }
    Some((Heading::Wrapped(mark, width), inner))
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Marker {
    Bullet(u8),
    Number(u8),
    Letter(u8, bool),
}

fn marker(words: &str) -> Option<(Marker, &str, u32)> {
    let first = *words.as_bytes().first()?;
    let (kind, width, ordinal) = match first {
        b'-' | b'+' | b'*' => {
            if words.bytes().all(|b| b == first || b.is_ascii_whitespace()) && words.bytes().filter(|b| *b == first).count() >= 3 {
                return None;
            }
            (Marker::Bullet(first), 1, 0)
        }
        b'0'..=b'9' => {
            let digits = words.bytes().take_while(u8::is_ascii_digit).count();
            let punct = *words.as_bytes().get(digits)?;
            if digits > 9 || !matches!(punct, b'.' | b')') {
                return None;
            }
            (Marker::Number(punct), digits + 1, words[..digits].parse().ok()?)
        }
        b'a'..=b'z' | b'A'..=b'Z' => {
            let punct = *words.as_bytes().get(1)?;
            if !matches!(punct, b'.' | b')') {
                return None;
            }
            (Marker::Letter(punct, first.is_ascii_uppercase()), 2, u32::from(first.to_ascii_lowercase() - b'a'))
        }
        _ => return None,
    };
    (words.len() == width || words[width..].starts_with([' ', '\t'])).then_some((kind, &words[..width], ordinal))
}

fn item_marker(words: &str) -> Option<(Marker, &str, u32)> {
    marker(words).or_else(|| marker(wrapped(words)?.1.trim()))
}

fn wrapped_end(lines: &[Line<'_>], heading: Heading, indent: usize, count: u32) -> Option<usize> {
    let last = lines.iter().rposition(|line| item_marker(line.words).is_some())?;
    if count != 0 {
        let marks = lines[..=last].iter().filter(|line| item_marker(line.words).is_some());
        let top = marks.clone().map(|line| line.indent).min()?;
        if marks.filter(|line| line.indent == top).count() != count as usize {
            return None;
        }
    }
    lines[last + 1..]
        .iter()
        .find(|line| line.indent <= indent && line.blank_before && wrapped(line.words).is_some_and(|(kind, _)| kind == heading))
        .map(|line| line.start)
}

fn split_items<'a>(
    text: &'a str,
    lines: &[Line<'_>],
    body: usize,
    end: usize,
    count: u32,
) -> Option<(&'a str, Vec<ReportQuestionItem>, &'a str)> {
    let marks = || {
        lines.iter().filter(move |line| (body..end).contains(&line.start)).filter_map(|line| {
            let (kind, label, ordinal) = item_marker(line.words)?;
            Some((line, kind, label, ordinal))
        })
    };
    let indent = marks().map(|(line, ..)| line.indent).min()?;
    let items: Vec<_> = marks().filter(|(line, ..)| line.indent == indent).collect();
    let &(first, kind, _, ordinal) = items.first()?;
    if items.len() > ReportQuestions::ITEMS_MAX
        || count != 0 && items.len() != count as usize
        || items.iter().any(|(line, next, label, _)| {
            let content = wrapped(line.words).map_or(line.words, |(_, inner)| inner.trim());
            *next != kind || content == *label
        })
    {
        return None;
    }
    // Markdown also accepts repeated `1.` markers for an ordered list.
    let numbered = !matches!(kind, Marker::Bullet(_));
    let repeated = matches!(kind, Marker::Number(_)) && items.iter().all(|(_, _, _, n)| *n == 1);
    if numbered && !repeated && items.iter().enumerate().any(|(i, (_, _, _, n))| *n != ordinal + i as u32) {
        return None;
    }
    // A standalone line between items can be a new group. Only the next
    // number or letter confirms that the same list continues across it.
    for pair in items.windows(2) {
        let (previous, _, _, before) = pair[0];
        let (next, _, _, after) = pair[1];
        if numbered && after == before + 1 {
            continue;
        }
        let from = lines.partition_point(|line| line.start < previous.end);
        let to = lines.partition_point(|line| line.start < next.start);
        if lines[from..to].iter().any(|line| line.indent == indent && line.blank_before && !line.words.is_empty()) {
            return None;
        }
    }
    let last = items.last()?.0;
    let prose = lines.iter().find(|line| {
        line.start >= last.end
            && line.start < end
            && line.indent <= indent
            && line.blank_before
            && !line.words.is_empty()
            && wrapped(line.words).is_none()
            && atx(line.words).is_none()
            && item_marker(line.words).is_none()
    });
    let items_end = prose.map_or(end, |line| line.start);
    Some((
        &text[body..first.start],
        items
            .iter()
            .enumerate()
            .map(|(i, (line, _, label, _))| {
                let end = items.get(i + 1).map_or(items_end, |(next, ..)| next.start);
                ReportQuestionItem { marker: Some((*label).into()), text: text[line.start..end].into() }
            })
            .collect(),
        &text[items_end..end],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tonarius_window::dto::WaitingTexts;

    fn extract_with<'a>(text: &'a str, heading: &str, count: u32) -> Extracted<'a> {
        extract(text, heading, count, &WaitingTexts::default().texts, None)
    }

    #[test]
    fn report_question_lists_keep_markers_options_continuations_and_line_endings() {
        for (head, preference, first, second, markers) in [
            (
                "## QUESTIONS",
                "QUESTIONS",
                "1. Pick a color.\n   a) Blue\n   b) Red\n",
                "2. Keep the label.\n   a) Yes\n   b) No\n",
                ["1.", "2."],
            ),
            ("**Questions**", "QUESTIONS", "- Pick a color.\n  a) Blue\n  b) Red\n", "- Keep the label.\n  a) Yes\n  b) No\n", ["-", "-"]),
            ("`QUESTIONS`", "QUESTIONS", "A) Pick a color.\n   With this sample.\n", "B) Keep the label.\n", ["A)", "B)"]),
            ("## שאלות", "שאלות", "1) איזה\n", "2) ماذا\n", ["1)", "2)"]), // lang-check: allow
            ("質問\n====", "質問", "+ Pick a color.\n", "+ Keep the label.\n", ["+", "+"]), // lang-check: allow
            ("``QUESTIONS``", "QUESTIONS", "1. Pick a color.\r\n\r\n", "1. Keep the label.\r\n", ["1.", "1."]),
        ] {
            let eol = if first.contains('\r') { "\r\n" } else { "\n" };
            let report = format!("{head}{eol}{first}{second}`STATUS: AWAITING OPERATOR · QUESTIONS: 2`{eol}");
            let found = extract_with(&report, preference, 2);
            assert_eq!(found.kind, ReportQuestionKind::List, "{report:?}");
            assert_eq!(found.text, report);
            let expected = [first, second]
                .into_iter()
                .zip(markers)
                .map(|(text, marker)| ReportQuestionItem { marker: Some(marker.into()), text: text.into() })
                .collect::<Vec<_>>();
            assert_eq!(found.items, expected, "{report:?}");
        }
    }

    #[test]
    fn report_question_sections_ignore_quotes_and_fences_and_stop_at_a_peer_or_footer() {
        for (before, header, after) in [
            ("> ## QUESTIONS\n> - A sample\n\n", "## QUESTIONS", "## Results\nOther work\n"),
            ("> A quoted paragraph\n**Questions**\n\n", "**Questions**", "\n**Results**\nOther work\n"),
            ("\n````md\n## QUESTIONS\n```\n## QUESTIONS\n````\n", "## QUESTIONS", "# Results\nOther work\n"),
            ("~~~md\n`QUESTIONS`\n~~~\n", "`QUESTIONS`", "\n`Results`\nOther work\n"),
            ("    ## QUESTIONS\n", "QUESTIONS", "AWAITING OPERATOR\nOther work\n"),
        ] {
            let report = format!("{before}{header}\n- First\n- Second\n{after}");
            let found = extract_with(&report, "QUESTIONS", 0);
            assert_eq!(found.kind, ReportQuestionKind::List, "{report:?}");
            let second = if after.starts_with('\n') { "- Second\n\n" } else { "- Second\n" };
            assert_eq!(found.items.iter().map(|item| item.text.as_str()).collect::<Vec<_>>(), ["- First\n", second]);
        }
        let report = "## QUESTIONS\n1. First\n### Detail\nA continuation.\n2. Second\n## Results\n";
        assert_eq!(extract_with(report, "QUESTIONS", 2).items[0].text, "1. First\n### Detail\nA continuation.\n");
        let report = "## QUESTIONS\n- Which one?\nNEEDS A DECISION";
        let footer = report.find("NEEDS A DECISION");
        assert_eq!(extract(report, "QUESTIONS", 0, &[], footer).items[0].text, "- Which one?\n");
    }

    #[test]
    fn report_question_fallback_keeps_the_section_or_a_marked_utf8_tail() {
        for (body, count) in [
            ("1. First\n- Second\n", 2),
            ("1. First\na) Blue\nb) Red\n2. Second\n", 2),
            ("1. First\n2. Second\n", 3),
            ("1. First\n4. Second\n", 0),
            ("- First\n+ Second\n", 2),
            ("Which one?\n", 1),
        ] {
            let section = format!("## QUESTIONS\n{body}");
            let report = format!("Summary\n{section}STATUS: WORKING\n");
            let found = extract_with(&report, "QUESTIONS", count);
            assert_eq!(found.kind, ReportQuestionKind::Section, "{report:?}");
            assert_eq!(found.items, [ReportQuestionItem { marker: None, text: section }]);
        }

        for report in ["Pick a color.\n", "## QUESTIONS\n- First\n**Questions**\n- Second\n", "```\nQUESTIONS\n```\n"] {
            let found = extract_with(report, "QUESTIONS", 1);
            assert_eq!(found.kind, ReportQuestionKind::Tail, "{report:?}");
            assert_eq!(found.items, [ReportQuestionItem { marker: None, text: report.into() }]);
        }

        let report = format!("## QUESTIONS\n- {}\nSTATUS: AWAITING OPERATOR", "\u{0645}".repeat(ReportQuestions::TEXT_MAX));
        let found = extract_with(&report, "QUESTIONS", 1);
        assert_eq!(found.kind, ReportQuestionKind::Tail);
        assert_eq!(found.items, [ReportQuestionItem { marker: None, text: found.text.into() }]);
        assert!(found.text.len() <= ReportQuestions::TAIL_MAX && found.text.len() >= ReportQuestions::TAIL_MAX - 1);
        assert!(report.ends_with(found.text));
    }

    #[test]
    fn report_question_wrapped_peers_need_a_blank_single_span_and_a_complete_list() {
        for (report, count, first, second) in [
            (
                concat!(
                    "`QUESTIONS`\n1. Which check?\n   a) Format\n   b) Tests\n\n`cargo fmt --check`\n",
                    "2. Which color?\n   a) Blue\n   b) Red\n`STATUS: WORKING · QUESTIONS: 2`\n",
                ),
                2,
                "1. Which check?\n   a) Format\n   b) Tests\n\n`cargo fmt --check`\n",
                "2. Which color?\n   a) Blue\n   b) Red\n",
            ),
            (
                "**QUESTIONS**\n**1. Which color?**\n\n**A** or **B**\n2. Which label?\n",
                0,
                "**1. Which color?**\n\n**A** or **B**\n",
                "2. Which label?\n",
            ),
            (
                "`QUESTIONS`\na) Which check?\n\n`cargo fmt --check`\nb) Which color?\n",
                0,
                "a) Which check?\n\n`cargo fmt --check`\n",
                "b) Which color?\n",
            ),
            (
                "**QUESTIONS**\n1. Which color?\n2. Which label?\n\n**Results**\nOther work.\n",
                2,
                "1. Which color?\n",
                "2. Which label?\n\n",
            ),
        ] {
            let found = extract_with(report, "QUESTIONS", count);
            assert_eq!(found.kind, ReportQuestionKind::List, "{report:?}");
            assert_eq!(found.items.iter().map(|item| item.text.as_str()).collect::<Vec<_>>(), [first, second]);
        }
        let report = "**QUESTIONS**\n1. Which color?\n\n**Required context**\n";
        let found = extract_with(report, "QUESTIONS", 2);
        assert_eq!(found.kind, ReportQuestionKind::Section);
        assert_eq!(found.items[0].text, report);
    }

    #[test]
    fn report_question_lists_with_interleaved_titles_need_the_next_number_or_letter() {
        for (heading, first, second) in [
            ("**QUESTIONS**", "**Which color?**", "**Which label?**"),
            ("## QUESTIONS", "**Which color?**", "**Which label?**"),
            ("## QUESTIONS", "Which color?", "Which label?"),
        ] {
            for count in [0, 2] {
                let section = format!("{heading}\n\n{first}\n\n- Blue\n- Red\n\n{second}\n\n- Short\n- Long\n");
                let report = format!("{section}STATUS: WORKING · QUESTIONS: {count}");
                let found = extract_with(&report, "QUESTIONS", count);
                assert_eq!(found.kind, ReportQuestionKind::Section, "{report:?}");
                assert_eq!(found.items[0].text, section);
            }
        }
        let report = "`QUESTIONS`\n1. First\n\n`cargo fmt --check`\n1. Second\n";
        let found = extract_with(report, "QUESTIONS", 0);
        assert_eq!(found.kind, ReportQuestionKind::Section);
        assert_eq!(found.items[0].text, report);
    }

    #[test]
    fn report_question_list_retains_opening_and_closing_prose_beside_the_items() {
        let report = "## QUESTIONS\nTwo decisions remain.\n\n1. Which color?\n2. Which label?\n\nI will start after both decisions.\n";
        let found = extract_with(report, "QUESTIONS", 2);
        assert_eq!(found.kind, ReportQuestionKind::List);
        assert_eq!(found.before_items, "Two decisions remain.\n\n");
        assert_eq!(found.items[0].text, "1. Which color?\n");
        assert_eq!(found.items[1].text, "2. Which label?\n\n");
        assert_eq!(found.after_items, "I will start after both decisions.\n");
    }

    #[test]
    fn report_question_fence_on_a_list_marker_preserves_the_next_item() {
        let report = "## QUESTIONS\n1. ````text\n   ## QUESTIONS\n   2. Example\n   ````\n2. Which color?\nSTATUS: AWAITING OPERATOR\n";
        let found = extract_with(report, "QUESTIONS", 0);
        assert_eq!(found.kind, ReportQuestionKind::List);
        assert_eq!(found.items.len(), 2);
        assert_eq!(found.items[0].text, "1. ````text\n   ## QUESTIONS\n   2. Example\n   ````\n");
        assert_eq!(found.items[1].text, "2. Which color?\n");
    }
}
