; Tonarius's own steps, which installer.nsi takes at the points Tauri's NSIS
; template has hooks at.

; The install folder is also Tonarius's data folder wherever it is writable: the
; sessions' history (agents.jsonl), the log, settings, attachments. Left to inherit, it takes the ACL of the folder it is in,
; which on a second drive commonly lets every signed-in user read all of that,
; replace the exe or plant a DLL beside it. Setup makes a new or explicitly
; chosen folder private before writing files. It resets existing contents
; only in a chosen folder or in data an uninstall kept. An automatic update uses the permissions already
; in place. Tonarius checks its data as its core starts (paths.rs `protect_data_dir`).
; Whether the folder will do comes before a running Tonarius is closed, its
; permissions after: a Tonarius at work makes and deletes files meanwhile.
!macro NSIS_HOOK_PREINSTALL
  Call TonariusCheckInstallDir
  Call TonariusCheckIfRunning
  Call TonariusClaimInstallDir
!macroend

; A define or variable that does not resolve in Tonarius's own steps fails the
; build (warning 6000, "unknown variable/constant"), rather than leave the
; text as it is, so that the checks below see resolved paths.
!pragma warning push
!pragma warning error 6000

; Stops the installation with `$R9` said, and Tonarius started again where this was
; its update.
!macro TonariusRefuse
  Call TonariusStartAgain
  MessageBox MB_ICONSTOP|MB_OK "$R9" /SD IDOK
  DetailPrint "$R9"
  Call TonariusTellCaller
  SetErrorLevel 2
  Abort "$R9"
!macroend

; What the setup and the uninstaller both ask of a folder: whose it is, and
; whether a link leads to it.
!macro TonariusFolderFunctions UN
; Says $R9 to the caller of a silent run, which has no dialog and no details to
; see: in its console, or where it sent the output.
Function ${UN}TonariusTellCaller
  ${If} ${Silent}
    Push $0
    System::Call 'kernel32::AttachConsole(i -1) i .r0'
    System::Call 'kernel32::GetStdHandle(i -11) p .r0'
    FileWrite $0 "$R9$\n"
    ClearErrors
    Pop $0
  ${EndIf}
FunctionEnd

; The path $R0 in full and in long names, no separator at its end; "" when it
; is no usable path. One that is not there keeps the names it has.
Function ${UN}TonariusFullPath
  Push $0
  Push $1
  ${If} $R0 != ""
    System::Call 'kernel32::GetFullPathNameW(w R0, i ${NSIS_MAX_STRLEN}, w .r1, p 0) i .r0'
    ${If} $0 = 0
    ${OrIf} $0 >= ${NSIS_MAX_STRLEN}
      StrCpy $R0 ""
    ${Else}
      StrCpy $R0 $1
      System::Call 'kernel32::GetLongPathNameW(w R0, w .r1, i ${NSIS_MAX_STRLEN}) i .r0'
      ${If} $0 > 0
      ${AndIf} $0 < ${NSIS_MAX_STRLEN}
        StrCpy $R0 $1
      ${EndIf}
      StrCpy $1 $R0 1 -1
      ${IfThen} $1 == "\" ${|} StrCpy $R0 $R0 -1 ${|}
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Where the path $R0 leads, through any link, as Windows names it; "" when that
; cannot be told.
Function ${UN}TonariusRealPath
  Push $R1
  StrCpy $TonariusItemForm 0
  System::Call 'kernel32::CreateFileW(w R0, i 0x80, i 7, p 0, i 3, i 0x02000000, p 0) p .R1'
  StrCpy $R0 ""
  ${If} $R1 P<> -1
    Call ${UN}TonariusPlaceOf
    System::Call 'kernel32::CloseHandle(p R1)'
  ${EndIf}
  Pop $R1
FunctionEnd

; Whether $R0 and $R1 name one folder, in $R2: however each is spelled, and
; where a link leads from one to the other, as when Tonarius's folder was moved
; and a junction left in its place.
Function ${UN}TonariusSameFolder
  Push $R0
  Push $R1
  StrCpy $R2 $R1
  Call ${UN}TonariusFullPath
  StrCpy $R1 $R0
  StrCpy $R0 $R2
  Call ${UN}TonariusFullPath
  StrCpy $R2 0
  ${If} $R0 != ""
    Call ${UN}TonariusSameText
    ${If} $R2 = 0
      Call ${UN}TonariusRealPath
      Push $R0
      StrCpy $R0 $R1
      Call ${UN}TonariusRealPath
      Pop $R1
      ${IfThen} $R0 != "" ${|} Call ${UN}TonariusSameText ${|}
    ${EndIf}
  ${EndIf}
  Pop $R1
  Pop $R0
FunctionEnd

; Whether Windows' uninstall entry is that of the Tonarius in $INSTDIR, in $R2.
; There is one entry, the last setup's; another copy may have written it.
Function ${UN}TonariusEntryIsThisFolder
  Push $R0
  Push $R1
  ReadRegStr $R0 SHCTX "${UNINSTKEY}" "InstallLocation"
  StrCpy $R1 $R0 1
  ${If} $R1 == '"'
    StrCpy $R0 $R0 "" 1
    StrCpy $R0 $R0 -1
  ${EndIf}
  StrCpy $R1 $INSTDIR
  Call ${UN}TonariusSameFolder
  Pop $R1
  Pop $R0
FunctionEnd

; The link or junction at the full path $R1 or on the way to it, in $R9;
; "" when there is none.
Function ${UN}TonariusLinkOnTheWay
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  StrCpy $R9 ""
  ${Do}
    StrLen $R0 "$R1"
    ${IfThen} $R0 <= 2 ${|} ${ExitDo} ${|}
    ; Any length, where it is a drive's path.
    StrCpy $R0 $R1
    StrCpy $R2 $R1 2
    ${IfThen} $R2 != "\\" ${|} StrCpy $R0 "\\?\$R1" ${|}
    System::Call 'kernel32::GetFileAttributesW(w R0) i .R2'
    ${If} $R2 <> -1
      IntOp $R3 $R2 & 0x400 ; FILE_ATTRIBUTE_REPARSE_POINT
      ${If} $R3 <> 0
        StrCpy $R9 $R1
        ${ExitDo}
      ${EndIf}
    ${EndIf}
    ${GetParent} "$R1" $R1
  ${LoopUntil} $R1 == ""
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd

; Whose the data in the folder $R0 is by the note there (TONARIUS_USED_BY), in $R2:
; "" where there is no note, 1 where it names $INSTDIR and no other, else 0,
; a note that does not read or is a link included.
Function ${UN}TonariusWhoNoted
  Push $0
  Push $1
  Push $R0
  Push $R1
  StrCpy $R2 0
  StrCpy $R0 "$R0\${TONARIUS_USED_BY}"
  System::Call 'kernel32::GetFileAttributesW(w R0) i .r0 ?e'
  Pop $1
  ${If} $0 = -1
    ; ERROR_FILE_NOT_FOUND; one that cannot be looked at is not absent.
    ${IfThen} $1 = 2 ${|} StrCpy $R2 "" ${|}
    Goto done
  ${EndIf}
  IntOp $0 $0 & 0x410 ; FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY
  ${IfThen} $0 <> 0 ${|} Goto done ${|}
  ClearErrors
  FileOpen $0 $R0 r
  ${If} ${Errors}
    ClearErrors
    Goto done
  ${EndIf}
  FileReadUTF16LE $0 $R0
  FileReadUTF16LE $0 $1
  FileClose $0
  ClearErrors
  ; One whole line and nothing after it.
  StrCpy $R1 $R0 1 -1
  ${If} $1 == ""
  ${AndIf} $R1 == "$\n"
    StrCpy $R0 $R0 -1
    StrCpy $R1 $INSTDIR
    Call ${UN}TonariusSameFolder
  ${EndIf}
  done:
  Pop $R1
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd
!macroend

; The folders whose Tonarius kept its data in %LOCALAPPDATA%\tonarius-data, as each
; noted there when it started (paths.rs `note_local_data_use`): UTF-16, a
; line each.
!define TONARIUS_USED_BY "used-by.txt"
; Under PRODUCTKEY, a value for each folder that kept a Tonarius's data when it was
; uninstalled or when Tonarius moved away from it: how the setup knows such a
; folder again once the record names another.
!define TONARIUS_KEPT "Kept"

!include "items.nsh"
!insertmacro TonariusItemFunctions ""
!insertmacro TonariusItemFunctions "un."
!insertmacro TonariusFolderFunctions ""
!insertmacro TonariusFolderFunctions "un."

; What makes $INSTDIR no place for Tonarius as a path, in $R9 (empty when
; nothing does): a drive's root, whose ACL is the whole drive's, or a link or
; junction at the folder or on the way to it, through which a DACL set there
; would land wherever it points.
Function TonariusPathProblem
  Push $R0
  Push $R1
  Push $R2
  StrCpy $R9 ""
  System::Call 'kernel32::GetFullPathNameW(w d, i ${NSIS_MAX_STRLEN}, w .R1, p 0) i .R0'
  ${If} $R0 = 0
  ${OrIf} $R0 >= ${NSIS_MAX_STRLEN}
    StrCpy $R9 "$INSTDIR is not a usable path. Choose a folder of its own for Tonarius."
    Goto done
  ${EndIf}
  ; Inspect the directory itself even if the spelling ends in a separator.
  StrCpy $R0 $R1 1 -1
  ${IfThen} $R0 == "\" ${|} StrCpy $R1 $R1 -1 ${|}
  StrLen $R0 "$R1"
  ${GetParent} "$R1" $R2
  ${If} $R0 <= 3
  ${OrIf} $R2 == ""
    StrCpy $R9 "$INSTDIR is the root of a drive. Choose a folder of its own for Tonarius."
  ${EndIf}
  ${If} $R9 == ""
    Call TonariusLinkOnTheWay
    ${If} $R9 != ""
      StrCpy $R9 "$R9 is a link or junction. Choose a folder that is not reached through one."
    ${EndIf}
  ${EndIf}
  done:
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd

; Whether both of Tonarius's installed executables are plain files, in $R2.
Function TonariusHasInstallFiles
  Push $R0
  Push $R1
  StrCpy $R2 0
  StrCpy $R0 "$INSTDIR\${MAINBINARYNAME}.exe"
  StrCpy $R1 "$INSTDIR\uninstall.exe"
  System::Call 'kernel32::GetFileAttributesW(w R0) i .R0'
  System::Call 'kernel32::GetFileAttributesW(w R1) i .R1'
  ${If} $R0 <> -1
  ${AndIf} $R1 <> -1
    IntOp $R0 $R0 | $R1
    IntOp $R0 $R0 & 0x410 ; FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY
    ${IfThen} $R0 = 0 ${|} StrCpy $R2 1 ${|}
  ${EndIf}
  Pop $R1
  Pop $R0
FunctionEnd

; Whether Tonarius's exe is there as a plain file, in $R2.
Function TonariusHasMainBinary
  Push $R0
  StrCpy $R2 0
  StrCpy $R0 "$INSTDIR\${MAINBINARYNAME}.exe"
  System::Call 'kernel32::GetFileAttributesW(w R0) i .R0'
  ${If} $R0 <> -1
    IntOp $R0 $R0 & 0x410 ; as above
    ${IfThen} $R0 = 0 ${|} StrCpy $R2 1 ${|}
  ${EndIf}
  Pop $R0
FunctionEnd

