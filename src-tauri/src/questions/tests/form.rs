//! The form of a page (page.rs) and of its pictures (picture.rs).

use super::super::page::{
    self, Refusal, Refused, ARGUMENTS_MAX, ITEMS_MAX, OPTIONS_MAX, PICTURES_MAX, REFUSED_MAX, ROWS_MAX, SECTIONS_MAX, TEXTS_MAX,
};
use super::super::picture::{ALL_MAX, KEPT_MAX, ONE_MAX, PIXELS_MAX, SIDE_MAX};
use super::*;

fn refused_as(args: &Value) -> Refused {
    match page::read(args) {
        Ok(page) => panic!("it was taken: {:?}", page.page.title),
        Err(refused) => refused,
    }
}

fn all_refused(args: &Value) -> Vec<Refusal> {
    refused_as(args).faults
}

fn refused(args: &Value) -> Refusal {
    let refused = all_refused(args);
    assert_eq!(refused.len(), 1, "{refused:?}");
    refused[0]
}

/// `args` is refused for `row`, and the reason has `why` in it.
fn refuses(args: &Value, row: impl Into<Option<usize>>, why: &str) {
    let refused = refused(args);
    assert_eq!((refused.row, refused.why.contains(why)), (row.into(), true), "{refused}, not {why:?}");
}

/// A section with one item, and `rows` after it.
fn item_and(rows: &[Value]) -> Value {
    let mut all = vec![json!(["section", "Beds"]), json!(["item", "bed", "Which bed?"])];
    all.extend_from_slice(rows);
    args(&all)
}

fn with(name: &str, value: impl Into<Value>) -> Value {
    let mut args = item_and(&[]);
    args[name] = value.into();
    args
}

fn picture(png: &[u8]) -> Value {
    json!(["picture", "A bed", STANDARD.encode(png)])
}

#[test]
fn a_page_is_read_as_its_rows_have_it() {
    let read = submission(&args(&garden()));
    assert_eq!(read.key, "garden-1");
    let mut page = serde_json::to_value(&read.page).unwrap();
    let sha256 = page["sections"][0]["items"][0]["pictures"][0]["sha256"].take();
    assert_eq!(sha256.as_str().map(str::len), Some(64));
    assert_eq!(
        page,
        json!({
            "language": "en",
            "title": "The garden",
            "saveLabel": "Save",
            "sendLabel": "Send to the chat",
            "sections": [
                { "title": "Beds", "items": [
                    {
                        "id": "bed",
                        "question": "Which bed comes first?\nBoth need work.",
                        "options": [{ "id": "north", "label": "The north bed" }, { "id": "south", "label": "The south bed" }],
                        "recommendation": { "option": "south", "why": "It has the sun." },
                        "pictures": [{ "caption": "Both beds", "width": 4, "height": 3, "sha256": null }],
                    },
                    {
                        "id": "seeds",
                        "question": "Which seeds are there?",
                        "options": [],
                        "recommendation": { "option": null, "why": "Count them first." },
                        "pictures": [],
                    },
                ] },
                { "title": "Tools", "items": [{
                    "id": "spade",
                    "question": "Is the spade mended?",
                    "options": [{ "id": "yes", "label": "Yes" }, { "id": "no", "label": "No" }],
                    "recommendation": null,
                    "pictures": [],
                }] },
            ],
        })
    );
    // Of an item, options, a recommendation and pictures come in any order.
    submission(&item_and(&[json!(["recommend", "a", "Why not."]), picture(&png(1, 1)), json!(["option", "a", "A"])]));
}

