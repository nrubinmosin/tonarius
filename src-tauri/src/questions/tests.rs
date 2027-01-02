//! What a page may be, and that nothing of one or of its answers is lost
//! unsaid, whatever happens to the files.

mod form;
mod keeping;
mod listing;
mod opening;
#[cfg(windows)]
mod window;

use super::page::{self, Submission};
use super::store::{Answer, Asker, Store};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::io;
use std::path::Path;

thread_local! {
    /// How many more steps a run has (store.rs `alive`); None for no end.
    static LEFT: Cell<Option<usize>> = const { Cell::new(None) };
    /// The names that files were flushed for (store.rs `flush`).
    static FLUSHED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn flushed(name: &str) {
    FLUSHED.with_borrow_mut(|names| names.push(name.into()));
}

pub(super) fn alive() -> io::Result<()> {
    match LEFT.get() {
        Some(0) => Err(io::Error::other("the run ended here")),
        left => {
            LEFT.set(left.map(|left| left - 1));
            Ok(())
        }
    }
}

/// Runs `run` as one that ends for good after `steps` of its steps; and whether
/// it had any left.
fn ending_after<T>(steps: usize, run: impl FnOnce() -> T) -> (T, bool) {
    LEFT.set(Some(steps));
    let ran = run();
    (ran, LEFT.take() != Some(0))
}

fn args(rows: &[Value]) -> Value {
    let rows: Vec<String> = rows.iter().map(Value::to_string).collect();
    json!({
        "requestKey": "garden-1",
        "language": "en",
        "title": "The garden",
        "saveLabel": "Save",
        "sendLabel": "Send to the chat",
        "rows": rows,
    })
}

/// A page of two sections and three items, with a picture.
fn garden() -> Vec<Value> {
    vec![
        json!(["section", "Beds"]),
        json!(["item", "bed", "Which bed comes first?\nBoth need work."]),
        json!(["option", "north", "The north bed"]),
        json!(["option", "south", "The south bed"]),
        json!(["recommend", "south", "It has the sun."]),
        json!(["picture", "Both beds", STANDARD.encode(png(4, 3))]),
        json!(["item", "seeds", "Which seeds are there?"]),
        json!(["recommend", "", "Count them first."]),
        json!(["section", "Tools"]),
        json!(["item", "spade", "Is the spade mended?"]),
        json!(["option", "yes", "Yes"]),
        json!(["option", "no", "No"]),
    ]
}

fn submission(args: &Value) -> Submission {
    page::read(args).unwrap_or_else(|refused| panic!("{refused:?}"))
}

/// `garden`, under a `requestKey` of its own.
fn page(key: &str) -> Submission {
    let mut args = args(&garden());
    args["requestKey"] = key.into();
    submission(&args)
}

fn local(chat: &str) -> Asker {
    Asker { environment: None, chat: chat.into(), conversation: "0f".repeat(32) }
}

fn of(environment: &str, chat: &str) -> Asker {
    Asker { environment: Some(environment.into()), ..local(chat) }
}

fn answer(item: &str, option: &str, words: &str) -> Answer {
    Answer { item: item.into(), option: (!option.is_empty()).then(|| option.into()), words: words.into() }
}

/// A still gray PNG.
fn png(width: u32, height: u32) -> Vec<u8> {
    encoded(width, height, png::ColorType::Grayscale, png::BitDepth::Eight, &vec![7; (width * height) as usize], |_| {})
}

fn encoded(
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    pixels: &[u8],
    with: impl FnOnce(&mut png::Encoder<&mut Vec<u8>>),
) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    with(&mut encoder);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

/// A page with its picture and answers in `data`, as the uninstaller finds one.
pub(crate) fn fill_for_test(data: &Path) {
    let store = Store::new(data);
    let id = store.keep(&local("chat-1"), &page("garden-1")).unwrap().id;
    store.save(&id, 0, vec![answer("bed", "south", "")]).unwrap();
    store.mark_opened(&id).unwrap();
}

pub(crate) fn full_picture_page_for_test() -> Value {
    let mut rows = vec![json!(["section", "Garden"]), json!(["item", "beds", "Which bed comes first?"])];
    let picture = STANDARD.encode(form::sized(super::picture::ONE_MAX));
    rows.extend((0..super::picture::ALL_MAX / super::picture::ONE_MAX).map(|_| json!(["picture", "Beds", picture])));
    args(&rows)
}

pub(crate) fn with_environment_room(data: &Path, world: Box<dyn super::World>) -> std::sync::Arc<super::Pages> {
    let store = Store::with_room(data, super::store::Room { all: 8 << 20, environment: 1 << 20 });
    super::Pages::with_store_for_test(store, world)
}
