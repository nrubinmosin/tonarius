; What an uninstall takes of Tonarius's data, and its two pages: the first asks,
; the last says what stayed and where (docs/architecture/desktop-services.md,
; "Installer").
;
; Only a name of the list below is ever deleted, each through items.nsh, and
; only at the top of this Tonarius's own data folder. A name alone proves nothing:
; a person may have put a file of theirs into `updates`. So of a folder only the
; entries go that Tonarius's exe tells to be of Tonarius's making (src/uninstall.rs),
; the folder once it is empty, and a file the exe does not tell stays too. What
; stays is named. So is one of these folders in which the person's accounts,
; Library, a project or a worktree are, as the exe tells, of which nothing goes;
; and nothing at all is deleted where it could not tell.
;
; The order is that of a run broken off half way. The program goes last, so
; that the uninstaller can be run again; and before it, what says where the
; person's things are, which that next run goes by.

!include "uninstall-texts.nsh"

; 1 where the person ticked the first page's box.
Var TonariusBox
; The folder this Tonarius's data is in, "" where that is not shown to be its own.
Var TonariusDataDir
; 1 once $PLUGINSDIR\places.txt is whole.
Var TonariusPlacesTold
; How far un.TonariusClean came: 1 the core's folder, 2 `remade`, 3 `asked`, 4 `says`.
Var TonariusTook
; 1 where Tonarius's exe could not be removed.
Var TonariusProgramStays
; Why nothing was deleted of the data; "" where it was.
Var TonariusKeptAll
; The kind of names that un.TonariusTakeKind deletes and un.TonariusTellKind tells.
Var TonariusKind
; The last page's list, 0 where the page is not there; the heading that the next
; line goes under, "" once it is said; whether anything was.
Var TonariusStaysList
Var TonariusStaysHead
Var TonariusStaysSaid

; Every name Tonarius has at the top of its data folder (src/paths.rs `OWN_NAMES`,
; which a test holds this to), and what an uninstall does with it:
;   remade   downloaded, or made again as Tonarius runs: always deleted
;   core     as `remade`, and by a silent uninstall too
;   asked    deleted where the box is ticked
;   says     as `asked`, but last, and only where nothing of the person's is
;            in one of Tonarius's folders
;   library, environments, nvidia   stay
;   note     the fallback's note of who uses it (un.TonariusTakeOffNote)
;   program  the install's own files
!macro TonariusNames
  !insertmacro TonariusName remade "account-settings.lock"
  !insertmacro TonariusName remade "claude-cli"
  !insertmacro TonariusName remade "claude-config-locks"
  !insertmacro TonariusName remade "claude-models-cwd"
  !insertmacro TonariusName remade "claude-models.json"
  !insertmacro TonariusName remade "codex-cli"
  !insertmacro TonariusName core "core"
  !insertmacro TonariusName remade "environment-cores"
  !insertmacro TonariusName remade "hooks"
  !insertmacro TonariusName remade "library-state.json.lock"
  !insertmacro TonariusName remade "mcp"
  !insertmacro TonariusName remade "nvidia-profile.lock"
  !insertmacro TonariusName remade "role-layers"
  !insertmacro TonariusName remade "session-skills"
  !insertmacro TonariusName remade "settings.json.lock"
  !insertmacro TonariusName remade "tonarius.core.run"
  !insertmacro TonariusName remade "tonarius.log.lock"
  !insertmacro TonariusName remade "tonarius.run"
  !insertmacro TonariusName remade "tonarius.window.lock"
  !insertmacro TonariusName remade "question-browser"
  !insertmacro TonariusName remade "tonarius.window.sock"
  !insertmacro TonariusName remade "updates"
  !insertmacro TonariusName asked "account-settings-draft.json"
  !insertmacro TonariusName asked "agents"
  !insertmacro TonariusName asked "agents.jsonl"
  !insertmacro TonariusName asked "chat-ties.json"
  !insertmacro TonariusName asked "chat-ties.since.json"
  !insertmacro TonariusName asked "guest-settings.json"
  !insertmacro TonariusName asked "helpers.json"
  !insertmacro TonariusName asked "helpers.since.json"
  !insertmacro TonariusName asked "kept-jobs"
  !insertmacro TonariusName asked "notes-served.json"
  !insertmacro TonariusName asked "question-answers.json"
  !insertmacro TonariusName asked "question-pages"
  !insertmacro TonariusName asked "settings.unread"
  !insertmacro TonariusName asked "temporary-folders.json"
  !insertmacro TonariusName asked "tied-jobs"
  !insertmacro TonariusName asked "tonarius.log"
  !insertmacro TonariusName asked "tonarius.log.1"
  !insertmacro TonariusName asked "unread-records"
  !insertmacro TonariusName asked "update-stop.json"
  !insertmacro TonariusName asked "window-state.json"
  !insertmacro TonariusName asked "window.json"
  !insertmacro TonariusName says "settings.json"
  !insertmacro TonariusName says "window"
  !insertmacro TonariusName library "library"
  !insertmacro TonariusName library "library-backups"
  !insertmacro TonariusName library "library-conflicts"
  !insertmacro TonariusName library "library-draft.json"
  !insertmacro TonariusName library "library-hooks"
  !insertmacro TonariusName library "library-state.json"
  !insertmacro TonariusName library "library-state.json.kept"
  !insertmacro TonariusName library "library-state.json.unreadable"
  !insertmacro TonariusName environments "docker-environments"
  !insertmacro TonariusName nvidia "nvidia-profile.json"
  !insertmacro TonariusName nvidia "nvidia-setting.json"
  !insertmacro TonariusName note "used-by.txt"
  !insertmacro TonariusName program "third-party-notices.txt"
!macroend

!macro TonariusName KIND NAME
  StrCpy $R1 "${NAME}"
  Call un.TonariusSameText
  ${IfThen} $R2 = 1 ${|} StrCpy $R3 ${KIND} ${|}
!macroend

; A name with digits of its own: PREFIX, as many hex digits, SUFFIX.
!macro TonariusNameOf KIND PREFIX DIGITS SUFFIX
  StrCpy $1 "${PREFIX}"
  StrCpy $2 ${DIGITS}
  StrCpy $3 "${SUFFIX}"
  Call un.TonariusNameMatches
  ${IfThen} $R2 = 1 ${|} StrCpy $R3 ${KIND} ${|}
!macroend

; Whether $R0 is not empty and each of its characters one of $R1's, in $R2.
Function un.TonariusAllOf
  Push $0
  Push $1
  Push $2
  Push $3
  StrCpy $R2 0
  StrCpy $0 0
  ${Do}
    StrCpy $1 $R0 1 $0
    ${IfThen} $1 == "" ${|} ${ExitDo} ${|}
    StrCpy $R2 0
    StrCpy $2 0
    ${Do}
      StrCpy $3 $R1 1 $2
      ${IfThen} $3 == "" ${|} ${ExitDo} ${|}
      ${If} $3 S== $1
        StrCpy $R2 1
        ${ExitDo}
      ${EndIf}
      IntOp $2 $2 + 1
    ${Loop}
    ${IfThen} $R2 = 0 ${|} ${ExitDo} ${|}
    IntOp $0 $0 + 1
  ${Loop}
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Whether $R0 is $1, then $2 hex digits as Tonarius writes them, then $3, in $R2.
Function un.TonariusNameMatches
  Push $4
  Push $5
  Push $R0
  Push $R1
  StrLen $4 $1
  StrCpy $5 $R0 $2 $4
  StrCpy $R1 "$1$5$3"
  Call un.TonariusSameText
  ${If} $R2 = 1
    StrLen $4 $5
    ${If} $4 = $2
      StrCpy $R0 $5
      StrCpy $R1 "0123456789abcdef"
      Call un.TonariusAllOf
    ${Else}
      StrCpy $R2 0
    ${EndIf}
  ${EndIf}
  Pop $R1
  Pop $R0
  Pop $5
  Pop $4
FunctionEnd

; The kind of the name $R0 itself, in $R3, "" where it is none of Tonarius's.
Function un.TonariusNamedKind
  Push $1
  Push $2
  Push $3
  Push $4
  Push $R1
  Push $R2
  StrCpy $R3 ""
  !insertmacro TonariusNames
  !insertmacro TonariusNameOf asked "kept-job-" 32 ""
  !insertmacro TonariusNameOf asked "account-settings-draft-" 64 ".json"
  !insertmacro TonariusNameOf asked "question-answers-" 64 ".json"
  !insertmacro TonariusNameOf library "library-draft-" 64 ".json"
  ; window-state.unreadable-<seconds>-<6 hex digits>.json
  StrLen $4 $R0
  ${If} $R3 == ""
  ${AndIf} $4 > 36
    IntOp $4 $4 - 11
    StrCpy $1 $R0 $4
    StrCpy $2 6
    StrCpy $3 ".json"
    Call un.TonariusNameMatches
    ${If} $R2 = 1
      StrCpy $2 $R0
      StrCpy $3 $1 1 -1
      StrCpy $R0 $1 24
      StrCpy $R1 "window-state.unreadable-"
      Call un.TonariusSameText
      ${If} $R2 = 1
      ${AndIf} $3 == "-"
        StrCpy $R0 $1 -1 24
        StrCpy $R1 "0123456789"
        Call un.TonariusAllOf
        ${IfThen} $R2 = 1 ${|} StrCpy $R3 asked ${|}
      ${EndIf}
      StrCpy $R0 $2
    ${EndIf}
  ${EndIf}
  Pop $R2
  Pop $R1
  Pop $4
  Pop $3
  Pop $2
  Pop $1
FunctionEnd

; The same, of a name that Tonarius gives a file of its own for a while too:
; being written (`<name>.<16 hex digits>.tmp`), which is always deleted, or put
; aside as others could open it (`<name>.untrusted-<16 hex digits>`), which
; goes as the file does (src/paths.rs `is_own_temp`, `put_aside`).
Function un.TonariusKindOf
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $R0
  Push $R2
  Call un.TonariusNamedKind
  StrLen $4 $R0
  ${If} $R3 == ""
  ${AndIf} $4 > 21
    IntOp $0 $4 - 21
    StrCpy $0 $R0 $0
    StrCpy $1 "$0."
    StrCpy $2 16
    StrCpy $3 ".tmp"
    Call un.TonariusNameMatches
    ${If} $R2 = 1
      StrCpy $R0 $0
      Call un.TonariusNamedKind
      ${IfThen} $R3 != "" ${|} StrCpy $R3 remade ${|}
    ${ElseIf} $4 > 27
      IntOp $0 $4 - 27
      StrCpy $0 $R0 $0
      StrCpy $1 "$0.untrusted-"
      StrCpy $3 ""
      Call un.TonariusNameMatches
      ${If} $R2 = 1
        StrCpy $R0 $0
        Call un.TonariusNamedKind
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Pop $R2
  Pop $R0
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Has Tonarius's exe write down what in the data folder is Tonarius's own, where the
; person's things are, and which names here hold some of them
; (src/uninstall.rs). It only reads. One that hangs, on a drive that does not
; answer say, is ended after a minute. What it says of another folder than
; $TonariusDataDir is not taken.
Function un.TonariusAskPlaces
  Push $0
  Push $R0
  Push $R1
  Push $R2
  Push $R9
  StrCpy $TonariusPlacesTold 0
  InitPluginsDir
  nsExec::Exec /TIMEOUT=60000 '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-places "$PLUGINSDIR\places.txt"'
  Pop $0
  StrCpy $R9 $0
  ${If} $R9 == 0
    Call un.TonariusOpenPlaces
    Call un.TonariusNextPlace
    ${IfThen} $R1 == "" ${|} StrCpy $0 "" ${|}
    ${If} $R1 == "D"
      StrCpy $R1 $TonariusDataDir
      Call un.TonariusSameFolder
      ${If} $R2 = 1
        ${Do}
          FileReadUTF16LE $0 $R0
          ${IfThen} $R0 == "" ${|} ${ExitDo} ${|}
          ${If} $R0 == ".$\n"
            StrCpy $TonariusPlacesTold 1
            ${ExitDo}
          ${EndIf}
        ${Loop}
      ${Else}
        StrCpy $R9 "$R9, of $R0"
      ${EndIf}
    ${EndIf}
    ${IfThen} $0 != "" ${|} FileClose $0 ${|}
  ${EndIf}
  ${If} $TonariusPlacesTold <> 1
  ${AndIf} $UpdateMode <> 1
    DetailPrint "Could not tell where your accounts, Library and projects are (tonarius --uninstall-places: $R9)."
  ${EndIf}
  ClearErrors
  Pop $R9
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $0
FunctionEnd

; places.txt, open in $0; "" where it does not open.
Function un.TonariusOpenPlaces
  ClearErrors
  FileOpen $0 "$PLUGINSDIR\places.txt" r
  ${IfThen} ${Errors} ${|} StrCpy $0 "" ${|}
FunctionEnd

; The next line of places.txt, open in $0: its kind in $R1, "" after the last
; one, and what it says in $R0.
Function un.TonariusNextPlace
  StrCpy $R1 ""
  ${IfThen} $0 == "" ${|} Return ${|}
  FileReadUTF16LE $0 $R0
  StrCpy $R1 $R0 1
  StrCpy $R0 $R0 -1 1
  ${If} $R1 == "."
  ${OrIf} $R1 == ""
    StrCpy $R1 ""
    FileClose $0
    ClearErrors
  ${EndIf}
FunctionEnd

; Whether the name $R0 at the top of the data folder is to stay, in $R2, as
; something of the person's is in it, or may be: that could not be told. For $R0
; "", whether any is that would go otherwise.
Function un.TonariusIsHeld
  StrCpy $R2 1
  ${IfThen} $TonariusPlacesTold <> 1 ${|} Return ${|}
  StrCpy $R2 0
  Push $0
  Push $1
  Push $R0
  Push $R1
  Push $R3
  StrCpy $1 $R0
  Call un.TonariusOpenPlaces
  ${Do}
    Call un.TonariusNextPlace
    ${IfThen} $R1 == "" ${|} ${ExitDo} ${|}
    ${If} $R1 == "H"
    ${AndIf} $R2 = 0
      ${If} $1 == ""
        Call un.TonariusKindOf
        ${If} $R3 == remade
        ${OrIf} $R3 == core
        ${OrIf} $R3 == asked
        ${OrIf} $R3 == says
          StrCpy $R2 1
        ${EndIf}
      ${Else}
        StrCpy $R1 $1
        Call un.TonariusSameText
      ${EndIf}
    ${EndIf}
  ${Loop}
  Pop $R3
  Pop $R1
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd

; Deletes what is of $TonariusKind at the top of the data folder, but for what is
; held, which is noted.
Function un.TonariusTakeKind
  Push $0
  Push $1
  Push $R0
  Push $R2
  Push $R3
  FindFirst $0 $1 "$TonariusDataDir\*"
  ${DoWhile} $1 != ""
    StrCpy $R0 $1
    Call un.TonariusKindOf
    ${If} $R3 == $TonariusKind
      Call un.TonariusIsHeld
      ${If} $R2 <> 0
        StrCpy $TonariusItem "$TonariusDataDir\$1"
        StrCpy $TonariusItemError "held"
        Call un.TonariusLeaveItem
      ${Else}
        Call un.TonariusTakeName
      ${EndIf}
    ${EndIf}
    FindNext $0 $1
  ${Loop}
  FindClose $0
  ClearErrors
  Pop $R3
  Pop $R2
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd

; Deletes the name $R0 at the top of the data folder: of a folder what the exe
; told to be Tonarius's own in it, then the folder, where nothing is left in it; a
; file where the exe told that. What stays is noted. That the data is still
; where the exe was asked about is made sure of again for each: another copy of
; Tonarius may have come to the folder they share, or this one's moved there.
Function un.TonariusTakeName
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $R0
  Push $R1
  Push $R2
  Push $R9
  StrCpy $1 $R0
  StrCpy $TonariusItem "$TonariusDataDir\$1"
  Call un.TonariusDataRoot
  StrCpy $R1 $TonariusDataDir
  Call un.TonariusSameText
  ${If} $R0 == ""
  ${OrIf} $R2 = 0
    StrCpy $TonariusItemError "other"
  ${Else}
    StrCpy $TonariusItemError ""
  ${EndIf}
  ${If} $TonariusItemError != ""
    ${IfThen} ${FileExists} "$TonariusItem" ${|} Call un.TonariusLeaveItem ${|}
    Goto done
  ${EndIf}

  ; $2 what begins an entry of the folder, $3 its length, $4 what was noted so far.
  StrCpy $2 "$1\"
  StrLen $3 $2
  StrCpy $4 $TonariusLeftCount
  Call un.TonariusOpenPlaces
  ${Do}
    Call un.TonariusNextPlace
    ${IfThen} $R1 == "" ${|} ${ExitDo} ${|}
    ${If} $R1 == "O"
      StrCpy $R9 $R0
      StrCpy $R0 $R9 $3
      StrCpy $R1 $2
      Call un.TonariusSameText
      ${If} $R2 = 0
        StrCpy $R0 $R9
        StrCpy $R1 $1
        Call un.TonariusSameText
      ${EndIf}
      ${If} $R2 = 1
        !insertmacro TonariusRemove "un." "$TonariusDataDir\$R9"
      ${EndIf}
    ${EndIf}
  ${Loop}

  ; $4 1 where something of Tonarius's own could not go, which is noted.
  ${If} $TonariusLeftCount = $4
    StrCpy $4 0
  ${Else}
    StrCpy $4 1
  ${EndIf}
  StrCpy $R0 "$TonariusDataDir\$1"
  Call un.TonariusFullPath
  StrCpy $TonariusItem $R0
  StrCpy $TonariusItemPlace ""
  StrCpy $TonariusItemMayBeLink 0
  StrCpy $TonariusItemAccess ${TONARIUS_DELETE}
  Call un.TonariusOpenItem
  ${If} $TonariusItemHandle P= -1
    ; ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND: gone.
    ${If} $TonariusItemError != 2
    ${AndIf} $TonariusItemError != 3
    ${AndIf} $4 = 0
      Call un.TonariusLeaveItem
    ${EndIf}
    Goto done
  ${EndIf}
  IntOp $3 $TonariusItemAttributes & 0x10 ; FILE_ATTRIBUTE_DIRECTORY
  ${If} $3 = 0
    StrCpy $TonariusItemError "stray"
  ${Else}
    Call un.TonariusDropItem
  ${EndIf}
  !insertmacro TonariusCloseItem
  ${If} $TonariusItemError == 145 ; ERROR_DIR_NOT_EMPTY
    Call un.TonariusNoteStrays
  ${ElseIf} $TonariusItemError != 0
  ${AndIf} $4 = 0
    Call un.TonariusLeaveItem
  ${EndIf}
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

; Notes what is still in the folder $1 of the data folder and is not Tonarius's: all
; of it, where nothing of Tonarius's own stayed ($4 0).
Function un.TonariusNoteStrays
  Push $0
  Push $2
  Push $R0
  Push $R2
  FindFirst $0 $2 "$TonariusDataDir\$1\*"
  ${DoWhile} $2 != ""
    ${If} $2 != "."
    ${AndIf} $2 != ".."
      StrCpy $R2 0
      ${If} $4 = 1
        StrCpy $R0 "$1\$2"
        Call un.TonariusIsOwn
      ${EndIf}
      ${If} $R2 = 0
        StrCpy $TonariusItem "$TonariusDataDir\$1\$2"
        StrCpy $TonariusItemError "stray"
        Call un.TonariusLeaveItem
      ${EndIf}
    ${EndIf}
    FindNext $0 $2
  ${Loop}
  FindClose $0
  Pop $R2
  Pop $R0
  Pop $2
  Pop $0
FunctionEnd

; Whether the exe told $R0, a path in the data folder, to be Tonarius's own, in $R2.
Function un.TonariusIsOwn
  Push $0
  Push $1
  Push $R0
  Push $R1
  StrCpy $1 $R0
  StrCpy $R2 0
  Call un.TonariusOpenPlaces
  ${Do}
    Call un.TonariusNextPlace
    ${IfThen} $R1 == "" ${|} ${ExitDo} ${|}
    ${If} $R1 == "O"
    ${AndIf} $R2 = 0
      StrCpy $R1 $1
      Call un.TonariusSameText
    ${EndIf}
  ${Loop}
  Pop $R1
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd

; Whether a core has its lock (src/coreproc.rs `hold_data_dir`), in $R2: the file
; stays when it ends. One that does not open may be held.
Function un.TonariusCoreRuns
  Push $0
  Push $1
  StrCpy $R2 1
  StrCpy $1 "$TonariusDataDir\core\core.lock"
  ; GENERIC_READ, shared with everyone; OPEN_EXISTING.
  System::Call 'kernel32::CreateFileW(w r1, i 0x80000000, i 7, p 0, i 3, i 0, p 0) p .r0 ?e'
  Pop $1
  ${If} $0 P= -1
    ${If} $1 = 2
    ${OrIf} $1 = 3
      StrCpy $R2 0
    ${EndIf}
  ${Else}
    ; All of it, at once or not at all.
    System::Call 'kernel32::LockFile(p r0, i 0, i 0, i -1, i -1) i .r1'
    ${IfThen} $1 <> 0 ${|} StrCpy $R2 0 ${|}
    System::Call 'kernel32::CloseHandle(p r0)'
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Opens Tonarius's exe for itself alone, its handle in $0, -1 where that fails: a
; running exe opens for no writing, and until the handle is closed Windows
; starts none from it. A virus scanner has a file for a moment: tried for five
; seconds.
Function un.TonariusHoldExe
  Push $1
  Push $2
  StrCpy $2 "$INSTDIR\${MAINBINARYNAME}.exe"
  ${For} $1 1 10
    ; GENERIC_READ | GENERIC_WRITE, not shared; OPEN_EXISTING;
    ; FILE_FLAG_OPEN_REPARSE_POINT.
    System::Call 'kernel32::CreateFileW(w r2, i 0xC0000000, i 0, p 0, i 3, i 0x00200000, p 0) p .r0 ?e'
    Exch $3
    ${If} $3 = 5
      ; A folder it cannot write, its data in the shared one. That no Tonarius has
      ; the exe open was asked already (un.TonariusCheckIfRunning).
      System::Call 'kernel32::CreateFileW(w r2, i 0x80000000, i 0, p 0, i 3, i 0x00200000, p 0) p .r0'
    ${EndIf}
    Pop $3
    ${IfThen} $0 P<> -1 ${|} ${ExitFor} ${|}
    Sleep 500
  ${Next}
  Pop $2
  Pop $1
FunctionEnd

; Takes Tonarius's data, once its window is closed and its core stopped, and with
; its exe held so that neither starts again meanwhile. Not on an update. A
; silent uninstall, which has no one to tell, keeps all but the core's copies.
Function un.TonariusClean
  ${If} $UpdateMode = 1
    Return
  ${EndIf}
  Push $0
  Push $R0
  Push $R1
  Push $R2
  StrCpy $TonariusTook 0
  StrCpy $TonariusKeptAll ""
  ; Another copy may have come to the data meanwhile, or this one's may be in
  ; another folder by now, which the exe was not asked about.
  Call un.TonariusDataRoot
  StrCpy $R1 $TonariusDataDir
  Call un.TonariusSameText
  ${If} $R0 == ""
  ${OrIf} $TonariusDataDir == ""
    StrCpy $TonariusKeptAll "${TONARIUS_KEPT_OTHERS}"
  ${ElseIf} $R2 = 0
    StrCpy $TonariusKeptAll "${TONARIUS_KEPT_MOVED}"
  ${ElseIf} $TonariusCoreStopped <> 1
    StrCpy $TonariusKeptAll "${TONARIUS_KEPT_CORE}"
  ${ElseIf} $TonariusAppClosed <> 1
    StrCpy $TonariusKeptAll "${TONARIUS_KEPT_WINDOW}"
  ${ElseIf} $TonariusPlacesTold <> 1
    StrCpy $TonariusKeptAll "${TONARIUS_KEPT_UNTOLD}"
  ${Else}
    Call un.TonariusHoldExe
    ${If} $0 P= -1
      StrCpy $TonariusKeptAll "${TONARIUS_KEPT_WINDOW}"
    ${Else}
      ; Started again since it was stopped?
      Call un.TonariusCoreRuns
      ${If} $R2 <> 0
        StrCpy $TonariusKeptAll "${TONARIUS_KEPT_CORE}"
      ${Else}
        StrCpy $TonariusTook 1
        StrCpy $TonariusKind core
        Call un.TonariusTakeKind
        ${IfNot} ${Silent}
          StrCpy $TonariusTook 2
          StrCpy $TonariusKind remade
          Call un.TonariusTakeKind
          ${If} $TonariusBox = 1
            StrCpy $TonariusTook 3
            StrCpy $TonariusKind asked
            Call un.TonariusTakeKind
            StrCpy $R0 ""
            Call un.TonariusIsHeld
            ${If} $R2 = 0
              StrCpy $TonariusTook 4
              StrCpy $TonariusKind says
              Call un.TonariusTakeKind
            ${EndIf}
          ${EndIf}
        ${EndIf}
      ${EndIf}
      System::Call 'kernel32::CloseHandle(p r0)'
    ${EndIf}
  ${EndIf}
  ${If} $TonariusKeptAll != ""
    DetailPrint "${TONARIUS_KEPT_ALL} $TonariusKeptAll"
  ${EndIf}
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $0
FunctionEnd

; Whether Tonarius's exe is still there, in $TonariusProgramStays. With it stays what
; it is uninstalled again by: the uninstaller, the entry in Installed apps, and
; what names this folder (installer.nsi). An update puts its own there.
Function un.TonariusSeeProgram
  Push $0
  Push $1
  StrCpy $TonariusProgramStays 0
  StrCpy $0 "$INSTDIR\${MAINBINARYNAME}.exe"
  System::Call 'kernel32::GetFileAttributesW(w r0) i .r1'
  ${If} $1 <> -1
  ${AndIf} $UpdateMode <> 1
    ; A folder of its name is the person's.
    IntOp $1 $1 & 0x10 ; FILE_ATTRIBUTE_DIRECTORY
    ${IfThen} $1 = 0 ${|} StrCpy $TonariusProgramStays 1 ${|}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Says $R9 on the last page, else to a silent run's caller, else in the log.
Function un.TonariusStaysLine
  ${If} $TonariusStaysList P<> 0
    SendMessage $TonariusStaysList 0xC2 0 "STR:$R9$\r$\n" ; EM_REPLACESEL
  ${ElseIf} ${Silent}
    Call un.TonariusTellCaller
  ${Else}
    DetailPrint "$R9"
  ${EndIf}
FunctionEnd

; Says $R9 under its heading.
Function un.TonariusStaysItem
  ${If} $TonariusStaysHead != ""
    Push $R9
    ${If} $TonariusStaysSaid = 1
      StrCpy $R9 ""
      Call un.TonariusStaysLine
    ${EndIf}
    StrCpy $R9 $TonariusStaysHead
    Call un.TonariusStaysLine
    Pop $R9
    StrCpy $TonariusStaysHead ""
  ${EndIf}
  StrCpy $TonariusStaysSaid 1
  StrCpy $R9 "    $R9"
  Call un.TonariusStaysLine
FunctionEnd

; Says which names of $TonariusKind are still at the top of the folder $R0, on as
; few lines as they fit; "any" for all, "" for those that are not Tonarius's. One
; that holds something of the person's is marked.
Function un.TonariusTellKind
  Push $0
  Push $1
  Push $2
  Push $R0
  Push $R2
  Push $R3
  Push $R9
  StrCpy $R9 ""
  StrCpy $2 $R0
  ${If} $2 != ""
    FindFirst $0 $1 "$2\*"
    ${DoWhile} $1 != ""
      ${If} $1 != "."
      ${AndIf} $1 != ".."
        StrCpy $R0 $1
        Call un.TonariusKindOf
        ${If} $TonariusKind == "any"
          StrCpy $R3 "any"
        ${ElseIf} $R0 == "${MAINBINARYNAME}.exe"
        ${OrIf} $R0 == "uninstall.exe"
          StrCpy $R3 program
        ${EndIf}
        ${If} $R3 == $TonariusKind
          ${If} $TonariusPlacesTold = 1
            ${If} $R3 == remade
            ${OrIf} $R3 == core
            ${OrIf} $R3 == asked
            ${OrIf} $R3 == says
              Call un.TonariusIsHeld
              ${IfThen} $R2 <> 0 ${|} StrCpy $1 "$1 (${TONARIUS_STAYS_HELD})" ${|}
            ${EndIf}
          ${EndIf}
          ${If} $R9 == ""
            StrCpy $R9 "$2: $1"
          ${Else}
            StrCpy $R9 "$R9, $1"
          ${EndIf}
          StrLen $R0 $R9
          ${If} $R0 > 400
            Call un.TonariusStaysItem
            StrCpy $R9 ""
          ${EndIf}
        ${EndIf}
      ${EndIf}
      FindNext $0 $1
    ${Loop}
    FindClose $0
    ${IfThen} $R9 != "" ${|} Call un.TonariusStaysItem ${|}
  ${EndIf}
  ClearErrors
  Pop $R9
  Pop $R3
  Pop $R2
  Pop $R0
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

!macro TonariusTellKind KIND HEAD
  StrCpy $TonariusStaysHead "${HEAD}"
  StrCpy $TonariusKind "${KIND}"
  StrCpy $R0 $TonariusDataDir
  Call un.TonariusTellKind
!macroend

; What Tonarius's exe told of the kind $R3, and of $R2, which cannot be reached now.
Function un.TonariusTellPlaces
  Push $0
  Push $R0
  Push $R1
  Push $R9
  StrCpy $0 ""
  ${IfThen} $TonariusPlacesTold = 1 ${|} Call un.TonariusOpenPlaces ${|}
  ${Do}
    Call un.TonariusNextPlace
    ${IfThen} $R1 == "" ${|} ${ExitDo} ${|}
    ${If} $R1 == $R3
      StrCpy $R9 $R0
      Call un.TonariusStaysItem
    ${ElseIf} $R1 == $R2
      StrCpy $R9 "$R0 (${TONARIUS_STAYS_UNREACHABLE})"
      Call un.TonariusStaysItem
    ${EndIf}
  ${Loop}
  Pop $R9
  Pop $R1
  Pop $R0
  Pop $0
FunctionEnd

!macro TonariusTellPlaces KIND AWAY HEAD
  StrCpy $TonariusStaysHead "${HEAD}"
  StrCpy $R3 "${KIND}"
  StrCpy $R2 "${AWAY}"
  Call un.TonariusTellPlaces
!macroend

; Says all that stayed, and where.
Function un.TonariusTellStays
  Push $0
  Push $R0
  Push $R1
  Push $R2
  Push $R3
  Push $R9
  StrCpy $TonariusStaysSaid 0
  ${If} $TonariusKeptAll != ""
    StrCpy $TonariusStaysHead "${TONARIUS_KEPT_ALL}"
    StrCpy $R9 $TonariusKeptAll
    Call un.TonariusStaysItem
  ${EndIf}
  ; All of them, where a message has room for the first (un.TonariusLeaveItem).
  StrCpy $TonariusStaysHead "${TONARIUS_STAYS_LEFT}"
  ClearErrors
  FileOpen $0 "$PLUGINSDIR\left.txt" r
  ${IfNot} ${Errors}
    ${Do}
      FileReadUTF16LE $0 $R9
      ${IfThen} $R9 == "" ${|} ${ExitDo} ${|}
      StrCpy $R9 $R9 -1
      Call un.TonariusStaysItem
    ${Loop}
    FileClose $0
  ${EndIf}
  ClearErrors

  !insertmacro TonariusTellPlaces "A" "U" "${TONARIUS_STAYS_ACCOUNTS}"
  !insertmacro TonariusTellPlaces "L" "M" "${TONARIUS_STAYS_LIBRARY}"
  ; Under the same heading, where the person's own folder came first.
  StrCpy $0 $TonariusStaysHead
  !insertmacro TonariusTellKind library "$0"
  !insertmacro TonariusTellPlaces "F" "G" "${TONARIUS_STAYS_PROJECTS}"
  !insertmacro TonariusTellPlaces "T" "V" "${TONARIUS_STAYS_TEMPORARY}"
  !insertmacro TonariusTellPlaces "E" "none" "${TONARIUS_STAYS_ENVIRONMENTS}"
  Call un.TonariusTellUnread
  StrCpy $0 $TonariusStaysHead
  !insertmacro TonariusTellKind environments "$0"
  ${If} $TonariusPlacesTold <> 1
    StrCpy $TonariusStaysHead "${TONARIUS_STAYS_UNTOLD}"
    StrCpy $R9 "${TONARIUS_STAYS_UNTOLD_MORE}"
    Call un.TonariusStaysItem
  ${EndIf}
  !insertmacro TonariusTellPlaces "P" "none" "${TONARIUS_STAYS_CALLS}"
  ; What was to go and did not is among what could not be removed.
  ; The answers are named only where there are some and they were not to go:
  ; most people never had a question page, nor answers they did not send.
  StrCpy $0 "${TONARIUS_STAYS_ASKED}"
  ${If} $TonariusTook < 3
  ${AndIf} $TonariusDataDir != ""
    ${If} ${FileExists} "$TonariusDataDir\question-pages\*.*"
    ${OrIf} ${FileExists} "$TonariusDataDir\question-answers*.json"
      StrCpy $0 "${TONARIUS_STAYS_ASKED_ANSWERS}"
    ${EndIf}
  ${EndIf}
  StrCpy $TonariusStaysHead $0
  ${If} $TonariusTook < 3
    !insertmacro TonariusTellKind asked "$0"
  ${EndIf}
  ${If} $TonariusTook < 4
    StrCpy $0 $TonariusStaysHead
    !insertmacro TonariusTellKind says "$0"
  ${EndIf}
  !insertmacro TonariusTellKind nvidia "${TONARIUS_STAYS_NVIDIA}"
  StrCpy $TonariusStaysHead "${TONARIUS_STAYS_REMADE}"
  ${If} $TonariusTook < 1
    !insertmacro TonariusTellKind core "${TONARIUS_STAYS_REMADE}"
  ${EndIf}
  ${If} $TonariusTook < 2
    StrCpy $0 $TonariusStaysHead
    !insertmacro TonariusTellKind remade "$0"
  ${EndIf}
  !insertmacro TonariusTellKind "" "${TONARIUS_STAYS_OTHER}"
  ${If} $TonariusDataDir != $INSTDIR
    StrCpy $TonariusKind "any"
    StrCpy $R0 $INSTDIR
    Call un.TonariusTellKind
  ${EndIf}
  ${If} $TonariusStaysSaid = 0
    StrCpy $R9 "${TONARIUS_STAYS_NOTHING}"
    Call un.TonariusStaysLine
  ${EndIf}
  Pop $R9
  Pop $R3
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $0
FunctionEnd

; Says that the list of environments does not read, where it does not.
Function un.TonariusTellUnread
  ${IfThen} $TonariusPlacesTold <> 1 ${|} Return ${|}
  Push $0
  Push $R0
  Push $R1
  Push $R9
  Call un.TonariusOpenPlaces
  ${Do}
    Call un.TonariusNextPlace
    ${IfThen} $R1 == "" ${|} ${ExitDo} ${|}
    ${If} $R1 == "X"
      StrCpy $R9 "${TONARIUS_STAYS_ENVIRONMENTS_UNREAD}"
      Call un.TonariusStaysItem
    ${EndIf}
  ${Loop}
  Pop $R9
  Pop $R1
  Pop $R0
  Pop $0
FunctionEnd

; The first page: where Tonarius is, and the box, which starts unticked.
Var TonariusAskBox
Function un.TonariusAskPage
  Call un.SkipIfPassive
  !insertmacro MUI_HEADER_TEXT "${TONARIUS_ASK_TITLE}" "${TONARIUS_ASK_SUBTITLE}"
  Push $0
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 9u "${TONARIUS_ASK_FOLDER}"
  Pop $0
  ${NSD_CreateText} 0 10u 100% 12u "$INSTDIR"
  Pop $0
  SendMessage $0 0xCF 1 0 ; EM_SETREADONLY
  ${NSD_CreateLabel} 0 27u 100% 18u "${TONARIUS_ASK_ALWAYS}"
  Pop $0
  ${NSD_CreateCheckbox} 0 50u 100% 10u "${TONARIUS_ASK_BOX}"
  Pop $TonariusAskBox
  ${IfThen} $TonariusBox = 1 ${|} SendMessage $TonariusAskBox ${BM_SETCHECK} 1 0 ${|}
  ${NSD_CreateLabel} 12u 62u -12u 26u "${TONARIUS_ASK_BOX_MORE}"
  Pop $0
  ${NSD_CreateLabel} 0 95u 100% 35u "${TONARIUS_ASK_NEVER}"
  Pop $0
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^UninstallBtn)"
  nsDialogs::Show
  Pop $0
FunctionEnd
Function un.TonariusAskLeave
  Push $0
  StrCpy $TonariusBox 0
  SendMessage $TonariusAskBox ${BM_GETCHECK} 0 0 $0
  ${IfThen} $0 = 1 ${|} StrCpy $TonariusBox 1 ${|}
  Pop $0
FunctionEnd

; The last page.
Function un.TonariusStaysPage
  Call un.SkipIfPassive
  ${IfThen} $UpdateMode = 1 ${|} Abort ${|}
  ${If} $TonariusProgramStays = 1
    !insertmacro MUI_HEADER_TEXT "${TONARIUS_UNFINISHED_TITLE}" "${TONARIUS_UNFINISHED_SUBTITLE}"
  ${Else}
    !insertmacro MUI_HEADER_TEXT "${TONARIUS_STAYS_TITLE}" "${TONARIUS_STAYS_SUBTITLE}"
  ${EndIf}
  Push $0
  nsDialogs::Create 1018
  Pop $0
  ; A list to read, scroll and copy from: WS_CHILD | WS_VISIBLE | WS_VSCROLL |
  ; WS_TABSTOP | ES_READONLY | ES_AUTOVSCROLL | ES_MULTILINE, WS_EX_CLIENTEDGE.
  nsDialogs::CreateControl "EDIT" 0x50210844 0x200 0 0 100% 100% ""
  Pop $TonariusStaysList
  SendMessage $TonariusStaysList 0xC5 0 0 ; EM_SETLIMITTEXT: as long as it gets
  Call un.TonariusTellStays
  SendMessage $TonariusStaysList 0xB1 0 0 ; EM_SETSEL: back to its start
  SendMessage $TonariusStaysList 0xB7 0 0 ; EM_SCROLLCARET
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^CloseBtn)"
  GetDlgItem $0 $HWNDPARENT 3
  EnableWindow $0 0
  GetDlgItem $0 $HWNDPARENT 2
  EnableWindow $0 0
  nsDialogs::Show
  Pop $0
FunctionEnd