#[test]
fn arguments_of_another_shape_are_refused() {
    for args in [json!(null), json!([]), json!("page"), json!(1)] {
        refuses(&args, None, "no object");
    }
    refuses(&with("environment", "mine"), None, "a field that a page does not have");
    refuses(&with("Title", "mine"), None, "a field that a page does not have");
    for name in ["requestKey", "language", "title", "saveLabel", "sendLabel"] {
        refuses(&with(name, 1), None, "each a string");
        refuses(&with(name, Value::Null), None, "each a string");
        let mut without = item_and(&[]);
        without.as_object_mut().unwrap().remove(name);
        refuses(&without, None, "each a string");
    }
    for rows in [json!(null), json!("[]"), json!({}), json!([["section", "Beds"]]), json!(["[]", 1])] {
        refuses(&with("rows", rows), None, "an array of strings");
    }
    for key in ["", " \t"] {
        refuses(&with("requestKey", key), None, "requestKey");
    }
    for language in ["", "e", "english language", "en-", "-en", "en--US", "en_US", "1n", "en-x", "enenenene", "\u{435}\u{43d}"] {
        refuses(&with("language", language), None, "language");
    }
    for language in ["en", "pt-BR", "zh-Hant-TW", "de-CH-1996", "en-x-garden"] {
        submission(&with("language", language));
    }
    for bad in ["", "  ", "two\nlines", "a\u{7f}", "a\u{85}b", "a\u{2028}b", "a\u{2029}", "\u{200b}", "\u{3164}"] {
        refuses(&with("title", bad), None, "title has to be");
        refuses(&with("saveLabel", bad), None, "saveLabel and sendLabel");
        refuses(&with("sendLabel", bad), None, "saveLabel and sendLabel");
    }
    refuses(&args(&[]), None, "no sections");
}

#[test]
fn a_row_of_another_form_is_refused_by_its_number() {
    for row in ["", "section", "{}", "1", "null", "[1]", "[\"section\", 1]", "[\"section\", null]", "[\"section\", [\"a\"]]"] {
        refuses(&with("rows", vec![row]), 1, "a JSON array of strings");
    }
    for row in ["[\"section\", \"Beds\"", "[\"section\", \"Beds\"] x", "[\"section\", \"Beds\"][]", "[\"section\", \"\\ud800\"]"] {
        refuses(&with("rows", vec![row]), 1, "a JSON array of strings");
    }
    for row in [json!([]), json!([""]), json!(["Section", "Beds"]), json!(["sections", "Beds"]), json!(["html", "a", "b"])] {
        refuses(&item_and(&[row]), 3, "a row has to begin with");
    }
    // Each kind with one string less than it has, one more, and many.
    for (kind, has) in [("section", 1), ("item", 2), ("option", 2), ("recommend", 2), ("picture", 2)] {
        for cells in [0, has - 1, has + 1, 40] {
            let row: Vec<&str> = [kind].into_iter().chain(std::iter::repeat_n("a", cells)).collect();
            refuses(&item_and(&[json!(row)]), 3, "another number of strings");
            refuses(&args(&[json!(row)]), 1, "another number of strings");
        }
    }
}

#[test]
fn a_row_where_it_does_not_belong_is_refused() {
    refuses(&args(&[json!(["item", "bed", "Which?"])]), 1, "after a section");
    for row in [json!(["option", "a", "A"]), json!(["recommend", "a", "So."]), picture(&png(1, 1))] {
        refuses(&args(std::slice::from_ref(&row)), 1, "after an item");
        // Not that of the section before.
        let refused = all_refused(&item_and(&[json!(["section", "Tools"]), row]));
        assert_eq!(refused.iter().map(|it| it.row).collect::<Vec<_>>(), [Some(3), Some(4)], "{refused:?}");
        assert!(refused[0].why.contains("no items") && refused[1].why.contains("after an item"), "{refused:?}");
    }
    refuses(&args(&[json!(["section", "Beds"])]), 1, "the section has no items");
    refuses(&item_and(&[json!(["section", "Tools"])]), 3, "the section has no items");
    refuses(&args(&[json!(["section", "Beds"]), json!(["section", "Tools"]), json!(["item", "a", "A?"])]), 1, "the section has no items");
}

#[test]
fn an_id_is_the_only_one_of_its_name_and_plain() {
    refuses(&item_and(&[json!(["section", "Tools"]), json!(["item", "bed", "Again?"])]), 4, "another item");
    refuses(&item_and(&[json!(["option", "a", "A"]), json!(["option", "a", "B"])]), 4, "another option");
    // Of each item its own; a capital letter makes another.
    let options = [json!(["option", "a", "A"]), json!(["option", "A", "B"]), json!(["item", "Bed", "And?"]), json!(["option", "a", "A"])];
    submission(&item_and(&options));
    for id in ["", " ", "a b", "-a", "_a", "a.b", "a/b", "a\n", "\u{e9}", "\u{430}"] {
        refuses(&item_and(&[json!(["option", id, "A"])]), 3, "an id has to be");
        refuses(&item_and(&[json!(["item", id, "A?"])]), 3, "an id has to be");
    }
}

