use crate::demo::{FakeHost, WindowAct};
use crate::host::cmd;
use serde_json::json;

const MARKDOWN: &str = "# Tonarius

Run Claude Code and Codex CLI sessions side by side in terminal panes. See the [user guide](docs/user-guide/README.md) or [the releases page](https://github.com/nrubinmosin/tonarius/releases).

> Tonarius keeps its own files in one folder: the exe's folder wherever that is writable.

## Install

1. Download the installer from the release page.
2. Run it; Tonarius starts in the tray.
3. Add an account in **Menu → Accounts**.

```powershell
pwsh ./scripts/test-build.ps1 -Run
# a throwaway build beside its exe
```

## Layout

| Folder | What lives there | Notes |
| ------ | ---------------- | ----- |
| `src-tauri/` | The app and the window crate | Rust |
| `docs/` | User guide, architecture, ADRs | Markdown |
| `scripts/` | Build, gate, live tests | PowerShell 7.4+ |

---

### Also

- Skills and instructions: [Library](docs/user-guide/library.md)
- License: see `LICENSE`
";

fn path(relative: &str) -> String {
    let root = if cfg!(windows) { r"E:\Codebase\Examples\tonarius" } else { "/home/dev/projects/tonarius" };
    let path: std::path::PathBuf = std::path::Path::new(root).join(relative).components().collect();
    path.into_os_string().into_string().unwrap()
}

/// A folder of an environment, as its core lists it.
fn listed(entries: &[(&str, &str, Option<u64>)], total: usize, more: bool) -> serde_json::Value {
    let entries: Vec<_> = entries.iter().map(|(name, kind, size)| json!({ "name": name, "kind": kind, "size": size })).collect();
    json!({ "entries": entries, "total": total, "more": more })
}

fn project() -> serde_json::Value {
    let long = format!("{}.log", "a-long-name-".repeat(20));
    let entries = [
        (".git", "folder", None),
        ("docs", "folder", None),
        ("src", "folder", None),
        (".env.example", "file", Some(212)),
        ("Cargo.toml", "file", Some(1_843)),
        ("README.md", "file", Some(6_400)),
        ("current", "link", None),
        ("invoice\u{202e}fdp.sh", "file", Some(940)),
        ("parser.sock", "other", None),
        ("sample.tar", "file", Some(73 << 20)),
        (&long, "file", Some(5 << 30)),
    ];
    listed(&entries, entries.len(), false)
}

fn crowded() -> serde_json::Value {
    let names: Vec<_> = (0..crate::FOLDER_MAX).map(|n| format!("part-{n:05}.json")).collect();
    let entries: Vec<_> = names.iter().map(|name| (name.as_str(), "file", Some(4_096))).collect();
    listed(&entries, crate::FOLDER_SCAN, true)
}

pub(crate) fn scenes() -> Vec<(&'static str, WindowAct)> {
    vec![
        ("viewer-markdown", |w, window, cx| w.demo_file(path("README.md"), None, window, cx)),
        ("viewer-editor", |w, window, cx| w.demo_file(path("README.md"), None, window, cx)),
        ("viewer-markdown-source", |w, window, cx| w.demo_file(path("README.md"), Some(12), window, cx)),
        ("viewer-narrow-board", |w, window, cx| w.demo_file(path("README.md"), None, window, cx)),
        // The production sidebar is 232 px. Reserve the wider fixture for screenshots.
        #[cfg(all(feature = "shots", not(test)))]
        ("viewer-stress-board", |w, window, cx| {
            w.sidebar.update(cx, |sidebar, cx| sidebar.demo_width(456., cx));
            cx.notify();
            w.demo_file(path("README.md"), None, window, cx);
        }),
        ("viewer-changed", |w, window, cx| {
            w.demo_file(path("README.md"), None, window, cx);
            w.demo_viewer_changed(false, cx);
        }),
        ("viewer-link-lost", |w, window, cx| {
            w.demo_file(path("README.md"), None, window, cx);
            w.demo_viewer_changed(true, cx);
        }),
        ("viewer-source", |w, window, cx| w.demo_file(path("src-tauri/src/library/reach.rs"), Some(42), window, cx)),
        ("viewer-binary", |w, window, cx| w.demo_file(path("docs/brand/logo.png"), None, window, cx)),
        ("viewer-binary-editor", |w, window, cx| w.demo_file(path("docs/brand/logo.png"), None, window, cx)),
        ("viewer-folder", |w, window, cx| w.demo_link("/home/agent/projects/parser", true, window, cx)),
        ("viewer-folder-inside", |w, window, cx| {
            w.demo_link("/home/agent/projects/parser", true, window, cx);
            w.demo_viewer_into("/home/agent/projects/parser/src", window, cx);
        }),
        ("viewer-folder-crowded", |w, window, cx| w.demo_link("/home/agent/projects/parser/parts", true, window, cx)),
        ("viewer-folder-empty", |w, window, cx| w.demo_link("/home/agent/projects/parser/out", true, window, cx)),
        ("viewer-folder-missing", |w, window, cx| w.demo_link("/home/agent/projects/old", true, window, cx)),
        ("viewer-missing", |w, window, cx| w.demo_file(path("docs/old-notes.md"), None, window, cx)),
    ]
}

fn guest_answer(host: &FakeHost, folder: serde_json::Value) {
    host.session_paths_as(crate::SessionPaths::GuestLinux(1));
    host.answer(cmd::LIST_GUEST_FOLDER, folder);
}

pub(crate) fn answer(host: &FakeHost, scene: &str) {
    let text_file = |text: &str| json!({ "text": text, "size": text.len(), "encoding": "UTF-8", "lineCount": text.lines().count() });
    match scene {
        "viewer-markdown"
        | "viewer-editor"
        | "viewer-markdown-source"
        | "viewer-narrow-board"
        | "viewer-stress-board"
        | "viewer-changed"
        | "viewer-link-lost" => {
            host.answer(cmd::READ_TEXT_FILE, text_file(MARKDOWN));
        }
        "viewer-source" => {
            let text = include_str!("../../../../src/library/reach.rs");
            host.answer(cmd::READ_TEXT_FILE, text_file(text));
        }
        "viewer-binary" | "viewer-binary-editor" => host.fail(cmd::READ_TEXT_FILE, Some("not a text file")),
        "viewer-folder" | "viewer-folder-inside" => guest_answer(host, project()),
        "viewer-folder-crowded" => guest_answer(host, crowded()),
        "viewer-folder-empty" => guest_answer(host, listed(&[], 0, false)),
        "viewer-folder-missing" => {
            guest_answer(host, json!(null));
            host.fail(cmd::LIST_GUEST_FOLDER, Some("folder does not exist"));
        }
        "viewer-missing" => host.fail(cmd::READ_TEXT_FILE, Some("file does not exist")),
        _ => {}
    }
}
