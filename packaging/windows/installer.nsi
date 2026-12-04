; Trinix Ultra Windows installer (per-user, no admin needed).
; Built by scripts/package.sh with makensis -DVERSION=x.y.z -DSRC=<folder with the exe>.
Unicode true
!include "MUI2.nsh"

Name "Trinix Ultra"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\Trinix Ultra"
InstallDirRegKey HKCU "Software\Trinix Ultra" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Trinix Ultra ${VERSION}"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Trinix Ultra.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Trinix Ultra now"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Trinix Ultra"
VIAddVersionKey "FileDescription" "Trinix Ultra installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Apache-2.0"

Section "Install"
  ; Close a running copy so files can be replaced (updates).
  nsExec::Exec 'taskkill /F /IM "Trinix Ultra.exe"'
  Sleep 500
  SetOutPath "$INSTDIR"
  File "${SRC}\Trinix Ultra.exe"
  File "${SRC}\LICENSE"
  File "${SRC}\NOTICE"
  File "${SRC}\README-Windows.md"
  ; Drivers that ship with Trinix Ultra (no other apps):
  ;  - VB-CABLE virtual microphone, so other devices' mics work in Windows apps
  ;  - Virtual display (MttVDD), so a tablet can be a real extra monitor
  SetOutPath "$INSTDIR\VB-CABLE"
  File /r "${SRC}\VB-CABLE\*.*"
  SetOutPath "$INSTDIR\VirtualDisplay"
  File /r "${SRC}\VirtualDisplay\*.*"
  SetOutPath "$INSTDIR"
  DetailPrint "Installing the virtual microphone and display drivers (one Windows prompt)..."
  ExecShellWait "runas" "$INSTDIR\Trinix Ultra.exe" "--install-drivers all" SW_HIDE
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateDirectory "$SMPROGRAMS\Trinix Ultra"
  CreateShortcut "$SMPROGRAMS\Trinix Ultra\Trinix Ultra.lnk" "$INSTDIR\Trinix Ultra.exe"
  CreateShortcut "$SMPROGRAMS\Trinix Ultra\Uninstall Trinix Ultra.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\Trinix Ultra.lnk" "$INSTDIR\Trinix Ultra.exe"
  WriteRegStr HKCU "Software\Trinix Ultra" "InstallDir" "$INSTDIR"
  ; Start with Windows (minimized) so paired devices reconnect without clicks.
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "TrinixUltra" '"$INSTDIR\Trinix Ultra.exe" --minimized'
  !define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\TrinixUltra"
  WriteRegStr HKCU "${UNINST}" "DisplayName" "Trinix Ultra"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "Publisher" "Trinix Ultra"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\Trinix Ultra.exe"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /F /IM "Trinix Ultra.exe"'
  Sleep 500
  ; Remove the virtual display Trinix Ultra added (VB-CABLE stays: other apps may use it).
  ExecShellWait "runas" "$INSTDIR\Trinix Ultra.exe" "--uninstall-drivers" SW_HIDE
  RMDir /r "$INSTDIR\VirtualDisplay"
  Delete "$INSTDIR\Trinix Ultra.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\README-Windows.md"
  ; VB-CABLE itself stays installed (other apps may use it); remove its files only.
  RMDir /r "$INSTDIR\VB-CABLE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Trinix Ultra\Trinix Ultra.lnk"
  Delete "$SMPROGRAMS\Trinix Ultra\Uninstall Trinix Ultra.lnk"
  RMDir "$SMPROGRAMS\Trinix Ultra"
  Delete "$DESKTOP\Trinix Ultra.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "TrinixUltra"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TrinixUltra"
  DeleteRegKey HKCU "Software\Trinix Ultra"
SectionEnd