/// A page of many rows is mended in one go: each row at fault is named, and none
/// that is at fault only for the one before it.
#[test]
fn all_rows_at_fault_are_named_at_once() {
    let rows = |rows: &[Value]| -> Vec<Option<usize>> { all_refused(&item_and(rows)).iter().map(|refused| refused.row).collect() };
    let option = |id: &str| json!(["option", id, "South"]);
    let item = |id: &str| json!(["item", id, "Which bed?"]);
    assert_eq!(
        rows(&[option("a b"), option("south"), option("south"), json!(["section", ""]), item("seeds")]),
        [Some(3), Some(5), Some(6)]
    );
    // The options of an item that was refused are not the one's before it.
    assert_eq!(rows(&[option("south"), item("bed"), option("south"), option("a b"), item("rake"), option("a b")]), [Some(4), Some(8)]);
    assert_eq!(rows(&[option("south"), json!(["item", "rake"]), option("south"), json!("item"), option("south")]), [Some(4), Some(6)]);
    // Each recommendation too.
    let recommend = || json!(["recommend", "north", "Sun."]);
    assert_eq!(rows(&[option("south"), recommend(), item("rake"), option("south"), recommend()]), [Some(4), Some(7)]);
    // No more than an agent reads, and nothing after a bound of the whole page.
    assert_eq!(rows(&vec![option("a b"); 50]).len(), REFUSED_MAX);
    let sections: Vec<_> = (0..SECTIONS_MAX + 5).flat_map(|n| [json!(["section", "Beds"]), item(&format!("i{n}"))]).collect();
    assert_eq!(rows(&sections), [Some(2 * SECTIONS_MAX + 1)]);
}

/// What is checked last is checked of what is sound whatever else is wrong, and
/// a page of which not all was looked at is not said to have no other fault.
#[test]
fn a_refusal_says_all_it_can_and_whether_that_is_all() {
    let option = |id: &str| json!(["option", id, "South"]);
    let item = |id: &str| json!(["item", id, "Which bed?"]);
    let recommend = || json!(["recommend", "north", "Sun."]);
    let section = || json!(["section", "Tools"]);
    let said = |rows: &[Value]| {
        let refused = refused_as(&item_and(rows));
        (refused.faults.iter().map(|it| it.row.unwrap()).collect::<Vec<_>>(), refused.more)
    };
    // Every empty section, beside a bad row, a recommendation and a picture.
    let (faults, more) = said(&[option("a b"), section(), section(), item("rake"), option("south"), recommend(), section()]);
    assert_eq!((faults, more), (vec![3, 4, 8, 9], false));
    assert_eq!(said(&[section(), item("rake"), picture(&claiming(&png(4, 3), 4, 4)), option("a b")]), (vec![5, 6], false));
    // The heads with the rows, and the heads first.
    let mut args = item_and(&[option("a b")]);
    args["title"] = "".into();
    args["language"] = "".into();
    let refused = refused_as(&args);
    assert_eq!(refused.faults.iter().map(|it| it.row).collect::<Vec<_>>(), [None, None, Some(3)]);
    assert!(!refused.more);
    // The option that was refused may be the one that is recommended, and a
    // section with an item that was refused is not empty.
    assert_eq!(said(&[json!(["option", "north", ""]), recommend()]), (vec![3], true));
    assert_eq!(said(&[json!(["Option", "north", "North"]), recommend()]), (vec![3], true));
    assert_eq!(said(&[section(), item("a b"), section(), json!("item"), item("rake")]), (vec![4, 6], false));
    // Rows that were not looked at, for the one before them or for a bound.
    assert_eq!(said(&[item("a b"), option("south")]), (vec![3], true));
    assert_eq!(said(&[json!(["section"]), json!("item"), item("rake")]), (vec![3, 4], false));
    assert!(refused_as(&with("environment", "mine")).more);
    let many: Vec<_> = (0..ITEMS_MAX).map(|n| item(&format!("i{n}"))).collect();
    assert_eq!(said(&many), (vec![ITEMS_MAX + 2], false));
    assert_eq!(said(&[many, vec![item("rake")]].concat()), (vec![ITEMS_MAX + 2], true));
    // No item is held against a section that was refused before it.
    let refused = refused_as(&super::args(&[json!("section"), item("rake"), option("south")]));
    assert_eq!((refused.faults.len(), refused.faults[0].row, refused.more), (1, Some(1), true));
}

#[test]
fn a_recommendation_is_one_and_of_the_items_own_options() {
    let option = json!(["option", "a", "A"]);
    refuses(&item_and(&[option.clone(), json!(["recommend", "b", "So."])]), 4, "none of the item's");
    refuses(&item_and(&[option.clone(), json!(["recommend", "", "So."])]), 4, "none of the item's");
    refuses(&item_and(&[json!(["recommend", "a", "So."])]), 3, "none of the item's");
    refuses(&item_and(&[json!(["recommend", "a", "So."]), json!(["item", "b", "B?"]), option.clone()]), 3, "none of the item's");
    refuses(&item_and(&[option, json!(["recommend", "a", "So."]), json!(["recommend", "a", "So."])]), 5, "a recommendation already");
}

#[test]
fn a_text_is_taken_up_to_its_bound_and_not_past_it() {
    let (label, text) = ("\u{e9}".repeat(128), "\u{e9}".repeat(2048));
    let past = |text: &str| format!("{text}a");
    for name in ["title", "saveLabel", "sendLabel"] {
        submission(&with(name, label.as_str()));
        refuses(&with(name, past(&label)), None, "1 to 256 bytes");
    }
    // In characters, as it is no text of the page.
    submission(&with("requestKey", "\u{e9}".repeat(128)));
    refuses(&with("requestKey", "\u{e9}".repeat(129)), None, "1 to 128 characters");
    let parts = "-abcdefg".repeat(4);
    submission(&with("language", format!("eng{parts}")));
    refuses(&with("language", format!("engl{parts}")), None, "language");

    let id = "a".repeat(32);
    submission(&item_and(&[json!(["item", id, "A?"]), json!(["option", id, "A"])]));
    refuses(&item_and(&[json!(["item", past(&id), "A?"])]), 3, "1 to 32 letters");

    for (row, most) in [
        (json!(["section", label]), 256),
        (json!(["option", "a", label]), 256),
        (json!(["picture", label, STANDARD.encode(png(1, 1))]), 256),
        (json!(["item", "a", text]), 4096),
        (json!(["recommend", "", text]), 4096),
    ] {
        let at = if row[0] == "section" || row[0] == "picture" { 1 } else { 2 };
        let after: &[Value] = if row[0] == "section" { &[json!(["item", "b", "B?"])] } else { &[] };
        let page = |said: &str| {
            let mut row = row.clone();
            row[at] = said.into();
            item_and(&[&[row], after].concat())
        };
        let said = row[at].as_str().unwrap();
        assert_eq!(said.len(), most);
        submission(&page(said));
        refuses(&page(&past(said)), 3, if most == 256 { "over 256 bytes" } else { "over 4 KiB" });
        refuses(&page(" \t"), 3, "empty");
        refuses(&page("\u{200b}\u{2060} \u{feff}"), 3, "empty");
        refuses(&page("a\u{0}b"), 3, "control character");
        refuses(&page("a\u{1b}[2J"), 3, "control character");
        refuses(&page("a\r\nb"), 3, "control character");
        if most == 256 {
            refuses(&page("a\nb"), 3, "line break");
            refuses(&page("a\u{2028}b"), 3, "line break");
            refuses(&page("a\u{2029}b"), 3, "line break");
        } else {
            submission(&page("a\n\tb"));
            submission(&page("a\u{2028}b\u{2029}c"));
        }
    }
}

#[test]
fn a_text_with_nothing_to_see_in_it_is_empty() {
    let option = |label: String| item_and(&[json!(["option", "a", label])]);
    // Blanks, a soft hyphen, joiners and marks of direction, letters and a
    // sign with nothing in them, selectors, tags, notes' and music's marks.
    for c in "\u{a0}\u{3000}\u{ad}\u{34f}\u{61c}\u{115f}\u{1160}\u{17b4}\u{180e}\u{200b}\u{200d}\u{200f}\u{202e}\u{2060}\u{2066}\u{2800}\u{3164}\u{fe0f}\u{feff}\u{ffa0}\u{fffb}\u{1bca0}\u{1d173}\u{e0020}\u{e0100}"
        .chars()
    {
        refuses(&option(c.to_string()), 3, "empty");
        refuses(&option(format!(" {c}{c}")), 3, "empty");
        refuses(&item_and(&[json!(["item", "a", c.to_string()])]), 3, "empty");
        // Beside what shows it is a part of the text.
        submission(&option(format!("a{c}")));
    }
    for shown in ["-", "\u{301}", "\u{5d0}", "\u{2764}\u{fe0f}", "\u{1f469}\u{200d}\u{1f33e}", "\u{2801}", "\u{fffd}"] {
        submission(&option(shown.into()));
    }
}

