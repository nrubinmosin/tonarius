//! The editor of Settings → Window: its command as a program and arguments,
//! for Open in editor (native/files/editor.rs) and for the CLIs' own Ctrl+G,
//! which opens the prompt in the editor `VISUAL` names (`for_chat`). In a
//! Docker environment, where that setting names nothing, it is the image's own.

use crate::applied::Item;
use crate::provider::Provider;
use std::path::{Path, PathBuf};

/// What a blank setting stands for.
pub(crate) const BLANK: Option<&str> = if cfg!(windows) { Some("notepad") } else { None };

/// Both CLIs read `VISUAL`, then `EDITOR`. Tonarius sets the first alone: in the
/// shell a Codex agent runs its commands in (`TERM=dumb`) git goes by `EDITOR`
/// but not by `VISUAL`, so a `git commit` with no message says so at once
/// rather than wait on an editor window the agent cannot see. In a Claude Code
/// one `GIT_EDITOR` is `true` (docs/cli-compatibility.md).
const VISUAL: &str = "VISUAL";
const NAMES: [&str; 2] = [VISUAL, "EDITOR"];

/// The editor of an environment's image (docker/env-tonarius/Dockerfile), which
/// older images have not. By its full path, in a folder only the image
/// writes: a `nano` of the guest's own is another program.
const IMAGE_EDITOR: &str = "/usr/bin/nano";

/// `VISUAL` for a chat of the person's, and the item that says so: on This PC
/// from `setting` as the window sent it, in an environment its image's editor.
/// None where a variable of the two is already in the environment or in what
/// the CLI lays over it, and where there is no such program.
pub(crate) fn for_chat(setting: Option<&str>, provider: Provider, account: &str, folder: &str) -> Option<(Item, &'static str, String)> {
    let theirs = || {
        NAMES.iter().any(|name| std::env::var_os(name).is_some())
            || match provider {
                Provider::Claude => in_claude_settings(account, folder, &crate::claude::defaults::managed_dir()),
                Provider::Codex => in_codex_dotenv(Path::new(account)),
            }
    };
    if crate::core_volume::root().is_some() {
        return image_editor(Path::new(IMAGE_EDITOR), theirs).map(|line| (Item::ImageEditor, VISUAL, line));
    }
    let setting = setting?;
    match (!theirs()).then(|| command_line(setting, resolve))?? {
        Ok(line) => Some((Item::Editor, VISUAL, line)),
        Err(why) => {
            crate::log::warn("editor", &format!("a chat starts with no editor for Ctrl+G: {why}"));
            None
        }
    }
}

/// Whether a settings file's `env` names an editor, or may: one of them will
/// not read. What Claude Code finds there it lays over its environment, but
/// `VISUAL` goes before an `EDITOR` wherever that came from.
fn in_claude_settings(account: &str, folder: &str, managed: &Path) -> bool {
    let Some(files) = crate::claude::defaults::settings_of(account, folder, managed) else { return true };
    files.iter().any(|settings| {
        let env = settings.get("env");
        NAMES.iter().any(|name| env.is_some_and(|env| env.get(name).is_some()))
    })
}

/// Whether the account's `.env` names an editor, or may: it will not read.
/// Codex sets what it finds there over its environment, but takes `VISUAL`
/// before an `EDITOR` wherever that came from.
fn in_codex_dotenv(account: &Path) -> bool {
    let read = crate::boundary::read_settings_file(&account.join(".env"), crate::boundary::SETTINGS_MAX);
    let bytes = match read {
        Ok(bytes) => bytes.unwrap_or_default(),
        Err(_) => return true,
    };
    let text = String::from_utf8_lossy(&bytes);
    text.trim_start_matches('\u{feff}').lines().any(|line| {
        let line = line.trim_start();
        let line = line.strip_prefix("export").filter(|rest| rest.starts_with([' ', '\t'])).unwrap_or(line);
        let Some((name, value)) = line.split_once('=') else { return false };
        let name = name.trim();
        NAMES.iter().any(|n| if cfg!(windows) { name.eq_ignore_ascii_case(n) } else { name == *n }) && dotenv_reads(value)
    })
}

/// Whether Codex takes `value` from a line of its `.env`, by the rules of
/// dotenvy 0.15.7: with a space outside quotes (`code --wait`), or a backslash
/// before a letter other than `n` (`C:\Windows`), it skips the line. A value
/// with a variable, or with a quote that may close on a later line, is taken
/// for one it reads, so that nothing goes before what may be theirs.
fn dotenv_reads(value: &str) -> bool {
    let value = value.trim();
    if value.starts_with('#') {
        return true;
    }
    let mut quote = None;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some('\''), '\'') | (Some('"'), '"') => quote = None,
            (Some('\''), _) => {}
            (_, '$') => return true,
            (_, '\\') if chars.next().is_some_and(|c| !r#"\'"$ n"#.contains(c)) => return false,
            (None, '\'' | '"') => quote = Some(c),
            (None, ' ' | '\t') => {
                let rest = chars.as_str().trim_start_matches([' ', '\t']);
                return rest.is_empty() || rest.starts_with('#');
            }
            _ => {}
        }
    }
    true
}

/// The image's editor where it has one and there is none of `theirs`. A look at
/// the file, no start of it: a chat's start waits for this.
fn image_editor(program: &Path, theirs: impl FnOnce() -> bool) -> Option<String> {
    let line = program.to_str().filter(|_| program.is_file())?;
    (!theirs()).then(|| line.to_owned())
}

/// `setting` as both CLIs split it into words again: the program by its full
/// path, so that neither looks for it in the chat's folder. None: no editor.
fn command_line(setting: &str, resolve: impl FnOnce(&Path) -> Result<PathBuf, String>) -> Option<Result<String, String>> {
    let setting = Some(setting.trim()).filter(|s| !s.is_empty()).or(BLANK)?;
    let line = || {
        if setting.contains(['\0', '\r', '\n']) {
            return Err("the editor command contains an invalid character".to_owned());
        }
        let mut words = arguments(setting)?;
        let program = words.first().filter(|p| !p.is_empty()).ok_or("the editor command needs a program")?;
        words[0] = resolve(Path::new(program))?.into_os_string().into_string().map_err(|_| "its path is not Unicode")?;
        joined(&words)
    };
    Some(line())
}

#[cfg(unix)]
fn joined(words: &[String]) -> Result<String, String> {
    Ok(shell_words::join(words))
}

/// Codex splits the line as a program does its own arguments, Claude Code
/// through cmd: a word in quotes is one word to both.
#[cfg(windows)]
fn joined(words: &[String]) -> Result<String, String> {
    if words.iter().any(|w| w.contains('"')) {
        return Err("an argument of the editor command has a quote in it".into());
    }
    let plain = |w: &String| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || r"\/:._-+=@~".contains(c));
    let quoted = |w: &String| {
        // A backslash before the closing quote would take it for a letter.
        let slashes = w.len() - w.trim_end_matches('\\').len();
        format!("\"{w}{}\"", "\\".repeat(slashes))
    };
    Ok(words.iter().map(|w| if plain(w) { w.clone() } else { quoted(w) }).collect::<Vec<_>>().join(" "))
}

#[cfg(unix)]
pub(crate) fn arguments(setting: &str) -> Result<Vec<String>, String> {
    shell_words::split(setting).map_err(|_| "Check the quotes in the editor command.".into())
}

#[cfg(windows)]
pub(crate) fn arguments(setting: &str) -> Result<Vec<String>, String> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::UI::Shell::CommandLineToArgvW;

    let mut count = 0;
    let setting = HSTRING::from(setting);
    // SAFETY: setting is NUL terminated. A successful call yields count
    // pointers to NUL-terminated strings in one LocalFree allocation.
    unsafe {
        let argv = CommandLineToArgvW(&setting, &mut count);
        if argv.is_null() {
            return Err("Could not read the editor command.".into());
        }
        let words = std::slice::from_raw_parts(argv, count as usize).iter().map(|arg| arg.to_string()).collect::<Result<_, _>>();
        let _ = LocalFree(Some(HLOCAL(argv.cast())));
        words.map_err(|_| "The editor command contains an invalid character.".into())
    }
}

