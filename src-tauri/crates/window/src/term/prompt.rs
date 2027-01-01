//! Where a CLI's prompt stands in its pane, for what must not cover it
//! (dialogs/card.rs). Nothing says it: it is read off the grid, by the caret
//! and by the rules Claude Code draws over and under what is typed. Codex draws
//! none, and Claude Code hides the caret while the pane has no keyboard: then
//! it is the last rows with text.

use super::TermPane;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use gpui::{Bounds, Pixels, Window, size};
use std::ops::Range;

/// How far from the caret, or the last text, a rule is looked for: as many
/// lines as a prompt has before it is longer than most.
const REACH: usize = 12;
/// The CLI's own lines under the prompt: its mode, its hints.
const UNDER: usize = 3;
/// The rows taken for a prompt that has no rules.
const BARE: usize = 4;

/// A pane's prompt, in the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Prompt {
    pub rows: Range<Pixels>,
    /// The line typed in, while the pane has the keyboard.
    pub typed: Option<Range<Pixels>>,
    /// A composition of the input method's is open.
    pub composing: bool,
}

impl TermPane {
    /// The pane's rows, in the window.
    pub(crate) fn grid(&self) -> Bounds<Pixels> {
        let at = self.geom.get();
        Bounds::new(at.origin, size(at.cell_w * at.cols as f32, at.line_h * at.rows as f32))
    }

    /// None: scrolled back, or nothing is drawn yet.
    pub(crate) fn prompt(&self, window: &Window) -> Option<Prompt> {
        let at = self.geom.get();
        let text: Vec<String> = {
            let term = self.parser.term.lock();
            let grid = term.grid();
            if grid.display_offset() != 0 {
                return None;
            }
            let row = |line| (0..grid.columns()).map(|col| grid[Line(line)][Column(col)].c).collect();
            (0..grid.screen_lines() as i32).map(row).collect()
        };
        let caret = at.cursor.map(|(_, row)| row);
        let rows = rows(&text, caret)?;
        let y = |row: usize| at.origin.y + at.line_h * row as f32;
        let typed = self.focus.is_focused(window).then(|| caret.map_or(rows.clone(), |row| row..row + 1));
        Some(Prompt {
            rows: y(rows.start)..y(rows.end),
            typed: typed.map(|rows| y(rows.start)..y(rows.end)),
            composing: self.marked.is_some(),
        })
    }
}

/// The prompt's rows in `text`, by the caret where it shows.
fn rows(text: &[String], caret: Option<usize>) -> Option<Range<usize>> {
    let blank = |row: usize| text[row].trim().is_empty();
    let last = (0..text.len()).rev().find(|row| !blank(*row));
    let Some(caret) = caret.filter(|row| *row < text.len()) else {
        let last = last?;
        // The two rules nearest its end, or the one over a question.
        let mut rules = (last.saturating_sub(REACH)..=last).rev().filter(|row| rule(&text[*row])).take(2);
        let nearest = rules.next();
        let top = rules.next().or(nearest).unwrap_or((last + 1).saturating_sub(BARE));
        return Some(top..last + 1);
    };
    let over = (caret.saturating_sub(REACH)..=caret).rev().find(|row| rule(&text[*row]));
    let under = (caret + 1..text.len().min(caret + 1 + REACH)).find(|row| rule(&text[*row]));
    let foot = under.unwrap_or(caret);
    let hints = (foot..text.len().min(foot + UNDER + 1)).rev().find(|row| !blank(*row));
    Some(over.unwrap_or(caret.saturating_sub(1))..hints.unwrap_or(foot).max(foot) + 1)
}

/// A line drawn across, or the edge of a box.
fn rule(row: &str) -> bool {
    let mut start = row.trim_start().chars().take(3);
    matches!(start.next(), Some('─' | '━' | '═' | '╭' | '╰')) && start.filter(|c| matches!(c, '─' | '━' | '═')).count() == 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, caret: Option<usize>) -> Option<Range<usize>> {
        rows(&text.split('\n').map(str::to_owned).collect::<Vec<_>>(), caret)
    }

    #[test]
    fn a_prompt_is_found_by_its_rules_and_its_caret() {
        // Claude Code's, with the pane's keyboard and without.
        let claude = "● Done.\n\n\n────────\n> now\n────────\n  ? for shortcuts\n\n";
        assert_eq!(at(claude, Some(4)), Some(3..7));
        assert_eq!(at(claude, None), Some(3..7));
        // Its question, which has one rule.
        assert_eq!(at("● Done.\n\n────────\n Do you want to go on?\n 1. Yes\n 2. No\n", None), Some(2..6));
        // Codex's, which has none.
        assert_eq!(at("• Done.\n\n\n› now\n\n  gpt · 42% left\n\n", Some(3)), Some(2..6));
        assert_eq!(at("• Done.\n\n\n› now\n\n  gpt · 42% left\n\n", None), Some(2..6));
        // A line of a table of the answer's is none of its rules.
        assert_eq!(at("┌───┬───┐\n│ a │ b │\n\n› now", Some(3)), Some(2..4));
        assert_eq!(at("\n\n", None), None);
        assert_eq!(at("", Some(0)), Some(0..1));
    }

    #[test]
    fn a_prompt_grows_with_what_is_typed() {
        let long = |lines: usize| format!("● Done.\n────────\n> {}\n────────\n  auto mode", vec!["and"; lines].join("\n"));
        assert_eq!(at(&long(6), Some(7)), Some(1..10));
        assert_eq!(at(&long(REACH * 2), Some(REACH * 2)).unwrap().start, REACH * 2 - 1, "past its reach, the line typed in");
    }
}