#[test]
fn there_are_as_many_of_each_as_its_bound_and_no_more() {
    let sections =
        |n: usize| args(&(0..n).flat_map(|n| [json!(["section", "Bed"]), json!(["item", format!("i{n}"), "Which?"])]).collect::<Vec<_>>());
    submission(&sections(SECTIONS_MAX));
    refuses(&sections(SECTIONS_MAX + 1), 2 * SECTIONS_MAX + 1, "more than 20 sections");

    let items = |n: usize| item_and(&(1..n).map(|n| json!(["item", format!("i{n}"), "Which?"])).collect::<Vec<_>>());
    submission(&items(ITEMS_MAX));
    refuses(&items(ITEMS_MAX + 1), ITEMS_MAX + 2, "more than 100 items");

    let options = |n: usize| item_and(&(0..n).map(|n| json!(["option", format!("o{n}"), "So"])).collect::<Vec<_>>());
    submission(&options(OPTIONS_MAX));
    refuses(&options(OPTIONS_MAX + 1), OPTIONS_MAX + 3, "more than 12 options");

    let pictures = |n: usize| item_and(&vec![picture(&png(1, 1)); n]);
    assert_eq!(submission(&pictures(PICTURES_MAX)).pictures.len(), PICTURES_MAX);
    refuses(&pictures(PICTURES_MAX + 1), PICTURES_MAX + 3, "more than 8 pictures");

    // No page has as many: at the edge its first row is at fault.
    let refused = all_refused(&with("rows", vec!["x"; ROWS_MAX]));
    assert_eq!((refused.len(), refused[0].row), (REFUSED_MAX, Some(1)));
    assert!(refused[0].why.contains("a JSON array"), "{}", refused[0]);
    refuses(&with("rows", vec!["x"; ROWS_MAX + 1]), None, "more than 1500 rows");
}

#[test]
fn all_of_it_together_has_its_bounds_too() {
    // The heads and the first two rows, then questions up to the edge.
    let heads = ["en", "The garden", "Save", "Send to the chat", "Beds", "bed", "Which bed?"].map(str::len).iter().sum::<usize>();
    let page = |more: usize| {
        let mut left = TEXTS_MAX - heads + more;
        let mut rows = Vec::new();
        while left > 0 {
            let id = format!("i{:03}", rows.len());
            let question = (left - id.len()).min(4000);
            left -= id.len() + question;
            rows.push(json!(["item", id, "q".repeat(question)]));
        }
        (rows.len() + 2, item_and(&rows))
    };
    submission(&page(0).1);
    let (last, past) = page(1);
    refuses(&past, last, "over 128 KiB");

    // Blanks between a row's strings are no text, and count here alone.
    let page = |more: usize| {
        let mut args = item_and(&[]);
        let said: usize = args.as_object().unwrap().values().filter_map(Value::as_str).map(str::len).sum();
        let rows = args["rows"].as_array_mut().unwrap();
        let left = ARGUMENTS_MAX + more - said - rows[1].as_str().unwrap().len();
        let row = rows[0].as_str().unwrap();
        rows[0] = format!("{row}{}", " ".repeat(left - row.len())).into();
        args
    };
    submission(&page(0));
    refuses(&page(1), None, "over 3 MiB");
}

/// A refusal may be logged, and goes to the chat.
#[test]
fn a_refusal_never_has_the_content_in_it() {
    let secret = "marigold";
    let long = secret.repeat(1000);
    for page in [
        with(secret, secret),
        with("title", long.as_str()),
        with("requestKey", long.as_str()),
        with("language", secret.repeat(2)),
        with("rows", vec![secret]),
        with("rows", vec![format!("[\"{secret}\"")]),
        item_and(&[json!([secret, secret])]),
        item_and(&[json!(["item", "marigold!", "A?"])]),
        item_and(&[json!(["item", "a", long])]),
        item_and(&[json!(["item", secret, "A?"]), json!(["item", secret, "A?"])]),
        item_and(&[json!(["recommend", secret, "So."])]),
        item_and(&[json!(["picture", secret, secret])]),
        item_and(&[json!(["picture", secret, STANDARD.encode(secret)])]),
    ] {
        let refused = refused(&page);
        assert!(!format!("{refused} {refused:?}").contains(secret), "{refused}");
    }
    assert_eq!(refused(&item_and(&[json!(["html"])])).to_string().split(':').next(), Some("row 3"));
}

#[test]
fn the_same_content_is_the_same_however_it_is_written() {
    let as_it_is = submission(&args(&garden()));
    let mut other = args(&garden());
    other["requestKey"] = "another".into();
    other["rows"][0] = " [ \"\\u0073ection\" , \"Be\\u0064s\" ]\n".into();
    let other = submission(&other);
    assert_eq!((&other.content, &other.page), (&as_it_is.content, &as_it_is.page));

    let mut contents = vec![as_it_is.content];
    for (name, value) in [("language", "de"), ("title", "A garden"), ("saveLabel", "Keep"), ("sendLabel", "Save")] {
        let mut args = args(&garden());
        args[name] = value.into();
        contents.push(submission(&args).content);
    }
    // What one text loses and the next has is another page too.
    for (at, row) in [
        (1, json!(["item", "bed", "Which bed comes first?"])),
        (2, json!(["option", "northT", "he north bed"])),
        (5, json!(["picture", "Both beds", STANDARD.encode(png(3, 4))])),
        (5, json!(["picture", "Both bed", STANDARD.encode(png(4, 3))])),
    ] {
        let mut rows = garden();
        rows[at] = row;
        contents.push(submission(&args(&rows)).content);
    }
    let count = contents.len();
    contents.sort();
    contents.dedup();
    assert_eq!(contents.len(), count);
}

// Pictures.

fn crc(bytes: &[u8]) -> [u8; 4] {
    let crc = bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 })
    });
    (!crc).to_be_bytes()
}

fn chunk(name: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let named = [name.as_slice(), data].concat();
    [(data.len() as u32).to_be_bytes().as_slice(), &named, &crc(&named)].concat()
}

/// Where the header ends.
const HEADER: usize = 33;

/// `png` with `chunks` after its header.
fn with_chunks(png: &[u8], chunks: &[u8]) -> Vec<u8> {
    [&png[..HEADER], chunks, &png[HEADER..]].concat()
}

/// A picture that takes `len` bytes.
pub(super) fn sized(len: usize) -> Vec<u8> {
    let png = png(1, 1);
    let sized = with_chunks(&png, &chunk(b"tEXt", &vec![b'a'; len - png.len() - 12]));
    assert_eq!(sized.len(), len);
    sized
}

/// `png`, its header saying another size.
fn claiming(png: &[u8], width: u32, height: u32) -> Vec<u8> {
    let header = [&width.to_be_bytes()[..], &height.to_be_bytes(), &png[24..29]].concat();
    [&png[..8], &chunk(b"IHDR", &header), &png[HEADER..]].concat()
}

fn refuses_picture(png: &[u8], why: &str) {
    refuses(&item_and(&[picture(png)]), 3, why);
}

#[test]
fn a_picture_of_any_color_is_kept_as_its_pixels_and_nothing_else() {
    use png::{BitDepth, ColorType};
    let (gray, deep) = (png(4, 3), encoded(1, 2, ColorType::Rgba, BitDepth::Sixteen, &[9; 16], |_| {}));
    let palette = encoded(8, 1, ColorType::Indexed, BitDepth::One, &[0b1010_1010], |encoder| {
        encoder.set_palette(vec![1, 2, 3, 4, 5, 6]);
        encoder.set_trns(vec![0, 255]);
    });
    let mut said =
        with_chunks(&gray, &[chunk(b"tEXt", b"Author\0marigold"), chunk(b"iCCP", b"marigold"), chunk(b"eXIf", b"marigold")].concat());
    let end = said.len() - 12;
    said.splice(end..end, chunk(b"tIME", b"marigold"));
    for (png, color, pixels) in [
        (&gray, ColorType::Grayscale, vec![7; 12]),
        (&said, ColorType::Grayscale, vec![7; 12]),
        (&deep, ColorType::Rgba, vec![9; 8]),
        (&palette, ColorType::Rgba, [[4, 5, 6, 255], [1, 2, 3, 0]].repeat(4).concat()),
    ] {
        let read = submission(&item_and(&[picture(png)]));
        let kept = &read.pictures[0];
        let mut reader = png::Decoder::new(io::Cursor::new(kept)).read_info().unwrap();
        let mut drawn = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut drawn).unwrap();
        let said = read.page.pictures().next().unwrap();
        assert_eq!((info.color_type, info.bit_depth, info.width, info.height), (color, BitDepth::Eight, said.width, said.height));
        assert_eq!(drawn, pixels);
        // No chunk but the ones a picture is made of.
        let mut names = Vec::new();
        let mut rest = &kept[8..];
        while let Some((length, after)) = rest.split_first_chunk::<4>() {
            names.push(&after[..4]);
            rest = &after[u32::from_be_bytes(*length) as usize + 8..];
        }
        names.dedup();
        assert_eq!(names, [b"IHDR", b"IDAT", b"IEND"]);
    }
}

#[test]
fn what_is_no_whole_still_png_is_refused() {
    let whole = png(4, 3);
    for base64 in ["", "marigold", "aGk", "aGk=\n", " aGk=", "aGk-"] {
        let why = if base64.is_empty() || base64 == "marigold" { "no whole PNG" } else { "strict base64" };
        refuses(&item_and(&[json!(["picture", "A bed", base64])]), 3, why);
    }
    let encoded_whole = STANDARD.encode(&whole);
    for base64 in [format!("data:image/png;base64,{encoded_whole}"), format!("{encoded_whole}\n"), format!("{encoded_whole}====")] {
        refuses(&item_and(&[json!(["picture", "A bed", base64])]), 3, "strict base64");
    }
    for other in [&b"\xff\xd8\xff\xe0\0\x10JFIF"[..], b"GIF89a", b"<svg xmlns='http://www.w3.org/2000/svg'/>", b"RIFF\0\0\0\0WEBP"] {
        refuses_picture(other, "no whole PNG");
    }
    // Cut anywhere, and more after its end.
    for len in 0..whole.len() {
        refuses_picture(&whole[..len], "no whole PNG");
    }
    refuses_picture(&[&whole[..], b"\0"].concat(), "no whole PNG");
    refuses_picture(&[&whole[..], &whole].concat(), "no whole PNG");
    // A wrong checksum, two headers, none, a chunk that is needed and unknown,
    // a length past the end.
    let mut wrong = whole.clone();
    wrong[HEADER + 10] ^= 1;
    refuses_picture(&wrong, "no whole PNG");
    refuses_picture(&with_chunks(&whole, &whole[8..HEADER]), "no whole PNG");
    refuses_picture(&[&whole[..8], &whole[HEADER..]].concat(), "no whole PNG");
    refuses_picture(&with_chunks(&whole, &chunk(b"GARD", b"")), "no whole PNG");
    refuses_picture(&with_chunks(&whole, b"\xff\xff\xff\xfftEXt"), "no whole PNG");
    for name in [b"acTL", b"fcTL", b"fdAT"] {
        refuses_picture(&with_chunks(&whole, &chunk(name, &[0; 8])), "animated");
    }
}

/// The decoder panics on any other (found by the fuzz target).
#[test]
fn a_palette_has_1_to_256_whole_colors() {
    let png = encoded(5, 3, png::ColorType::Indexed, png::BitDepth::One, &[0xa0, 0x50, 0xa0], |encoder| {
        encoder.set_palette(vec![1, 2, 3]);
    });
    assert_eq!(&png[HEADER + 4..HEADER + 8], b"PLTE");
    let with_palette = |len: usize| [&png[..HEADER], &chunk(b"PLTE", &vec![9; len]), &png[HEADER + 15..]].concat();
    for len in [3, 6, 768] {
        submission(&item_and(&[picture(&with_palette(len))]));
    }
    for len in [0, 1, 2, 4, 5, 7, 767, 769, 770, 771, 3000] {
        refuses_picture(&with_palette(len), "no whole PNG");
    }
}

#[test]
fn a_picture_that_lies_about_its_size_is_not_drawn() {
    let whole = png(4, 3);
    refuses_picture(&claiming(&whole, 0, 3), "no whole PNG");
    refuses_picture(&claiming(&whole, 4, 0), "no whole PNG");
    refuses_picture(&claiming(&whole, u32::MAX, u32::MAX), "over 2048 pixels");
    refuses_picture(&claiming(&whole, SIDE_MAX + 1, 1), "over 2048 pixels");
    refuses_picture(&claiming(&whole, 1, SIDE_MAX + 1), "over 2048 pixels");
    // Within the bounds, with no such pixels in it.
    refuses_picture(&claiming(&whole, 2000, 2000), "no whole PNG");
    refuses_picture(&claiming(&whole, 4, 4), "no whole PNG");
    // More in it than it says: a row, a column, and one byte.
    refuses_picture(&claiming(&whole, 4, 2), "more in it than its size says");
    refuses_picture(&claiming(&whole, 3, 3), "more in it than its size says");
    refuses_picture(&packed(4, 3, [8, 0], 0, &[0; 16]), "more in it than its size says");
    submission(&item_and(&[picture(&png(SIDE_MAX, 1)), picture(&png(1, SIDE_MAX))]));
}

