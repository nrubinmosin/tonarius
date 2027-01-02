; What the setup and the uninstaller do to files and folders that are there
; already: delete them, or make them the user's alone. Not with NSIS's Delete
; and RMDir /r, nor with icacls /T: those go by path, and through a junction
; inside the folder, whatever that leads to.
;
; Each item is opened itself (of a link, the link and never what it leads to)
; and shown by its handle to be where it is meant to be; what is done is done
; through that handle. The first one stays open, not shared for deletion, while
; what is in it is worked through: Windows then lets no one move it or a folder
; above it, and a link put in their place since the check shows in the handle's
; path. So another user of this PC, whom a folder above may be open to, cannot
; turn either to files that are not Tonarius's.
;
; Included by hooks.nsh, whose TonariusLinkOnTheWay it uses.

; The item to open, its full path, and where its handle must say it is: ""
; for the first one, which no link may be at or on the way to.
Var TonariusItem
Var TonariusItemPlace
Var TonariusItemAccess
; 1 where the first item may itself be a link, to be taken away.
Var TonariusItemMayBeLink
; 1 where the item to delete is a file of Tonarius's: a folder of its name stays.
Var TonariusItemFileOnly
; What comes back: -1 for the handle when it could not be opened or is not
; where it is meant to be, and then why: Windows' error, "link", "moved" or
; "unnamed", where its drive does not tell where anything is.
Var TonariusItemHandle
Var TonariusItemAttributes
Var TonariusItemError
; The link found at the first item or on the way to it.
Var TonariusItemLink
; The item's path as Windows takes one of any length.
Var TonariusItemLong
; How the first item's place names its volume, and so every other's.
Var TonariusItemForm

; What stays though it was to go, for the person: a line each.
Var TonariusLeft
Var TonariusLeftCount
Var TonariusLeftLink
Var TonariusLeftMore

; FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES: enough to keep it from moving.
!define TONARIUS_HOLD 0x81
; DELETE, WRITE_DAC and WRITE_OWNER, each with FILE_READ_ATTRIBUTES.
!define TONARIUS_DELETE 0x10080
!define TONARIUS_WRITE_DAC 0x40080
!define TONARIUS_WRITE_OWNER 0x80080

!macro TonariusCloseItem
  System::Call 'kernel32::CloseHandle(p $TonariusItemHandle)'
!macroend

!macro TonariusItemFunctions UN
; Whether $R0 and $R1 are one name as NTFS compares them, in $R2: unit by
; unit but for the case. NSIS's own == goes by the language, in which
; "Straße" is "Strasse", two folders on disk.
Function ${UN}TonariusSameText
  System::Call 'kernel32::CompareStringOrdinal(w R0, i -1, w R1, i -1, i 1) i .R2'
  ${If} $R2 = 2 ; CSTR_EQUAL
    StrCpy $R2 1
  ${Else}
    StrCpy $R2 0
  ${EndIf}
FunctionEnd

; Where the handle $R1's file is, its volume named as $TonariusItemForm says, in $R0;
; "" when that cannot be told.
Function ${UN}TonariusPlaceOf
  Push $0
  System::Call 'kernel32::GetFinalPathNameByHandleW(p R1, w .R0, i ${NSIS_MAX_STRLEN}, i $TonariusItemForm) i .r0'
  ${If} $0 = 0
  ${OrIf} $0 >= ${NSIS_MAX_STRLEN}
    StrCpy $R0 ""
  ${EndIf}
  Pop $0
FunctionEnd

Function ${UN}TonariusOpenItem
  Push $0
  Push $1
  Push $R0
  Push $R1
  Push $R2
  Push $R9
  StrCpy $0 $TonariusItem 2
  ${If} $0 == "\\"
    StrCpy $0 $TonariusItem "" 1
    StrCpy $TonariusItemLong "\\?\UNC$0"
  ${Else}
    StrCpy $TonariusItemLong "\\?\$TonariusItem"
  ${EndIf}
  StrCpy $TonariusItemAttributes 0
  ; Shared for reading and writing, not for deleting; OPEN_EXISTING;
  ; FILE_FLAG_BACKUP_SEMANTICS (a folder) | FILE_FLAG_OPEN_REPARSE_POINT.
  StrCpy $0 $TonariusItemLong
  System::Call 'kernel32::CreateFileW(w r0, i $TonariusItemAccess, i 3, p 0, i 3, i 0x02200000, p 0) p .r1 ?e'
  Pop $TonariusItemError
  StrCpy $TonariusItemHandle $1
  ${If} $TonariusItemHandle P= -1
    Goto done
  ${EndIf}
  StrCpy $R1 $TonariusItemHandle
  ${If} $TonariusItemPlace == ""
    ; By the drive's letter, else by the volume's GUID, its device or not at
    ; all: some RAM disks have only the last two.
    StrCpy $R9 0
    !ifdef TONARIUS_CASES
      ReadEnvStr $R9 TONARIUS_CASES_PLACES
    !endif
    ${For} $R2 $R9 3
      StrCpy $TonariusItemForm "0124" 1 $R2
      Call ${UN}TonariusPlaceOf
      ${IfThen} $R0 != "" ${|} ${ExitFor} ${|}
    ${Next}
    ${If} $R2 > 3
      StrCpy $TonariusItemError "unnamed"
      Goto refuse
    ${EndIf}
  ${Else}
    Call ${UN}TonariusPlaceOf
  ${EndIf}
  StrCpy $0 $R0
  ${If} $TonariusItemPlace == ""
    ; Asked only now that it is held: what was found before may have moved.
    StrCpy $R1 $TonariusItem
    ${If} $TonariusItemMayBeLink = 1
      ${GetParent} "$R1" $R1
    ${EndIf}
    Call ${UN}TonariusLinkOnTheWay
    ${If} $R9 != ""
      StrCpy $TonariusItemLink $R9
      StrCpy $TonariusItemError "link"
      Goto refuse
    ${EndIf}
    ; And once more by its path: a link gone from it by now may have led the
    ; first opening elsewhere.
    StrCpy $R0 $TonariusItemLong
    System::Call 'kernel32::CreateFileW(w R0, i 0x80, i 7, p 0, i 3, i 0x02200000, p 0) p .R1'
    StrCpy $R0 ""
    ${If} $R1 P<> -1
      Call ${UN}TonariusPlaceOf
      System::Call 'kernel32::CloseHandle(p R1)'
    ${EndIf}
    StrCpy $TonariusItemPlace $0
  ${EndIf}
  StrCpy $R1 $TonariusItemPlace
  Call ${UN}TonariusSameText
  ${If} $R2 = 0
    StrCpy $TonariusItemError "moved"
    Goto refuse
  ${EndIf}
  ; BY_HANDLE_FILE_INFORMATION, 52 bytes: the attributes come first.
  System::Alloc 52
  Pop $0
  System::Call 'kernel32::GetFileInformationByHandle(p $TonariusItemHandle, p r0) i .r1 ?e'
  Pop $TonariusItemError
  System::Call '*$0(i .R0)'
  System::Free $0
  ${If} $1 <> 0
    StrCpy $TonariusItemAttributes $R0
    Goto done
  ${EndIf}
  refuse:
  !insertmacro TonariusCloseItem
  StrCpy $TonariusItemHandle -1
  done:
  Pop $R9
  Pop $R2
  Pop $R1
  Pop $R0
  Pop $1
  Pop $0
FunctionEnd

; Notes that $TonariusItem stays, and why ($TonariusItemError): in the log now, for the
; person at the end. A link that several were to go through is told once.
Function ${UN}TonariusLeaveItem
  Push $0
  ${If} $TonariusItemError == "link"
    ${If} $TonariusLeftLink == $TonariusItemLink
      Goto done
    ${EndIf}
    StrCpy $TonariusLeftLink $TonariusItemLink
    StrCpy $0 "$TonariusItem ($TonariusItemLink is a link or junction)"
  ${ElseIf} $TonariusItemError == "moved"
    StrCpy $0 "$TonariusItem (it is not where it was)"
  ${ElseIf} $TonariusItemError == "other"
    StrCpy $0 "$TonariusItem (another Tonarius's)"
  ${ElseIf} $TonariusItemError == "held"
    StrCpy $0 "$TonariusItem (something of yours is in it, or may be)"
  ${ElseIf} $TonariusItemError == "stray"
    StrCpy $0 "$TonariusItem (not known to be Tonarius's)"
  ${ElseIf} $TonariusItemError == "unnamed"
    StrCpy $0 "$TonariusItem (its drive does not tell where it is)"
  ${ElseIf} $TonariusItemError == "long"
    StrCpy $0 "$TonariusItem (its path is too long)"
  ${ElseIf} $TonariusItemError = 5
  ${OrIf} $TonariusItemError = 32
    StrCpy $0 "$TonariusItem (in use, or not yours to change)"
  ${Else}
    StrCpy $0 "$TonariusItem (Windows error $TonariusItemError)"
  ${EndIf}
  DetailPrint "Left as it is: $0"
  IntOp $TonariusLeftCount $TonariusLeftCount + 1
  Push $1
  !if "${UN}" == "un."
    ; All of them, for the last page (uninstall.nsh).
    InitPluginsDir
    FileOpen $1 "$PLUGINSDIR\left.txt" a
    FileSeek $1 0 END
    FileWriteUTF16LE $1 "$0$\n"
    FileClose $1
    ClearErrors
  !endif
  StrLen $1 "$TonariusLeft$0"
  ${If} $1 < 500
    StrCpy $TonariusLeft "$TonariusLeft$\n$0"
  ${Else}
    StrCpy $TonariusLeftMore "$\nand more, which the details list."
  ${EndIf}
  Pop $1
  done:
  Pop $0
FunctionEnd

; Deletes $TonariusItem and, of a folder, all in it. A link inside goes itself.
; One that cannot go is noted (TonariusLeaveItem), and the rest goes on.
Function ${UN}TonariusDeleteItem
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  StrCpy $0 $TonariusItem
  StrCpy $5 0
  StrCpy $TonariusItemAccess ${TONARIUS_DELETE}
  Call ${UN}TonariusOpenItem
  ${If} $TonariusItemHandle P= -1
    ; ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND: gone already.
    ${If} $TonariusItemError == 2
    ${OrIf} $TonariusItemError == 3
      Goto done
    ${EndIf}
    ${If} $TonariusItemError == 5
    ${OrIf} $TonariusItemError == 32
      ; A folder that may not go itself (a program has it open): what is in
      ; it still does.
      StrCpy $5 $TonariusItemError
      StrCpy $TonariusItemAccess ${TONARIUS_HOLD}
      Call ${UN}TonariusOpenItem
    ${EndIf}
    ${If} $TonariusItemHandle P= -1
      Call ${UN}TonariusLeaveItem
      Goto done
    ${EndIf}
  ${EndIf}
  StrCpy $1 $TonariusItemHandle
  StrCpy $2 $TonariusItemPlace
  IntOp $3 $TonariusItemAttributes & 0x10 ; FILE_ATTRIBUTE_DIRECTORY
  ${If} $3 <> 0
  ${AndIf} $TonariusItemFileOnly = 1
    !insertmacro TonariusCloseItem
    StrCpy $TonariusItemError "stray"
    Call ${UN}TonariusLeaveItem
    Goto done
  ${EndIf}
  IntOp $3 $TonariusItemAttributes & 0x410 ; FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY
  ${If} $3 = 0x10
    ClearErrors
    FindFirst $3 $4 "$TonariusItemLong\*"
    ; One that cannot be listed stays, and is named.
    ${IfThen} ${Errors} ${|} StrCpy $5 5 ${|}
    ${DoWhile} $4 != ""
      ${If} $4 != "."
      ${AndIf} $4 != ".."
        StrCpy $TonariusItem "$0\$4"
        StrCpy $TonariusItemPlace "$2\$4"
        Call ${UN}TonariusItemFits
        ${If} $TonariusItemError == "long"
          Call ${UN}TonariusLeaveItem
        ${Else}
          Call ${UN}TonariusDeleteItem
        ${EndIf}
      ${EndIf}
      FindNext $3 $4
    ${Loop}
    FindClose $3
  ${EndIf}
  ${If} $5 = 0
    StrCpy $TonariusItemHandle $1
    Call ${UN}TonariusDropItem
    StrCpy $5 $TonariusItemError
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r1)'
  ; ERROR_DIR_NOT_EMPTY: what is still in it has been noted.
  ${If} $5 <> 0
  ${AndIf} $5 <> 145
    StrCpy $TonariusItem $0
    StrCpy $TonariusItemError $5
    Call ${UN}TonariusLeaveItem
  ${EndIf}
  done:
  ClearErrors
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; Whether NSIS's strings hold $TonariusItemPlace, the longer of the two:
; $TonariusItemError "long" where it may have been cut.
Function ${UN}TonariusItemFits
  Push $0
  Push $1
  StrCpy $TonariusItemError ""
  StrLen $0 $TonariusItemPlace
  IntOp $1 ${NSIS_MAX_STRLEN} - 8
  ${If} $0 >= $1
    StrCpy $TonariusItemError "long"
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

; Deletes what $TonariusItemHandle has open for it, once the handle is closed;
; $TonariusItemError 0 or why not. FileDispositionInfoEx: the name goes at once,
; and so does a read-only file; a volume that has no such thing (FAT) takes
; FileDispositionInfo.
Function ${UN}TonariusDropItem
  Push $0
  System::Call 'kernel32::SetFileInformationByHandle(p $TonariusItemHandle, i 21, *i 0x13, i 4) i .r0 ?e'
  Pop $TonariusItemError
  ${If} $0 = 0
  ${AndIf} $TonariusItemError <> 145
    System::Call 'kernel32::SetFileInformationByHandle(p $TonariusItemHandle, i 4, *i 1, i 1) i .r0 ?e'
    Pop $TonariusItemError
  ${EndIf}
  ${If} $0 <> 0
    StrCpy $TonariusItemError 0
  ${EndIf}
  Pop $0
FunctionEnd
!macroend

; Deletes PATH, a file or a folder with all in it, unless a link or junction
; is at it or on the way to it: what that leads to is not this install's.
!macro TonariusRemove UN PATH
  Push $R0
  StrCpy $R0 "${PATH}"
  Call ${UN}TonariusFullPath
  StrCpy $TonariusItem $R0
  StrCpy $TonariusItemPlace ""
  StrCpy $TonariusItemMayBeLink 0
  ${If} $TonariusItem != ""
    Call ${UN}TonariusDeleteItem
  ${EndIf}
  Pop $R0
!macroend

; The same for PATH, a file: a folder of that name is not this install's.
!macro TonariusRemoveFile UN PATH
  StrCpy $TonariusItemFileOnly 1
  !insertmacro TonariusRemove "${UN}" "${PATH}"
  StrCpy $TonariusItemFileOnly 0
!macroend

; What the setup makes private: how many items it could not, the first of them
; and why.
Var TonariusClaimFailed
Var TonariusClaimFirst
Var TonariusClaimError
; The security descriptors, for the install folder, a folder and a file in it.
Var TonariusClaimRoot
Var TonariusClaimFolder
Var TonariusClaimFile
; 1 to go into the folder.
Var TonariusClaimInside

; Makes $TonariusItem the user's: the DACL first, which gives the right to change
; the owner. What is set is just what it is given here, no propagation of
; Windows' own; a link gets it itself. A failure is counted, and the rest goes
; on, so that as much as can be is private.
Function TonariusClaimItem
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  StrCpy $0 $TonariusItem
  StrCpy $4 $TonariusClaimRoot
  ${If} $TonariusItemPlace != ""
    StrCpy $4 ""
  ${EndIf}
  StrCpy $TonariusItemAccess ${TONARIUS_WRITE_DAC}
  Call TonariusOpenItem
  ${If} $TonariusItemHandle P= -1
    Goto closed
  ${EndIf}
  StrCpy $2 $TonariusItemPlace
  ${If} $4 == ""
    IntOp $1 $TonariusItemAttributes & 0x10 ; FILE_ATTRIBUTE_DIRECTORY
    StrCpy $4 $TonariusClaimFile
    ${IfThen} $1 <> 0 ${|} StrCpy $4 $TonariusClaimFolder ${|}
  ${EndIf}
  ; DACL_SECURITY_INFORMATION, then OWNER_SECURITY_INFORMATION.
  System::Call 'advapi32::SetKernelObjectSecurity(p $TonariusItemHandle, i 4, p r4) i .r1 ?e'
  Pop $TonariusItemError
  !insertmacro TonariusCloseItem
  ${IfThen} $1 = 0 ${|} Goto failed ${|}
  StrCpy $TonariusItemAccess ${TONARIUS_WRITE_OWNER}
  Call TonariusOpenItem
  ${IfThen} $TonariusItemHandle P= -1 ${|} Goto closed ${|}
  System::Call 'advapi32::SetKernelObjectSecurity(p $TonariusItemHandle, i 1, p r4) i .r1 ?e'
  Pop $TonariusItemError
  !insertmacro TonariusCloseItem
  ${IfThen} $1 = 0 ${|} Goto failed ${|}
  Goto inside
  closed:
  ; Gone since it was listed: nothing to make private.
  ${If} $TonariusItemError == 2
  ${OrIf} $TonariusItemError == 3
    Goto done
  ${EndIf}
  failed:
  IntOp $TonariusClaimFailed $TonariusClaimFailed + 1
  ${If} $TonariusClaimFirst == ""
    StrCpy $TonariusClaimFirst $0
    StrCpy $TonariusClaimError $TonariusItemError
  ${EndIf}
  DetailPrint "Not made private: $0 ($TonariusItemError)"
  Goto done
  inside:
  IntOp $1 $TonariusItemAttributes & 0x410
  ${If} $1 = 0x10
  ${AndIf} $TonariusClaimInside = 1
    ClearErrors
    FindFirst $1 $3 "$TonariusItemLong\*"
    ${If} ${Errors}
      StrCpy $TonariusItemError 5
      Goto failed
    ${EndIf}
    ${DoWhile} $3 != ""
      ${If} $3 != "."
      ${AndIf} $3 != ".."
        StrCpy $TonariusItem "$0\$3"
        StrCpy $TonariusItemPlace "$2\$3"
        Call TonariusItemFits
        ${If} $TonariusItemError == "long"
          IntOp $TonariusClaimFailed $TonariusClaimFailed + 1
          ${If} $TonariusClaimFirst == ""
            StrCpy $TonariusClaimFirst $TonariusItem
            StrCpy $TonariusClaimError "path too long"
          ${EndIf}
        ${Else}
          Call TonariusClaimItem
        ${EndIf}
      ${EndIf}
      FindNext $1 $3
    ${Loop}
    FindClose $1
  ${EndIf}
  done:
  ClearErrors
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd
