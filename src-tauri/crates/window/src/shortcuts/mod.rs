//! The Shortcuts page (docs/architecture/native-window.md, "Keys"): every key
//! of Tonarius (mine.rs), of Claude Code and of Codex (cli.rs, over the
//! person's own, own.rs), what becomes of it in a chat (reach.rs), and a key
//! caught in the search to look it up by (view.rs, listen.rs).

mod cli;
#[cfg(any(test, feature = "shots"))]
pub(crate) mod demo;
mod listen;
mod mine;
pub mod own;
mod reach;
mod stroke;
mod view;

pub(crate) use listen::let_go;
#[cfg(any(windows, test))]
pub(crate) use listen::listening;
pub(crate) use view::ShortcutsPanel;
#[cfg(test)]
pub(crate) use view::{Badge, Line, Show, Source};
