//! The form of a question page as an agent's tool call has it: `requestKey`,
//! `language`, `title`, `saveLabel`, `sendLabel` and `rows`, strings all, each
//! row a JSON array of strings in the order the page shows them:
//!
//! ```text
//! ["section", title]
//! ["item", id, question]
//! ["option", id, label]
//! ["recommend", option's id, why]      "" for an item with no options
//! ["picture", caption, PNG as base64]
//! ```
//!
//! An item belongs to the section before it; options, a recommendation and
//! pictures to the item before them. An item with no options is answered in
//! words.
//!
//! All of it is checked before anything is kept. A refusal says which row and
//! one of the fixed reasons here, never what was in it: it may go into a log.
//! Each row at fault is named, up to `REFUSED_MAX`, so that a page of many rows
//! is mended in one go and not sent again for each of them; where not all could be
//! looked at, the refusal has that in it (`Refused::more`).
//! Everything is plain text, shown as such; what may mislead in a text (bidi
//! controls, look-alikes) is for what shows it.

use super::picture;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashSet;

/// All the strings of a call, pictures included.
pub(super) const ARGUMENTS_MAX: usize = 3 << 20;
/// All the texts, which is everything but the pictures.
pub(super) const TEXTS_MAX: usize = 128 << 10;
/// A question, and why an option is recommended.
pub(super) const TEXT_MAX: usize = 4 << 10;
/// A title, a button, an option, a caption.
pub(super) const LABEL_MAX: usize = 256;
pub(super) const LANGUAGE_MAX: usize = 35;
pub(super) const ID_MAX: usize = 32;
/// In characters, as every tool's `requestKey`.
pub(super) const KEY_MAX: usize = 128;
pub(super) const ROWS_MAX: usize = 1500;
pub(super) const SECTIONS_MAX: usize = 20;
pub(super) const ITEMS_MAX: usize = 100;
pub(super) const OPTIONS_MAX: usize = 12;
pub(super) const PICTURES_MAX: usize = 8;
/// How many rows at fault are named.
pub(super) const REFUSED_MAX: usize = 8;

/// Why a page was not taken.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Refusal {
    /// From 1; None where no single row is at fault.
    pub row: Option<usize>,
    pub why: &'static str,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.row {
            Some(row) => write!(f, "row {row}: {}", self.why),
            None => f.write_str(self.why),
        }
    }
}

/// All that was found wrong with a page, in the order of its rows.
#[derive(Debug, PartialEq)]
pub(crate) struct Refused {
    /// At least one, and `REFUSED_MAX` at most.
    pub faults: Vec<Refusal>,
    /// Not all of the page was looked at, or there were more.
    pub more: bool,
}

impl Refused {
    /// A fault for which nothing else is looked at.
    fn whole(why: &'static str) -> Refused {
        Refused { faults: vec![Refusal { row: None, why }], more: true }
    }

    fn is_full(&self) -> bool {
        self.faults.len() == REFUSED_MAX
    }