/// A picture of `rows` as they are, each with its filter before it.
fn packed(width: u32, height: u32, [depth, color]: [u8; 2], interlaced: u8, rows: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    zlib.write_all(rows).unwrap();
    let header = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[depth, color, 0, 0, interlaced]].concat();
    [&b"\x89PNG\r\n\x1a\n"[..], &chunk(b"IHDR", &header), &chunk(b"IDAT", &zlib.finish().unwrap()), &chunk(b"IEND", b"")].concat()
}

/// What the rows come to is worked out for each depth and color, and for a
/// picture in passes: neither a byte more nor one less.
#[test]
fn a_picture_of_each_form_has_just_its_rows() {
    for (color, channels, depths) in [(0, 1, &[1, 2, 4, 8, 16][..]), (2, 3, &[8, 16][..]), (4, 2, &[8, 16][..]), (6, 4, &[8, 16][..])] {
        for depth in depths.iter().copied() {
            // Passes of Adam7 in a picture of 5 by 5, by their pixels across
            // and down, and the ones a single column has.
            for (width, height, interlaced, passes) in [
                (5, 5, 0, &[(5, 5)][..]),
                (5, 5, 1, &[(1, 1), (1, 1), (2, 1), (1, 2), (3, 1), (2, 3), (5, 2)][..]),
                (1, 9, 1, &[(1, 2), (1, 1), (1, 2), (1, 4)][..]),
            ] {
                let rows: usize =
                    passes.iter().map(|(across, down)| down * (1 + (across * channels * usize::from(depth)).div_ceil(8))).sum();
                let with = |more: usize| packed(width, height, [depth, color], interlaced, &vec![0; rows + more - 1]);
                let said = format!("color {color}, depth {depth}, {width} by {height}, interlaced {interlaced}");
                assert!(page::read(&item_and(&[picture(&with(1))])).is_ok(), "{said}");
                refuses_picture(&with(0), "no whole PNG");
                refuses_picture(&with(2), "more in it than its size says");
            }
        }
    }
}

#[test]
fn pictures_are_taken_up_to_their_bounds_and_not_past_them() {
    submission(&item_and(&[picture(&sized(ONE_MAX))]));
    refuses_picture(&sized(ONE_MAX + 1), "over 512 KiB");
    refuses_picture(&sized(ONE_MAX + 4), "over 512 KiB");

    assert_eq!(ALL_MAX, 4 * ONE_MAX);
    let mut rows = vec![picture(&sized(ONE_MAX)); 4];
    submission(&item_and(&rows));
    rows.push(picture(&png(1, 1)));
    refuses(&item_and(&rows), 7, "over 2 MiB");

    let mut rows = vec![picture(&png(2000, 2000)); PIXELS_MAX as usize / 4_000_000];
    submission(&item_and(&rows));
    rows.push(picture(&png(1, 1)));
    refuses(&item_and(&rows), 5, "over 8 million pixels");

    // Pixels at random of 256 colors at random are a byte each as they come,
    // and four as they are drawn, which are noise once a filter went over them.
    let mut state = 1_u32;
    let mut noise = |len: usize| -> Vec<u8> {
        let next = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        };
        std::iter::repeat_with(next).take(len).collect()
    };
    let (colors, clear) = (noise(768), noise(256));
    let mut of_rows = |rows: u32| {
        let png = encoded(700, rows, png::ColorType::Indexed, png::BitDepth::Eight, &noise(700 * rows as usize), |encoder| {
            encoder.set_palette(colors.clone());
            encoder.set_trns(clear.clone());
        });
        assert!(png.len() <= ONE_MAX, "{rows} rows come to {}", png.len());
        item_and(&[picture(&png)])
    };
    refuses(&of_rows(735), 3, "over 1 MiB once it is drawn out");
    // It is its size that is refused, and no such picture as such.
    assert!(submission(&of_rows(200)).pictures[0].len() <= KEPT_MAX);
}
