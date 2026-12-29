Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!ifndef INSTALLATION_ID
  !define INSTALLATION_ID "Ceceliaee.Patina"
  !define PREVIOUS_INSTALLATION_ID "Patina.Desktop"
  !define PREVIOUS_SHORTCUT_NAME "Patina Desktop"
  !define EARLY_INSTALLATION_ID "Patina.GPUI"
  !define SHORTCUT_NAME "Patina"
!else
  !define SHORTCUT_NAME "${INSTALLATION_ID}"
!endif
!ifdef PREVIOUS_INSTALLATION_ID
  !define /ifndef PREVIOUS_SHORTCUT_NAME "${PREVIOUS_INSTALLATION_ID}"
!endif
!define /ifndef TAURI_PRODUCT "Patina"
!define /ifndef TAURI_STORAGE_KEY "Software\Patina\Storage\production"
!define /ifndef TAURI_DATA_DIR "$APPDATA\Patina"
!define TAURI_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${TAURI_PRODUCT}"

!ifndef APP_VERSION
  !error "APP_VERSION is required"
!endif
!ifndef RESOURCE_VERSION
  !error "RESOURCE_VERSION is required"
!endif
!ifndef CLI_BINARY
  !error "CLI_BINARY is required"
!endif
!ifndef APP_BINARY
  !error "APP_BINARY is required"
!endif
!ifndef OUTPUT_FILE
  !error "OUTPUT_FILE is required"
!endif
!ifndef DEFAULT_INSTALL_DIR
  !define DEFAULT_INSTALL_DIR "$LOCALAPPDATA\Programs\Patina"
!endif

Name "Patina"
OutFile "${OUTPUT_FILE}"
InstallDir "${DEFAULT_INSTALL_DIR}"
InstallDirRegKey HKCU "Software\${INSTALLATION_ID}" "InstallLocation"
VIProductVersion "${RESOURCE_VERSION}"
VIAddVersionKey /LANG=1033 "ProductName" "Patina"
VIAddVersionKey /LANG=1033 "CompanyName" "Ceceliaee"
VIAddVersionKey /LANG=1033 "FileDescription" "Patina Installer"
VIAddVersionKey /LANG=1033 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Ceceliaee"
!define MUI_ICON "..\..\apps\patina\assets\icons\icon.ico"
!define MUI_UNICON "${MUI_ICON}"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${INSTALLATION_ID}"

Var UpdatePid
Var UpdateGate
Var UpdateResume
Var ProfileParent
Var ProcessHandle
Var TauriUpdate
Var ShortcutPath
Var StartMenuFolder
Var FreshInstall
Var FinishAction
Var LoginCheckbox
Var DeleteCheckbox
Var DeleteData
!ifdef PREVIOUS_INSTALLATION_ID
Var PreviousInstallDir
!endif
!ifdef EARLY_INSTALLATION_ID
Var EarlyInstallDir
!endif

!define MUI_PAGE_CUSTOMFUNCTION_PRE FreshInstallOnly
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipUpdateDirectory
!insertmacro MUI_PAGE_DIRECTORY
!define MUI_PAGE_CUSTOMFUNCTION_PRE FreshInstallOnly
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE ValidateStartMenu
!define MUI_STARTMENUPAGE_DEFAULTFOLDER "${SHORTCUT_NAME}"
!insertmacro MUI_PAGE_STARTMENU Patina $StartMenuFolder
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE FreshInstallOnly
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowFinishOptions
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE ApplyLoginChoice
!define MUI_FINISHPAGE_NOREBOOTSUPPORT
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunAfterSetup
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!insertmacro MUI_PAGE_FINISH
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ShowDataChoice
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.ReadDataChoice
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString un.MissingHost ${LANG_ENGLISH} "Patina.exe is missing. Uninstall will continue, but you may need to check Windows startup apps and your user PATH for entries pointing to $INSTDIR."
LangString un.MissingHost ${LANG_SIMPCHINESE} "找不到 patina.exe，卸载将继续。请检查 Windows 启动应用和用户 PATH 中是否还有指向 $INSTDIR 的项目。"
LangString un.RegistrationFailed ${LANG_ENGLISH} "Patina could not remove its startup or user PATH entries. Check your permissions and try uninstalling again."
LangString un.RegistrationFailed ${LANG_SIMPCHINESE} "无法清理 Patina 的登录启动项或用户 PATH 登记。请检查权限后重新卸载。"
LangString un.FilesBusy ${LANG_ENGLISH} "Close Patina and any programs using its files, then try uninstalling again."
LangString un.FilesBusy ${LANG_SIMPCHINESE} "请关闭 Patina 和正在使用其文件的程序，然后重新卸载。"

LangString LoginFailed ${LANG_ENGLISH} "Patina is installed, but setup could not enable launch at login. Check Startup apps in Windows and Settings > Resident in Patina."
LangString LoginFailed ${LANG_SIMPCHINESE} "Patina 已安装，但未能开启自启动。请检查 Windows 的启动应用和 Patina 的「设置 → 常驻」。"

!macro LockSetup ID
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\${ID}.Setup") p.r1 ?e'
  Pop $2
  ${If} $1 == 0
  ${OrIf} $2 == 183
    SetErrorLevel 1
    Abort "A Patina installation is already in progress."
  ${EndIf}
!macroend

!macro LockPreviousSetup ID DIRECTORY
  ReadRegStr ${DIRECTORY} HKCU "Software\${ID}" "InstallLocation"
  ${If} ${DIRECTORY} != ""
    !insertmacro LockSetup "${ID}"
  ${EndIf}
!macroend

!macro SetupMutex
  SetRegView 64
  SetShellVarContext current
  !insertmacro LockSetup "${INSTALLATION_ID}"
!ifdef PREVIOUS_INSTALLATION_ID
  !insertmacro LockPreviousSetup "${PREVIOUS_INSTALLATION_ID}" $PreviousInstallDir
!endif
!ifdef EARLY_INSTALLATION_ID
  !insertmacro LockPreviousSetup "${EARLY_INSTALLATION_ID}" $EarlyInstallDir
!endif
!macroend

Function un.onInit
  !insertmacro SetupMutex
  StrCpy $LANGUAGE ${LANG_ENGLISH}
  StrCpy $DeleteData 0
FunctionEnd

; MUI's native confirmation page is a Win32 dialog, not an nsDialogs page.
; Add the classic Tauri option just below the directory field, in dialog units.
Function un.ShowDataChoice
  StrCpy $DeleteCheckbox 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    Return
  ${EndIf}
  ClearErrors
  System::Call '*(i 0, i 62, i 300, i 14) p.r0'
  ${If} $0 P<> 0
    System::Call 'user32::MapDialogRect(p $mui.UnConfirmPage, p r0) i.r1'
    System::Call '*$0(i, i .r2, i .r3, i .r4)'
    System::Free $0
    ${If} $1 != 0
      System::Call 'user32::CreateWindowExW(i 0, w "BUTTON", w "Delete the application data", i ${__NSD_CheckBox_STYLE}, i 0, i r2, i r3, i r4, p $mui.UnConfirmPage, p 0, p 0, p 0) p.r0'
      StrCpy $DeleteCheckbox $0
      SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $1
      SendMessage $DeleteCheckbox ${WM_SETFONT} $1 1
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.ReadDataChoice
  ${If} $DeleteCheckbox P<> 0
    ${NSD_GetState} $DeleteCheckbox $DeleteData
  ${EndIf}
FunctionEnd

Function FreshInstallOnly
  ${If} $FreshInstall != 1
    Abort
  ${EndIf}
FunctionEnd

Function SkipUpdateDirectory
  ${If} $TauriUpdate == 1
  ${OrIf} $UpdatePid != ""
    Abort
  ${EndIf}
FunctionEnd

!macro ReadSetupOption PREFIX DESTINATION
  StrLen $4 "${PREFIX}"
  StrCpy $5 $3 $4
  ${If} $5 == "${PREFIX}"
    StrCpy ${DESTINATION} $3 "" $4
  ${EndIf}
!macroend

!macro UsePreviousDirectory DIRECTORY
  ${If} ${DIRECTORY} != ""
    ${If} ${FileExists} "${DIRECTORY}\patina-installation"
    ${OrIf} ${FileExists} "${DIRECTORY}\.patina-previous\patina-installation"
    ${OrIf} ${FileExists} "${DIRECTORY}\patina-gpui-installation"
    ${OrIf} ${FileExists} "${DIRECTORY}\.patina-previous\patina-gpui-installation"
      StrCpy $INSTDIR ${DIRECTORY}
      Goto options_done
    ${EndIf}
  ${EndIf}
!macroend

Function .onInit
  !insertmacro SetupMutex
  ; Windows callers may quote the entire /OPTION=value argument when a path contains spaces.
  System::Call 'kernel32::GetCommandLineW() p.r0'
  System::Call 'shell32::CommandLineToArgvW(p r0, *i .r1) p.r0'
  ${If} $0 == 0
    Goto shutdown_failed
  ${EndIf}
  StrCpy $2 $0
  ${While} $1 > 1
    IntOp $1 $1 - 1
    IntPtrOp $2 $2 + ${NSIS_PTR_SIZE}
    System::Call '*$2(w .r3)'
    ${If} $3 == "/UPDATE"
      StrCpy $TauriUpdate 1
    ${ElseIf} $3 == "/ARGS"
      ${ExitWhile}
    ${EndIf}
    ; NSIS consumes the rest of the command line as the unquoted /D= destination.
    StrCpy $4 $3 3
    ${If} $4 == "/D="
      Goto options_done
    ${EndIf}
    !insertmacro ReadSetupOption "/UPDATEPID=" $UpdatePid
    !insertmacro ReadSetupOption "/UPDATEGATE=" $UpdateGate
    !insertmacro ReadSetupOption "/RESUME=" $UpdateResume
    !insertmacro ReadSetupOption "/PROFILEPARENT=" $ProfileParent
  ${EndWhile}
  ReadRegStr $3 HKCU "Software\${INSTALLATION_ID}" "InstallLocation"
  ${If} $3 != ""
    StrCpy $INSTDIR $3
  ${Else}
!ifdef PREVIOUS_INSTALLATION_ID
    !insertmacro UsePreviousDirectory $PreviousInstallDir
!endif
!ifdef EARLY_INSTALLATION_ID
    !insertmacro UsePreviousDirectory $EarlyInstallDir
!endif
  ${EndIf}
options_done:
  System::Call 'kernel32::LocalFree(p r0)'
  ; A manually opened installer must adopt the same Tauri installation as its updater.
  ${If} $TauriUpdate != 1
    ReadRegStr $1 HKCU "${TAURI_UNINSTALL_KEY}" "InstallLocation"
    StrCpy $3 $1 1
    ${If} $3 == '"'
      StrCpy $1 $1 -1 1
    ${EndIf}
    ReadRegStr $2 HKCU "${TAURI_UNINSTALL_KEY}" "MainBinaryName"
    ReadRegStr $3 HKCU "${TAURI_UNINSTALL_KEY}" "UninstallString"
    ${If} $1 != ""
    ${AndIf} $2 == "Patina.exe"
    ${AndIf} $3 == '"$1\uninstall.exe"'
    ${AndIf} ${FileExists} "$1\Patina.exe"
      ${If} $INSTDIR == $1
      ${OrIf} $INSTDIR == "${DEFAULT_INSTALL_DIR}"
        StrCpy $TauriUpdate 1
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ${If} $TauriUpdate == 1
    ReadRegStr $1 HKCU "${TAURI_UNINSTALL_KEY}" "InstallLocation"
    ReadRegStr $2 HKCU "${TAURI_UNINSTALL_KEY}" "MainBinaryName"
    StrCpy $3 $1 1
    ${If} $3 == '"'
      StrCpy $1 $1 -1 1
    ${EndIf}
    ReadRegStr $3 HKCU "${TAURI_UNINSTALL_KEY}" "UninstallString"
    ${If} $1 == ""
    ${OrIf} $2 != "Patina.exe"
    ${OrIf} $3 != '"$1\uninstall.exe"'
      Goto invalid_previous_install
    ${EndIf}
    ReadRegStr $3 HKCU "Software\${INSTALLATION_ID}" "InstallLocation"
    ${If} $3 != ""
    ${AndIf} $3 != $1
      Goto invalid_previous_install
    ${EndIf}
    StrCpy $INSTDIR $1
    ; Tauri starts NSIS before its process exits. Wait for the installed executable to be released.
    StrCpy $4 0
    ${DoWhile} ${FileExists} "$INSTDIR\Patina.exe"
      System::Call 'kernel32::CreateFileW(w "$INSTDIR\Patina.exe", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r2'
      ${If} $2 P<> -1
        System::Call 'kernel32::CloseHandle(p r2)'
        ${ExitDo}
      ${EndIf}
      IntOp $4 $4 + 1
      ${If} $4 >= 150
        Goto shutdown_failed
      ${EndIf}
      Sleep 100
    ${Loop}
    SetAutoClose true
  ${EndIf}
  ${If} $UpdatePid != ""
    ${If} $UpdateGate == ""
      Goto shutdown_failed
    ${EndIf}
    System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i $UpdatePid) p.r1'
    StrCpy $ProcessHandle $1
    ${If} $ProcessHandle != 0
      System::Call 'kernel32::WaitForSingleObject(p $ProcessHandle, i 60000) i.r2'
      System::Call 'kernel32::CloseHandle(p $ProcessHandle)'
      ${If} $2 != 0
        Goto shutdown_failed
      ${EndIf}
    ${EndIf}
    ClearErrors
    FileOpen $1 "$UpdateGate" r
    ${If} ${Errors}
      Goto shutdown_failed
    ${EndIf}
    FileRead $1 $2
    FileClose $1
    ${If} $2 != "clean"
      Goto shutdown_failed
    ${EndIf}
    SetAutoClose true
  ${ElseIf} $UpdateGate != ""
    Goto shutdown_failed
  ${EndIf}
  ; Preserve the update UI and never offer first-install choices during recovery.
  ReadRegStr $0 HKCU "Software\${INSTALLATION_ID}" "InstallLocation"
  ${IfNot} ${Silent}
  ${AndIf} $UpdatePid == ""
  ${AndIf} $TauriUpdate != 1
  ${AndIf} $0 == ""
  ${AndIfNot} ${FileExists} "$INSTDIR\patina-installation"
  ${AndIfNot} ${FileExists} "$INSTDIR\patina-gpui-installation"
  ${AndIfNot} ${FileExists} "$INSTDIR\.patina-backing"
  ${AndIfNot} ${FileExists} "$INSTDIR\.patina-publishing"
    StrCpy $FreshInstall 1
    StrCpy $LANGUAGE ${LANG_ENGLISH}
  ${EndIf}
  Return
invalid_previous_install:
  MessageBox MB_OK|MB_ICONSTOP "Patina could not identify the existing installation for this update." /SD IDOK
  SetErrorLevel 1
  Quit
shutdown_failed:
  MessageBox MB_OK|MB_ICONSTOP "Patina could not finish shutting down. The update was not installed." /SD IDOK
  SetErrorLevel 1
  Quit
FunctionEnd

!macro Backup NAME
  IfFileExists "$INSTDIR\${NAME}" 0 +4
    ClearErrors
    Rename "$INSTDIR\${NAME}" "$INSTDIR\.patina-previous\${NAME}"
    IfErrors rollback
!macroend

!macro Restore NAME
  IfFileExists "$INSTDIR\.patina-previous\${NAME}" 0 +4
    ClearErrors
    Rename "$INSTDIR\.patina-previous\${NAME}" "$INSTDIR\${NAME}"
    IfErrors recovery_failed
!macroend

!macro RemoveCurrent NAME
  Delete "$INSTDIR\${NAME}"
  IfFileExists "$INSTDIR\${NAME}" recovery_failed
!macroend

!macro Publish NAME
  ClearErrors
  Rename "$INSTDIR\.patina-staging\${NAME}" "$INSTDIR\${NAME}"
  IfErrors rollback
!macroend

!macro CleanOwned DIRECTORY
  Delete "$INSTDIR\${DIRECTORY}\Font-Licenses.txt"
  Delete "$INSTDIR\${DIRECTORY}\patina.exe"
  Delete "$INSTDIR\${DIRECTORY}\patina.com"
  Delete "$INSTDIR\${DIRECTORY}\patina-ui.exe"
  Delete "$INSTDIR\${DIRECTORY}\patina-probe.exe"
  Delete "$INSTDIR\${DIRECTORY}\patina-gpui.exe"
  Delete "$INSTDIR\${DIRECTORY}\patina-gpui-installation"
  Delete "$INSTDIR\${DIRECTORY}\patina-installation"
  Delete "$INSTDIR\${DIRECTORY}\Uninstall.exe"
  RMDir "$INSTDIR\${DIRECTORY}"
!macroend

!macro RecoveryFunction NAME
Function ${NAME}
  IfFileExists "$INSTDIR\.patina-publishing" 0 backing
    !insertmacro RemoveCurrent "Font-Licenses.txt"
    !insertmacro RemoveCurrent "patina.exe"
    !insertmacro RemoveCurrent "patina.com"
    !insertmacro RemoveCurrent "patina-ui.exe"
    !insertmacro RemoveCurrent "patina-probe.exe"
    !insertmacro RemoveCurrent "Uninstall.exe"
    !insertmacro RemoveCurrent "patina-installation"
    !insertmacro RemoveCurrent "patina-gpui-installation"
    ClearErrors
    Rename "$INSTDIR\.patina-publishing" "$INSTDIR\.patina-backing"
    IfErrors recovery_failed
backing:
  IfFileExists "$INSTDIR\.patina-backing" 0 done
  !insertmacro Restore "Font-Licenses.txt"
  !insertmacro Restore "patina-gpui.exe"
  !insertmacro Restore "patina-gpui-installation"
  !insertmacro Restore "patina.exe"
  !insertmacro Restore "patina.com"
  !insertmacro Restore "patina-ui.exe"
  !insertmacro Restore "patina-probe.exe"
  !insertmacro Restore "Uninstall.exe"
  !insertmacro Restore "patina-installation"
  Delete "$INSTDIR\.patina-backing"
  IfFileExists "$INSTDIR\.patina-backing" recovery_failed
done:
  !insertmacro CleanOwned ".patina-staging"
  !insertmacro CleanOwned ".patina-previous"
  Return
recovery_failed:
  SetErrorLevel 1
  Abort "Close Patina and run setup again to restore the previous installation."
FunctionEnd

!macroend
!insertmacro RecoveryFunction "Recover"
!insertmacro RecoveryFunction "un.Recover"

!macro RemovePreviousRegistration ID DIRECTORY SHORTCUT
  ${If} ${DIRECTORY} == $INSTDIR
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ID}"
    DeleteRegValue HKCU "Software\${ID}" "InstallLocation"
    DeleteRegKey /ifempty HKCU "Software\${ID}"
    StrCpy $ShortcutPath "$SMPROGRAMS\${SHORTCUT}.lnk"
    Call CheckShortcutTarget
    ${If} $9 == 1
    ${OrIf} $9 == 2
      Delete "$ShortcutPath"
    ${EndIf}
  ${EndIf}
!macroend

Function SetShortcutAppId
  ; Open the link itself for writing its System.AppUserModel.ID property.
  System::Call 'shell32::SHGetPropertyStoreFromParsingName(w "$ShortcutPath", p 0, i 2, g "${IID_IPropertyStore}", *p .r0) i.r1'
  ${If} $1 == 0
    System::Call '*${SYSSTRUCT_PROPERTYKEY}(${PKEY_AppUserModel_ID})p.r2'
    System::Call '*(&w${NSIS_MAX_STRLEN} "${INSTALLATION_ID}")p.r3'
    System::Call '*${SYSSTRUCT_PROPVARIANT}(${VT_LPWSTR},,p r3)p.r4'
    ${IPropertyStore::SetValue} $0 '($2,$4).r1'
    ${If} $1 == 0
      ${IPropertyStore::Commit} $0 ""
    ${EndIf}
    System::Free $4
    System::Free $3
    System::Free $2
    ${IUnknown::Release} $0 ""
  ${EndIf}
FunctionEnd

!macro CheckShortcutTarget PREFIX
; Compare $4 to the installation directory. The shell, registry and NSIS
; may use different 8.3 aliases. Expand only existing directories, since
; the executable has already been moved away during uninstall.
Function ${PREFIX}MatchesInstallDir
  StrCpy $8 1
  StrCmp $4 $INSTDIR done
  StrCpy $8 0
  StrCmp $4 "" done
  System::Call 'kernel32::GetLongPathNameW(w r4, w .r5, i ${NSIS_MAX_STRLEN}) i.r6'
  IntCmp $6 0 done done
  IntCmp $6 ${NSIS_MAX_STRLEN} done 0 done
  System::Call 'kernel32::GetLongPathNameW(w "$INSTDIR", w .r7, i ${NSIS_MAX_STRLEN}) i.r6'
  IntCmp $6 0 done done
  IntCmp $6 ${NSIS_MAX_STRLEN} done 0 done
  StrCmp $5 $7 0 done
  StrCpy $8 1
done:
FunctionEnd

Function ${PREFIX}CheckShortcutTarget
  ; 0: foreign or unsafe, 1: this install, 2: previous GPUI host, -1: absent, -2: read failed.
  StrCpy $9 0
  StrCpy $0 $ShortcutPath
  System::Call 'kernel32::GetFileAttributesW(w r0) i.r1 ?e'
  Pop $2
  ${If} $1 == -1
    ${If} $2 == 2
      StrCpy $9 -1
    ${EndIf}
    Return
  ${EndIf}
  IntOp $1 $1 & 0x410 ; Reject reparse points and directories.
  StrCmp $1 0 0 done
  !insertmacro ComHlpr_CreateInProcInstance ${CLSID_ShellLink} ${IID_IShellLink} r0 ""
  ${If} $0 P<> 0
    ${IUnknown::QueryInterface} $0 '("${IID_IPersistFile}",.r1)'
    ${If} $1 P<> 0
      StrCpy $9 -2
      ${IPersistFile::Load} $1 '("$ShortcutPath",${STGM_SHARE_DENY_WRITE}).r2'
      ${If} $2 == 0
        ${IShellLink::GetPath} $0 '(.r3,${NSIS_MAX_STRLEN},0,0).r2'
        ${If} $2 == 0
          StrCpy $9 0
          ${GetParent} "$3" $4
          Call ${PREFIX}MatchesInstallDir
          ${If} $8 == 1
          ${AndIf} $3 == "$4\Patina.exe"
            StrCpy $9 1
          ${ElseIf} $8 == 1
          ${AndIf} $3 == "$4\patina-gpui.exe"
            StrCpy $9 2
          ${EndIf}
        ${EndIf}
      ${EndIf}
      ${IUnknown::Release} $1 ""
    ${EndIf}
    ${IUnknown::Release} $0 ""
  ${EndIf}
done:
FunctionEnd
!macroend
!insertmacro CheckShortcutTarget ""
!insertmacro CheckShortcutTarget "un."

; The shell may still have a newly created shortcut open. Recheck its
; ownership on every attempt and never retry a known foreign target.
Function un.RemoveOwnedShortcut
  StrCpy $R8 20
retry:
  Call un.CheckShortcutTarget
  ${If} $9 == 1
    ClearErrors
    Delete "$ShortcutPath"
    IfErrors 0 done
    StrCpy $9 0
  ${ElseIf} $9 != -2
    Return
  ${EndIf}
  IntOp $R8 $R8 - 1
  StrCmp $R8 0 done
  Sleep 50
  Goto retry
done:
FunctionEnd

; The MUI page returns a relative folder, or a leading ">" for no shortcut.
; Recheck the saved choice on uninstall before touching any files.
!macro ResolveMenuShortcut PREFIX
Function ${PREFIX}ResolveMenuShortcut
  StrCpy $ShortcutPath ""
  ${If} $StartMenuFolder == ""
    ; Silent installs and earlier versions use the Programs root.
    StrCpy $ShortcutPath "$SMPROGRAMS\${SHORTCUT_NAME}.lnk"
    Return
  ${EndIf}
  StrLen $0 "$SMPROGRAMS\$StartMenuFolder\${SHORTCUT_NAME}.lnk"
  ${If} $0 >= 260
    Return
  ${EndIf}
  StrCpy $0 "$SMPROGRAMS"
  StrCpy $1 0
  StrCpy $2 ""
  ${Do}
    StrCpy $3 $StartMenuFolder 1 $1
    IntOp $1 $1 + 1
    ${If} $3 == "\"
    ${OrIf} $3 == ""
      StrCpy $4 $2 1 -1
      ${If} $2 == ""
      ${OrIf} $4 == "."
      ${OrIf} $4 == " "
        Return
      ${EndIf}
      StrCpy $0 "$0\$2"
      StrCpy $2 ""
      ; A menu shortcut must never bypass the separate launch-at-login choice.
      StrCmp $0 "$SMSTARTUP" invalid
      System::Call 'kernel32::GetFileAttributesW(w r0) i.r4 ?e'
      Pop $5
      ${If} $4 == -1
        ${If} $5 != 2
        ${AndIf} $5 != 3
          Return
        ${EndIf}
      ${Else}
        IntOp $4 $4 & 0x410 ; Only ordinary directories, never junctions.
        StrCmp $4 16 0 invalid
        GetFullPathName /SHORT $4 "$0"
        GetFullPathName /SHORT $5 "$SMSTARTUP"
        StrCmp $4 "" +2
        StrCmp $4 $5 invalid
      ${EndIf}
    ${ElseIf} $3 == ">"
    ${OrIf} $3 == "<"
    ${OrIf} $3 == ":"
    ${OrIf} $3 == "/"
    ${OrIf} $3 == "*"
    ${OrIf} $3 == "?"
    ${OrIf} $3 == "|"
    ${OrIf} $3 == '"'
      Return
    ${Else}
      StrCpy $2 "$2$3"
    ${EndIf}
  ${LoopUntil} $3 == ""
  StrCpy $ShortcutPath "$0\${SHORTCUT_NAME}.lnk"
invalid:
FunctionEnd
!macroend
!insertmacro ResolveMenuShortcut ""
!insertmacro ResolveMenuShortcut "un."

Function ValidateStartMenu
  StrCpy $0 $StartMenuFolder 1
  StrCmp $0 ">" done
  Call ResolveMenuShortcut
  ${If} $ShortcutPath == ""
    MessageBox MB_OK|MB_ICONEXCLAMATION "Choose a valid folder inside the Start Menu."
    Abort
  ${EndIf}
done:
FunctionEnd

Function CreateAppShortcut
  Call CheckShortcutTarget
  ${If} $9 == -1
    ClearErrors
    CreateShortcut "$ShortcutPath" "$INSTDIR\patina.exe" "--main"
    IfErrors failed
  ${ElseIf} $9 != 1
    Goto failed
  ${EndIf}
  Call SetShortcutAppId
  StrCpy $9 1
  Return
failed:
  StrCpy $9 0
  ${If} $FreshInstall == 1
    MessageBox MB_OK|MB_ICONEXCLAMATION "Patina was installed, but setup could not create this shortcut:$\r$\n$ShortcutPath" /SD IDOK
  ${EndIf}
FunctionEnd

Function CreateDesktopShortcut
  StrCpy $ShortcutPath "$DESKTOP\${SHORTCUT_NAME}.lnk"
  Call CreateAppShortcut
FunctionEnd

Section "Patina"
  SetOutPath "$INSTDIR"
  Call Recover
  ; The directory page may have selected an existing or recovered installation.
  ${If} ${FileExists} "$INSTDIR\patina-installation"
  ${OrIf} ${FileExists} "$INSTDIR\patina-gpui-installation"
    StrCpy $FreshInstall 0
  ${EndIf}
  ${If} $TauriUpdate == 1
  ${AndIfNot} ${FileExists} "$INSTDIR\Patina.exe"
    SetErrorLevel 1
    Abort "The installed Patina executable is missing."
  ${EndIf}
  ; The previous installation can contain separate window and probe executables.
  CreateDirectory "$INSTDIR\.patina-previous"
  SetOutPath "$INSTDIR\.patina-staging"
  ClearErrors
  File /oname=patina.exe "${APP_BINARY}"
  File /oname=patina.com "${CLI_BINARY}"
  File "..\..\crates\quietpro\assets\fonts\Font-Licenses.txt"
  WriteUninstaller "$INSTDIR\.patina-staging\Uninstall.exe"
  FileOpen $0 "$INSTDIR\.patina-staging\patina-installation" w
  FileWrite $0 "patina-desktop"
  FileClose $0
  IfErrors stage_failed
  SetOutPath "$INSTDIR"
  FileOpen $0 "$INSTDIR\.patina-backing" w
  IfErrors stage_failed
  FileClose $0
  !insertmacro Backup "patina-gpui.exe"
  !insertmacro Backup "patina-gpui-installation"
  !insertmacro Backup "Font-Licenses.txt"
  !insertmacro Backup "patina.exe"
  !insertmacro Backup "patina.com"
  !insertmacro Backup "patina-ui.exe"
  !insertmacro Backup "patina-probe.exe"
  !insertmacro Backup "Uninstall.exe"
  !insertmacro Backup "patina-installation"
  ${If} $TauriUpdate == 1
    StrCpy $1 ""
    ${If} $ProfileParent != ""
      StrCpy $1 "$ProfileParent\."
    ${EndIf}
    nsExec::ExecToStack '"$INSTDIR\.patina-staging\patina.exe" --upgrade-tauri-profile "$1" "${TAURI_DATA_DIR}" "${TAURI_STORAGE_KEY}"'
    Pop $1
    Pop $2
    ${If} $1 != 0
      MessageBox MB_OK|MB_ICONSTOP "Unable to open the existing Patina data. The previous application will be restored.$\r$\n$2" /SD IDOK
      Goto rollback
    ${EndIf}
  ${EndIf}
  ClearErrors
  Rename "$INSTDIR\.patina-backing" "$INSTDIR\.patina-publishing"
  IfErrors rollback
  !insertmacro Publish "Uninstall.exe"
  !insertmacro Publish "Font-Licenses.txt"
  !insertmacro Publish "patina-installation"
  !insertmacro Publish "patina.exe"
  !insertmacro Publish "patina.com"
  Delete "$INSTDIR\.patina-publishing"
  IfFileExists "$INSTDIR\.patina-publishing" rollback
  !insertmacro CleanOwned ".patina-previous"
  RMDir "$INSTDIR\.patina-staging"
  ${If} $TauriUpdate == 1
    StrCpy $1 ""
    ${If} $ProfileParent != ""
      StrCpy $1 "$ProfileParent\."
    ${EndIf}
    nsExec::ExecToStack '"$INSTDIR\patina.exe" --handoff-tauri-login "$1" "${TAURI_PRODUCT}"'
    Pop $1
    Pop $2
    ${If} $1 != 0
      SetErrorLevel 1
      Abort "Patina was installed. Run setup again to finish transferring the login item."
    ${EndIf}
  ${EndIf}
  WriteRegStr HKCU "Software\${INSTALLATION_ID}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Patina"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Ceceliaee"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\patina.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/Ceceliaee/patina"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
  ${If} $FreshInstall == 1
    ; MUI's no-shortcut sentinel must also survive a silent upgrade.
    StrCpy $0 $StartMenuFolder 1
    ${If} $0 == ">"
      StrCpy $StartMenuFolder ">"
    ${EndIf}
    WriteRegStr HKCU "Software\${INSTALLATION_ID}" "StartMenuFolder" "$StartMenuFolder"
  ${Else}
    ReadRegStr $StartMenuFolder HKCU "Software\${INSTALLATION_ID}" "StartMenuFolder"
  ${EndIf}
  ; Existing custom links already point at the same executable. Do not write
  ; to a registry-supplied folder or recreate a link the user has removed.
  ${If} $FreshInstall == 1
  ${OrIf} $StartMenuFolder == ""
    Call ResolveMenuShortcut
    ${If} $ShortcutPath != ""
      ${If} $StartMenuFolder != ""
        CreateDirectory "$SMPROGRAMS\$StartMenuFolder"
      ${EndIf}
      Call CreateAppShortcut
    ${EndIf}
  ${EndIf}
  ${If} $TauriUpdate == 1
    ${If} $StartMenuFolder == ""
    ${AndIf} $9 == 1
      ; Retire the previous nested link only after the replacement exists.
      StrCpy $StartMenuFolder "${TAURI_PRODUCT}"
      Call ResolveMenuShortcut
      ${If} $ShortcutPath != ""
        StrCpy $ShortcutPath "$SMPROGRAMS\${TAURI_PRODUCT}\${TAURI_PRODUCT}.lnk"
        Call CheckShortcutTarget
        ${If} $9 == 1
          Delete "$ShortcutPath"
          RMDir "$SMPROGRAMS\${TAURI_PRODUCT}"
        ${EndIf}
      ${EndIf}
    ${EndIf}
    StrCpy $ShortcutPath "$DESKTOP\${TAURI_PRODUCT}.lnk"
    Call CheckShortcutTarget
    ${If} $9 == 1
      Call SetShortcutAppId
    ${EndIf}
    DeleteRegKey HKCU "${TAURI_UNINSTALL_KEY}"
  ${EndIf}
!ifdef PREVIOUS_INSTALLATION_ID
  !insertmacro RemovePreviousRegistration "${PREVIOUS_INSTALLATION_ID}" $PreviousInstallDir "${PREVIOUS_SHORTCUT_NAME}"
!endif
!ifdef EARLY_INSTALLATION_ID
  !insertmacro RemovePreviousRegistration "${EARLY_INSTALLATION_ID}" $EarlyInstallDir "${EARLY_INSTALLATION_ID}"
!endif
  Goto finished
rollback:
  Call Recover
stage_failed:
  SetOutPath "$INSTDIR"
  !insertmacro CleanOwned ".patina-staging"
  SetErrorLevel 1
  Abort "Unable to install the complete Patina application. The previous installation has been kept."
finished:
SectionEnd

; A reinstall may have a retained profile. The host checks again under its profile lock.
Function ShowFinishOptions
  StrCpy $FinishAction "skip"
  StrCpy $LoginCheckbox 0
  StrCpy $0 $ProfileParent
  ${If} $0 == ""
    ReadEnvStr $0 PATINA_PROFILE_PARENT
  ${EndIf}
  ${If} $0 == ""
    ReadEnvStr $0 PATINA_GPUI_PROFILE_PARENT
  ${EndIf}
  ${If} $0 == ""
    StrCpy $0 "$APPDATA"
    Push "$LOCALAPPDATA"
    Call CheckProfileDirectory
    StrCmp $2 1 done
  ${EndIf}
  Push $0
  Call CheckProfileDirectory
  StrCmp $2 1 done
  ; MUI's Run and desktop checkboxes occupy 90u and 110u.
  ${NSD_CreateCheckbox} 120u 130u 195u 10u "Run at startup"
  Pop $LoginCheckbox
  ${If} $LoginCheckbox != "error"
    SetCtlColors $LoginCheckbox "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
    ${NSD_Check} $LoginCheckbox
  ${Else}
    StrCpy $LoginCheckbox 0
  ${EndIf}
done:
FunctionEnd

Function CheckProfileDirectory
  Pop $1
  StrCpy $2 0
  ${If} ${FileExists} "$1\Patina\patina.db"
  ${OrIf} ${FileExists} "$1\Patina\database-location.json"
  ${OrIf} ${FileExists} "$1\Patina.Desktop\*.*"
  ${OrIf} ${FileExists} "$1\Patina.GPUI.Experimental\*.*"
    StrCpy $2 1
  ${EndIf}
FunctionEnd

Function RunAfterSetup
  StrCpy $FinishAction "run"
FunctionEnd

Function ApplyLoginChoice
  StrCmp $LoginCheckbox 0 done
  ${NSD_GetState} $LoginCheckbox $0
  StrCmp $0 ${BST_CHECKED} 0 done
  StrCpy $1 ""
  ${If} $ProfileParent != ""
    StrCpy $1 "$ProfileParent\."
  ${EndIf}
  nsExec::ExecToStack '"$INSTDIR\patina.exe" --setup-login "$1"'
  Pop $1
  Pop $2
  ${If} $1 != "0"
    MessageBox MB_OK|MB_ICONEXCLAMATION "$(LoginFailed)" /SD IDOK
  ${EndIf}
done:
FunctionEnd

Function .onInstSuccess
  ${If} $FinishAction == "skip"
    Return
  ${EndIf}
  StrCpy $2 "--main"
  ${If} $UpdatePid != ""
    ${If} $UpdateResume == "tray"
      StrCpy $2 "--resume-tray"
    ${ElseIf} $UpdateResume == "mini"
      StrCpy $2 "--resume-mini"
    ${ElseIf} $UpdateResume == "mini-collapsed"
      StrCpy $2 "--resume-mini-collapsed"
    ${ElseIf} $UpdateResume == "main-minimized"
      StrCpy $2 "--resume-main-minimized"
    ${ElseIf} $UpdateResume == "main-minimized-mini"
      StrCpy $2 "--resume-main-minimized-mini"
    ${ElseIf} $UpdateResume == "main-minimized-mini-collapsed"
      StrCpy $2 "--resume-main-minimized-mini-collapsed"
    ${EndIf}
  ${EndIf}
  ${If} $ProfileParent == ""
    Exec '"$INSTDIR\patina.exe" $2'
  ${Else}
    ; Each trailing backslash must survive the closing quote in the restarted host's argv.
    StrCpy $0 $ProfileParent
    ${Do}
      StrCpy $1 $0 1 -1
      ${If} $1 != "\"
        ${ExitDo}
      ${EndIf}
      StrCpy $0 $0 -1
      StrCpy $ProfileParent "$ProfileParent\"
    ${Loop}
    Exec '"$INSTDIR\patina.exe" $2 --profile-parent "$ProfileParent"'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.Recover
  StrCpy $R0 "$(un.FilesBusy)"
  ; Move the full program set before deleting it so a locked child leaves the installation intact.
  CreateDirectory "$INSTDIR\.patina-previous"
  ClearErrors
  FileOpen $0 "$INSTDIR\.patina-backing" w
  IfErrors busy
  ; Only an explicit interactive choice can authorize the staged host.
  ${IfNot} ${Silent}
  ${AndIf} $DeleteData == ${BST_CHECKED}
    FileWrite $0 "delete-app-data"
  ${EndIf}
  FileClose $0
  IfErrors rollback
  !insertmacro Backup "Font-Licenses.txt"
  !insertmacro Backup "patina.exe"
  !insertmacro Backup "patina.com"
  !insertmacro Backup "patina-ui.exe"
  !insertmacro Backup "patina-probe.exe"
  IfFileExists "$INSTDIR\.patina-previous\patina.exe" remove_registration
  MessageBox MB_OK|MB_ICONEXCLAMATION "$(un.MissingHost)" /SD IDOK
  Goto registration_removed
remove_registration:
  nsExec::ExecToStack '"$INSTDIR\.patina-previous\patina.exe" --remove-registration'
  Pop $0
  Pop $1
  ${If} $0 != "0"
    StrCpy $R0 "$(un.RegistrationFailed)"
    Goto rollback
  ${EndIf}
registration_removed:
  ${IfNot} ${Silent}
  ${AndIf} $DeleteData == ${BST_CHECKED}
    nsExec::ExecToStack '"$INSTDIR\.patina-previous\patina.exe" --delete-app-data'
    Pop $0
    Pop $1
    ${If} $0 != "0"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Patina could not remove all application data. Check for a running instance or a custom data location. Uninstall will continue. Backups are kept." /SD IDOK
    ${EndIf}
  ${EndIf}
  Delete "$INSTDIR\.patina-backing"
  IfFileExists "$INSTDIR\.patina-backing" rollback
  !insertmacro CleanOwned ".patina-previous"
  Delete "$INSTDIR\patina-installation"
  Delete "$INSTDIR\Uninstall.exe"
  ReadRegStr $4 HKCU "Software\${INSTALLATION_ID}" "InstallLocation"
  Call un.MatchesInstallDir
  ${If} $8 == 1
    ReadRegStr $StartMenuFolder HKCU "Software\${INSTALLATION_ID}" "StartMenuFolder"
    Call un.ResolveMenuShortcut
    ${If} $ShortcutPath != ""
      Call un.RemoveOwnedShortcut
      ${If} $9 == 1
      ${AndIf} $StartMenuFolder != ""
        RMDir "$SMPROGRAMS\$StartMenuFolder"
      ${EndIf}
    ${EndIf}
    DeleteRegValue HKCU "Software\${INSTALLATION_ID}" "StartMenuFolder"
    DeleteRegValue HKCU "Software\${INSTALLATION_ID}" "InstallLocation"
    DeleteRegKey /ifempty HKCU "Software\${INSTALLATION_ID}"
  ${EndIf}
  StrCpy $ShortcutPath "$DESKTOP\${SHORTCUT_NAME}.lnk"
  Call un.RemoveOwnedShortcut
!if "${TAURI_PRODUCT}" != "${SHORTCUT_NAME}"
  StrCpy $ShortcutPath "$DESKTOP\${TAURI_PRODUCT}.lnk"
  Call un.RemoveOwnedShortcut
!endif
  ReadRegStr $4 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  Call un.MatchesInstallDir
  ${If} $8 == 1
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
  ${EndIf}
  RMDir "$INSTDIR"
  Goto done
rollback:
  !insertmacro Restore "Font-Licenses.txt"
  !insertmacro Restore "patina.exe"
  !insertmacro Restore "patina.com"
  !insertmacro Restore "patina-ui.exe"
  !insertmacro Restore "patina-probe.exe"
  Delete "$INSTDIR\.patina-backing"
  RMDir "$INSTDIR\.patina-previous"
  Goto busy
recovery_failed:
  StrCpy $R0 "$(un.FilesBusy)"
busy:
  SetErrorLevel 1
  Abort "$R0"
done:
SectionEnd
