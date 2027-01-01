; Tonarius's installer, made without Tauri's bundler (scripts/build-windows.ps1
; -Installer), from Tauri's NSIS template: per user into
; %LOCALAPPDATA%\Tonarius (or wherever the last install went), its uninstall
; key and install-location key in HKCU, the Start-menu shortcut with the
; AUMID toasts go out under, and the command line Tonarius's updater passes,
; `/P /UPDATE /R /ARGS ...` (docs/architecture/desktop-services.md,
; "Installer"). Its names are Tonarius's identifier's, not those Tauri's
; template would give. Tonarius's own steps, the folder's DACL and the
; core's stop, are hooks.nsh's, as in Tauri's, and so is the NVIDIA
; profile's removal after the running check.
;
; What the build passes (makensis -D...):
;   VERSION            x.y.z, or x.y.z-pre (semver, as Cargo.toml has it)
;   VIVERSION          x.y.z.0, the numeric version Windows' version
;                      resource takes
;   MAINBINARYSRCPATH  the exe cargo built, installed as tonarius.exe
;   NOTICES            THIRD-PARTY-NOTICES.txt, installed beside it
;   INSTALLERICON      icons/icon.ico
;   OUTFILE            the setup to write
;
; Adapted from Tauri's NSIS template: tauri-bundler 2.10.5,
; crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi of
; https://github.com/tauri-apps/tauri, Copyright (c) 2017 - Present Tauri
; Apps Contributors, MIT OR Apache-2.0 (third-party-licenses/installer/
; tauri-nsis-template, and the installed THIRD-PARTY-NOTICES.txt). Taken
; from it, some of it word for word: the pages, .onInit's choice of the
; folder, the install and uninstall sections, the macros that set a
; shortcut's AUMID, test its target, unpin it and clear the AUMID's lists,
; the Restart Manager check (CheckIfAppIsRunning there) and the restart
; after an update (its .onInstSuccess). What was changed, as the Apache License asks a modified
; file to say, is listed here.
;
; Left out from Tauri's: the WebView2 bootstrap (no WebView), the
; page offering to uninstall a previous version first (an install always
; goes in place, as an update does), WiX migration (Tonarius ships no
; MSI), file associations and deep links (none), and its helper DLL: the
; version compare and string replace it did are plain NSIS here, and its
; de-elevated start (RunAsUser) is `TonariusRunAsUser`, through the System
; plug-in. Tonarius's: the `/ARGS` tail handed on as it stands
; (`SplitCmdLine`), where the template read it with ${GetOptions}, which
; takes the quotes off a tail that opens and ends with a quoted argument;
; and that restart started from the end of the install section rather than
; from .onInstSuccess, where a setup with a window cannot ask the shell.
; Setup also refuses an elevated token before the install section.
; The uninstaller's pages before and after its progress, and what it takes
; of the data, are uninstall.nsh's.

Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID lzma

!ifndef VERSION | VIVERSION | MAINBINARYSRCPATH | NOTICES | INSTALLERICON | OUTFILE
  !error "pass VERSION, VIVERSION, MAINBINARYSRCPATH, NOTICES, INSTALLERICON and OUTFILE"
!endif
; The setup reads its command line into a string of NSIS_MAX_STRLEN units,
; and Tonarius's updater sizes the restart's arguments to 1024
; (desktop/updater.rs SETUP_CMDLINE_MAX): a makensis with shorter strings
; would cut them.
!if ${NSIS_MAX_STRLEN} < 1024
  !error "this setup needs a makensis whose NSIS_MAX_STRLEN is 1024 or more"
!endif

!include MUI2.nsh
!include nsDialogs.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include WordFunc.nsh
!include x64.nsh
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "Win\RestartManager.nsh"

; The names Tonarius goes by (identity.rs). The exe's may not end in -core,
; which the core's copy of the exe adds (corelink.rs `core_exe`). LOCALDIR is
; where Tonarius falls back to for its data where the exe's folder cannot hold
; it (paths.rs `APP_DIR`): not the identifier, which Windows, reading no case in
; a name, takes for DEFAULTINSTALLDIR.
!define PRODUCTNAME "Tonarius"
!define MANUFACTURER "tonarius"
!define BUNDLEID "tonarius"
!define MAINBINARYNAME "tonarius"
!define DEFAULTINSTALLDIR "Tonarius"
!define LOCALDIR "tonarius-data"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${BUNDLEID}"
; Where the last install went (its default value) and the installer's
; language.
!define PRODUCTKEY "Software\${BUNDLEID}"

Var PassiveMode
Var UpdateMode
Var NoShortcutMode
; The starting folder when Setup chose it. Empty when /D= supplied it.
Var TonariusAutomaticDir
; 1 when Setup created the new default itself.
Var TonariusCreatedInstallDir
; $CMDLINE up to the updater's " /ARGS", and what follows it (SplitCmdLine).
Var CmdHead
Var RestartArgs
; 1 when $CMDLINE filled its string, and so may have been cut: the restart
; then gets no arguments rather than some of them.
Var ArgsCut
; What TonariusRunAsUser starts Tonarius with.
Var RunArgs
; 1 where an update found no installed Tonarius: there is none to start again.
Var TonariusNoneInstalled

!include "hooks.nsh"
!include "version.nsh"

Name "${PRODUCTNAME}"
BrandingText " "
OutFile "${OUTFILE}"
; Not the install folder: .onInit tells a /D= from this and picks the folder.
!define PLACEHOLDER_INSTALL_DIR "placeholder\${PRODUCTNAME}"
InstallDir "${PLACEHOLDER_INSTALL_DIR}"
; Per user.
RequestExecutionLevel user

