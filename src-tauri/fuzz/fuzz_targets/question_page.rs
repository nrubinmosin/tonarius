//! A question page as an agent's tool call hands it over, made of whatever
//! bytes: the arguments as JSON, or else a picture, or the rows alone, a line
//! each, so that what is found in a row or a picture does not have to get
//! through the JSON around it. Seeds: fixtures/question-pages/.
#![no_main]

use base64::{engine::general_purpose::STANDARD, Engine};
use libfuzzer_sys::fuzz_target;
use serde_json::{json, Value};
use tonarius_fuzz::{from_input, strings_in};
use tonarius_lib::question_pages::checked;

fn args(rows: &[String]) -> Value {
    json!({ "requestKey": "k", "language": "en", "title": "T", "saveLabel": "Save", "sendLabel": "Send", "rows": rows })
}

fn with_picture(png: &[u8]) -> Value {
    let picture = json!(["picture", "A bed", STANDARD.encode(png)]);
    args(&[json!(["section", "Beds"]), json!(["item", "bed", "Which?"]), picture].map(|row| row.to_string()))
}

fuzz_target!(|data: &[u8]| {
    let given = match serde_json::from_slice::<Value>(data) {
        Ok(given) => given,
        Err(_) if data.starts_with(b"\x89PNG") => with_picture(data),
        Err(_) => args(&String::from_utf8_lossy(data).split('\n').map(str::to_owned).collect::<Vec<_>>()),
    };
    let rows = given["rows"].as_array().map_or(0, Vec::len);
    let (page, pictures) = match checked(&given) {
        Ok(read) => read,
        Err((row, why)) => {
            assert!(row.is_none_or(|row| (1..=rows).contains(&row)) && !why.is_empty());
            return;
        }
    };

    let list = |of: &Value, name: &str| of[name].as_array().expect("a list").clone();
    let sections = list(&page, "sections");
    let items: Vec<Value> = sections.iter().flat_map(|section| list(section, "items")).collect();
    assert!((1..=20).contains(&sections.len()) && (1..=100).contains(&items.len()));
    assert!(items.iter().all(|item| list(item, "options").len() <= 12));
    let said: Vec<Value> = items.iter().flat_map(|item| list(item, "pictures")).collect();
    assert!(said.len() == pictures.len() && pictures.len() <= 8);

    // Nothing is in the page that was not handed over, and no more than may be.
    let strings = strings_in(given.to_string().as_bytes());
    let mut texts = Vec::new();
    texts_in(&page, &mut texts);
    assert!(texts.iter().map(|text| text.len()).sum::<usize>() <= 128 << 10);
    for text in texts {
        assert!(from_input(text, &strings), "{text:?} is in no string of the input");
    }

    for (said, png) in said.iter().zip(&pictures) {
        let side = |name: &str| said[name].as_u64().expect("a number");
        assert!((1..=2048).contains(&side("width")) && (1..=2048).contains(&side("height")));
        assert!(png.len() <= 1 << 20);
        // As it is kept it is a picture of that size, and drawn anew the same.
        if png.len() <= 512 << 10 {
            let (again, same) = checked(&with_picture(png)).expect("what is kept is a picture");
            let again = &again["sections"][0]["items"][0]["pictures"][0];
            assert!(same[0] == *png && ["width", "height", "sha256"].iter().all(|name| again[name] == said[name]));
        }
    }
});

/// Every text of the page; a picture's digest is none.
fn texts_in<'a>(of: &'a Value, texts: &mut Vec<&'a str>) {
    match of {
        Value::String(text) => texts.push(text),
        Value::Array(all) => all.iter().for_each(|one| texts_in(one, texts)),
        Value::Object(fields) => fields.iter().filter(|(name, _)| *name != "sha256").for_each(|(_, one)| texts_in(one, texts)),
        _ => {}
    }
}
