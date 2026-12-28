; Installs LoopWin for the current user, without administrator rights. Built by package.sh.
;
; makensis -DVERSION=0.4.0 -DFILES=folder-with-the-program -DOUT=LoopWin-setup.exe setup.nsi

Unicode true
ManifestDPIAware true
ManifestSupportedOS Win10
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include x64.nsh
!include FileFunc.nsh

!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\LoopWin"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
; WM_QUIT_APP in crates/app/src/shared.rs
!define WM_QUIT_APP 0x8006

Name "LoopWin"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\LoopWin"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
BrandingText "LoopWin ${VERSION}"
SetFont "Segoe UI" 9
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "LoopWin"
VIAddVersionKey "FileDescription" "LoopWin setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-only"

Var WasRunning

!define MUI_ICON "../crates/app/icon.ico"
!define MUI_UNICON "../crates/app/icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "Set up LoopWin ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Window snapping, one flick away. Built in Rust.$\r$\n$\r$\nThis installs LoopWin for your account only and needs no administrator rights. Settings from an earlier version are kept.$\r$\n$\r$\nIf LoopWin is running, it is closed first."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "LoopWin is installed"
!define MUI_FINISHPAGE_TEXT "You can find it in the Start menu. While it runs, its icon is next to the clock."
!define MUI_FINISHPAGE_RUN "$INSTDIR\loopwin.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start LoopWin now"
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Add a shortcut to the desktop"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION AddDesktopShortcut
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "LoopWin needs 64-bit Windows 10 or 11." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; Asks a running LoopWin to save its settings and quit, wherever it was started from.
!macro CloseLoopWin un
Function ${un}CloseLoopWin
  StrCpy $WasRunning 0
  retry:
  StrCpy $1 0
  ${Do}
    FindWindow $0 "LoopWinMain"
    ${If} $0 == 0
      ; Windows lets go of the file a moment after the program ends
      ${If} $WasRunning == 1
        Sleep 300
      ${EndIf}
      Return
    ${EndIf}
    StrCpy $WasRunning 1
    ${If} $1 == 0
      System::Call "user32::PostMessageW(p $0, i ${WM_QUIT_APP}, p 0, p 0)"
    ${EndIf}
    Sleep 100
    IntOp $1 $1 + 1
  ${LoopUntil} $1 > 50
  ; Versions before the first setup don't know that message
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "LoopWin is still running. Right-click its icon next to the clock, choose Quit, then press Retry." /SD IDCANCEL IDRETRY retry
  SetErrorLevel 2
  Abort "LoopWin is still running."
FunctionEnd
!macroend
!insertmacro CloseLoopWin ""
!insertmacro CloseLoopWin "un."

Section
  Call CloseLoopWin
  SetOutPath "$INSTDIR"
  File "${FILES}/loopwin.exe"
  File "${FILES}/README.md"
  File "${FILES}/LICENSE"
  File "${FILES}/THIRD-PARTY-LICENSES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\LoopWin.lnk" "$INSTDIR\loopwin.exe" "" "" "" "" "" "Window snapping, one flick away"

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "LoopWin"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\loopwin.exe"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "LoopWin"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K /G=0" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0

  ; With a normal setup, the last page offers to start it
  ${If} ${Silent}
  ${AndIf} $WasRunning == 1
    Exec '"$INSTDIR\loopwin.exe" --background'
  ${EndIf}
SectionEnd

Function AddDesktopShortcut
  CreateShortcut "$DESKTOP\LoopWin.lnk" "$INSTDIR\loopwin.exe"
FunctionEnd

Section Uninstall
  Call un.CloseLoopWin
  ; Only what the setup put there, in case the folder holds other files too
  Delete "$INSTDIR\loopwin.exe"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD-PARTY-LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\LoopWin.lnk"
  Delete "$DESKTOP\LoopWin.lnk"
  ; Another copy that starts with Windows is left alone
  ReadRegStr $0 HKCU "${RUN}" "LoopWin"
  ${If} $0 == '"$INSTDIR\loopwin.exe" --background'
    DeleteRegValue HKCU "${RUN}" "LoopWin"
  ${EndIf}
  DeleteRegKey HKCU "${UNINSTALL}"

  ${If} ${FileExists} "$APPDATA\LoopWin\*.*"
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Delete your LoopWin settings and usage count too?" /SD IDNO IDNO keep
    Delete "$APPDATA\LoopWin\settings.json"
    Delete "$APPDATA\LoopWin\settings.broken.json"
    Delete "$APPDATA\LoopWin\usage.json"
    Delete "$APPDATA\LoopWin\usage.broken.json"
    RMDir "$APPDATA\LoopWin"
    keep:
  ${EndIf}
SectionEnd