VIProductVersion "${VIVERSION}"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME}"
VIAddVersionKey "LegalCopyright" ""
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define MUI_ICON "${INSTALLERICON}"
!define MUI_UNICON "${INSTALLERICON}"
; Where the installer's language is kept, as Tauri's keeps it.
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${PRODUCTKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

; Installer pages. Passive mode (/P, the updater's) shows only the progress.
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose an empty folder or the folder of your existing Tonarius installation."
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
; The details stay up after the install, for whoever has to tell what failed.
!define MUI_FINISHPAGE_NOAUTOCLOSE
; The readme box is the desktop shortcut's.
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(createDesktop)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunMainBinary
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

; Uninstaller pages.
UninstPage custom un.TonariusAskPage un.TonariusAskLeave
!insertmacro MUI_UNPAGE_INSTFILES
UninstPage custom un.TonariusStaysPage

!insertmacro MUI_LANGUAGE "English"
LangString createDesktop ${LANG_ENGLISH} "Create desktop shortcut"
LangString appRunning ${LANG_ENGLISH} "${PRODUCTNAME} is running. Close it first, then try again."
LangString appRunningOkKill ${LANG_ENGLISH} "${PRODUCTNAME} is running.$\nClick OK to close it."
LangString failedToKillApp ${LANG_ENGLISH} "Could not close ${PRODUCTNAME}. Close it yourself, then try again."
LangString notRestarted ${LANG_ENGLISH} "${PRODUCTNAME} was not started again: it could not be started without administrator rights, or whether it would be could not be told. Start it from the Start menu."
LangString argsCut ${LANG_ENGLISH} "${PRODUCTNAME} is started again without the arguments it ran with: they were too long for this setup's command line."
LangString noPermissionToCloseApp ${LANG_ENGLISH} "${PRODUCTNAME} is running as another user or as administrator, and this setup may not close it. Close it yourself, then try again."

; After the pages, whose header it sets.
!include "uninstall.nsh"

; The shell and registry views of a per-user, 64-bit install.
!macro SetContext
  SetShellVarContext current
  ${If} ${RunningX64}
    SetRegView 64
  ${EndIf}
!macroend

; Stops a running Tonarius before its exe is replaced, through the Restart
; Manager: asked first in the full UI, done at once when silent or passive
; (the updater's Tonarius has exited by then, or is about to). The core runs
; from a copy under core\, so this never meets it; hooks.nsh stops it on
; uninstall. $TonariusAppClosed is 1 only where the Restart Manager answered that
; nothing has the exe open, or closed what had it: what may run after the
; window is gone (the NVIDIA undo, hooks.nsh) waits for that.
!macro TonariusCheckIfRunningFunction UN
Function ${UN}TonariusCheckIfRunning
  Push $0
  Push $1
  Push $2
  Push $3
  Push $R0
  StrCpy $TonariusAppClosed 0
  !insertmacro RestartManager_StartSession $R0
  ${If} $R0 == ""
    Goto done
  ${EndIf}
  !insertmacro RestartManager_RegisterFile $R0 "$INSTDIR\${MAINBINARYNAME}.exe"
  ${If} $0 <> 0
    Goto end_session
  ${EndIf}
  System::Call 'RSTRTMGR::RmGetList(p R0, *i .r1, *i .r2, p 0, *i .r3) i .r0'
  ; 0: nothing has the exe open. 234, ERROR_MORE_DATA: something has it open.
  ${If} $0 = 0
    StrCpy $TonariusAppClosed 1
    Goto end_session
  ${EndIf}
  ${If} $0 <> 234
    Goto end_session
  ${EndIf}
  IntOp $0 $3 & ${RmRebootReasonPermissionDenied}
  ${If} $0 <> 0
    StrCpy $1 "$(noPermissionToCloseApp)"
    Goto refuse
  ${EndIf}
  ${IfNot} ${Silent}
  ${AndIf} $PassiveMode <> 1
    MessageBox MB_OKCANCEL "$(appRunningOkKill)" IDOK kill
    StrCpy $1 "$(appRunning)"
    Goto refuse
  ${EndIf}
  kill:
  ; A passive update runs here with no question asked, and RmForceShutdown
  ; ends Tonarius whatever it holds: the native window writes its chat list, theme
  ; and place before it starts this setup (native/desktop.rs `install_with`),
  ; and nothing here waits for it.
  System::Call 'RSTRTMGR::RmShutdown(p R0, i ${RmForceShutdown}, p 0) i .r0'
  ${If} $0 = 0
    StrCpy $TonariusAppClosed 1
    Goto end_session
  ${EndIf}
  StrCpy $1 "$(failedToKillApp)"
  refuse:
  !insertmacro RestartManager_EndSession $R0
  ${If} ${Silent}
    ; A silent run's caller reads the console, if it has one.
    System::Call 'kernel32::AttachConsole(i -1) i .r0'
    ${If} $0 <> 0
      System::Call 'kernel32::GetStdHandle(i -11) i .r0'
      FileWrite $0 "$1$\n"
    ${EndIf}
  ${EndIf}
  SetErrorLevel 2
  Abort "$1"
  end_session:
  !insertmacro RestartManager_EndSession $R0
  done:
  Pop $R0
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro TonariusCheckIfRunningFunction ""
!insertmacro TonariusCheckIfRunningFunction "un."

; Pushes whether the process `pid` (empty: this setup) runs elevated, by
; its token's TokenElevation: 0 no, 1 yes, empty when that cannot be read.
; An administrator's token with UAC off counts as elevated.
Function TonariusElevation
  Exch $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  StrCpy $5 ""
  ${If} $0 == ""
    System::Call 'kernel32::GetCurrentProcess() p .r1'
  ${Else}
    ; PROCESS_QUERY_LIMITED_INFORMATION
    System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r0) p .r1'
  ${EndIf}
  ${If} $1 P<> 0
    ; TOKEN_QUERY
    System::Call 'advapi32::OpenProcessToken(p r1, i 8, *p .r2) i .r3'
    ${If} $3 <> 0
      ; TokenElevation (20): a TOKEN_ELEVATION, one DWORD.
      System::Call 'advapi32::GetTokenInformation(p r2, i 20, *i .r4, i 4, *i .r6) i .r3'
      ${If} $3 <> 0
        ${If} $4 = 0
          StrCpy $5 0
        ${Else}
          StrCpy $5 1
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::CloseHandle(p r2)'
    ${EndIf}
    ; Not this process's own pseudo-handle.
    ${If} $0 != ""
      System::Call 'kernel32::CloseHandle(p r1)'
    ${EndIf}
  ${EndIf}
  StrCpy $0 $5
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Pushes 2 where this process is the elevated half of a split administrator's
; token (TokenElevationTypeFull): the account's ordinary programs then have
; fewer rights, and are what Tonarius runs as. Also where that cannot be read. 1
; for an elevated token where the account has no other (UAC off, the built-in
; Administrator, SYSTEM): Setup refuses there, as Tonarius would start no session
; (elevation.rs), but a Tonarius from before UAC was turned off must be able to go.
; 0 for an ordinary one.
Function un.TonariusTokenRights
  Push $0
  Push $1
  Push $2
  Push $3
  StrCpy $0 ""
  StrCpy $3 ""
  ; This process's pseudo-handle, TOKEN_QUERY; TokenElevationType (18).
  System::Call 'advapi32::OpenProcessToken(p -1, i 8, *p .r1) i .r2'
  ${If} $2 <> 0
    System::Call 'advapi32::GetTokenInformation(p r1, i 18, *i .r0, i 4, *i .r2) i .r2'
    ${IfThen} $2 = 0 ${|} StrCpy $0 "" ${|}
    ; TokenElevation (20).
    System::Call 'advapi32::GetTokenInformation(p r1, i 20, *i .r3, i 4, *i .r2) i .r2'
    ${IfThen} $2 = 0 ${|} StrCpy $3 "" ${|}
    System::Call 'kernel32::CloseHandle(p r1)'
  ${EndIf}
  !ifdef TONARIUS_CASES
    ${GetOptions} $CMDLINE "/TOKENTYPE=" $1
    ${IfNot} ${Errors}
      StrCpy $0 $1
    ${EndIf}
  !endif
  ; TokenElevationTypeLimited, TokenElevationTypeDefault.
  ${If} $0 == 3
    StrCpy $0 0
  ${ElseIf} $0 == 1
  ${AndIf} $3 != ""
    ${IfThen} $3 = 0 ${|} StrCpy $0 0 ${|}
  ${Else}
    StrCpy $0 2
  ${EndIf}
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Gives a shortcut the AUMID Windows matches toasts and the taskbar by.
!macro SetLnkAppUserModelId SHORTCUT
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${SHORTCUT}", ${STGM_READWRITE})'
      ${IUnknown::QueryInterface} $0 '("${IID_IPropertyStore}",.r2)'
      ${If} $2 P<> 0
        System::Call 'Oleaut32::SysAllocString(w "${BUNDLEID}") i.r3'
        System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r4'
        System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_BSTR},,&i4 $3)p.r5'
        ${IPropertyStore::SetValue} $2 '($4,$5)'
        System::Call 'Oleaut32::SysFreeString($3)'
        System::Free $4
        System::Free $5
        ${IPropertyStore::Commit} $2 ""
        ${IUnknown::Release} $2 ""
        ${IPersistFile::Save} $1 '("${SHORTCUT}",1)'
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; Pushes 1 when the shortcut points at the exe in $INSTDIR, by whatever path
; leads there, 0 otherwise; uses $0-$3 and $R0-$R2.
!macro IsOurShortcut SHORTCUT
  StrCpy $3 0
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      ${IPersistFile::Load} $1 '("${SHORTCUT}", ${STGM_READ})'
      System::Alloc 520
      Pop $2
      ; 0x4, SLGP_RAWPATH: the path as stored, not resolved.
      ${IShellLink::GetPath} $0 '(.r2, 260, 0, 0x4)'
      ${GetParent} "$2" $R0
      ${If} $2 == "$R0\${MAINBINARYNAME}.exe"
        StrCpy $R1 $INSTDIR
        Call un.TonariusSameFolder
        StrCpy $3 $R2
      ${EndIf}
      System::Free $2
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
  Push $3
