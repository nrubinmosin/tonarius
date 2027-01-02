//! What Tonarius tools cost a chat, as the window says it: the tokens their
//! descriptions and the instructions take in every request, rounded to
//! hundreds. An environment offers fewer tools. The core's test of
//! docs/user-guide/context.md holds these, and what the docs say, to the texts
//! themselves (src/context_page.rs).

pub const THIS_PC: usize = 3_800;
pub const ENVIRONMENT: usize = 3_100;

/// A number of tokens as the window and the docs write it.
pub fn written(tokens: usize) -> String {
    if tokens < 1_000 { tokens.to_string() } else { format!("{},{:03}", tokens / 1_000, tokens % 1_000) }
}