pub(crate) fn resolve(program: &Path) -> Result<PathBuf, String> {
    #[cfg(windows)]
    if ["notepad", "notepad.exe"].iter().any(|name| program.as_os_str().eq_ignore_ascii_case(name)) {
        return windows_program(&notepad()?);
    }
    let resolved = if program.is_absolute() {
        program.to_owned()
    } else {
        if program.file_name() != Some(program.as_os_str()) {
            return Err("Use an editor name on PATH or the full path to its program.".into());
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        on_path(program, &path).ok_or("The editor program was not found on PATH.")?
    };
    #[cfg(windows)]
    let resolved = windows_program(&resolved)?;
    Ok(resolved)
}

/// Windows' own Notepad. A PC may have System32's, the Store's, both or
/// neither.
#[cfg(windows)]
pub(crate) fn notepad() -> Result<PathBuf, String> {
    // The known folder, not the `LOCALAPPDATA` Tonarius inherits.
    notepad_in(&system_directory()?, dirs::data_local_dir().as_deref())
}

/// The Store's goes by its alias: the program's own folder has the version in
/// its name, and an update takes it away under a chat that has it as `VISUAL`.
#[cfg(windows)]
fn notepad_in(system: &Path, local: Option<&Path>) -> Result<PathBuf, String> {
    let alias = local.map(|dir| dir.join(r"Microsoft\WindowsApps\notepad.exe"));
    // An alias is a link CreateFile cannot follow; is_file says yes of it.
    [Some(system.join("notepad.exe")), alias]
        .into_iter()
        .flatten()
        .find(|program| program.is_file())
        .ok_or_else(|| "Notepad was not found on this PC. Set an editor in Settings.".into())
}

#[cfg(windows)]
fn system_directory() -> Result<PathBuf, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    let mut buffer = vec![0; 260];
    // SAFETY: the API writes at most the length of the supplied buffer.
    let mut len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    if len >= buffer.len() {
        buffer.resize(len, 0);
        // SAFETY: same buffer contract as above.
        len = unsafe { GetSystemDirectoryW(Some(&mut buffer)) } as usize;
    }
    if len == 0 || len >= buffer.len() {
        return Err("The Windows system directory could not be found.".into());
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..len])))
}

#[cfg(windows)]
pub(crate) fn windows_program(program: &Path) -> Result<PathBuf, String> {
    let program = std::path::absolute(program).map_err(|err| err.to_string())?;
    let spelling = program.as_os_str().to_string_lossy();
    // Rust tests the suffix, including a file named just ".cmd" or ".bat".
    let batch = spelling.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat"));
    // The pinned standard library escapes argv, but not these characters
    // in the batch launcher's own pathname.
    if batch && spelling.contains(['%', '^']) {
        return Err("The batch editor's path cannot contain % or ^.".into());
    }
    Ok(program)
}

#[cfg(unix)]
fn on_path(program: &Path, path: &std::ffi::OsStr) -> Option<PathBuf> {
    use nix::unistd::{access, AccessFlags};

    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file() && access(candidate.as_path(), AccessFlags::X_OK).is_ok())
}

#[cfg(windows)]
fn on_path(program: &Path, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    on_windows_path(program, path, &extensions)
}

#[cfg(windows)]
pub(crate) fn on_windows_path(program: &Path, path: &std::ffi::OsStr, extensions: &str) -> Option<PathBuf> {
    let names = if program.extension().is_some() {
        vec![program.to_owned()]
    } else {
        extensions
            .split(';')
            .map(str::trim)
            .filter(|ext| [".exe", ".cmd", ".bat", ".com"].iter().any(|known| ext.eq_ignore_ascii_case(known)))
            .map(|ext| program.with_extension(&ext[1..]))
            .collect()
    };
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn here(program: &Path) -> Result<PathBuf, String> {
        Ok(program.to_owned())
    }

    #[test]
    fn a_blank_editor_is_notepad_on_windows_and_none_elsewhere() {
        for setting in ["", "  "] {
            let line = command_line(setting, resolve);
            #[cfg(windows)]
            {
                // Its folder may have a space in it, and then the line has quotes.
                let line = line.unwrap();
                assert_eq!(
                    line.clone().and_then(|line| arguments(&line)),
                    notepad().map(|p| vec![p.to_str().unwrap().to_owned()]),
                    "{line:?}"
                );
            }
            #[cfg(not(windows))]
            assert_eq!(line, None);
        }
    }

    /// An app execution alias as the Store makes one: an empty file that is a
    /// link of a kind only CreateProcess follows. This one leads nowhere.
    #[cfg(windows)]
    fn make_alias(at: &Path) {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::IO::DeviceIoControl;

        const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
        const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let mut data = 3u32.to_le_bytes().to_vec();
        for text in ["Example.Editor_abc", "Example.Editor_abc!App", r"C:\no-such-folder\editor.exe", "0"] {
            data.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        let mut buffer = IO_REPARSE_TAG_APPEXECLINK.to_le_bytes().to_vec();
        buffer.extend((data.len() as u32).to_le_bytes());
        buffer.extend(data);
        let file = std::fs::OpenOptions::new().write(true).create_new(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(at).unwrap();
        // SAFETY: the file's handle and the buffer outlive the call, which
        // reads the buffer's length of it and writes nothing back.
        unsafe {
            DeviceIoControl(
                HANDLE(file.as_raw_handle()),
                FSCTL_SET_REPARSE_POINT,
                Some(buffer.as_ptr().cast()),
                buffer.len() as u32,
                None,
                0,
                None,
                None,
            )
        }
        .unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn notepad_is_system32s_else_the_stores_else_none() {
        let root = tempfile::tempdir().unwrap();
        let (system, local) = (root.path().join("System32"), root.path().join("Local"));
        let aliases = local.join("Microsoft").join("WindowsApps");
        std::fs::create_dir_all(&system).unwrap();
        std::fs::create_dir_all(&aliases).unwrap();
        for local in [Some(&*local), None] {
            assert!(notepad_in(&system, local).unwrap_err().contains("Set an editor in Settings"));
        }
        let alias = aliases.join("notepad.exe");
        make_alias(&alias);
        assert!(std::fs::File::open(&alias).is_err(), "a link that opens is not what the Store makes");
        assert_eq!(notepad_in(&system, Some(&local)).unwrap(), alias);
        let paths = std::env::join_paths([&aliases]).unwrap();
        let on_path = on_windows_path(Path::new("notepad"), &paths, ".EXE").unwrap();
        assert!(on_path.as_os_str().eq_ignore_ascii_case(&alias), "{on_path:?}: other Store programs are found the same way");
        std::fs::write(system.join("notepad.exe"), b"").unwrap();
        assert_eq!(notepad_in(&system, Some(&local)).unwrap(), system.join("notepad.exe"));
    }

    #[test]
    fn a_command_goes_by_its_full_path_and_splits_into_the_same_words_again() {
        #[cfg(windows)]
        let (found, setting) = (r"C:\Program Files\Editor (x86)\code.cmd", r#"code --wait --profile "My profile" "C:\a b\\""#);
        #[cfg(not(windows))]
        let (found, setting) = ("/opt/my editor/code", r#"code --wait --profile "My profile" "/a b/""#);
        let line = command_line(setting, |_| Ok(found.into())).unwrap().unwrap();
        let mut want = arguments(setting).unwrap();
        want[0] = found.into();
        assert_eq!(arguments(&line).unwrap(), want, "{line}");
        assert_eq!(command_line("code --wait", here).unwrap().unwrap(), "code --wait", "no quotes where none are needed");
        assert!(command_line("no-such-editor-of-tonarius", resolve).unwrap().is_err());
        assert!(command_line("code\n--wait", here).unwrap().is_err());
    }

    #[test]
    fn an_editor_in_codexs_dotenv_is_left_alone() {
        let account = tempfile::tempdir().unwrap();
        let named = |text: &str| {
            std::fs::write(account.path().join(".env"), text).unwrap();
            in_codex_dotenv(account.path())
        };
        assert!(!in_codex_dotenv(account.path()), "no file");
        for name in NAMES {
            for line in [format!("{name}=vim"), format!("A=1\r\n  export {name} = 'vim -u NONE'\r\n"), format!("\u{feff}{name}=")] {
                assert!(named(&line), "{line:?}");
            }
            let read = [
                r#""code --wait""#,
                r"'C:\Windows\notepad.exe'",
                r"code\ --wait",
                "vim # mine",
                "# none",
                "'a'\"b c\"",
                "$MINE --wait",
                "\"vim",
            ];
            for value in read {
                assert!(named(&format!("{name}={value}")), "{value:?}");
            }
            // Lines Codex skips as a mistake.
            for value in ["code --wait", "code --wait # mine", r"C:\Windows\notepad.exe", r#""C:\Windows\notepad.exe""#, "'vim' -u NONE"] {
                assert!(!named(&format!("{name}={value}")), "{value:?}");
            }
        }
        for line in ["", "# EDITOR=vim", "GIT_EDITOR=vim", "exportEDITOR=vim", "PAGER=EDITOR", "EDITOR"] {
            assert!(!named(line), "{line:?}");
        }
        std::fs::remove_file(account.path().join(".env")).unwrap();
        std::fs::create_dir(account.path().join(".env")).unwrap();
        assert!(in_codex_dotenv(account.path()), "one that will not read may name one");
    }

    #[test]
    fn an_environment_has_its_images_editor_or_none() {
        let image = tempfile::tempdir().unwrap();
        let nano = image.path().join("nano");
        assert_eq!(image_editor(&nano, || false), None, "an older image");
        std::fs::create_dir(&nano).unwrap();
        assert_eq!(image_editor(&nano, || false), None);
        std::fs::remove_dir(&nano).unwrap();
        std::fs::write(&nano, b"").unwrap();
        assert_eq!(image_editor(&nano, || false).as_deref(), nano.to_str());
        assert_eq!(image_editor(&nano, || true), None, "one set there stays");
        // The setting names a program of This PC, whoever sends it: here one
        // that is found.
        let setting = format!("\"{}\" --wait", std::env::current_exe().unwrap().display());
        assert!(command_line(&setting, resolve).unwrap().is_ok());
        let account = image.path().to_str().unwrap();
        for provider in [Provider::Claude, Provider::Codex] {
            let given = crate::core_volume::as_guest(image.path(), || for_chat(Some(&setting), provider, account, account));
            assert!(given.is_none_or(|given| given == (Item::ImageEditor, VISUAL, IMAGE_EDITOR.to_owned())));
        }
    }

    #[test]
    fn an_editor_in_claude_codes_settings_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let dir = |name: &str| {
            let dir = root.path().join(name);
            std::fs::create_dir_all(dir.join(".claude")).unwrap();
            dir
        };
        let (account, folder, managed) = (dir("account"), dir("project"), dir("managed"));
        let named = || in_claude_settings(account.to_str().unwrap(), folder.to_str().unwrap(), &managed);
        assert!(!named());
        for file in [
            account.join("settings.json"),
            folder.join(".claude").join("settings.json"),
            folder.join(".claude").join("settings.local.json"),
            managed.join("managed-settings.json"),
        ] {
            for name in NAMES {
                std::fs::write(&file, format!(r#"{{ "env": {{ "{name}": "vim" }} }}"#)).unwrap();
                assert!(named(), "{name} in {file:?}");
            }
            std::fs::write(&file, "{ not json").unwrap();
            assert!(named(), "{file:?} may name one");
            std::fs::write(&file, r#"{ "env": { "PAGER": "less" } }"#).unwrap();
            assert!(!named());
        }
    }
}