!macroend

; Takes a shortcut off the Start menu's and the taskbar's pins.
!macro UnpinShortcut SHORTCUT
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_StartMenuPin} ${IID_IStartMenuPinnedList} r0 ""
  ${If} $0 P<> 0
    System::Call 'SHELL32::SHCreateItemFromParsingName(ws, p0, g "${IID_IShellItem}", *p0r1)' "${SHORTCUT}"
    ${If} $1 P<> 0
      ${IStartMenuPinnedList::RemoveFromList} $0 '(r1)'
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
!macroend

; Clears the jump list and recent items kept under the AUMID.
!macro DeleteAppUserModelId
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_DestinationList} ${IID_ICustomDestinationList} r1 ""
  ${If} $1 P<> 0
    ${ICustomDestinationList::DeleteList} $1 '("${BUNDLEID}")'
    ${IUnknown::Release} $1 ""
  ${EndIf}
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ApplicationDestinations} ${IID_IApplicationDestinations} r1 ""
  ${If} $1 P<> 0
    ${IApplicationDestinations::SetAppID} $1 '("${BUNDLEID}")i.r0'
    ${If} $0 >= 0
      ${IApplicationDestinations::RemoveAllDestinations} $1 ''
    ${EndIf}
    ${IUnknown::Release} $1 ""
  ${EndIf}
!macroend

; Splits $CMDLINE at the updater's " /ARGS" (a word of its own, after the
; program's name): $CmdHead, the part before it, where the setup's own
; options are read, so that nothing in the tail is taken for one; and
; $RestartArgs, everything after it as it stands, Windows' quoting and all,
; for Tonarius's restart. ${GetOptions} would take the quotes off a tail that
; opens and ends with a quoted argument. No " /ARGS": all of it is the head.
Function SplitCmdLine
  Push $0
  Push $1
  Push $2
  Push $3
  StrCpy $CmdHead $CMDLINE
  StrCpy $RestartArgs ""
  StrLen $1 $CMDLINE
  ; Past the program's name: to its closing quote, or from the start when
  ; it is not quoted, as a name without a space needs not be.
  StrCpy $0 0
  StrCpy $2 $CMDLINE 1
  ${If} $2 == '"'
    StrCpy $0 1
    ${Do}
      ${If} $0 >= $1
        ${ExitDo}
      ${EndIf}
      StrCpy $2 $CMDLINE 1 $0
      IntOp $0 $0 + 1
      ${If} $2 == '"'
        ${ExitDo}
      ${EndIf}
    ${Loop}
  ${EndIf}
  ${Do}
    ${If} $0 >= $1
      ${ExitDo}
    ${EndIf}
    StrCpy $2 $CMDLINE 6 $0
    ${If} $2 == " /ARGS"
      IntOp $3 $0 + 6
      StrCpy $2 $CMDLINE 1 $3
      ${If} $2 == " "
      ${OrIf} $2 == ""
        StrCpy $CmdHead $CMDLINE $0
        IntOp $3 $3 + 1
        StrCpy $RestartArgs $CMDLINE "" $3
        ${ExitDo}
      ${EndIf}
    ${EndIf}
    IntOp $0 $0 + 1
  ${Loop}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Try the candidate in $4. Leave $R2 at 0 unless this is an eligible
; destination for an automatic install.
Function TonariusExistingInstallDir
  StrCpy $R2 0
  ${IfThen} $4 == "" ${|} Return ${|}
  StrCpy $INSTDIR $4
  Call TonariusPathProblem
  ${If} $R9 == ""
    Call TonariusHasAutomaticInstall
  ${EndIf}
FunctionEnd

Function TonariusSelectInstallDir
  ReadRegStr $4 SHCTX "${PRODUCTKEY}" ""
  Call TonariusExistingInstallDir
  ${If} $R2 = 1
    Return
  ${EndIf}

  ReadRegStr $4 SHCTX "${UNINSTKEY}" "InstallLocation"
  StrCpy $5 $4 1
  StrCpy $6 $4 1 -1
  ${If} $5 == '"'
  ${AndIf} $6 == '"'
    StrCpy $4 $4 -1 1
  ${EndIf}
  Call TonariusExistingInstallDir
  ${If} $R2 = 1
    Return
  ${EndIf}

  ; No install of Tonarius's: the data an uninstall kept, where the last one was.
  ReadRegStr $4 SHCTX "${PRODUCTKEY}" ""
  ${If} $4 != ""
    StrCpy $INSTDIR $4
    Call TonariusPathProblem
    ${If} $R9 == ""
      Call TonariusHoldsKeptData
      ${If} $R2 = 1
        Return
      ${EndIf}
    ${EndIf}
  ${EndIf}
  StrCpy $INSTDIR "$LOCALAPPDATA\${DEFAULTINSTALLDIR}"
FunctionEnd

Function .onInit
  ; The setup scripts/installer-cases.ps1 builds holds a stand-in for Tonarius: it
  ; runs only on a runner of GitHub's, or for the user the cases make there.
  !ifdef TONARIUS_CASES
    ReadEnvStr $0 GITHUB_ACTIONS
    System::Call 'advapi32::GetUserNameW(w .r1, *i ${NSIS_MAX_STRLEN})'
    ${If} $0 != "true"
    ${AndIf} $1 != "tonarius-cases"
      MessageBox MB_ICONSTOP|MB_OK "This setup is for Tonarius's installer cases only: it holds no Tonarius. Nothing was changed." /SD IDOK
      SetErrorLevel 3
      Abort
    ${EndIf}
  !endif
  Call SplitCmdLine
  ; NSIS copies the command line into a string of NSIS_MAX_STRLEN units, its
  ; NUL among them, and cuts the rest: one that fills it may have lost the
  ; end of its /ARGS tail.
  StrCpy $ArgsCut 0
  StrLen $0 $CMDLINE
  IntOp $1 ${NSIS_MAX_STRLEN} - 1
  ${If} $0 >= $1
    StrCpy $ArgsCut 1
    StrCpy $RestartArgs ""
  ${EndIf}
  ${GetOptions} $CmdHead "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ${GetOptions} $CmdHead "/NS" $NoShortcutMode
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}
  ${GetOptions} $CmdHead "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  !insertmacro SetContext
  ; NSIS has already set $INSTDIR when /D= was passed.
  ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
    Call TonariusSelectInstallDir
    StrCpy $TonariusAutomaticDir $INSTDIR
  ${EndIf}
  ; Refused before anything is changed. An update only over an install of
  ; these names in this folder, its record and exe there: not into a folder
  ; an uninstalled Tonarius's kept data left in PRODUCTKEY, nor where another
  ; app's updater runs it.
  StrCpy $R9 ""
  ${If} $UpdateMode = 1
    ReadRegStr $5 SHCTX "${UNINSTKEY}" "UninstallString"
    ${If} $5 == ""
    ${OrIfNot} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      StrCpy $R9 "This update to ${PRODUCTNAME} ${VERSION} found no installed ${PRODUCTNAME} in $INSTDIR to update. To install it, download the setup and run it yourself. Nothing was changed."
      StrCpy $TonariusNoneInstalled 1
    ${EndIf}
  ${EndIf}
  ${If} $R9 != ""
    !insertmacro TonariusRefuse
  ${EndIf}
  ; A user-level manifest does not drop the token of a manually elevated
  ; setup. Refuse before it can create Administrators-owned files.
  Push ""
  Call TonariusElevation
  Pop $0
  ${If} $0 != "0"
    StrCpy $R9 "Run Tonarius Setup as your ordinary Windows user. Setup cannot install with administrator rights or an unreadable access token."
    !insertmacro TonariusRefuse
  ${EndIf}
FunctionEnd

; An update (/UPDATE, the updater's) never puts an older Tonarius over the one
; installed here. The updater compares the release with the Tonarius that runs
; it, which may be an older copy elsewhere (a portable one) than the Tonarius
; this setup replaces; so the installed one is read here, before anything is
; changed, from what the install folder holds (`TonariusInstalledVersion`), and
; compared with this setup's by SemVer precedence (version.nsh): an older
; one is refused, the same one (a repair) goes ahead. Where only the
; installed numbers could be told, a pre-release of the same numbers is
; refused too: what is installed may be their release. Nothing installed,
; or nothing that reads: nothing refused.
Function TonariusRefuseDowngrade
  Push $0
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Call TonariusInstalledVersion
  StrCpy $R3 $R0
  ${If} $R3 == ""
    Goto done
  ${EndIf}
  ${If} $R1 = 1
    StrCpy $R1 "${VERSION}"
    Call TonariusSemverCompare
    ${If} $R2 = 1
      Goto refuse
    ${EndIf}
    Goto done
  ${EndIf}
  StrCpy $R0 "${VERSION}"
  Call TonariusSemverParts
  ${VersionCompare} $R3 $R0 $0
  ${If} $0 == 1
    Goto refuse
  ${EndIf}
  ${If} $0 == 0
  ${AndIf} $R1 != ""
    Goto refuse
  ${EndIf}
  Goto done
  refuse:
  StrCpy $R9 "A newer ${PRODUCTNAME} ($R3) is installed in $INSTDIR than this update (${VERSION}), which would replace it with an older one: the update was not installed."
  !insertmacro TonariusRefuse
  done:
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $0
FunctionEnd

; One setup at a time from its check of what is installed through the copy
; and the registry's record of it: two at once could each pass the check
; before either copied. A mutex in the session's namespace, waited on; one
; whose setup ended without letting go (a refusal, a crash) is ours at once
; (WAIT_ABANDONED). A setup still holding it after ten minutes, or a mutex
; this setup may not open (an elevated setup's), refuses this one.
Var TonariusSetupMutex
Function TonariusOneSetupAtATime
  Push $0
  Push $1
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\${BUNDLEID}-setup") p .r0 ?e'
  Pop $1
  ${If} $0 = 0
    StrCpy $R9 "Another ${PRODUCTNAME} setup is running, and this one cannot wait for it (error $1): run it again once the other is done."
    !insertmacro TonariusRefuse
  ${EndIf}
  System::Call 'kernel32::WaitForSingleObject(p r0, i 600000) i .r1'
  ; WAIT_OBJECT_0 or WAIT_ABANDONED.
  ${If} $1 <> 0
  ${AndIf} $1 <> 0x80
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCpy $R9 "Another ${PRODUCTNAME} setup has been running for ten minutes: run this one again once it is done."
    !insertmacro TonariusRefuse
  ${EndIf}
  StrCpy $TonariusSetupMutex $0
  Pop $1
  Pop $0
FunctionEnd

Function TonariusNextSetup
  System::Call 'kernel32::ReleaseMutex(p $TonariusSetupMutex)'
  System::Call 'kernel32::CloseHandle(p $TonariusSetupMutex)'
  StrCpy $TonariusSetupMutex 0
FunctionEnd

Section Install
  ; Before anything is changed, a running Tonarius stopped included, and one
  ; setup at a time from here through the registry's record.
  Call TonariusOneSetupAtATime
  ; SetOutPath creates directories even when a junction is on the path.
  ; Check here as well as on the directory page, which /P and /S skip.
  Call TonariusPathProblem
  ${If} $R9 != ""
    !insertmacro TonariusRefuse
  ${EndIf}
  Call TonariusInstallDirWasChosen
  ${If} $R2 = 0
    ; Only a successful creation here entitles Setup to claim an automatic
    ; destination. Inheritable ACL changes could affect an existing tree.
    System::Call 'kernel32::CreateDirectoryW(w d, p 0) i .R0'
    StrCpy $TonariusCreatedInstallDir $R0
  ${EndIf}
  SetOutPath $INSTDIR
  ${If} $UpdateMode = 1
    Call TonariusRefuseDowngrade
  ${EndIf}
  !insertmacro NSIS_HOOK_PREINSTALL

  ; A file NSIS could not write (one another program holds, its own
  ; Abort/Retry/Ignore answered Ignore) or a registry value it could not
  ; set only raises its error flag and the setup goes on: checked here, so
  ; that a partial install stops and says why (a box, unless silent; exit
  ; code 2).
  ; A link at one of their names would have them written where it leads.
  !insertmacro TonariusRemoveLink "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro TonariusRemoveLink "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  !insertmacro TonariusRemoveLink "$INSTDIR\uninstall.exe"
  ${If} $TonariusLeft != ""
    StrCpy $R9 "${PRODUCTNAME} was not installed: this could not be removed.$TonariusLeft"
    !insertmacro TonariusRefuse
  ${EndIf}
  ClearErrors
  File "/oname=${MAINBINARYNAME}.exe" "${MAINBINARYSRCPATH}"
  File "/oname=THIRD-PARTY-NOTICES.txt" "${NOTICES}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} ${Errors}
    StrCpy $R9 "${PRODUCTNAME} could not write all of its files to $INSTDIR (another program may hold one): it is not fully installed. Close what holds its files, then run this setup again."
    !insertmacro TonariusRefuse
  ${EndIf}

  Call TonariusLetGoInstallDir

  ; The folder Tonarius moves from: with its data in it, a setup finds it again
  ; (TonariusIsRecorded).
  ReadRegStr $R0 SHCTX "${PRODUCTKEY}" ""
  ${If} $R0 != ""
    StrCpy $R1 $INSTDIR
    Call TonariusSameFolder
    ${If} $R2 = 0
      WriteRegStr SHCTX "${PRODUCTKEY}\${TONARIUS_KEPT}" $R0 "${VERSION}"
    ${EndIf}
  ${EndIf}

  ClearErrors
  ; Where the next install and update go.
  WriteRegStr SHCTX "${PRODUCTKEY}" "" $INSTDIR
  WriteRegStr SHCTX "${UNINSTKEY}" "MainBinaryName" "${MAINBINARYNAME}.exe"

  ; Installed apps, Settings.
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayIcon" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr SHCTX "${UNINSTKEY}" "InstallLocation" "$\"$INSTDIR$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoModify" "1"
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoRepair" "1"
  ${If} ${Errors}
    StrCpy $R9 "${PRODUCTNAME}'s files are in $INSTDIR, but Windows' record of the install (its entry in Installed apps, and where the next update goes) could not be written. Run this setup again."
    !insertmacro TonariusRefuse
  ${EndIf}
  ; What this installed, in KB: not the folder, which is the data folder too.
  ; Only a figure for Installed apps: a size not read is no failure.
  ${GetSize} "$INSTDIR" "/M=${MAINBINARYNAME}.exe /S=0K /G=0" $0 $1 $2
  ${GetSize} "$INSTDIR" "/M=uninstall.exe /S=0K /G=0" $1 $2 $3
  IntOp $0 $0 + $1
  ${GetSize} "$INSTDIR" "/M=THIRD-PARTY-NOTICES.txt /S=0K /G=0" $1 $2 $3
  IntOp $0 $0 + $1
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD SHCTX "${UNINSTKEY}" "EstimatedSize" "$0"
  ; What is installed here and what the registry says of it agree now: the
  ; next setup may check it.
  Call TonariusNextSetup

  Call CreateStartMenuShortcut
  ; The finish page, which offers the desktop one, is skipped in these.
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Call CreateDesktopShortcut
  ${EndIf}

  !ifmacrodef NSIS_HOOK_POSTINSTALL
    !insertmacro NSIS_HOOK_POSTINSTALL
  !endif

  ${If} $PassiveMode = 1
    SetAutoClose true
  ${EndIf}

  ; /R, with /P or /S (the updater's): Tonarius starts again, with what /ARGS
  ; carries, the arguments the updating Tonarius ran with, as they stand. From
  ; here, not from .onInstSuccess as in Tauri's template: with a window
  ; (/P), that callback runs while the window handles a message the install
  ; thread sent it, where COM refuses any call to another process
  ; (RPC_E_CANTCALLOUT_ININPUTSYNCCALL), so the shell could never be asked
  ; and Tonarius always started as this setup's child, in the updating Tonarius's
  ; environment. This section runs on the install thread (silent, on the
  ; setup's only thread), where the call goes through.
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CmdHead "/R" $R0
    ${IfNot} ${Errors}
      ${If} $ArgsCut = 1
        DetailPrint "$(argsCut)"
      ${EndIf}
      StrCpy $RunArgs $RestartArgs
      Call TonariusRunAsUser
    ${EndIf}
  ${EndIf}
SectionEnd

; An update that is refused starts Tonarius again, which had stopped its sessions
; for it: with what the updater gave (/R, /ARGS), once the Tonarius that ran it has
; ended, and only an exe that is whole (its version resource is at its end).
; Adds to $R9 what came of it.
Var TonariusStarted
Var TonariusStartTried
Function TonariusStartAgain
  ${IfThen} $UpdateMode <> 1 ${|} Return ${|}
  StrCpy $TonariusStartTried 1
  Push $0
  Push $1
  Push $R0
  Push $R1
  Push $R2
  StrCpy $TonariusStarted 0
  ${GetOptions} $CmdHead "/R" $0
  ${IfNot} ${Errors}
    Call TonariusHasMainBinary
    ${If} $R2 = 1
      Call TonariusExeVersionStrings
      ${If} $R0 != ""
      ${AndIf} $R1 S== "${PRODUCTNAME}"
        ; A running exe opens for no writing. Ten seconds at most.
        ${For} $1 1 20
          ClearErrors
          FileOpen $0 "$INSTDIR\${MAINBINARYNAME}.exe" a
          ${IfNot} ${Errors}
            FileClose $0
            ${ExitFor}
          ${EndIf}
          Sleep 500
        ${Next}
        StrCpy $RunArgs $RestartArgs
        Call TonariusRunAsUser
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $TonariusStarted = 1
    StrCpy $R9 "$R9 Tonarius was started again."
  ${ElseIf} $TonariusNoneInstalled <> 1
    StrCpy $R9 "$R9 Start Tonarius again to get your sessions back."
  ${EndIf}
  ClearErrors
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd

; As the window of a setup that stopped is closed (at once when silent): by
; TonariusRefuse, which has started Tonarius again, or by NSIS itself, as when the
; person answers Abort to a file it could not write. A Tonarius this setup did not
; get closed, or cannot say it did, is not started a second time.
Function .onInstFailed
  ${If} $UpdateMode <> 1
  ${OrIf} $TonariusStartTried = 1
  ${OrIf} $TonariusAppClosed <> 1
    Return
  ${EndIf}
  StrCpy $R9 "The update was stopped before all of ${PRODUCTNAME} was installed: run its setup again."
  Call TonariusStartAgain
  ${If} $TonariusStarted <> 1
    MessageBox MB_ICONSTOP|MB_OK "$R9" /SD IDOK
  ${EndIf}
  Call TonariusTellCaller
FunctionEnd

; The finish page's Run box.
Function RunMainBinary
  StrCpy $RunArgs ""
  Call TonariusRunAsUser
FunctionEnd

; The shell objects TonariusRunAsUser goes through (shldisp.h, shobjidl.h,
; servprov.h), and the values it passes them.
!define TONARIUS_CLSID_ShellWindows "{9BA05972-F6A8-11CF-A442-00A0C90A8F39}"
!define TONARIUS_IID_IShellWindows "{85CB6900-4D95-11CF-960C-0080C7F4EE85}"
!define TONARIUS_IID_IServiceProvider "{6D5140C1-7436-11CE-8034-00AA006009FA}"
!define TONARIUS_SID_STopLevelBrowser "{4C96BE40-915C-11CF-99D3-00AA004AE837}"
!define TONARIUS_IID_IShellBrowser "{000214E2-0000-0000-C000-000000000046}"
!define TONARIUS_IID_IDispatch "{00020400-0000-0000-C000-000000000046}"
!define TONARIUS_IID_IShellFolderViewDual "{E7A1AF80-4D96-11CF-960C-0080C7F4EE85}"
!define TONARIUS_IID_IShellDispatch2 "{A4C6892C-3BA9-11D2-9DEA-00C04FB16162}"
!define TONARIUS_CLSCTX_LOCAL_SERVER 4
!define TONARIUS_SWC_DESKTOP 8
!define TONARIUS_SWFO_NEEDDISPATCH 1
!define TONARIUS_SVGIO_BACKGROUND 0
!define TONARIUS_VT_BSTR 8
!define TONARIUS_VT_I4 3
!define TONARIUS_SW_SHOWNORMAL 1

; Starts "$INSTDIR\${MAINBINARYNAME}.exe" $RunArgs as the desktop's own
; user, never elevated, with the environment the shell has rather than this
; setup's, which is the updating Tonarius's: what Tauri's template does through
; nsis_tauri_utils::RunAsUser. The desktop's shell (explorer) is asked to do
; the start itself: IShellWindows finds its desktop window, whose view
; hands out the shell's IShellDispatch2, and ShellExecute there runs in
; explorer, as explorer runs (Raymond Chen, "How can I launch an
; unelevated process from my elevated process and vice versa?", The Old
; New Thing, 2013-11-18). Each COM call goes through its vtable slot, on
; the 32-bit stub: ShellExecute's four VARIANTs are passed by value, 16
; bytes each, as four dwords (vt and its reserved words, then the value).
; The shell is asked only when its own token is not elevated
; (TonariusElevation on the process of the desktop window it found): an
; explorer run elevated, as with UAC off, would start Tonarius elevated too.
; Otherwise, or with no shell to ask (no explorer, a setup run under
; another desktop): started directly when this setup's token is not
; elevated, since it then runs as the desktop's user anyway. When the
; setup's is elevated, or either cannot be read, Tonarius is not started at
; all, and the details say so. Called only where COM may call another
; process: never while the setup's window handles a message another
; thread sent it (the install section's end says why).
Function TonariusRunAsUser
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R5
  Push $R6
  Push $R7
  Push $R8
  ; Started or not.
  StrCpy $9 0
  ; S_OK, or S_FALSE where this thread already had COM: either is undone.
  System::Call 'ole32::CoInitializeEx(p 0, i 2) i .r0'
  StrCpy $R8 $0
  System::Call 'ole32::CoCreateInstance(g "${TONARIUS_CLSID_ShellWindows}", p 0, i ${TONARIUS_CLSCTX_LOCAL_SERVER}, g "${TONARIUS_IID_IShellWindows}", *p .r1) i .r0'
  ${If} $0 = 0
    ; An empty VARIANT (VT_EMPTY, all zero) for both locations.
    System::Alloc 16
    Pop $2
    StrCpy $4 0
    ; IShellWindows::FindWindowSW, slot 15.
    System::Call '$1->15(p r2, p r2, i ${TONARIUS_SWC_DESKTOP}, *i .r3, i ${TONARIUS_SWFO_NEEDDISPATCH}, *p .r4) i .r0'
    System::Free $2
    ${If} $0 = 0
    ${AndIf} $4 P<> 0
      ; The shell's own token: it starts Tonarius as it runs. 0 is no window's
      ; process, which TonariusElevation cannot read.
      StrCpy $R7 0
      System::Call 'user32::GetWindowThreadProcessId(p r3, *i .R7) i .r0'
      ${If} $R7 = 0
        StrCpy $R7 ""
      ${Else}
        Push $R7
        Call TonariusElevation
        Pop $R7
      ${EndIf}
      ${If} $R7 == "0"
        System::Call '$4->0(g "${TONARIUS_IID_IServiceProvider}", *p .r5) i .r0'
      ${Else}
        StrCpy $0 1
      ${EndIf}
      ${If} $0 = 0
        ; IServiceProvider::QueryService, slot 3.
        System::Call '$5->3(g "${TONARIUS_SID_STopLevelBrowser}", g "${TONARIUS_IID_IShellBrowser}", *p .r6) i .r0'
        ${If} $0 = 0
          ; IShellBrowser::QueryActiveShellView, slot 15.
          System::Call '$6->15(*p .r7) i .r0'
          ${If} $0 = 0
            ; IShellView::GetItemObject, slot 15.
            System::Call '$7->15(i ${TONARIUS_SVGIO_BACKGROUND}, g "${TONARIUS_IID_IDispatch}", *p .r8) i .r0'
            ${If} $0 = 0
              System::Call '$8->0(g "${TONARIUS_IID_IShellFolderViewDual}", *p .R1) i .r0'
              ${If} $0 = 0
                ; IShellFolderViewDual::get_Application, slot 7.
                System::Call '$R1->7(*p .R2) i .r0'
                ${If} $0 = 0
                  System::Call '$R2->0(g "${TONARIUS_IID_IShellDispatch2}", *p .R3) i .r0'
                  ${If} $0 = 0
                    ; Through registers, not spelled into the call: a
                    ; path or an argument may hold what the call's syntax uses.
                    StrCpy $R7 "$INSTDIR\${MAINBINARYNAME}.exe"
                    System::Call 'oleaut32::SysAllocString(w R7) p .R4'
                    StrCpy $R7 $RunArgs
                    System::Call 'oleaut32::SysAllocString(w R7) p .R5'
                    StrCpy $R7 $INSTDIR
                    System::Call 'oleaut32::SysAllocString(w R7) p .R6'
                    StrCpy $R7 "open"
                    System::Call 'oleaut32::SysAllocString(w R7) p .r3'
                    ; IShellDispatch2::ShellExecute, slot 31: the file, then
                    ; the arguments, the folder and the verb as VT_BSTR, the
                    ; window's show state as VT_I4.
                    System::Call '$R3->31(p R4, i ${TONARIUS_VT_BSTR}, i 0, p R5, i 0, i ${TONARIUS_VT_BSTR}, i 0, p R6, i 0, i ${TONARIUS_VT_BSTR}, i 0, p r3, i 0, i ${TONARIUS_VT_I4}, i 0, i ${TONARIUS_SW_SHOWNORMAL}, i 0) i .r0'
                    ${If} $0 = 0
                      StrCpy $9 1
                    ${EndIf}
                    System::Call 'oleaut32::SysFreeString(p R4)'
                    System::Call 'oleaut32::SysFreeString(p R5)'
                    System::Call 'oleaut32::SysFreeString(p R6)'
                    System::Call 'oleaut32::SysFreeString(p r3)'
                    System::Call '$R3->2()'
                  ${EndIf}
                  System::Call '$R2->2()'
                ${EndIf}
                System::Call '$R1->2()'
              ${EndIf}
              System::Call '$8->2()'
            ${EndIf}
            System::Call '$7->2()'
          ${EndIf}
          System::Call '$6->2()'
        ${EndIf}
        System::Call '$5->2()'
      ${EndIf}
      System::Call '$4->2()'
    ${EndIf}
    System::Call '$1->2()'
  ${EndIf}
  ${If} $R8 >= 0
    System::Call 'ole32::CoUninitialize()'
  ${EndIf}
  ${If} $9 = 0
    Push ""
    Call TonariusElevation
    Pop $0
    ; The command line Exec takes is one NSIS string: one that fills it
    ; may have been cut, and Tonarius then starts without the arguments.
    StrCpy $1 '"$INSTDIR\${MAINBINARYNAME}.exe" $RunArgs'
    StrLen $2 $1
    IntOp $3 ${NSIS_MAX_STRLEN} - 1
    ${If} $2 >= $3
      DetailPrint "$(argsCut)"
      StrCpy $1 '"$INSTDIR\${MAINBINARYNAME}.exe"'
    ${EndIf}
    ${If} $0 == "0"
      ClearErrors
      Exec $1
      ${IfNot} ${Errors}
        StrCpy $9 1
      ${EndIf}
    ${Else}
      DetailPrint "$(notRestarted)"
    ${EndIf}
  ${EndIf}
  StrCpy $TonariusStarted $9
  Pop $R8
  Pop $R7
  Pop $R6
  Pop $R5
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
FunctionEnd

; Not on an update (the one there stays, pins and all), nor with /NS.
Function CreateStartMenuShortcut
  ${If} $UpdateMode = 1
  ${OrIf} $NoShortcutMode = 1
    Return
  ${EndIf}
  CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
FunctionEnd

Function CreateDesktopShortcut
  ${If} $UpdateMode = 1
  ${OrIf} $NoShortcutMode = 1
    Return
  ${EndIf}
  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
FunctionEnd

Function un.onInit
  ; The setup scripts/installer-cases.ps1 builds holds a stand-in for Tonarius: it
  ; runs only on a runner of GitHub's, or for the user the cases make there.
  !ifdef TONARIUS_CASES
    ReadEnvStr $0 GITHUB_ACTIONS
    System::Call 'advapi32::GetUserNameW(w .r1, *i ${NSIS_MAX_STRLEN})'
    ${If} $0 != "true"
    ${AndIf} $1 != "tonarius-cases"
      MessageBox MB_ICONSTOP|MB_OK "This setup is for Tonarius's installer cases only: it holds no Tonarius. Nothing was changed." /SD IDOK
      SetErrorLevel 3
      Abort
    ${EndIf}
  !endif
  !insertmacro SetContext
  !insertmacro MUI_UNGETLANGUAGE
  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
  ; Beside an ordinary token, administrator rights make folders
  ; look writable that are not to Tonarius, so where it keeps its data would be
  ; misjudged, and the registry and the profile may be another user's.
  Call un.TonariusTokenRights
  Pop $0
  StrCpy $R9 ""
  ${If} $0 = 2
    StrCpy $R9 "Uninstall Tonarius as the ordinary Windows user who installed it: with administrator rights, or an unreadable access token, the uninstaller cannot tell where this Tonarius keeps its data. Nothing was removed."
  ${ElseIf} $0 = 1
    ; With rights to every user's folder: only the Tonarius this account installed.
    Call un.TonariusEntryIsThisFolder
    ${If} $R2 = 0
      StrCpy $R9 "Nothing was removed: this Windows account runs everything with administrator rights, and the Tonarius in $INSTDIR is not the one in its Installed apps. Uninstall it from the ordinary Windows account that installed it. If that was this account, turn User Account Control on and restart Windows first."
    ${EndIf}
  ${EndIf}
  ${If} $R9 != ""
    Call un.TonariusSay
    SetErrorLevel 2
    Abort
  ${EndIf}
  Call un.TonariusCheckInstallDir
FunctionEnd

Function un.SkipIfPassive
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
FunctionEnd

Section Uninstall
  ; Before anything is closed or removed: what the person may cancel for.
  Call un.TonariusHooksLeft
  ; The window first, then the core: a window still open could start a core
  ; again after the core's stop, and either could write Tonarius's NVIDIA profile
  ; while the undo runs. (Tauri's template stops the app after its hook.)
  Call un.TonariusCheckIfRunning
  !insertmacro NSIS_HOOK_PREUNINSTALL
  Call un.TonariusNvidiaUndo
  Call un.TonariusClean

  ; The program last: with it goes the way to run this again.
  !insertmacro TonariusRemoveFile "un." "$INSTDIR\${MAINBINARYNAME}.exe"
  Call un.TonariusSeeProgram
  ${IfThen} $TonariusProgramStays = 1 ${|} Goto unfinished ${|}
  !insertmacro TonariusRemoveFile "un." "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  !insertmacro TonariusRemoveFile "un." "$INSTDIR\uninstall.exe"

  ; Asked now, not at the start: a setup may have run while this one waited
  ; for a core or an answer. The folder is still there to compare names by.
  Call un.TonariusReadWhatIsOurs

  ; An update keeps the shortcuts, their pins and the AUMID's lists.
  ${If} $UpdateMode <> 1
    ${If} $TonariusEntryIsOurs = 1
      !insertmacro DeleteAppUserModelId
    ${EndIf}
    !insertmacro IsOurShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    !insertmacro IsOurShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}

  ; One entry, one record of the folder, one AUMID and one RunOnce value for
  ; every copy of Tonarius: only what names this one goes (un.TonariusReadWhatIsOurs).
  ${If} $TonariusEntryIsOurs = 1
    DeleteRegKey HKCU "${UNINSTKEY}"
  ${EndIf}
  ; A restart Tonarius asked for (power/machine.rs `run_once`) would start an
  ; exe no longer there.
  ${If} $UpdateMode <> 1
  ${AndIf} $TonariusRunOnceIsOurs = 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\RunOnce" "${BUNDLEID}"
  ${EndIf}

  !insertmacro NSIS_HOOK_POSTUNINSTALL

  ; While data stays in the folder, so does what a setup finds it again by
  ; (TonariusIsRecorded). With none left the record goes too.
  ${If} $UpdateMode <> 1
    Call un.TonariusDataStays
    ${If} $R2 = 1
      WriteRegStr SHCTX "${PRODUCTKEY}\${TONARIUS_KEPT}" $INSTDIR "${VERSION}"
    ${Else}
      DeleteRegValue SHCTX "${PRODUCTKEY}\${TONARIUS_KEPT}" $INSTDIR
      DeleteRegKey /ifempty SHCTX "${PRODUCTKEY}\${TONARIUS_KEPT}"
      Call un.TonariusReadWhatIsOurs
      ${If} $TonariusRecordIsOurs = 1
        DeleteRegValue SHCTX "${PRODUCTKEY}" ""
        DeleteRegValue SHCTX "${PRODUCTKEY}" "Installer Language"
        DeleteRegKey /ifempty SHCTX "${PRODUCTKEY}"
      ${EndIf}
    ${EndIf}
  ${EndIf}
  StrCpy $R0 $INSTDIR
  Call un.TonariusRemoveEmptyDir
  ${If} $TonariusDataDir != ""
  ${AndIf} $TonariusDataDir != $INSTDIR
  ${AndIfNot} ${Silent}
  ${AndIf} $UpdateMode <> 1
    StrCpy $R0 $TonariusDataDir
    Call un.TonariusRemoveEmptyDir
  ${EndIf}

  ; What stayed: on the last page, and to a silent run's caller.
  unfinished:
  StrCpy $0 "Tonarius is uninstalled."
  ${If} $TonariusProgramStays = 1
    StrCpy $0 "${TONARIUS_UNFINISHED_TITLE}. ${TONARIUS_UNFINISHED_SUBTITLE}"
    SetErrorLevel 2
  ${EndIf}
  ${If} ${Silent}
  ${AndIf} $UpdateMode <> 1
    StrCpy $R9 $0
    Call un.TonariusTellCaller
    StrCpy $TonariusStaysList 0
    Call un.TonariusTellStays
  ${ElseIf} $PassiveMode <> 1
  ${AndIf} $UpdateMode <> 1
    SetAutoClose true
  ${ElseIf} $TonariusLeft != ""
    StrCpy $R9 "$0 Left as it is:$TonariusLeft$TonariusLeftMore"
    Call un.TonariusSay
  ${EndIf}

  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd
