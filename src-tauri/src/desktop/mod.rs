//! The desktop's services for the window, as plain Rust: the tray, notifications, the single instance, the file
//! pickers, the clipboard, the window's size and place, and the updater
//! (docs/architecture/desktop-services.md). Each is functions and structs
//! taking callbacks, no window type of any toolkit, so that the native window
//! wires one in with a few lines.
//!
//! The native window wires them in (native.rs, native/desktop.rs); the
//! single instance is claimed before it opens (lib.rs `run`).
// The blocking pickers and a few accessors wait for the window's callers.
#![allow(dead_code)]

pub mod clipboard;
pub mod dialog;
pub mod gsync;
pub mod notify;
pub mod registration;
pub mod single;
pub mod tray;
pub mod updater;
pub mod volume;
pub(crate) mod web;
pub mod window_state;

/// A folder as every launcher here is given it: with a separator at its end,
/// which makes the path a folder's and that of nothing beside it.
fn as_folder(dir: &std::path::Path) -> std::path::PathBuf {
    dir.join("")
}

/// The file manager's command. `show`: the Finder shows where the folder is
/// instead of opening it, since on macOS an application is a folder too.
#[cfg(not(windows))]
fn directory_command(macos: bool, show: bool, dir: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new(if macos { "open" } else { "xdg-open" });
    command.args((macos && show).then_some("-R")).arg(as_folder(dir));
    command
}

#[cfg(not(windows))]
fn start(mut command: std::process::Command) -> Result<(), String> {
    command.spawn().map(|_| ()).map_err(|e| format!("{}: {e}", command.get_program().to_string_lossy()))
}

#[cfg(not(windows))]
fn open_directory(dir: &std::path::Path) -> Result<(), String> {
    start(directory_command(cfg!(target_os = "macos"), false, dir))
}

/// Hands the file manager a folder its caller has checked and holds, whose
/// path may come from a program.
#[cfg(not(windows))]
pub(crate) fn show_directory(dir: &std::path::Path) -> Result<(), String> {
    start(directory_command(cfg!(target_os = "macos"), true, dir))
}

#[cfg(windows)]
pub(crate) use open_directory as show_directory;

/// Opens a folder the person chose, which may be behind a link or on a share,
/// so that it is held to its names alone.
pub(crate) fn open_chosen_directory(dir: &std::path::Path) -> Result<(), String> {
    open_chosen(dir, open_directory)
}

fn open_chosen(dir: &std::path::Path, launch: impl FnOnce(&std::path::Path) -> Result<(), String>) -> Result<(), String> {
    spelled_names(dir)?;
    #[cfg(windows)]
    let _held = {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};
        let mut options = std::fs::OpenOptions::new();
        options.access_mode(FILE_READ_ATTRIBUTES.0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
        let held = options.open(dir).map_err(|e| format!("the folder could not be opened: {e}"))?;
        real_names(volume::long_names(&held))?;
        held
    };
    launch(dir)
}

/// Refuses a path with a name on it that the file manager takes for more than
/// a folder's.
pub(crate) fn spelled_names(path: &std::path::Path) -> Result<(), String> {
    folder_names(path.components().filter_map(|part| part.as_os_str().to_str()))
}

/// The same for the names the volume keeps, whatever the path spells them by.
#[cfg(windows)]
pub(crate) fn real_names(names: std::io::Result<String>) -> Result<(), String> {
    folder_names(names.map_err(|e| format!("the folder's name could not be read: {e}"))?.split('\\'))
}

fn folder_names<'a>(mut names: impl Iterator<Item = &'a str>) -> Result<(), String> {
    if names.any(names_shell_item) {
        return Err("the name stands for a part of Windows, not for a folder".into());
    }
    Ok(())
}

/// Whether Explorer opens what is registered under the class id a folder's
/// name ends in (`Name.{…}`) instead of the folder.
fn names_shell_item(name: &str) -> bool {
    cfg!(windows)
        && name.strip_suffix('}').and_then(|name| name.rsplit_once(".{")).is_some_and(|(_, id)| {
            id.len() == 36
                && id.bytes().enumerate().all(|(i, b)| if matches!(i, 8 | 13 | 18 | 23) { b == b'-' } else { b.is_ascii_hexdigit() })
        })
}

#[cfg(windows)]
struct ShellFolder(windows::core::HSTRING);

#[cfg(windows)]
impl ShellFolder {
    fn new(dir: &std::path::Path) -> Self {
        Self(as_folder(dir).as_os_str().into())
    }
}

#[cfg(windows)]
fn directory_request(dir: &ShellFolder) -> windows::Win32::UI::Shell::SHELLEXECUTEINFOW {
    use windows::core::{w, PCWSTR};
    use windows::Win32::UI::{Shell::*, WindowsAndMessaging::SW_SHOW};
    SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("explore"),
        // A shell item path, supplied separately from any command line.
        lpFile: PCWSTR(dir.0.as_ptr()),
        nShow: SW_SHOW.0,
        ..Default::default()
    }
}

#[cfg(windows)]
pub(crate) fn open_directory(dir: &std::path::Path) -> Result<(), String> {
    let dir = ShellFolder::new(dir);
    shell_execute(&mut directory_request(&dir)).map_err(|why| format!("Explorer: {why}"))
}

/// Has the shell do what `request` says, on a worker thread. The strings it
/// points at are the caller's to keep until this returns.
#[cfg(windows)]
fn shell_execute(request: &mut windows::Win32::UI::Shell::SHELLEXECUTEINFOW) -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows::Win32::UI::Shell::ShellExecuteExW;

    // SAFETY: init and uninit are paired on this thread, and the request and
    // its strings live through the call.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let done = ShellExecuteExW(request);
        CoUninitialize();
        done
    }
}

/// The whole of what the file manager is given for a folder.
#[cfg(test)]
fn given(dir: &std::path::Path) -> String {
    #[cfg(windows)]
    {
        let dir = ShellFolder::new(dir);
        let request = directory_request(&dir);
        assert!(request.lpParameters.is_null());
        // SAFETY: the shell item points at the live, NUL-terminated string.
        unsafe { request.lpFile.to_string() }.unwrap()
    }
    #[cfg(not(windows))]
    {
        let command = directory_command(true, false, dir);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args.len(), 1);
        args[0].to_str().unwrap().to_owned()
    }
}

#[cfg(test)]
#[test]
fn the_file_manager_is_given_one_path_that_only_a_folder_has() {
    #[cfg(windows)]
    let paths = [
        (r"C:\work\notes,archive", r"C:\work\notes,archive\"),
        (r"C:\work\two words", r"C:\work\two words\"),
        (r"C:\work\done\", r"C:\work\done\"),
        (r"C:\", r"C:\"),
    ];
    #[cfg(not(windows))]
    let paths = [
        ("/work/notes,archive", "/work/notes,archive/"),
        ("/work/two words", "/work/two words/"),
        ("/work/done/", "/work/done/"),
        ("/", "/"),
    ];
    for (dir, path) in paths {
        assert_eq!(given(std::path::Path::new(dir)), path);
    }
    // Beside files of its name, one of them for each way a name is completed.
    let root = std::env::temp_dir().join(format!("tonarius-given-folder-{}", std::process::id()));
    let tool = root.join("tool");
    std::fs::create_dir_all(&tool).unwrap();
    for neighbor in ["tool.exe", "tool.cmd", "tool.lnk"] {
        std::fs::write(root.join(neighbor), "").unwrap();
    }
    let path = given(&tool);
    assert_eq!(path, format!("{}{}", tool.display(), std::path::MAIN_SEPARATOR));
    assert!(std::fs::metadata(&path).unwrap().is_dir());
    for neighbor in ["tool.exe", "tool.cmd", "tool.lnk"] {
        assert!(std::fs::metadata(given(&root.join(neighbor))).is_err(), "{neighbor} is no folder");
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// Only the Finder is asked to show a folder in its parent.
#[cfg(all(test, not(windows)))]
#[test]
fn a_folder_a_program_may_have_named_is_shown_and_not_opened_on_macos() {
    let words = |macos, show| {
        let command = directory_command(macos, show, std::path::Path::new("/work/Tool.app"));
        std::iter::once(command.get_program()).chain(command.get_args()).map(|word| word.to_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(words(true, true), ["open", "-R", "/work/Tool.app/"]);
    assert_eq!(words(true, false), ["open", "/work/Tool.app/"]);
    for show in [true, false] {
        assert_eq!(words(false, show), ["xdg-open", "/work/Tool.app/"]);
    }
}

/// A pane's folder and the Library's: a link to a folder is one the person
/// may have chosen, and what it leads to is held to its names too.
#[cfg(test)]
#[test]
fn a_chosen_folder_opens_by_plain_names_only() {
    let opened = |dir: &std::path::Path| {
        let mut opened = None;
        open_chosen(dir, |dir| {
            opened = Some(dir.to_owned());
            Ok(())
        })
        .map(|()| opened.expect("a folder said to be opened reached the file manager"))
    };
    let root = std::env::temp_dir().join(format!("tonarius-chosen-folder-{}", std::process::id()));
    let shell_item = "Tools.{21EC2020-3AEA-1069-A2DD-08002B30309D}";
    for dir in ["a plain long name", shell_item] {
        std::fs::create_dir_all(root.join(dir).join("in")).unwrap();
    }
    crate::checkout::link_dir(&root.join("link"), &root.join("a plain long name"));
    crate::checkout::link_dir(&root.join("other link"), &root.join(shell_item));
    for plain in ["a plain long name", "link", "link/in"] {
        let dir: std::path::PathBuf = root.join(plain).components().collect();
        assert_eq!(opened(&dir), Ok(dir));
    }
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut named =
        vec![root.join(shell_item), root.join(shell_item).join("in"), root.join("other link"), root.join("other link").join("in")];
    #[cfg(windows)]
    {
        let short = |name: &str| root.join(crate::checkout::short_spelling(&root.join(name)).file_name().unwrap());
        let (item, plain) = (short(shell_item), short("a plain long name"));
        if item == root.join(shell_item) {
            eprintln!("{} makes no short names: only long ones were tried", root.display());
        } else {
            eprintln!("short names were tried");
            assert_eq!(opened(&plain), Ok(plain));
            named.extend([item.join("in"), item]);
        }
        assert!(opened(&root.join("gone")).is_err());
    }
    for dir in &named {
        if cfg!(windows) {
            assert_eq!(opened(dir).unwrap_err(), "the name stands for a part of Windows, not for a folder", "{}", dir.display());
        } else {
            assert_eq!(opened(dir), Ok(dir.clone()), "a name like any other here");
        }
    }
    for link in ["link", "other link"] {
        #[cfg(windows)]
        std::fs::remove_dir(root.join(link)).unwrap();
        #[cfg(unix)]
        std::fs::remove_file(root.join(link)).unwrap();
    }
    std::fs::remove_dir_all(&root).unwrap();
}

/// This build's names (identity.rs): the release's, or the test build's,
/// which runs beside the Tonarius in use.
fn identity() -> &'static crate::identity::Identity {
    crate::identity::of(env!("TONARIUS_FLAVOR"))
}

/// The app's identifier, as the installer registers it: the AUMID of the
/// Start-menu shortcut and of every toast, the bundle identifier on macOS,
/// and what the single-instance names are made from.
pub fn identifier() -> &'static str {
    identity().identifier
}

/// What brings the running window up: a second launch (`single`), set by
/// whichever window runs.
static BRING_UP: std::sync::Mutex<Option<std::sync::Arc<dyn Fn() + Send + Sync>>> = std::sync::Mutex::new(None);

/// Sets what `bring_up` does, once the window that does it is there.
pub fn on_bring_up(f: impl Fn() + Send + Sync + 'static) {
    *BRING_UP.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::sync::Arc::new(f));
}

/// Brings the running window up, if one has said how; on the caller's
/// thread, the lock let go first.
pub fn bring_up() {
    let f = BRING_UP.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if let Some(f) = f {
        f();
    }
}

/// The name a person sees: the window's title, the tray's tooltip, a
/// notification's sender.
pub fn product_name() -> &'static str {
    identity().product
}

#[cfg(test)]
mod tests {
    /// The value of `!define <name> "<value>"` in an NSIS script.
    fn define<'a>(nsi: &'a str, name: &str) -> &'a str {
        let line = nsi.lines().find(|l| l.starts_with(&format!("!define {name} "))).unwrap_or_else(|| panic!("no {name}"));
        line.split('"').nth(1).unwrap_or_else(|| panic!("{line}"))
    }

    /// The release's names are the ones the installer registers (an
    /// installed Tonarius's shortcut, toasts and uninstall key were made from
    /// them, and an update finds the install by them), and the test build's
    /// identifier the one its script gives its shortcut, which ties its
    /// toasts to it. Each build goes by its flavor's.
    #[test]
    fn the_names_are_the_ones_the_installer_and_the_test_build_use() {
        use crate::identity::{of, RELEASE, TEST};
        let nsi = include_str!("../../windows/installer.nsi");
        assert_eq!(define(nsi, "BUNDLEID"), RELEASE.identifier);
        assert_eq!(define(nsi, "PRODUCTNAME"), RELEASE.product);
        assert_eq!(define(nsi, "MANUFACTURER"), RELEASE.publisher);
        // Not one the core's copy would be taken for (paths.rs `scope`).
        assert_eq!(define(nsi, "MAINBINARYNAME"), "tonarius");
        assert_eq!(define(nsi, "LOCALDIR"), crate::paths::APP_DIR);
        // Each has a purpose of its own under LOCALAPPDATA.
        assert!(!define(nsi, "DEFAULTINSTALLDIR").eq_ignore_ascii_case(define(nsi, "LOCALDIR")));
        let script = include_str!("../../../scripts/test-build.ps1");
        assert!(script.contains(&format!("$appId = '{}'", TEST.identifier)), "test-build.ps1 names another AUMID");
        assert_ne!(TEST.identifier, RELEASE.identifier);
        assert_ne!(TEST.product, RELEASE.product);
        let flavor = of(env!("TONARIUS_FLAVOR"));
        assert_eq!((super::identifier(), super::product_name()), (flavor.identifier, flavor.product));
    }

    /// The lines of an NSIS script from the one that opens a block (`Section
    /// Install`, `Function .onInstSuccess`) to its end, or none where no such
    /// block is.
    fn block<'a>(nsi: &'a str, opens: &str) -> Vec<&'a str> {
        let mut lines = nsi.lines().skip_while(|l| l.trim_end() != opens);
        let Some(first) = lines.next() else { return Vec::new() };
        let end = if opens.starts_with("Section") { "SectionEnd" } else { "FunctionEnd" };
        std::iter::once(first).chain(lines.take_while(|l| l.trim_end() != end)).collect()
    }

    #[test]
    fn installer_prefers_an_override_then_recovers_the_existing_install() {
        let nsi = include_str!("../../windows/installer.nsi");
        let init = block(nsi, "Function .onInit").join("\n");
        assert!(nsi.contains(r#"InstallDir "${PLACEHOLDER_INSTALL_DIR}""#));
        assert!(init.contains(
            r#"  ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
    Call TonariusSelectInstallDir
    StrCpy $TonariusAutomaticDir $INSTDIR
  ${EndIf}"#
        ));
        let selection = block(nsi, "Function TonariusSelectInstallDir").join("\n");
        let record = selection.find(r#"ReadRegStr $4 SHCTX "${PRODUCTKEY}" """#).unwrap();
        let uninstall = selection.find(r#"ReadRegStr $4 SHCTX "${UNINSTKEY}" "InstallLocation""#).unwrap();
        let default = selection.find(r#"StrCpy $INSTDIR "$LOCALAPPDATA\${DEFAULTINSTALLDIR}""#).unwrap();
        assert!(record < uninstall && uninstall < default);
        // What an uninstall kept, only where no install was found.
        let kept = selection.find("Call TonariusHoldsKeptData\n      ${If} $R2 = 1\n        Return").unwrap();
        let recorded = selection[..kept].rfind(r#"ReadRegStr $4 SHCTX "${PRODUCTKEY}" """#).unwrap();
        assert!(
            uninstall < recorded && selection[recorded..kept].contains("Call TonariusPathProblem\n    ${If} $R9 == \"\"") && kept < default
        );
        for candidate in [&selection[record..uninstall], &selection[uninstall..recorded]] {
            assert!(candidate.contains("Call TonariusExistingInstallDir\n  ${If} $R2 = 1\n    Return\n  ${EndIf}"));
            assert_eq!(candidate.matches("Return").count(), 1, "failed candidates must fall through");
        }
        assert!(selection[uninstall..recorded].contains(
            r#"  ${If} $5 == '"'
  ${AndIf} $6 == '"'
    StrCpy $4 $4 -1 1
  ${EndIf}
  Call TonariusExistingInstallDir"#
        ));
        let existence = block(nsi, "Function TonariusExistingInstallDir").join("\n");
        assert!(existence.contains(
            r#"  StrCpy $R2 0
  ${IfThen} $4 == "" ${|} Return ${|}
  StrCpy $INSTDIR $4
  Call TonariusPathProblem
  ${If} $R9 == ""
    Call TonariusHasAutomaticInstall
  ${EndIf}"#
        ));
        let hooks = include_str!("../../windows/hooks.nsh");
        let path = block(hooks, "Function TonariusPathProblem").join("\n");
        assert!(path.contains("GetFullPathNameW"));
        assert!(path.contains("Call TonariusLinkOnTheWay"));
        let link = block(hooks, "Function ${UN}TonariusLinkOnTheWay").join("\n");
        assert!(link.contains("IntOp $R3 $R2 & 0x400"));
        let files = block(hooks, "Function TonariusHasInstallFiles").join("\n");
        assert!(files.contains(r#"StrCpy $R0 "$INSTDIR\${MAINBINARYNAME}.exe""#));
        assert!(files.contains(r#"StrCpy $R1 "$INSTDIR\uninstall.exe""#));
        assert!(files.contains(
            r#"  ${If} $R0 <> -1
  ${AndIf} $R1 <> -1
    IntOp $R0 $R0 | $R1
    IntOp $R0 $R0 & 0x410"#
        ));
    }

    #[test]
    fn installer_automatic_candidates_require_tonarius_version_resource() {
        let version = include_str!("../../windows/version.nsh");
        let resource = block(version, "Function TonariusExeVersionStrings").join("\n");
        assert!(resource.contains(r#"StrCpy $5 "$INSTDIR\${MAINBINARYNAME}.exe""#));
        assert!(resource.contains(
            "        !insertmacro TonariusExeVersionString ProductVersion R0\n        !insertmacro TonariusExeVersionString ProductName R1\n        !insertmacro TonariusExeVersionString CompanyName R2"
        ));
        let hooks = include_str!("../../windows/hooks.nsh");
        let candidate = block(hooks, "Function TonariusHasAutomaticInstall").join("\n");
        assert!(candidate.contains(
            r#"  Call TonariusEntryIsThisFolder
  ${If} $R2 = 1
    Call TonariusHasMainBinary
  ${Else}
    Call TonariusHasInstallFiles
  ${EndIf}
  ${IfThen} $R2 = 0 ${|} Return ${|}
  Push $0
  Push $1
  Push $R0
  Push $R1
  Call TonariusExeVersionStrings
  ${If} $R0 == ""
  ${OrIf} $R1 S!= "${PRODUCTNAME}"
  ${OrIf} $R2 S!= "${MANUFACTURER}"
    StrCpy $R2 0
    Goto done
  ${EndIf}"#
        ));
        assert!(candidate.contains("RegOpenKeyExW"));
        assert!(candidate.contains(
            r#"  StrCpy $R2 0
  ${If} $0 = 0
    System::Call 'advapi32::RegCloseKey(p r1)'
    ReadRegStr $1 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${IfThen} $1 S== $R0 ${|} StrCpy $R2 1 ${|}
  ${ElseIf} $0 = 2 ; ERROR_FILE_NOT_FOUND
    StrCpy $R2 1
  ${EndIf}"#
        ));
    }

    #[test]
    fn installer_only_claims_a_new_or_explicitly_chosen_folder() {
        let nsi = include_str!("../../windows/installer.nsi");
        let install = block(nsi, "Section Install").join("\n");
        assert!(install.contains(
            r#"  Call TonariusInstallDirWasChosen
  ${If} $R2 = 0
    ; Only a successful creation here entitles Setup to claim an automatic
    ; destination. Inheritable ACL changes could affect an existing tree.
    System::Call 'kernel32::CreateDirectoryW(w d, p 0) i .R0'
    StrCpy $TonariusCreatedInstallDir $R0
  ${EndIf}
  SetOutPath $INSTDIR"#
        ));
        let hooks = include_str!("../../windows/hooks.nsh");
        let claim = block(hooks, "Function TonariusClaimInstallDir").join("\n");
        let gate = claim
            .find(
                r#"  Call TonariusInstallDirWasChosen
  ; Kept data has been without Tonarius to watch over its permissions.
  ${IfThen} $R2 = 0 ${|} Call TonariusHoldsKeptData ${|}
  ${If} $R2 = 0
    ${If} $TonariusCreatedInstallDir <> 1
    ${OrIf} $TonariusClaimInside = 1
      Goto done
    ${EndIf}
  ${EndIf}"#,
            )
            .unwrap();
        let acl = claim.find("Call TonariusClaimItem").unwrap();
        let done = claim.find("  done:").unwrap();
        assert!(gate < acl && acl < done, "the skip must bypass all ACL and ownership changes");
        let check = block(hooks, "Function TonariusCheckInstallDir").join("\n");
        assert!(check.contains("StrCpy $TonariusClaimInside $R4"), "what is in the folder is claimed only where something was");
        // One that could not be is no install.
        let failed = claim.find("${If} $TonariusClaimFailed <> 0").unwrap();
        assert!(acl < failed && claim[failed..done].contains("!insertmacro TonariusRefuse"));
    }

    #[test]
    fn installer_checks_the_folder_before_writes_in_every_mode() {
        let nsi = include_str!("../../windows/installer.nsi");
        let hooks = include_str!("../../windows/hooks.nsh").replace("\r\n", "\n");
        let install = block(nsi, "Section Install").join("\n");
        assert!(install.contains(
            r#"  Call TonariusPathProblem
  ${If} $R9 != ""
    !insertmacro TonariusRefuse
  ${EndIf}
  Call TonariusInstallDirWasChosen"#
        ));
        let hook = install.find("!insertmacro NSIS_HOOK_PREINSTALL").unwrap();
        assert!(!install[..hook].contains("$PassiveMode") && !install[..hook].contains("${Silent}"));
        for operation in ["File ", "WriteUninstaller", "WriteRegStr"] {
            assert!(hook < install.find(operation).unwrap(), "{operation} follows the hook");
        }
        // A folder that will not do is refused with Tonarius still running; one is
        // made private only when no Tonarius works in it.
        assert!(hooks.contains("  Call TonariusCheckInstallDir\n  Call TonariusCheckIfRunning\n  Call TonariusClaimInstallDir\n!macroend"));
        assert!(!install.contains("Call TonariusCheckIfRunning"));
        let folder_check = block(&hooks, "Function TonariusInstallContentsProblem").join("\n");
        let refusal = folder_check.find("already holds files that are not Tonarius's").unwrap();
        assert!(folder_check[refusal..].contains(
            r#"    Call TonariusInstallDirWasChosen
    ${If} $R2 = 0
      Call TonariusHasAutomaticInstall
    ${Else}
      Call TonariusHasInstallFiles
      ; The user can repair an incomplete install, of which something of
      ; Tonarius's is there.
      ${If} $R2 = 0
        Call TonariusHasDataFile
        ${IfThen} $R2 = 0 ${|} Call TonariusHasMainBinary ${|}
        ${IfThen} $R2 = 1 ${|} Call TonariusEntryIsThisFolder ${|}
      ${EndIf}
    ${EndIf}
    ${If} $R2 = 0
      Call TonariusHoldsKeptData"#
        ));
        assert!(folder_check[refusal..].contains(r#"${IfThen} $R2 = 1 ${|} StrCpy $R9 "" ${|}"#));
        let verify = block(&hooks, "Function .onVerifyInstDir").join("\n");
        assert!(verify.contains(
            r#"  Call TonariusPathProblem
  ${If} $R9 == ""
    Call TonariusInstallContentsProblem
  ${EndIf}
  ${If} $R9 != ""
    Pop $R9
    Pop $R4
    Abort"#
        ));
        let check = block(&hooks, "Function TonariusCheckInstallDir").join("\n");
        assert!(check.contains("Call TonariusInstallContentsProblem\n  ${If} $R9 != \"\"\n    !insertmacro TonariusRefuse"));
        // Held before it is looked at, until its files are written.
        assert!(check.find("Call TonariusHoldInstallDir").unwrap() < check.find("Call TonariusPathProblem").unwrap());
        assert!(install.find("WriteUninstaller").unwrap() < install.find("Call TonariusLetGoInstallDir").unwrap());
        assert!(hooks.contains("MessageBox MB_ICONSTOP|MB_OK \"$R9\" /SD IDOK\n  DetailPrint \"$R9\"\n  Call TonariusTellCaller\n  SetErrorLevel 2\n  Abort \"$R9\""));
    }

    #[test]
    fn installer_uninstall_keeps_the_fresh_default_out_of_fallback_cleanup() {
        let nsi = include_str!("../../windows/installer.nsi");
        let hooks = include_str!("../../windows/hooks.nsh").replace("\r\n", "\n");
        // The default only chooses the setup destination. The uninstaller
        // works from its own folder and the separate data fallback.
        assert_eq!(nsi.matches("${DEFAULTINSTALLDIR}").count(), 1);
        assert!(!hooks.contains("${DEFAULTINSTALLDIR}"));
        // Where the data is, and whose, is asked again before each name goes.
        let root = block(&hooks, "Function un.TonariusDataRoot").join("\n");
        assert!(root
            .contains("Call un.TonariusFindData\n  StrCpy $R0 $INSTDIR\n  ${If} $TonariusLocalData = 1\n    StrCpy $R0 $TonariusLocalDir"));
        assert!(root.contains("${IfThen} $TonariusLocalOurs <> 1 ${|} StrCpy $R0 \"\" ${|}"));
        let data = include_str!("../../windows/uninstall.nsh").replace("\r\n", "\n");
        let take = block(&data, "Function un.TonariusTakeName").join("\n");
        let asked = take.find("Call un.TonariusDataRoot\n  StrCpy $R1 $TonariusDataDir\n  Call un.TonariusSameText").unwrap();
        assert!(asked < take.find("!insertmacro TonariusRemove").unwrap());
    }

    /// What several copies of Tonarius share goes only with the copy it names;
    /// scripts/installer-cases.ps1 runs each case. Every folder deleted whole
    /// goes through the check for links, and a shared data folder not shown
    /// to be this copy's has no core stopped and no profile undone.
    #[test]
    fn the_uninstaller_takes_only_what_is_shown_to_be_its_own() {
        let nsi = include_str!("../../windows/installer.nsi").replace("\r\n", "\n");
        let hooks = include_str!("../../windows/hooks.nsh").replace("\r\n", "\n");
        let uninstall = block(&nsi, "Section Uninstall").join("\n");
        for owned in [
            "${If} $TonariusEntryIsOurs = 1\n      !insertmacro DeleteAppUserModelId",
            "${If} $TonariusEntryIsOurs = 1\n    DeleteRegKey HKCU \"${UNINSTKEY}\"",
            "${AndIf} $TonariusRunOnceIsOurs = 1\n    DeleteRegValue",
            "${If} $TonariusRecordIsOurs = 1\n        DeleteRegValue SHCTX \"${PRODUCTKEY}\" \"\"",
        ] {
            assert!(uninstall.contains(owned), "{owned}");
        }
        // While data stays, so does what the setup finds it again by.
        let stays = uninstall.find("Call un.TonariusDataStays\n    ${If} $R2 = 1\n      WriteRegStr").unwrap();
        assert!(stays < uninstall.find("$TonariusRecordIsOurs").unwrap());
        // Whose each is, asked after the last wait.
        assert!(uninstall.find("Call un.TonariusNvidiaUndo").unwrap() < uninstall.find("Call un.TonariusReadWhatIsOurs").unwrap());
        // NSIS's own deletes and icacls go by path, through a junction inside:
        // only a shortcut goes so.
        let items = include_str!("../../windows/items.nsh");
        let data = include_str!("../../windows/uninstall.nsh");
        for line in nsi.lines().chain(hooks.lines()).chain(items.lines()).chain(data.lines()).map(str::trim_start) {
            assert!(!line.starts_with("RMDir ") && !line.contains("icacls.exe"), "{line}");
            assert!(!line.starts_with("Delete ") || line.contains(".lnk\""), "{line}");
        }
        // Nor is a file made to see whether one can be: its name may be
        // somebody's link to a file elsewhere.
        for line in hooks.lines().map(str::trim_start).filter(|line| line.starts_with("FileOpen ")) {
            assert!(line.ends_with(" r"), "{line}");
        }
        // Not with rights the account's other programs lack, and not in a
        // folder nothing could be deleted from: both before the first step.
        let init = block(&nsi, "Function un.onInit").join("\n");
        let refused = init.find("Call un.TonariusTokenRights\n  Pop $0\n  StrCpy $R9 \"\"\n  ${If} $0 = 2").unwrap();
        let named =
            init.find("Call un.TonariusEntryIsThisFolder\n    ${If} $R2 = 0").expect("an account with no other rights: its own alone");
        assert!(refused < named && named < init.find("Call un.TonariusCheckInstallDir").unwrap());
        let before = &hooks[hooks.find("!macro NSIS_HOOK_PREUNINSTALL").unwrap()..];
        let unproven = before.find("${If} $TonariusLocalData = 1\n  ${AndIf} $TonariusLocalOurs <> 1").unwrap();
        let otherwise = unproven + before[unproven..].find("\n  ${Else}\n").unwrap();
        assert!(otherwise < before.find("--stop-core'").unwrap());
        let undo = &hooks[hooks.find("Function un.TonariusNvidiaUndo").unwrap()..];
        assert!(undo.find("${AndIf} $TonariusLocalOurs <> 1\n    Return").unwrap() < undo.find("--nvidia-undo'").unwrap());
        // What the cases build, a stand-in under Tonarius's names, runs nowhere else.
        for opens in ["Function .onInit", "Function un.onInit"] {
            let init = block(&nsi, opens);
            assert!(init[3].trim() == "!ifdef TONARIUS_CASES" && init[4].contains("GITHUB_ACTIONS"), "{init:?}");
        }
        assert!(!include_str!("../../../scripts/build-windows.ps1").contains("TONARIUS_CASES"));
    }

    /// The data goes only after all that could still write it or start from it,
    /// and where the person's things are is known; the program, with which the
    /// uninstaller goes too, after the data.
    #[test]
    fn the_uninstaller_deletes_data_last_but_for_the_program() {
        let nsi = include_str!("../../windows/installer.nsi").replace("\r\n", "\n");
        let data = include_str!("../../windows/uninstall.nsh").replace("\r\n", "\n");
        let uninstall = block(&nsi, "Section Uninstall").join("\n");
        let steps = [
            "Call un.TonariusCheckIfRunning",
            "!insertmacro NSIS_HOOK_PREUNINSTALL",
            "Call un.TonariusNvidiaUndo",
            "Call un.TonariusClean",
            "!insertmacro TonariusRemoveFile \"un.\" \"$INSTDIR\\${MAINBINARYNAME}.exe\"",
            // A program that stays can be uninstalled again.
            "Call un.TonariusSeeProgram\n  ${IfThen} $TonariusProgramStays = 1 ${|} Goto unfinished ${|}",
            "!insertmacro TonariusRemoveFile \"un.\" \"$INSTDIR\\uninstall.exe\"",
            "DeleteRegKey HKCU",
            "!insertmacro NSIS_HOOK_POSTUNINSTALL",
            "unfinished:",
        ];
        let at: Vec<_> = steps.iter().map(|step| uninstall.find(step).unwrap_or_else(|| panic!("no {step}"))).collect();
        assert!(at.is_sorted(), "{at:?}");

        let clean = block(&data, "Function un.TonariusClean").join("\n");
        let steps = [
            "${If} $UpdateMode = 1\n    Return",
            "Call un.TonariusDataRoot\n  StrCpy $R1 $TonariusDataDir\n  Call un.TonariusSameText",
            "$TonariusCoreStopped <> 1",
            "$TonariusAppClosed <> 1",
            "$TonariusPlacesTold <> 1",
            "Call un.TonariusHoldExe",
            "Call un.TonariusCoreRuns",
            "StrCpy $TonariusKind core",
            "${IfNot} ${Silent}",
            "StrCpy $TonariusKind remade",
            "${If} $TonariusBox = 1",
            "StrCpy $TonariusKind asked",
            "StrCpy $TonariusKind says",
            "CloseHandle",
        ];
        let at: Vec<_> = steps.iter().map(|step| clean.find(step).unwrap_or_else(|| panic!("no {step}"))).collect();
        assert!(at.is_sorted(), "{at:?}");
        // Only a name of the list, and none that is held.
        let take = block(&data, "Function un.TonariusTakeKind").join("\n");
        let (kind, held) = (take.find("${If} $R3 == $TonariusKind").unwrap(), take.find("Call un.TonariusIsHeld").unwrap());
        assert!(kind < held && held < take.find("Call un.TonariusTakeName").unwrap());
        // Only what the exe told to be Tonarius's own, and in one place.
        let name = block(&data, "Function un.TonariusTakeName").join("\n");
        let (told, own) = (name.find("${If} $R1 == \"O\"").unwrap(), name.find("${If} $R2 = 1\n").unwrap());
        assert!(told < own && own < name.find("!insertmacro TonariusRemove").unwrap());
        assert_eq!(data.matches("!insertmacro TonariusRemove ").count(), 1);
        // The box starts unticked: nothing else sets it.
        assert_eq!(data.matches("StrCpy $TonariusBox 1").count(), 1);
        assert!(block(&data, "Function un.TonariusAskLeave").join("\n").contains("${IfThen} $0 = 1 ${|} StrCpy $TonariusBox 1 ${|}"));
    }

    /// The setup starts Tonarius again after an update (`/R`) from the end of
    /// its install section, never from .onInstSuccess: with the window an
    /// update's `/P` gives it, that callback runs inside a message the
    /// install thread sends the window, where COM refuses the call to the
    /// shell (RPC_E_CANTCALLOUT_ININPUTSYNCCALL), and Tonarius would be started as the setup's child instead, in
    /// the updating Tonarius's environment.
    #[test]
    fn the_restart_after_an_update_is_asked_of_the_shell_from_the_install_section() {
        let nsi = include_str!("../../windows/installer.nsi");
        let calls = |lines: &[&str]| lines.iter().filter(|l| l.trim() == "Call TonariusRunAsUser").count();
        let install = block(nsi, "Section Install");
        assert!(!install.is_empty(), "installer.nsi has no Section Install");
        assert_eq!(calls(&install), 1, "the install section starts Tonarius again once");
        let restart = install.iter().position(|l| l.contains(r#"${GetOptions} $CmdHead "/R""#)).expect("the install section reads /R");
        assert!(install[restart..].iter().any(|l| l.trim() == "Call TonariusRunAsUser"), "the restart follows the /R check");
        assert_eq!(calls(&block(nsi, "Function .onInstSuccess")), 0, ".onInstSuccess may not ask the shell");
    }

    /// The setup's refusal of an update with no install of Tonarius's names to
    /// update is made in .onInit, which runs before any section: nothing
    /// written, no folder made, no setup's mutex taken before it.
    #[test]
    fn the_refusals_come_before_anything_is_changed() {
        let nsi = include_str!("../../windows/installer.nsi");
        let init = block(nsi, "Function .onInit");
        assert!(!init.is_empty(), "installer.nsi has no .onInit");
        let refusal = init.iter().position(|l| l.trim() == "!insertmacro TonariusRefuse").expect("the refusal is in .onInit");
        for (what, needle) in [("the update's record", "${UNINSTKEY}"), ("the exe", "${MAINBINARYNAME}.exe")] {
            assert!(init[..refusal].iter().any(|l| l.contains(needle)), "{what} is checked before the refusal");
        }
        let changes = [
            "SetOutPath",
            "Write",
            "Delete",
            "RMDir",
            "CreateDirectory",
            "CopyFiles",
            "Rename",
            "Exec",
            "CreateMutex",
            "Call TonariusOneSetupAtATime",
        ];
        for line in &init {
            assert!(!changes.iter().any(|c| line.trim_start().starts_with(c)), ".onInit changes something: {line}");
        }
    }

    #[test]
    fn setup_refuses_elevation_before_installing() {
        let init = block(include_str!("../../windows/installer.nsi"), "Function .onInit");
        let at = init.iter().position(|line| line.trim() == "Call TonariusElevation").expect("setup checks its own token");
        assert_eq!(init[at - 1].trim(), r#"Push """#);
        assert_eq!(init[at + 1].trim(), "Pop $0");
        assert_eq!(init[at + 2].trim(), r#"${If} $0 != "0""#);
        assert_eq!(init[at + 4].trim(), "!insertmacro TonariusRefuse");
    }

    /// The updating Tonarius stopped its sessions before it ran the setup, so
    /// every refusal of an update starts Tonarius again, or says to: the shell is
    /// asked as after an update that went through, for an exe that reads as
    /// Tonarius's alone.
    #[test]
    fn an_update_that_is_refused_starts_tonarius_again() {
        let hooks = include_str!("../../windows/hooks.nsh").replace("\r\n", "\n");
        assert!(hooks.contains("!macro TonariusRefuse\n  Call TonariusStartAgain\n"));
        let nsi = include_str!("../../windows/installer.nsi");
        // NSIS's own way out too, once in all, and never beside a Tonarius that
        // was not closed.
        let failed = block(nsi, "Function .onInstFailed").join("\n");
        let unless = failed
            .find("${If} $UpdateMode <> 1\n  ${OrIf} $TonariusStartTried = 1\n  ${OrIf} $TonariusAppClosed <> 1\n    Return")
            .unwrap();
        assert!(unless < failed.find("Call TonariusStartAgain").unwrap());
        let again = block(nsi, "Function TonariusStartAgain").join("\n");
        assert!(again.contains("StrCpy $TonariusStartTried 1"));
        let at = |what: &str| again.find(what).unwrap_or_else(|| panic!("no {what}"));
        assert!(at("${IfThen} $UpdateMode <> 1 ${|} Return ${|}") < at("Call TonariusHasMainBinary"));
        assert!(at("Call TonariusHasMainBinary") < at("Call TonariusExeVersionStrings"));
        assert!(at("Call TonariusExeVersionStrings") < at("Call TonariusRunAsUser"));
        assert!(at("Call TonariusRunAsUser") < at("Start Tonarius again to get your sessions back"));
        // But not of a Tonarius that is not there.
        assert!(again.contains("${ElseIf} $TonariusNoneInstalled <> 1\n    StrCpy $R9 \"$R9 Start Tonarius again"));
        let init = block(nsi, "Function .onInit").join("\n");
        assert_eq!(nsi.matches("StrCpy $TonariusNoneInstalled 1").count(), 1);
        assert!(init.contains("Nothing was changed.\"\n      StrCpy $TonariusNoneInstalled 1"));
    }

    /// A partial install is never taken for a whole one: NSIS only raises its error
    /// flag for a file it could not write or a registry value it could not
    /// set, so the install section clears the flag before Tonarius's files and
    /// before the install's record, and stops (`TonariusRefuse`) where it is
    /// raised after either, before the restart.
    #[test]
    fn a_partial_install_stops_before_the_restart() {
        let nsi = include_str!("../../windows/installer.nsi");
        let install = block(nsi, "Section Install");
        let at = |what: &str| install.iter().position(|l| l.contains(what)).unwrap_or_else(|| panic!("the install section has no {what}"));
        let all = |what: &str| install.iter().enumerate().filter(|(_, l)| l.trim() == what).map(|(i, _)| i).collect::<Vec<_>>();
        let (clears, checks, refusals) = (all("ClearErrors"), all("${If} ${Errors}"), all("!insertmacro TonariusRefuse"));
        let checked_between =
            |from: usize, to: usize| checks.iter().any(|&c| from < c && c < to && refusals.iter().any(|&r| c < r && r < c + 4));
        let exe = at(r#"File "/oname=${MAINBINARYNAME}.exe""#);
        let (uninstaller, read, record) =
            (at("WriteUninstaller"), at(r#"ReadRegStr $R0 SHCTX "${PRODUCTKEY}""#), at(r#"WriteRegStr SHCTX "${PRODUCTKEY}" """#));
        let (last_value, restart) = (at(r#""NoRepair""#), at("Call TonariusRunAsUser"));
        assert!(clears.iter().any(|&c| c < exe), "the flag is cleared before Tonarius's files");
        assert!(checked_between(uninstaller, read), "a file not written stops the setup");
        assert!(clears.iter().any(|&c| read < c && c < record), "the flag the record's reads raise is cleared before its writes");
        assert!(checked_between(last_value, restart), "a record not written stops the setup before the restart");
    }
}