; Whether something of Tonarius's data is in $INSTDIR, in $R2: also what stays of it
; where an uninstall took the settings and logs. Only a file that no one else
; names so: a folder called `library` is in many a project.
Function TonariusHasDataFile
  StrCpy $R2 0
  ${If} ${FileExists} "$INSTDIR\tonarius.log"
  ${OrIf} ${FileExists} "$INSTDIR\settings.json"
  ${OrIf} ${FileExists} "$INSTDIR\agents.jsonl"
  ${OrIf} ${FileExists} "$INSTDIR\library-state.json"
  ${OrIf} ${FileExists} "$INSTDIR\docker-environments\registry.json"
  ${OrIf} ${FileExists} "$INSTDIR\nvidia-profile.json"
    StrCpy $R2 1
  ${EndIf}
FunctionEnd

; Whether $INSTDIR is on record as a folder Tonarius was in, in $R2: the one the
; last setup went to, or one of TONARIUS_KEPT's.
Function TonariusIsRecorded
  Push $0
  Push $R0
  Push $R1
  StrCpy $R1 $INSTDIR
  ReadRegStr $R0 SHCTX "${PRODUCTKEY}" ""
  Call TonariusSameFolder
  StrCpy $0 0
  ${DoWhile} $R2 = 0
    EnumRegValue $R0 SHCTX "${PRODUCTKEY}\${TONARIUS_KEPT}" $0
    ${IfThen} $R0 == "" ${|} ${ExitDo} ${|}
    Call TonariusSameFolder
    IntOp $0 $0 + 1
  ${Loop}
  ClearErrors
  Pop $R1
  Pop $R0
  Pop $0
FunctionEnd

; Whether the folder holds the data of a Tonarius uninstalled from it, in $R2: one
; on record, with something of Tonarius's in it and none of its executables. An
; update never goes there. Nor does a setup where another copy keeps its data
; in it too, or may ($TonariusKeptByOther 1).
Var TonariusKeptByOther
Function TonariusHoldsKeptData
  Push $R0
  Push $R1
  StrCpy $TonariusKeptByOther 0
  StrCpy $R2 0
  ${If} $UpdateMode = 1
  ${OrIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
  ${OrIf} ${FileExists} "$INSTDIR\uninstall.exe"
    Goto done
  ${EndIf}
  Call TonariusHasDataFile
  ${If} $R2 = 1
    Call TonariusIsRecorded
  ${EndIf}
  ${If} $R2 = 1
    StrCpy $R0 $INSTDIR
    Call TonariusWhoNoted
    ${If} $R2 == "0"
      StrCpy $TonariusKeptByOther 1
    ${Else}
      StrCpy $R2 1
    ${EndIf}
  ${EndIf}
  done:
  Pop $R1
  Pop $R0
FunctionEnd

; Whether the already checked path holds an installed Tonarius, in $R2: its exe
; with Tonarius's version resource, and either the uninstall entry naming this
; folder (a lost uninstaller, or a version the entry does not have, is put
; right by the setup) or the uninstaller beside it, any entry there is
; agreeing with the exe's full version, pre-release suffix included.
Function TonariusHasAutomaticInstall
  Call TonariusEntryIsThisFolder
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
  ${EndIf}
  Call TonariusEntryIsThisFolder
  ${IfThen} $R2 = 1 ${|} Goto done ${|}

  ; Distinguish a missing key from an existing key with no usable version.
  ; HKCU, KEY_QUERY_VALUE, in the same registry view SetContext chose.
  StrCpy $0 0x1
  ${IfThen} ${RunningX64} ${|} IntOp $0 $0 | 0x100 ${|}
  System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "${UNINSTKEY}", i 0, i r0, *p .r1) i .r0'
  StrCpy $R2 0
  ${If} $0 = 0
    System::Call 'advapi32::RegCloseKey(p r1)'
    ReadRegStr $1 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${IfThen} $1 S== $R0 ${|} StrCpy $R2 1 ${|}
  ${ElseIf} $0 = 2 ; ERROR_FILE_NOT_FOUND
    StrCpy $R2 1
  ${EndIf}
  done:
  Pop $R1
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd

; Whether the folder was supplied by /D= or changed on the directory page,
; in $R2. Compare full paths so spelling alone cannot turn the default
; into a choice.
Function TonariusInstallDirWasChosen
  StrCpy $R2 1
  ${IfThen} $TonariusAutomaticDir == "" ${|} Return ${|}
  StrCpy $R2 0
  ${If} ${Silent}
  ${OrIf} $PassiveMode = 1
    Return
  ${EndIf}
  Push $R0
  Push $R1
  StrCpy $R0 "$INSTDIR\."
  System::Call 'kernel32::GetFullPathNameW(w R0, i ${NSIS_MAX_STRLEN}, w .R0, p 0) i .R2'
  ${If} $R2 > 0
  ${AndIf} $R2 < ${NSIS_MAX_STRLEN}
    StrCpy $R1 "$TonariusAutomaticDir\."
    System::Call 'kernel32::GetFullPathNameW(w R1, i ${NSIS_MAX_STRLEN}, w .R1, p 0) i .R2'
    ${If} $R2 > 0
    ${AndIf} $R2 < ${NSIS_MAX_STRLEN}
      Call TonariusSameText
      IntOp $R2 1 - $R2
      Goto done
    ${EndIf}
  ${EndIf}
  StrCpy $R2 0
  done:
  Pop $R1
  Pop $R0
FunctionEnd

; Check the contents of a folder whose path has already been checked.
; $R9 gives the problem, if any, and $R4 tells the claim whether existing
; files need their ACLs reset.
Function TonariusInstallContentsProblem
  Push $R2
  Push $R5
  Push $R6

  ; Empty, or Tonarius already: a folder holding anything else is someone's, and
  ; making it private would take it away from them.
  StrCpy $R4 0
  FindFirst $R5 $R6 "$INSTDIR\*"
  ${DoWhile} $R6 != ""
    ${If} $R6 != "."
    ${AndIf} $R6 != ".."
      StrCpy $R4 1
    ${EndIf}
    FindNext $R5 $R6
  ${Loop}
  FindClose $R5
  ${If} $R4 = 1
    StrCpy $R9 "$INSTDIR already holds files that are not Tonarius's. Choose an empty folder for Tonarius."
    Call TonariusInstallDirWasChosen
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
      Call TonariusHoldsKeptData
      ${If} $TonariusKeptByOther = 1
        StrCpy $R9 "$INSTDIR holds the data of another Tonarius, or of one that cannot be told: ${TONARIUS_USED_BY} there does not name this folder alone. Choose another folder for Tonarius."
      ${EndIf}
    ${EndIf}
    ${IfThen} $R2 = 1 ${|} StrCpy $R9 "" ${|}
  ${EndIf}
  Pop $R6
  Pop $R5
  Pop $R2
FunctionEnd

; Keep Install disabled until the directory page holds a usable folder.
; Passive and silent installs skip the page; the hook still checks them.
Function .onVerifyInstDir
  Push $R4
  Push $R9
  Call TonariusPathProblem
  ${If} $R9 == ""
    Call TonariusInstallContentsProblem
  ${EndIf}
  ${If} $R9 != ""
    Pop $R9
    Pop $R4
    Abort
  ${EndIf}
  Pop $R9
  Pop $R4
FunctionEnd

; The install folder, opened itself and not shared for deletion: no one moves
; it, or a folder above it, until TonariusLetGoInstallDir.
Var TonariusHeldDir
Function TonariusHoldInstallDir
  Push $R0
  StrCpy $R0 $INSTDIR
  Call TonariusFullPath
  StrCpy $TonariusItem $R0
  StrCpy $TonariusItemPlace ""
  StrCpy $TonariusItemMayBeLink 1
  StrCpy $TonariusItemAccess ${TONARIUS_HOLD}
  Call TonariusOpenItem
  StrCpy $TonariusHeldDir $TonariusItemHandle
  ${If} $TonariusHeldDir P= -1
    StrCpy $R9 "$INSTDIR could not be opened ($TonariusItemError $TonariusItemLink). Tonarius was not installed."
    ${If} $TonariusItemError == "unnamed"
      StrCpy $R9 "The drive of $INSTDIR does not tell where a folder on it is, so Tonarius cannot be installed there safely. Choose a folder on another drive."
    ${EndIf}
    !insertmacro TonariusRefuse
  ${EndIf}
  Pop $R0
FunctionEnd
Function TonariusLetGoInstallDir
  System::Call 'kernel32::CloseHandle(p $TonariusHeldDir)'
FunctionEnd

; Takes PATH away where it is a link: what is then written there goes nowhere
; else. Of a PATH that is none, nothing.
!macro TonariusRemoveLink PATH
  StrCpy $R0 "${PATH}"
  Call TonariusRemoveLinkAt
!macroend
Function TonariusRemoveLinkAt
  Push $R1
  Call TonariusFullPath
  System::Call 'kernel32::GetFileAttributesW(w R0) i .R1'
  ${If} $R1 <> -1
    IntOp $R1 $R1 & 0x400 ; FILE_ATTRIBUTE_REPARSE_POINT
    ${If} $R1 <> 0
      StrCpy $TonariusItem $R0
      StrCpy $TonariusItemPlace ""
      StrCpy $TonariusItemMayBeLink 1
      Call TonariusDeleteItem
    ${EndIf}
  ${EndIf}
  Pop $R1
FunctionEnd

; Whether $INSTDIR will do for Tonarius; $TonariusClaimInside, whether it holds anything.
Function TonariusCheckInstallDir
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R4
  Push $R7
  Push $R9
  ; Kept from moving until Tonarius's files are in it, then looked at.
  Call TonariusHoldInstallDir
  Call TonariusPathProblem
  ${If} $R9 != ""
    !insertmacro TonariusRefuse
  ${EndIf}
  Call TonariusInstallContentsProblem
  ${If} $R9 != ""
    !insertmacro TonariusRefuse
  ${EndIf}
  StrCpy $TonariusClaimInside $R4
  Pop $R9
  Pop $R7
  Pop $R4
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd

Function TonariusClaimInstallDir
  ; The steps after this hook keep their registers.
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R7
  Push $R9
  Call TonariusInstallDirWasChosen
  ; Kept data has been without Tonarius to watch over its permissions.
  ${IfThen} $R2 = 0 ${|} Call TonariusHoldsKeptData ${|}
  ${If} $R2 = 0
    ${If} $TonariusCreatedInstallDir <> 1
    ${OrIf} $TonariusClaimInside = 1
      Goto done
    ${EndIf}
  ${EndIf}

  ; The installing user's SID, from `"machine\name","S-1-5-…"`: a name holds
  ; no quote, so the SID is what follows the last `","`.
  nsExec::ExecToStack '"$SYSDIR\whoami.exe" /user /fo csv /nh'
  Pop $R0
  Pop $R1
  StrCpy $R7 ""
  ${If} $R0 == 0
    StrCpy $R2 0
    ${Do}
      StrCpy $R3 $R1 4 $R2
      ${IfThen} $R3 == "" ${|} ${ExitDo} ${|}
      ${If} $R3 == '","S'
        IntOp $R2 $R2 + 3
        ${Do}
          StrCpy $R3 $R1 1 $R2
          ${IfThen} $R3 == '"' ${|} ${ExitDo} ${|}
          ${IfThen} $R3 == "" ${|} ${ExitDo} ${|}
          StrCpy $R7 "$R7$R3"
          IntOp $R2 $R2 + 1
        ${Loop}
        ${ExitDo}
      ${EndIf}
      IntOp $R2 $R2 + 1
    ${Loop}
  ${EndIf}
  StrCpy $R3 $R7 4
  ${If} $R3 != "S-1-"
    StrCpy $R9 "Could not tell which user is installing (whoami exit code $R0). Tonarius was not installed."
    !insertmacro TonariusRefuse
  ${EndIf}

  ; The folder has these three and nothing it inherits, all in it inherits
  ; them and has nothing of its own; and all is the installing user's, so that
  ; no one else keeps an owner's say over it. Set on each item by its handle
  ; (items.nsh), which a link inside does not lead out of the folder: not by
  ; `icacls /T`, which goes through a junction even with /L, and with /C says
  ; nothing of what it could not change. Auto-inherited, asked for with AR.
  StrCpy $R0 "D:PARAI(A;OICI;FA;;;$R7)(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)"
  StrCpy $R0 "O:$R7$R0"
  System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w R0, i 1, *p .R1, p 0) i .R2'
  StrCpy $TonariusClaimRoot $R1
  StrCpy $R0 "D:ARAI(A;OICIID;FA;;;$R7)(A;OICIID;FA;;;SY)(A;OICIID;FA;;;BA)"
  StrCpy $R0 "O:$R7$R0"
  System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w R0, i 1, *p .R1, p 0) i .R3'
  StrCpy $TonariusClaimFolder $R1
  IntOp $R2 $R2 & $R3
  StrCpy $R0 "D:ARAI(A;ID;FA;;;$R7)(A;ID;FA;;;SY)(A;ID;FA;;;BA)"
  StrCpy $R0 "O:$R7$R0"
  System::Call 'advapi32::ConvertStringSecurityDescriptorToSecurityDescriptorW(w R0, i 1, *p .R1, p 0) i .R3'
  StrCpy $TonariusClaimFile $R1
  IntOp $R2 $R2 & $R3
  ${If} $R2 = 0
    StrCpy $R9 "Could not make $INSTDIR private to you (no permissions for $R7). Tonarius was not installed."
    !insertmacro TonariusRefuse
  ${EndIf}
  StrCpy $TonariusClaimFailed 0
  StrCpy $TonariusClaimFirst ""
  StrCpy $R0 $INSTDIR
  Call TonariusFullPath
  StrCpy $TonariusItem $R0
  StrCpy $TonariusItemPlace ""
  StrCpy $TonariusItemMayBeLink 0
  Call TonariusClaimItem
  System::Call 'kernel32::LocalFree(p $TonariusClaimRoot)'
  System::Call 'kernel32::LocalFree(p $TonariusClaimFolder)'
  System::Call 'kernel32::LocalFree(p $TonariusClaimFile)'
  ${If} $TonariusClaimFailed <> 0
    StrCpy $R9 "Could not make all of $INSTDIR private to you: $TonariusClaimFailed of what is in it stayed as it was, first $TonariusClaimFirst (Windows error $TonariusClaimError). The rest is private now, no file was changed or deleted, and Tonarius was not installed. Move that out of the folder, or make it yours, then run this setup again."
    !insertmacro TonariusRefuse
  ${EndIf}

  ; Tonarius's note that a pass made its folder private (paths.rs
  ; `verified_marker`) is never taken from a folder that was open: the next
  ; start makes and verifies its own. A link at `core`, where Tonarius runs its
  ; core's copy of the exe from, goes: what it leads to was not made private.
  !insertmacro TonariusRemoveLink "$INSTDIR\core"
  !insertmacro TonariusRemove "" "$INSTDIR\core\private-verified"
  ${If} $TonariusLeft != ""
    StrCpy $R9 "Tonarius was not installed: this could not be removed.$TonariusLeft"
    !insertmacro TonariusRefuse
  ${EndIf}
  done:
  Pop $R9
  Pop $R7
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd
!pragma warning pop

; Whether this install's data is in %LOCALAPPDATA%\tonarius-data rather than in
; the install folder, $TonariusLocalData 1: as Tonarius decides it (paths.rs
; `data_dir`), by whether the install folder takes a file. Asked by the right
; to add one, with none made (paths.rs `takes_files`): one of a name somebody
; can foretell may be theirs, or a link of theirs to a file that is then
; emptied. Where it does, %LOCALAPPDATA%\tonarius-data is another Tonarius's (an install
; there, a portable copy's), and is left alone; where it does not, it still may
; be, and un.TonariusLocalDataIsOurs asks for the proof.
Var TonariusLocalData
Function un.TonariusDataIsLocal
  Push $0
  StrCpy $TonariusLocalData 1
  ; FILE_ADD_FILE on the folder, shared with everyone.
  System::Call 'kernel32::CreateFileW(w d, i 0x2, i 7, p 0, i 3, i 0x02000000, p 0) p .r0'
  ${If} $0 P<> -1
    System::Call 'kernel32::CloseHandle(p r0)'
    StrCpy $TonariusLocalData 0
  ${EndIf}
  Pop $0
FunctionEnd

; %LOCALAPPDATA%\tonarius-data, by the path this Tonarius is at where it is in it, as a
; junction there may lead here (un.TonariusFindData).
Var TonariusLocalDir

; Whether %LOCALAPPDATA%\tonarius-data is shown to be this install's alone,
; $TonariusLocalOurs 1: the note there names this folder and no other, no Tonarius is
; installed there, and no link leads to it. Anything else, a note that is
; missing or does not read included, is no proof, and nothing there is then
; stopped, undone or deleted. A folder that is not there is no one's. Where
; this Tonarius is the one installed there, the folder is its own unless a note names another copy too.
Var TonariusLocalOurs
Function un.TonariusLocalDataIsOurs
  Push $0
  Push $1
  Push $R0
  Push $R1
  Push $R2
  Push $R9
  StrCpy $TonariusLocalOurs 0
  StrCpy $R0 $TonariusLocalDir
  System::Call 'kernel32::GetFileAttributesW(w R0) i .r0 ?e'
  Pop $1
  ${If} $0 = -1
    ; ERROR_FILE_NOT_FOUND; one that cannot be looked at is not absent.
    ${IfThen} $1 = 2 ${|} StrCpy $TonariusLocalOurs 1 ${|}
    Goto done
  ${EndIf}
  StrCpy $R1 $INSTDIR
  Call un.TonariusSameFolder
  Call un.TonariusFullPath
  StrCpy $R1 $R0
  Call un.TonariusLinkOnTheWay
  ${If} $R0 == ""
  ${OrIf} $R9 != ""
    Goto done
  ${EndIf}
  ${If} $R2 = 0
    ${If} ${FileExists} "$R0\${MAINBINARYNAME}.exe"
    ${OrIf} ${FileExists} "$R0\uninstall.exe"
      Goto done
    ${EndIf}
  ${EndIf}
  StrCpy $TonariusLocalOurs $R2
  Call un.TonariusWhoNoted
  ${IfThen} $R2 != "" ${|} StrCpy $TonariusLocalOurs $R2 ${|}
  done:
  Pop $R9
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd

; Where this Tonarius's data is, and whether that is shown to be its own, for the
; steps that ask, each just before it acts: another copy may have been started
; while the uninstaller waited for a core or for an answer.
; One installed in %LOCALAPPDATA%\tonarius-data itself has its data there too, and
; maybe others'.
Function un.TonariusFindData
  Push $R0
  Push $R1
  Push $R2
  Call un.TonariusDataIsLocal
  StrCpy $R0 "$LOCALAPPDATA\${LOCALDIR}"
  StrCpy $R1 $INSTDIR
  Call un.TonariusSameFolder
  StrCpy $TonariusLocalDir $R0
  ${If} $R2 = 1
    StrCpy $TonariusLocalData 1
    StrCpy $TonariusLocalDir $INSTDIR
  ${EndIf}
  StrCpy $TonariusLocalOurs 0
  ${If} $TonariusLocalData = 1
    Call un.TonariusLocalDataIsOurs
  ${EndIf}
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd

; The folder this Tonarius's data is in now, in $R0; "" where that is not shown to
; be its own.
Function un.TonariusDataRoot
  Call un.TonariusFindData
  StrCpy $R0 $INSTDIR
  ${If} $TonariusLocalData = 1
    StrCpy $R0 $TonariusLocalDir
    ${IfThen} $TonariusLocalOurs <> 1 ${|} StrCpy $R0 "" ${|}
  ${EndIf}
FunctionEnd

; `tonarius --hooks-left`'s exit code where hooks of Tonarius's Library are still in
; the accounts (src/library/hooks/mod.rs).
!define TONARIUS_HOOKS_LEFT 3

; The accounts' CLIs run the Library's hooks by themselves, from the data
; folder, which stays: with Tonarius gone nothing takes them out. Said before
; anything is closed or removed, with a way back. An update keeps them, and
; a silent or passive uninstall has no one to ask: there the log says it.
; Where the data folder is not shown to be this Tonarius's alone, they may be
; another's as well, which taking them out would stop there too.
Function un.TonariusHooksLeft
  ${If} $UpdateMode = 1
    Return
  ${EndIf}
  Push $0
  Push $1
  nsExec::Exec /TIMEOUT=60000 '"$INSTDIR\${MAINBINARYNAME}.exe" --hooks-left'
  Pop $0
  ${If} $0 == ${TONARIUS_HOOKS_LEFT}
    Call un.TonariusFindData
    StrCpy $1 "$INSTDIR\library-hooks"
    ${If} $TonariusLocalData = 1
      StrCpy $1 "$LOCALAPPDATA\${LOCALDIR}\library-hooks"
    ${EndIf}
    ${If} $TonariusLocalData = 1
    ${AndIf} $TonariusLocalOurs <> 1
      StrCpy $1 "Hooks from Tonarius's Library stay in your accounts and keep running. Another Tonarius may use them too. If none does and you want to stop them, cancel and take them out of your accounts in Library first."
    ${Else}
      StrCpy $1 "Hooks from Tonarius's Library stay in your accounts and keep running. To stop them, cancel and take them out of your accounts in Library first. If you delete $1 later, they fail."
    ${EndIf}
    DetailPrint "$1"
    ${IfNot} ${Silent}
    ${AndIf} $PassiveMode <> 1
      MessageBox MB_ICONEXCLAMATION|MB_OKCANCEL|MB_DEFBUTTON2 "$1" IDOK goes_on
        Abort "Canceled. Nothing was removed."
      goes_on:
    ${EndIf}
  ${ElseIf} $0 != 0
    DetailPrint "Could not tell whether hooks from Tonarius's Library are still in your accounts (tonarius --hooks-left: $0)."
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; What is this copy's of the names every Tonarius shares, read before anything is
; removed: Windows' uninstall entry and the record of the install folder,
; each the last setup's, and the RunOnce value of the Tonarius that asked for a
; restart. 1 only where it names this folder.
Var TonariusEntryIsOurs
Var TonariusRecordIsOurs
Var TonariusRunOnceIsOurs
Function un.TonariusReadWhatIsOurs
  Push $R0
  Push $R1
  Push $R2
  Call un.TonariusEntryIsThisFolder
  StrCpy $TonariusEntryIsOurs $R2
  StrCpy $R1 $INSTDIR
  ReadRegStr $R0 SHCTX "${PRODUCTKEY}" ""
  Call un.TonariusSameFolder
  StrCpy $TonariusRecordIsOurs $R2
  ; `"<folder>\tonarius.exe"` (power/machine.rs `run_once_command`).
  ReadRegStr $R0 HKCU "Software\Microsoft\Windows\CurrentVersion\RunOnce" "${BUNDLEID}"
  StrCpy $R0 $R0 "" 1
  ${GetParent} "$R0" $R0
  Call un.TonariusSameFolder
  StrCpy $TonariusRunOnceIsOurs $R2
  ClearErrors
  Pop $R2
  Pop $R1
  Pop $R0
FunctionEnd

; Takes this Tonarius's line off the note in %LOCALAPPDATA%\tonarius-data, for the copies
; that stay, and the note with its last line. Held open for itself alone, so
; that no copy adds its own meanwhile; read whole before it is changed, and
; left as it is where a line of it does not read.
Function un.TonariusTakeOffNote
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $R0
  Push $R1
  Push $R2
  Push $R9
  StrCpy $R0 "$TonariusLocalDir\${TONARIUS_USED_BY}"
  ; GENERIC_READ | GENERIC_WRITE | DELETE; OPEN_EXISTING;
  ; FILE_FLAG_OPEN_REPARSE_POINT.
  System::Call 'kernel32::CreateFileW(w R0, i 0xC0010000, i 0, p 0, i 3, i 0x00200000, p 0) p .r0'
  ${If} $0 P= -1
    Goto done
  ${EndIf}
  Call un.TonariusFullPath
  StrCpy $R1 $R0
  Call un.TonariusLinkOnTheWay
  ${IfThen} $R9 != "" ${|} Goto close ${|}
  ; $1 this Tonarius's lines, $2 the others'.
  StrCpy $1 0
  StrCpy $2 0
  ${Do}
    ClearErrors
    FileReadUTF16LE $0 $R0
    ${IfThen} $R0 == "" ${|} ${ExitDo} ${|}
    StrCpy $R1 $R0 1 -1
    ${IfThen} $R1 != "$\n" ${|} Goto close ${|}
    StrCpy $R0 $R0 -1
    StrCpy $R1 $INSTDIR
    Call un.TonariusSameFolder
    IntOp $1 $1 + $R2
    IntOp $2 $2 + 1
    IntOp $2 $2 - $R2
  ${Loop}
  ${IfThen} $1 = 0 ${|} Goto close ${|}
  ${If} $2 = 0
    StrCpy $TonariusItemHandle $0
    Call un.TonariusDropItem
    Goto close
  ${EndIf}
  ; The others' lines move up: $3 where the next is read, $4 where it goes.
  StrCpy $3 0
  StrCpy $4 0
  ${Do}
    ClearErrors
    FileSeek $0 $3 SET
    FileReadUTF16LE $0 $R0
    ${IfThen} $R0 == "" ${|} ${ExitDo} ${|}
    FileSeek $0 0 CUR $3
    StrCpy $R1 $R0
    StrCpy $R0 $R0 -1
    Push $R1
    StrCpy $R1 $INSTDIR
    Call un.TonariusSameFolder
    Pop $R1
    ${If} $R2 = 0
      FileSeek $0 $4 SET
      FileWriteUTF16LE $0 $R1
      FileSeek $0 0 CUR $4
    ${EndIf}
  ${Loop}
  FileSeek $0 $4 SET
  System::Call 'kernel32::SetEndOfFile(p r0)'
  close:
  System::Call 'kernel32::CloseHandle(p r0)'
  done:
  ClearErrors
  Pop $R9
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Whether $INSTDIR still holds something, in $R2; one that cannot be looked
; into may.
Function un.TonariusDataStays
  Push $0
  Push $1
  StrCpy $R2 0
  ${If} ${FileExists} "$INSTDIR\*.*"
    ClearErrors
    FindFirst $0 $1 "$INSTDIR\*"
    ${IfThen} ${Errors} ${|} StrCpy $R2 1 ${|}
    ${DoWhile} $1 != ""
      ${If} $1 != "."
      ${AndIf} $1 != ".."
        StrCpy $R2 1
      ${EndIf}
      FindNext $0 $1
    ${Loop}
    FindClose $0
  ${EndIf}
  ClearErrors
  Pop $1
  Pop $0
FunctionEnd

; The folder $R0, the install's or its data's, goes only empty.
Function un.TonariusRemoveEmptyDir
  Push $R0
  Call un.TonariusFullPath
  StrCpy $TonariusItem $R0
  StrCpy $TonariusItemPlace ""
  StrCpy $TonariusItemMayBeLink 0
  StrCpy $TonariusItemAccess ${TONARIUS_DELETE}
  Call un.TonariusOpenItem
  ${If} $TonariusItemHandle P<> -1
    Call un.TonariusDropItem
    !insertmacro TonariusCloseItem
  ${EndIf}
  Pop $R0
FunctionEnd

; Says $R9: in the log, to the caller's console when silent, else in a message,
; as the setup's refusals are when passive too.
Function un.TonariusSay
  DetailPrint "$R9"
  Call un.TonariusTellCaller
  ${IfNot} ${Silent}
  ${AndIf} $UpdateMode <> 1
    MessageBox MB_ICONINFORMATION|MB_OK "$R9"
  ${EndIf}
FunctionEnd

; Refuses, before anything is stopped or removed, where nothing in the install
; folder could be: a link leads to it, which no delete goes through, or its
; drive does not tell where it is.
Function un.TonariusCheckInstallDir
  StrCpy $R0 $INSTDIR
  Call un.TonariusFullPath
  StrCpy $TonariusItem $R0
  StrCpy $TonariusItemPlace ""
  StrCpy $TonariusItemMayBeLink 0
  StrCpy $TonariusItemAccess ${TONARIUS_HOLD}
  Call un.TonariusOpenItem
  ${If} $TonariusItemHandle P<> -1
    !insertmacro TonariusCloseItem
    Return
  ${EndIf}
  ${If} $TonariusItemError == "link"
    StrCpy $R9 "Nothing was removed: $TonariusItemLink is a link or junction, and Tonarius's folder is behind it."
    Call un.TonariusRealPath
    StrCpy $R1 $R0 "" 4
    StrCpy $R2 $R1 4
    ${If} $R2 == "UNC\"
      StrCpy $R1 $R1 "" 3
      StrCpy $R1 "\$R1"
    ${EndIf}
    ${If} $R0 != ""
    ${AndIf} $R1 != $TonariusItem
      StrCpy $R9 "$R9 It is really in $R1: run uninstall.exe there."
    ${Else}
      StrCpy $R9 "$R9 Put the folder back where Tonarius was installed, then uninstall again."
    ${EndIf}
  ${ElseIf} $TonariusItemError == "unnamed"
    StrCpy $R9 "Nothing was removed: the drive of $INSTDIR does not tell where a folder on it is, so Tonarius cannot be removed from there safely. Move the folder to another drive, run Tonarius Setup for it there, then uninstall that one."
  ${Else}
    Return
  ${EndIf}
  Call un.TonariusSay
  SetErrorLevel 2
  Abort
FunctionEnd

; Whether the data in %LOCALAPPDATA%\tonarius-data was shown to be this Tonarius's before
; its core was stopped: where it was not, the person has been told already.
Var TonariusLocalWasOurs

; Whether the uninstaller knows Tonarius's window closed (TonariusCheckIfRunning, in
; installer.nsi) and its core stopped (NSIS_HOOK_PREUNINSTALL): 1 only then.
; The NVIDIA undo waits for both.
Var TonariusAppClosed
Var TonariusCoreStopped

!macro NSIS_HOOK_PREUNINSTALL
  Call un.TonariusDataRoot
  StrCpy $TonariusDataDir $R0
  StrCpy $TonariusLocalWasOurs $TonariusLocalOurs
  StrCpy $TonariusPlacesTold 0
  ; The sessions run in Tonarius's core, a process started from a copy of the exe
  ; under the data folder. Left running, it would keep its sessions going with
  ; no Tonarius to reach them, and hold files the uninstaller has to remove. Asked
  ; to stop, it has each session quit first; this waits until it is gone.
  StrCpy $TonariusCoreStopped 0
  ${If} $TonariusLocalData = 1
  ${AndIf} $TonariusLocalOurs <> 1
    ; The exe would find another Tonarius's core there, and its sessions.
    StrCpy $R9 "Tonarius's data in $LOCALAPPDATA\${LOCALDIR} is left as it is: it could not be shown to be this Tonarius's alone. A Tonarius core running from there keeps running, with its sessions, and Tonarius's G-SYNC profile in NVIDIA's settings stays. Hooks from its Library that are in your accounts run from there too. If no other Tonarius uses that folder and you do not need what it holds, restart Windows, then delete it yourself."
    Call un.TonariusSay
  ${Else}
    nsExec::Exec '"$INSTDIR\${MAINBINARYNAME}.exe" --stop-core'
    Pop $0
    ; After the last that could change it, and before the first file goes.
    Call un.TonariusAskPlaces
    ; The copies of the exe the core ran from are program, not data: they go
    ; with it, whatever else stays. They sit in the data folder. Only once no
    ; core runs (exit 0): one still running (held for an update under way,
    ; which stops only for the window that asked for it) keeps its folder,
    ; whose core.json is how a window finds it and whose lock keeps a second
    ; core from starting beside it. A job keeper can still hold an executable
    ; copy open: it stays, and is told. `uninstall.exe /UPDATE` takes them
    ; here, but where something of the person's is in the folder, or may be;
    ; else un.TonariusClean does, with the exe held.
    ${If} $0 == 0
      StrCpy $TonariusCoreStopped 1
      ${If} $UpdateMode = 1
      ${AndIf} $TonariusDataDir != ""
        StrCpy $TonariusKind core
        Call un.TonariusTakeKind
      ${EndIf}
    ${Else}
      StrCpy $R9 "A Tonarius core is still running (tonarius --stop-core: $0): it goes on with its sessions, and its folder is left in place."
      Call un.TonariusSay
    ${EndIf}
  ${EndIf}
!macroend

; The profile Tonarius made in NVIDIA's driver profiles for its exe, G-SYNC off
; (src/desktop/gsync.rs), removed, or only Tonarius's entries in it where someone
; added their own. Run only once the window is known closed and the core
; stopped (un.TonariusCheckIfRunning, NSIS_HOOK_PREUNINSTALL), so that neither
; writes the record or the profile meanwhile (the exe's lock keeps a window
; started since from it); else skipped, and said. Not on an update, whose
; Tonarius keeps it. Where it is not done (the driver asks for administrator
; rights, exit 2; the record is refused or another Tonarius holds it, 3; anything
; else), the exe's one line says why. What is skipped or not done is said in
; the log and, unless silent or passive, in a message.
Function un.TonariusNvidiaUndo
  ${If} $UpdateMode = 1
    Return
  ${EndIf}
  ; Its record is in the data folder; said already (NSIS_HOOK_PREUNINSTALL).
  Call un.TonariusFindData
  ${If} $TonariusLocalData = 1
  ${AndIf} $TonariusLocalOurs <> 1
    Return
  ${EndIf}
  Push $0
  Push $1
  StrCpy $0 0
  ${If} $TonariusCoreStopped <> 1
    StrCpy $0 "skipped"
    StrCpy $1 "Tonarius's G-SYNC profile in NVIDIA's settings is left in place: a Tonarius core is still running."
  ${ElseIf} $TonariusAppClosed <> 1
    StrCpy $0 "skipped"
    StrCpy $1 "Tonarius's G-SYNC profile in NVIDIA's settings is left in place: whether Tonarius's window is closed could not be told."
  ${Else}
    nsExec::ExecToStack '"$INSTDIR\${MAINBINARYNAME}.exe" --nvidia-undo'
    Pop $0
    Pop $1
    ${If} $1 == ""
      StrCpy $1 "Tonarius's G-SYNC profile in NVIDIA's settings may be left in place (tonarius --nvidia-undo: $0)."
    ${EndIf}
  ${EndIf}
  ${If} $0 != 0
    DetailPrint "$1"
    ${IfNot} ${Silent}
    ${AndIf} $PassiveMode <> 1
      MessageBox MB_ICONINFORMATION|MB_OK "$1"
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

!macro NSIS_HOOK_POSTUNINSTALL
  ; This Tonarius keeps no data there any more: the copies that do are left on the
  ; note, and the last of them is then shown to be alone. Not while its own core
  ; still runs there.
  ${If} $UpdateMode <> 1
    ${If} $TonariusCoreStopped = 1
    ${OrIf} $TonariusLocalWasOurs <> 1
      Call un.TonariusTakeOffNote
    ${EndIf}
  ${EndIf}
!macroend
