Unicode true
RequestExecutionLevel user
!include "MUI2.nsh"

Name "Alloy Sync"
OutFile "..\..\target\Alloy-Sync-${VERSION}-x64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Alloy Sync"
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Alloy Sync"
VIAddVersionKey "FileDescription" "Alloy Sync Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Michael Schwieger"

!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\app.alloy.Sync"
!define MUI_ICON "..\..\assets\icon.ico"
!define MUI_UNICON "..\..\assets\icon.ico"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\alloy-sync.exe"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section
    SetOutPath "$INSTDIR"
    File "..\..\target\windows\alloy-sync.exe"
    File "..\..\target\windows\ffmpeg.exe"
    File "..\..\target\windows\ffmpeg-license.txt"
    File "..\..\target\windows\ffmpeg-readme.txt"
    File /oname=Alloy-LICENSE.txt "..\..\LICENSE"
    File "..\..\assets\fonts\MonaSans-LICENSE.txt"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Alloy Sync.lnk" "$INSTDIR\alloy-sync.exe"
    WriteRegStr HKCU "${APPKEY}" "DisplayName" "Alloy Sync"
    WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${APPKEY}" "Publisher" "Alloy"
    WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\alloy-sync.exe"
    WriteRegStr HKCU "${APPKEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
    WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    Delete "$INSTDIR\alloy-sync.exe"
    IfFileExists "$INSTDIR\alloy-sync.exe" 0 +3
        MessageBox MB_OK "Quit Alloy Sync from the tray before uninstalling." /SD IDOK
        Abort
    Delete "$INSTDIR\ffmpeg.exe"
    Delete "$INSTDIR\ffmpeg-license.txt"
    Delete "$INSTDIR\ffmpeg-readme.txt"
    Delete "$INSTDIR\Alloy-LICENSE.txt"
    Delete "$INSTDIR\MonaSans-LICENSE.txt"
    Delete "$INSTDIR\Uninstall.exe"
    Delete "$SMPROGRAMS\Alloy Sync.lnk"
    DeleteRegKey HKCU "${APPKEY}"
    RMDir "$INSTDIR"
SectionEnd
