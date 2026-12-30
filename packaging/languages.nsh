; The texts of the setup, in the languages of LoopWin. Windows picks the language. The rest comes with NSIS.

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "TradChinese"

!macro Text name english simplified traditional
  LangString ${name} ${LANG_ENGLISH} "${english}"
  LangString ${name} ${LANG_SIMPCHINESE} "${simplified}"
  LangString ${name} ${LANG_TRADCHINESE} "${traditional}"
!macroend

!insertmacro Text WelcomeTitle "Set up LoopWin ${VERSION}" \
  "安装 LoopWin ${VERSION}" \
  "安裝 LoopWin ${VERSION}"
!insertmacro Text WelcomeText "Window snapping, one flick away. Built in Rust.$\r$\n$\r$\nThis installs LoopWin for your account only and needs no administrator rights. Settings from an earlier version are kept.$\r$\n$\r$\nIf LoopWin is running, it is closed first." \
  "轻轻一甩，窗口就位。用 Rust 打造。$\r$\n$\r$\nLoopWin 只为你的账户安装，不需要管理员权限。早期版本的设置会保留。$\r$\n$\r$\n如果 LoopWin 正在运行，会先将它关闭。" \
  "輕輕一甩，視窗就位。用 Rust 打造。$\r$\n$\r$\nLoopWin 只為你的帳戶安裝，不需要系統管理員權限。舊版本的設定會保留。$\r$\n$\r$\n如果 LoopWin 正在執行，會先將它關閉。"
!insertmacro Text FinishTitle "LoopWin is installed" "LoopWin 已安装" "LoopWin 已安裝"
!insertmacro Text FinishText "You can find it in the Start menu. While it runs, its icon is next to the clock." \
  "可以在开始菜单中找到它。运行时，它的图标在时钟旁边。" \
  "可以在開始功能表中找到它。執行時，它的圖示在時鐘旁邊。"
!insertmacro Text FinishRun "Start LoopWin now" "立即启动 LoopWin" "立即啟動 LoopWin"
!insertmacro Text FinishDesktop "Add a shortcut to the desktop" "在桌面上添加快捷方式" "在桌面上新增捷徑"
!insertmacro Text Tagline "Window snapping, one flick away" "轻轻一甩，窗口就位" "輕輕一甩，視窗就位"
!insertmacro Text NeedsWindows "LoopWin needs 64-bit Windows 10 or 11." \
  "LoopWin 需要 64 位的 Windows 10 或 11。" \
  "LoopWin 需要 64 位元的 Windows 10 或 11。"
!insertmacro Text StillRunning "LoopWin is still running." "LoopWin 仍在运行。" "LoopWin 仍在執行。"
!insertmacro Text QuitFirst "LoopWin is still running. Right-click its icon next to the clock, choose Quit, then press Retry." \
  "LoopWin 仍在运行。请右键单击时钟旁边的图标，选择“退出”，然后点击“重试”。" \
  "LoopWin 仍在執行。請在時鐘旁邊的圖示上按右鍵，選擇「結束」，然後按「重試」。"
!insertmacro Text NotInstalled "LoopWin wasn't installed." "LoopWin 没有安装。" "LoopWin 沒有安裝。"
!insertmacro Text DidNotStart "Windows didn't let the new version of LoopWin start, so it wasn't installed. If you had an earlier version, it is still there." \
  "Windows 不允许新版本的 LoopWin 启动，因此没有安装。如果之前装有旧版本，它仍然保留。" \
  "Windows 不允許新版本的 LoopWin 啟動，因此沒有安裝。如果之前裝有舊版本，它仍然保留。"
!insertmacro Text DeleteSettings "Delete your LoopWin settings and usage count too?" \
  "同时删除 LoopWin 的设置和使用统计吗？" \
  "同時刪除 LoopWin 的設定和使用統計嗎？"