    fn add(&mut self, row: Option<usize>, why: &'static str) {
        if self.is_full() {
            self.more = true;
        } else {
            self.faults.push(Refusal { row, why });
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Page {
    pub language: String,
    pub title: String,
    pub save_label: String,
    pub send_label: String,
    pub sections: Vec<Section>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Section {
    pub title: String,
    pub items: Vec<Item>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Item {
    /// The only one of its name on the page.
    pub id: String,
    pub question: String,
    /// None: answered in words.
    pub options: Vec<Choice>,
    pub recommendation: Option<Recommendation>,
    pub pictures: Vec<Picture>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Choice {
    /// The only one of its name in the item.
    pub id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Recommendation {
    /// One of the item's; None where it has none.
    pub option: Option<String>,
    pub why: String,
}

/// What the page says of a picture. Its bytes are beside the page, in the
/// order of `Page::pictures`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Picture {
    pub caption: String,
    pub width: u32,
    pub height: u32,
    /// Of the bytes as kept.
    pub sha256: String,
}

impl Page {
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        self.sections.iter().flat_map(|section| &section.items)
    }

    pub fn pictures(&self) -> impl Iterator<Item = &Picture> {
        self.items().flat_map(|item| &item.pictures)
    }
}

/// A page that passed every check, still to be kept.
#[derive(Debug)]
pub(crate) struct Submission {
    pub key: String,
    /// A digest of all that was handed over but the key: what "the same
    /// content" is. Of the values, so that how a row's JSON was spaced or
    /// escaped makes no other page of it, and of the pictures as they came, as
    /// another version may redraw them into other bytes.
    pub content: String,
    pub page: Page,
    /// As they are kept, in the order of `Page::pictures`.
    pub pictures: Vec<Vec<u8>>,
}

const FIELDS: [&str; 6] = ["requestKey", "language", "title", "saveLabel", "sendLabel", "rows"];

/// A row that was not taken. `last`: a bound of the whole page is passed, and
/// the rows after it are not read.
struct Fault {
    why: &'static str,
    last: bool,
}

impl From<&'static str> for Fault {
    fn from(why: &'static str) -> Fault {
        Fault { why, last: false }
    }
}

/// An error names all that was found wrong: what can be checked of a page is
/// checked whatever else is wrong with it, and what hangs on a fault is not
/// held against it.
pub(crate) fn read(args: &Value) -> Result<Submission, Refused> {
    let whole = Refused::whole;
    let fields = args.as_object().ok_or(whole("the arguments are no object"))?;
    if fields.keys().any(|name| !FIELDS.contains(&name.as_str())) {
        return Err(whole("there is a field that a page does not have"));
    }
    let field = |name: &str| fields.get(name).and_then(Value::as_str);
    let [Some(key), Some(language), Some(title), Some(save), Some(send)] =
        [FIELDS[0], FIELDS[1], FIELDS[2], FIELDS[3], FIELDS[4]].map(field)
    else {
        return Err(whole("requestKey, language, title, saveLabel and sendLabel have to be there, each a string"));
    };
    let rows = fields.get(FIELDS[5]).and_then(Value::as_array).ok_or(whole("rows has to be there, an array of strings"))?;
    if rows.len() > ROWS_MAX {
        return Err(whole("there are more than 1500 rows"));
    }
    let rows = rows.iter().map(Value::as_str).collect::<Option<Vec<_>>>().ok_or(whole("rows has to be there, an array of strings"))?;
    let heads = [language, title, save, send];
    if key.len() + heads.iter().chain(&rows).map(|text| text.len()).sum::<usize>() > ARGUMENTS_MAX {
        return Err(whole("the page is over 3 MiB in all"));
    }

    let mut refused = Refused { faults: Vec::new(), more: false };
    if key.trim().is_empty() || key.chars().count() > KEY_MAX {
        refused.add(None, "requestKey has to have 1 to 128 characters");
    }
    if !is_language(language) {
        refused.add(None, "language has to be a language tag such as en or pt-BR");
    }
    if label(title).is_err() {
        refused.add(None, "title has to be one line of 1 to 256 bytes with no control characters");
    }
    if [save, send].into_iter().any(|button| label(button).is_err()) {
        refused.add(None, "saveLabel and sendLabel have to be one line of 1 to 256 bytes with no control characters");
    }
    if rows.is_empty() {
        refused.add(None, "the page has no sections");
    }

    let mut texts = heads.iter().map(|text| text.len()).sum::<usize>();
    let mut content = Sha256::new();
    let mut add = |text: &str| {
        content.update((text.len() as u64).to_le_bytes());
        content.update(text);
    };
    heads.into_iter().for_each(&mut add);

    let mut sections: Vec<Section> = Vec::new();
    let (mut ids, mut items) = (HashSet::new(), 0);
    // The rows to go back to once the item they are in is whole; of a section,
    // whether it has a row that is an item or may have been one.
    let (mut section_rows, mut recommended) = (Vec::<(usize, bool)>::new(), Vec::new());
    let mut drawn: Vec<(usize, picture::Plain)> = Vec::new();
    let mut picture_bytes = 0;
    // The item that the rows are of was refused, and they are not to be taken
    // for the one before it.
    let mut astray = false;
    // A row was refused that was a section, or may have been.
    let mut headless = false;
    // The items with a row that was refused, which may have been an option.
    let mut unsound = HashSet::new();
    for (at, row) in rows.iter().enumerate() {
        let at = at + 1;
        let full = |why| Fault { why, last: true };
        // Of what it is a part, where it is no beginning of its own.
        let mut of = None;
        let mut skipped = false;
        let mut take = || -> Result<(), Fault> {
            let within = sections.last().and_then(|section| section.items.last()).filter(|_| !astray).map(|item| item.id.clone());
            let Some(cells) = cells(row) else {
                // It may have been an item, or a part of the one before it.
                (astray, headless) = (true, true);
                section_rows.last_mut().into_iter().for_each(|(_, items)| *items = true);
                of = within;
                return Err("a row has to be a JSON array of strings".into());
            };
            add(&cells.len().to_string());
            cells.iter().for_each(|cell| add(cell));
            let cells: Vec<&str> = cells.iter().map(String::as_str).collect();
            texts += match cells.as_slice() {
                ["picture", caption, _] => caption.len(),
                cells => cells.iter().skip(1).map(|cell| cell.len()).sum(),
            };
            if texts > TEXTS_MAX {
                return Err(full("the texts of the page come to over 128 KiB here"));
            }
            let begins = match cells.first() {
                Some(&"section") => {
                    headless = true;
                    true
                }
                Some(&"item") => {
                    // Until it is taken.
                    astray = true;
                    section_rows.last_mut().into_iter().for_each(|(_, items)| *items = true);
                    true
                }
                _ => false,
            };
            if astray && !begins {
                skipped = true;
                return Ok(());
            }
            of = within.filter(|_| !begins);
            let item = sections.last_mut().and_then(|section| section.items.last_mut());
            match (cells.as_slice(), item) {
                (["section", title], _) => {
                    if sections.len() == SECTIONS_MAX {
                        return Err(full("there are more than 20 sections"));
                    }
                    astray = false;
                    sections.push(Section { title: title.to_string(), items: Vec::new() });
                    section_rows.push((at, false));
                    label(title)?;
                }
                (["item", id, question], _) => {
                    let Some(section) = sections.last_mut() else {
                        skipped = headless;
                        return if headless { Ok(()) } else { Err("an item has to come after a section".into()) };
                    };
                    if items == ITEMS_MAX {
                        return Err(full("there are more than 100 items"));
                    }
                    if !is_id(id) {
                        return Err(BAD_ID.into());
                    }
                    if !ids.insert(id.to_string()) {
                        return Err("another item of the page has this id".into());
                    }
                    text(question)?;
                    items += 1;
                    astray = false;
                    section.items.push(Item {
                        id: id.to_string(),
                        question: question.to_string(),
                        options: Vec::new(),
                        recommendation: None,
                        pictures: Vec::new(),
                    });
                }
                (["option", id, name], Some(item)) => {
                    if item.options.len() == OPTIONS_MAX {
                        return Err("the item has more than 12 options".into());
                    }
                    if !is_id(id) {
                        return Err(BAD_ID.into());
                    }
                    if item.options.iter().any(|option| option.id == *id) {
                        return Err("another option of the item has this id".into());
                    }
                    label(name)?;
                    item.options.push(Choice { id: id.to_string(), label: name.to_string() });
                }
                (["recommend", option, why], Some(item)) => {
                    if item.recommendation.is_some() {
                        return Err("the item has a recommendation already".into());
                    }
                    text(why)?;
                    item.recommendation =
                        Some(Recommendation { option: (!option.is_empty()).then(|| option.to_string()), why: why.to_string() });
                    recommended.push((at, item.id.clone()));
                }
                (["picture", caption, png], Some(item)) => {
                    if drawn.len() == PICTURES_MAX {
                        return Err(full("there are more than 8 pictures"));
                    }
                    label(caption)?;
                    let (plain, bytes) = picture::plain(png)?;
                    picture_bytes += bytes;
                    if picture_bytes > picture::ALL_MAX {
                        return Err(full("the pictures come to over 2 MiB here"));
                    }
                    if drawn.iter().map(|(_, other)| other.pixels()).sum::<u32>() + plain.pixels() > picture::PIXELS_MAX {
                        return Err(full("the pictures come to over 8 million pixels here"));
                    }
                    item.pictures.push(Picture {
                        caption: caption.to_string(),
                        width: plain.width,
                        height: plain.height,
                        sha256: String::new(),
                    });
                    drawn.push((at, plain));
                }
                (["option" | "recommend" | "picture", _, _], None) => {
                    return Err("options, recommendations and pictures have to come after an item of their section".into())
                }
                (["section" | "item" | "option" | "recommend" | "picture", ..], _) => {
                    return Err("a row of this kind has another number of strings".into())
                }
                _ => return Err("a row has to begin with section, item, option, recommend or picture".into()),
            }
            Ok(())
        };
        let taken = take();
        refused.more |= skipped;
        if let Err(Fault { why, last }) = taken {
            refused.add(Some(at), why);
            unsound.extend(of);
            if last || refused.is_full() {
                // What the last section and item were to have is not known.
                refused.more |= at < rows.len();
                section_rows.last_mut().into_iter().for_each(|(_, items)| *items = true);
                unsound.extend(sections.last().and_then(|section| section.items.last()).map(|item| item.id.clone()));
                break;
            }
        }
    }

    for (row, _) in section_rows.iter().filter(|(_, items)| !items) {
        refused.add(Some(*row), "the section has no items");
    }
    let mut page = Page { language: language.into(), title: title.into(), save_label: save.into(), send_label: send.into(), sections };
    for (row, id) in recommended {
        let item = page.items().find(|item| item.id == id).expect("it was put there");
        let option = item.recommendation.as_ref().and_then(|recommended| recommended.option.as_deref());
        let fits = match option {
            Some(option) => item.options.iter().any(|known| known.id == option),
            None => item.options.is_empty(),
        };
        if !fits && unsound.contains(&id) {
            refused.more = true;
        } else if !fits {
            refused.add(Some(row), "the recommended option is none of the item's");
        }
    }

    // Last, as it is most of the work.
    let mut pictures = Vec::new();
    let mut said = page.sections.iter_mut().flat_map(|section| &mut section.items).flat_map(|item| &mut item.pictures);
    for (row, plain) in drawn {
        let picture = said.next().expect("one for each");
        if refused.is_full() {
            refused.more = true;
            break;
        }
        match plain.redraw() {
            Ok(bytes) => {
                picture.sha256 = hex(&Sha256::digest(&bytes));
                pictures.push(bytes);
            }
            Err(why) => refused.add(Some(row), why),
        }
    }
    if !refused.faults.is_empty() {
        refused.faults.sort_by_key(|fault| fault.row);
        return Err(refused);
    }
    Ok(Submission { key: key.into(), content: hex(&content.finalize()), page, pictures })
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// More than any row has: what comes after is counted as one too many.
const CELLS: usize = 4;

/// The strings of a row, the first `CELLS` of them at most; None where it is
/// anything but one array that begins with so many strings.
fn cells(row: &str) -> Option<Vec<String>> {
    struct Cells(Vec<String>);
    struct Visitor;
    impl<'de> serde::de::Visitor<'de> for Visitor {
        type Value = Cells;

        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an array of strings")
        }

        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Cells, A::Error> {
            let mut cells = Vec::new();
            while cells.len() < CELLS {
                match seq.next_element::<String>()? {
                    Some(cell) => cells.push(cell),
                    None => return Ok(Cells(cells)),
                }
            }
            while seq.next_element::<serde::de::IgnoredAny>()?.is_some() {}
            Ok(Cells(cells))
        }
    }
    impl<'de> Deserialize<'de> for Cells {
        fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Cells, D::Error> {
            from.deserialize_seq(Visitor)
        }
    }
    serde_json::from_str::<Cells>(row).ok().map(|cells| cells.0)
}

const BAD_ID: &str = "an id has to be 1 to 32 letters, digits, - and _, a letter or digit first";

/// It is what the message to the agent names an answer by.
fn is_id(id: &str) -> bool {
    id.len() <= ID_MAX
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// The shape of a BCP 47 tag: whether there is such a language is not asked.
fn is_language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let first = parts.next().unwrap_or_default();
    tag.len() <= LANGUAGE_MAX
        && (2..=8).contains(&first.len())
        && first.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|part| (1..=8).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_alphanumeric()))
        // A single letter says what the parts after it are.
        && tag.rsplit('-').next().is_some_and(|last| last.len() > 1)
}

/// Whether `c` shows: not blank, no control character, and none of those that
/// Unicode has drawn as nothing (its `Default_Ignorable_Code_Point`, the marks
/// of an annotation) or that are letters and signs with nothing in them, as
/// the Hangul fillers and the Braille pattern with no dots are.
fn shows(c: char) -> bool {
    !(c.is_whitespace()
        || c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}'))
}

fn label(label: &str) -> Result<(), &'static str> {
    if !label.chars().any(shows) {
        return Err("a text is empty");
    }
    if label.len() > LABEL_MAX {
        return Err("a title, label or caption is over 256 bytes");
    }
    // Unicode's line and paragraph separators break a line, and are no control
    // characters to it.
    if label.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err("a title, label or caption has a line break or another control character");
    }
    Ok(())
}

fn text(text: &str) -> Result<(), &'static str> {
    if !text.chars().any(shows) {
        return Err("a text is empty");
    }
    if text.len() > TEXT_MAX {
        return Err("a text is over 4 KiB");
    }
    if text.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
        return Err("a text has a control character other than a line feed or a tab");
    }
    Ok(())
}
