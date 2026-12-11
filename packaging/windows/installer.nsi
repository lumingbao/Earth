Unicode True

!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !error "VERSION must be supplied from Cargo metadata"
!endif
!ifndef VI_VERSION
  !error "VI_VERSION must be supplied from Cargo metadata"
!endif
!ifndef EXE_PATH
  !define EXE_PATH "..\..\dist\Earth.exe"
!endif
!ifndef ICON_PATH
  !define ICON_PATH "earth.ico"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "..\..\dist\Earth-${VERSION}-Windows-x64-Setup.exe"
!endif

!define APP_NAME "Earth"
!define APP_PUBLISHER "Earth"
!define APP_EXE "Earth.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"

Name "${APP_NAME} ${VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma

VIProductVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey "FileDescription" "${APP_NAME} Clipboard Manager Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define MUI_ICON "${ICON_PATH}"
!define MUI_UNICON "${ICON_PATH}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 ${APP_NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Var EarthParseMaj
Var EarthParseMin
Var EarthParsePat
Var EarthParsePre
Var EarthVer1Maj
Var EarthVer1Min
Var EarthVer1Pat
Var EarthVer1Pre
Var EarthVer2Maj
Var EarthVer2Min
Var EarthVer2Pat
Var EarthVer2Pre
Var EarthTokHead
Var EarthTokRest

Function .onInit
  Call CheckInstalledVersion
FunctionEnd

; Compare two UTF-16 strings by exact binary code-unit order (locale-independent).
; Returns "1" (<), "2" (==), "3" (>), or "0" on API failure.
Function EarthCmpOrdinal
  Exch $1 ; right
  Exch
  Exch $0 ; left
  Push $2

  System::Call 'kernel32::CompareStringOrdinal(w r0, i -1, w r1, i -1, i 0) i .r2'
  ${If} $2 == "1"
  ${OrIf} $2 == "2"
  ${OrIf} $2 == "3"
    StrCpy $0 $2
  ${Else}
    StrCpy $0 "0"
  ${EndIf}

  Pop $2
  Exch $0
  Exch
  Pop $1
FunctionEnd

; Classify a single UTF-16 code unit: "D" ([0-9]), "A" (-, [A-Za-z]), or "X" (invalid).
Function EarthClassifyChar
  Exch $0 ; ch
  Push $1
  Push $2

  StrLen $1 $0
  ${If} $1 <> 1
    StrCpy $0 "X"
    Goto classify_done
  ${EndIf}

  Push $0
  Push "0"
  Call EarthCmpOrdinal
  Pop $1
  ${If} $1 == "2"
  ${OrIf} $1 == "3"
    Push $0
    Push "9"
    Call EarthCmpOrdinal
    Pop $2
    ${If} $2 == "1"
    ${OrIf} $2 == "2"
      StrCpy $0 "D"
      Goto classify_done
    ${EndIf}
  ${EndIf}

  Push $0
  Push "-"
  Call EarthCmpOrdinal
  Pop $1
  ${If} $1 == "2"
    StrCpy $0 "A"
    Goto classify_done
  ${EndIf}

  Push $0
  Push "A"
  Call EarthCmpOrdinal
  Pop $1
  ${If} $1 == "2"
  ${OrIf} $1 == "3"
    Push $0
    Push "Z"
    Call EarthCmpOrdinal
    Pop $2
    ${If} $2 == "1"
    ${OrIf} $2 == "2"
      StrCpy $0 "A"
      Goto classify_done
    ${EndIf}
  ${EndIf}

  Push $0
  Push "a"
  Call EarthCmpOrdinal
  Pop $1
  ${If} $1 == "2"
  ${OrIf} $1 == "3"
    Push $0
    Push "z"
    Call EarthCmpOrdinal
    Pop $2
    ${If} $2 == "1"
    ${OrIf} $2 == "2"
      StrCpy $0 "A"
      Goto classify_done
    ${EndIf}
  ${EndIf}

  StrCpy $0 "X"

  classify_done:
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Validate one dot-free SemVer identifier under mode "CORE", "PRE", or "BUILD".
; Returns "N" (numeric), "S" (alphanumeric/build), or "X" (invalid).
Function EarthValidateIdent
  Exch $1 ; mode
  Exch
  Exch $0 ; ident
  Push $2 ; len
  Push $3 ; idx
  Push $4 ; ch / cmp
  Push $5 ; allDigits

  StrLen $2 $0
  ${If} $2 <= 0
    StrCpy $0 "X"
    Goto validate_ident_done
  ${EndIf}

  StrCpy $5 "1"
  StrCpy $3 0
  ${While} $3 < $2
    StrCpy $4 $0 1 $3
    Push $4
    Call EarthClassifyChar
    Pop $4
    ${If} $4 == "X"
      StrCpy $0 "X"
      Goto validate_ident_done
    ${EndIf}
    ${If} $4 != "D"
      StrCpy $5 "0"
    ${EndIf}
    IntOp $3 $3 + 1
  ${EndWhile}

  ${If} $1 == "CORE"
    ${If} $5 != "1"
      StrCpy $0 "X"
      Goto validate_ident_done
    ${EndIf}
    ${If} $2 > 1
      StrCpy $4 $0 1 0
      Push $4
      Push "0"
      Call EarthCmpOrdinal
      Pop $4
      ${If} $4 == "2"
        StrCpy $0 "X"
        Goto validate_ident_done
      ${EndIf}
    ${EndIf}
    StrCpy $0 "N"
    Goto validate_ident_done
  ${EndIf}

  ${If} $1 == "PRE"
    ${If} $5 == "1"
      ${If} $2 > 1
        StrCpy $4 $0 1 0
        Push $4
        Push "0"
        Call EarthCmpOrdinal
        Pop $4
        ${If} $4 == "2"
          StrCpy $0 "X"
          Goto validate_ident_done
        ${EndIf}
      ${EndIf}
      StrCpy $0 "N"
      Goto validate_ident_done
    ${EndIf}
    StrCpy $0 "S"
    Goto validate_ident_done
  ${EndIf}

  StrCpy $0 "S"

  validate_ident_done:
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Exch $0
  Exch
  Pop $1
FunctionEnd

; Validate a dot-separated identifier list ("PRE" or "BUILD"). Returns "1" or "0".
Function EarthValidateDotList
  Exch $1 ; mode
  Exch
  Exch $0 ; list
  Push $2 ; len
  Push $3 ; idx
  Push $4 ; start
  Push $5 ; isSep / segLen
  Push $6 ; ch / seg

  StrLen $2 $0
  ${If} $2 <= 0
    StrCpy $0 "0"
    Goto validate_list_done
  ${EndIf}

  StrCpy $4 0
  StrCpy $3 0
  ${While} $3 <= $2
    StrCpy $5 "0"
    ${If} $3 = $2
      StrCpy $5 "1"
    ${Else}
      StrCpy $6 $0 1 $3
      Push $6
      Push "."
      Call EarthCmpOrdinal
      Pop $6
      ${If} $6 == "2"
        StrCpy $5 "1"
      ${EndIf}
    ${EndIf}

    ${If} $5 == "1"
      IntOp $5 $3 - $4
      ${If} $5 <= 0
        StrCpy $0 "0"
        Goto validate_list_done
      ${EndIf}
      StrCpy $6 $0 $5 $4
      Push $6
      Push $1
      Call EarthValidateIdent
      Pop $6
      ${If} $6 == "X"
        StrCpy $0 "0"
        Goto validate_list_done
      ${EndIf}
      IntOp $4 $3 + 1
    ${EndIf}

    IntOp $3 $3 + 1
  ${EndWhile}

  StrCpy $0 "1"

  validate_list_done:
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Exch $0
  Exch
  Pop $1
FunctionEnd

; Find first exact occurrence of a single character in a string, or "-1".
Function EarthFindChar
  Exch $1 ; targetChar
  Exch
  Exch $0 ; str
  Push $2 ; len
  Push $3 ; idx
  Push $4 ; ch

  StrLen $2 $0
  StrCpy $3 0
  ${While} $3 < $2
    StrCpy $4 $0 1 $3
    Push $4
    Push $1
    Call EarthCmpOrdinal
    Pop $4
    ${If} $4 == "2"
      StrCpy $0 $3
      Goto find_char_done
    ${EndIf}
    IntOp $3 $3 + 1
  ${EndWhile}

  StrCpy $0 "-1"

  find_char_done:
  Pop $4
  Pop $3
  Pop $2
  Exch $0
  Exch
  Pop $1
FunctionEnd

; Strict SemVer 2.0 parser (length <= 512). Populates EarthParse* and returns "1" or "0".
Function EarthParseSemVer
  Exch $0 ; version string
  Push $1 ; main / core
  Push $2 ; build / pre / rest
  Push $3 ; pos / status
  Push $4 ; tmp / maj
  Push $5 ; min
  Push $6 ; pat

  StrLen $3 $0
  ${If} $3 <= 0
  ${OrIf} $3 > 512
    StrCpy $0 "0"
    Goto parse_done
  ${EndIf}

  ; Optional +build metadata
  Push $0
  Push "+"
  Call EarthFindChar
  Pop $3
  ${If} $3 >= 0
    ${If} $3 = 0
      StrCpy $0 "0"
      Goto parse_done
    ${EndIf}
    IntOp $4 $3 + 1
    StrCpy $2 $0 "" $4
    Push $2
    Push "BUILD"
    Call EarthValidateDotList
    Pop $4
    ${If} $4 != "1"
      StrCpy $0 "0"
      Goto parse_done
    ${EndIf}
    StrCpy $1 $0 $3
  ${Else}
    StrCpy $1 $0
  ${EndIf}

  ; Optional -prerelease identifiers
  Push $1
  Push "-"
  Call EarthFindChar
  Pop $3
  ${If} $3 >= 0
    ${If} $3 = 0
      StrCpy $0 "0"
      Goto parse_done
    ${EndIf}
    IntOp $4 $3 + 1
    StrCpy $2 $1 "" $4
    Push $2
    Push "PRE"
    Call EarthValidateDotList
    Pop $4
    ${If} $4 != "1"
      StrCpy $0 "0"
      Goto parse_done
    ${EndIf}
    StrCpy $EarthParsePre $2
    StrCpy $1 $1 $3
  ${Else}
    StrCpy $EarthParsePre ""
  ${EndIf}

  ; Required MAJOR.MINOR.PATCH
  Push $1
  Push "."
  Call EarthFindChar
  Pop $3
  ${If} $3 <= 0
    StrCpy $0 "0"
    Goto parse_done
  ${EndIf}
  StrCpy $4 $1 $3
  IntOp $3 $3 + 1
  StrCpy $2 $1 "" $3

  Push $2
  Push "."
  Call EarthFindChar
  Pop $3
  ${If} $3 <= 0
    StrCpy $0 "0"
    Goto parse_done
  ${EndIf}
  StrCpy $5 $2 $3
  IntOp $3 $3 + 1
  StrCpy $6 $2 "" $3

  Push $4
  Push "CORE"
  Call EarthValidateIdent
  Pop $3
  ${If} $3 != "N"
    StrCpy $0 "0"
    Goto parse_done
  ${EndIf}

  Push $5
  Push "CORE"
  Call EarthValidateIdent
  Pop $3
  ${If} $3 != "N"
    StrCpy $0 "0"
    Goto parse_done
  ${EndIf}

  Push $6
  Push "CORE"
  Call EarthValidateIdent
  Pop $3
  ${If} $3 != "N"
    StrCpy $0 "0"
    Goto parse_done
  ${EndIf}

  StrCpy $EarthParseMaj $4
  StrCpy $EarthParseMin $5
  StrCpy $EarthParsePat $6
  StrCpy $0 "1"

  parse_done:
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

; Arbitrary-precision comparison of two validated decimal strings.
; Returns "-1", "0", "1", or "ERR".
Function EarthCompareNumeric
  Exch $1 ; right
  Exch
  Exch $0 ; left
  Push $2
  Push $3

  StrLen $2 $0
  StrLen $3 $1
  ${If} $2 < $3
    StrCpy $0 "-1"
    Goto cmp_num_done
  ${ElseIf} $2 > $3
    StrCpy $0 "1"
    Goto cmp_num_done
  ${EndIf}

  Push $0
  Push $1
  Call EarthCmpOrdinal
  Pop $2
  ${If} $2 == "1"
    StrCpy $0 "-1"
  ${ElseIf} $2 == "2"
    StrCpy $0 "0"
  ${ElseIf} $2 == "3"
    StrCpy $0 "1"
  ${Else}
    StrCpy $0 "ERR"
  ${EndIf}

  cmp_num_done:
  Pop $3
  Pop $2
  Exch $0
  Exch
  Pop $1
FunctionEnd

; Split the first dot-separated token into EarthTokHead and remainder into EarthTokRest.
Function EarthNextDotToken
  Exch $0 ; list
  Push $1 ; pos

  Push $0
  Push "."
  Call EarthFindChar
  Pop $1
  ${If} $1 >= 0
    StrCpy $EarthTokHead $0 $1
    IntOp $1 $1 + 1
    StrCpy $EarthTokRest $0 "" $1
  ${Else}
    StrCpy $EarthTokHead $0
    StrCpy $EarthTokRest ""
  ${EndIf}

  Pop $1
  Pop $0
FunctionEnd

; Compare installed vs offered SemVer 2.0 versions.
; Returns "-1" (installed < offered), "0" (equal precedence), "1" (installed > offered), or "ERR".
Function EarthCompareSemVer
  Exch $1 ; offered
  Exch
  Exch $0 ; installed
  Push $2 ; tmp / pre1
  Push $3 ; pre2
  Push $4 ; tokA
  Push $5 ; tokB
  Push $6 ; ord
  Push $7 ; aKind

  Push $0
  Call EarthParseSemVer
  Pop $2
  ${If} $2 != "1"
    StrCpy $0 "ERR"
    Goto cmp_semver_done
  ${EndIf}
  StrCpy $EarthVer1Maj $EarthParseMaj
  StrCpy $EarthVer1Min $EarthParseMin
  StrCpy $EarthVer1Pat $EarthParsePat
  StrCpy $EarthVer1Pre $EarthParsePre

  Push $1
  Call EarthParseSemVer
  Pop $2
  ${If} $2 != "1"
    StrCpy $0 "ERR"
    Goto cmp_semver_done
  ${EndIf}
  StrCpy $EarthVer2Maj $EarthParseMaj
  StrCpy $EarthVer2Min $EarthParseMin
  StrCpy $EarthVer2Pat $EarthParsePat
  StrCpy $EarthVer2Pre $EarthParsePre

  Push $EarthVer1Maj
  Push $EarthVer2Maj
  Call EarthCompareNumeric
  Pop $2
  ${If} $2 != "0"
    StrCpy $0 $2
    Goto cmp_semver_done
  ${EndIf}

  Push $EarthVer1Min
  Push $EarthVer2Min
  Call EarthCompareNumeric
  Pop $2
  ${If} $2 != "0"
    StrCpy $0 $2
    Goto cmp_semver_done
  ${EndIf}

  Push $EarthVer1Pat
  Push $EarthVer2Pat
  Call EarthCompareNumeric
  Pop $2
  ${If} $2 != "0"
    StrCpy $0 $2
    Goto cmp_semver_done
  ${EndIf}

  ${If} $EarthVer1Pre == ""
    ${If} $EarthVer2Pre == ""
      StrCpy $0 "0"
    ${Else}
      StrCpy $0 "1"
    ${EndIf}
    Goto cmp_semver_done
  ${EndIf}
  ${If} $EarthVer2Pre == ""
    StrCpy $0 "-1"
    Goto cmp_semver_done
  ${EndIf}

  StrCpy $2 $EarthVer1Pre
  StrCpy $3 $EarthVer2Pre
  ${While} $2 != ""
    ${If} $3 == ""
      StrCpy $0 "1"
      Goto cmp_semver_done
    ${EndIf}

    Push $2
    Call EarthNextDotToken
    StrCpy $4 $EarthTokHead
    StrCpy $2 $EarthTokRest

    Push $3
    Call EarthNextDotToken
    StrCpy $5 $EarthTokHead
    StrCpy $3 $EarthTokRest

    Push $4
    Push $5
    Call EarthCmpOrdinal
    Pop $6
    ${If} $6 == "0"
      StrCpy $0 "ERR"
      Goto cmp_semver_done
    ${EndIf}
    ${If} $6 != "2"
      Push $4
      Push "PRE"
      Call EarthValidateIdent
      Pop $7
      Push $5
      Push "PRE"
      Call EarthValidateIdent
      Pop $0

      ${If} $7 == "N"
        ${If} $0 == "N"
          Push $4
          Push $5
          Call EarthCompareNumeric
          Pop $0
          Goto cmp_semver_done
        ${Else}
          StrCpy $0 "-1"
          Goto cmp_semver_done
        ${EndIf}
      ${ElseIf} $0 == "N"
        StrCpy $0 "1"
        Goto cmp_semver_done
      ${EndIf}

      ${If} $6 == "1"
        StrCpy $0 "-1"
      ${ElseIf} $6 == "3"
        StrCpy $0 "1"
      ${Else}
        StrCpy $0 "ERR"
      ${EndIf}
      Goto cmp_semver_done
    ${EndIf}
  ${EndWhile}

  ${If} $3 == ""
    StrCpy $0 "0"
  ${Else}
    StrCpy $0 "-1"
  ${EndIf}

  cmp_semver_done:
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Exch $0
  Exch
  Pop $1
FunctionEnd

Function CheckInstalledVersion
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4

  ; Read HKCU\...\Uninstall\Earth\DisplayVersion directly via Win32 RegGetValueW
  ; (RRF_RT_REG_SZ = 0x00000002, max 512 UTF-16 chars + NUL = 1026 bytes).
  ; Avoids external script hosts, which fail on machines where script execution
  ; is restricted or the .js file association is reassigned.
  StrCpy $3 "${UNINSTALL_KEY}"
  StrCpy $4 "DisplayVersion"
  StrCpy $1 ""
  System::Call 'advapi32::RegGetValueW(p 0x80000001, w r3, w r4, i 0x00000002, p 0, w .r1, *i 1026 r2) i .r0'

  ${If} $0 == "2"
  ${OrIf} $0 == "3"
    ; ERROR_FILE_NOT_FOUND / ERROR_PATH_NOT_FOUND: no existing registration.
    ; SecMain separately refuses an unregistered existing Earth.exe in $INSTDIR.
    Goto check_done
  ${EndIf}

  ${If} $0 != "0"
    Goto check_error
  ${EndIf}

  ; Reject embedded NUL bytes inside REG_SZ data.
  StrLen $3 $1
  IntOp $3 $3 + 1
  IntOp $3 $3 * 2
  ${If} $2 <> $3
    Goto check_error
  ${EndIf}

  Push $1
  Push "${VERSION}"
  Call EarthCompareSemVer
  Pop $0

  ${If} $0 == "1"
    MessageBox MB_OK|MB_ICONSTOP "A newer Earth version is already installed, including prerelease precedence. Downgrade cancelled."
    Abort
  ${ElseIf} $0 == "0"
    Goto check_done
  ${ElseIf} $0 == "-1"
    Goto check_done
  ${EndIf}

  check_error:
  MessageBox MB_OK|MB_ICONSTOP "Earth could not safely verify the installed version. Installation cancelled; inspect or uninstall the existing Earth installation first."
  Abort

  check_done:
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

Section "${APP_NAME} (必选)" SecMain
  SectionIn RO

  ; Recheck after directory selection and before terminating or replacing Earth.
  ; An unregistered existing executable has no reliable full SemVer metadata.
  IfFileExists "$INSTDIR\${APP_EXE}" 0 version_check
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  StrCmp $0 "$INSTDIR" 0 unregistered_install
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "DisplayVersion"
  StrCmp $0 "" unregistered_install version_check
  unregistered_install:
    MessageBox MB_OK|MB_ICONSTOP "This directory contains an Earth installation whose version cannot be verified. Choose an empty directory or explicitly remove the existing installation first."
    Abort
  version_check:
  Call CheckInstalledVersion

  ; Gracefully close any running Earth instance before replacing the binary
  nsExec::ExecToStack 'taskkill /F /IM ${APP_EXE}'
  Pop $0
  Pop $1
  Sleep 250

  SetOutPath "$INSTDIR"
  File "/oname=${APP_EXE}" "${EXE_PATH}"
  File "/oname=earth.ico" "${ICON_PATH}"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  ; Start Menu shortcuts
  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\earth.ico" 0
  CreateShortcut "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk" "$INSTDIR\Uninstall.exe"

  ; Desktop shortcut
  CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}" "" "$INSTDIR\earth.ico" 0

  ; Register Add/Remove Programs metadata
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "VersionQuad" "${VI_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${APP_PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" "$0"
SectionEnd

Section "Uninstall"
  nsExec::ExecToStack 'taskkill /F /IM ${APP_EXE}'
  Pop $0
  Pop $1
  Sleep 250

  Delete "$DESKTOP\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\卸载 ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"

  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\earth.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
