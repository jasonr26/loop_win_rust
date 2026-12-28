# LoopWin

<img src="assets/icon.svg" width="96" alt="">

**Window snapping, one flick away. Built in Rust.**

Place windows on Windows with a radial menu, opened from any mouse button or key. It works like
[Loop](https://github.com/MrKai77/Loop) for macOS.

![The radial menu, with a preview of where the window will go](docs/menu.png)

The menu and the preview are frosted glass in the accent color of Windows, the colors of your wallpaper, a preset, or colors
you pick. The settings show every change in a small live demo.

![The settings window with its live demo](docs/settings.png)

LoopWin is written in [Rust](https://www.rust-lang.org), from the mouse and keyboard handling to the drawing of the menu
and the settings window. It is one program file that needs nothing else installed.

LoopWin is a separate project. The authors of Loop don't make or endorse it.

## Use it

1. Click your trigger once. A ring opens around the pointer.
2. Move toward a side. A preview shows where the window will go. Stay near the middle to maximize.
3. Click to place the window.

You can also press the trigger, drag toward a side and let go in one motion.

| While the menu is open | |
| --- | --- |
| Left click, or the trigger again | Place the window |
| Mouse wheel | Go through the sizes: half, third, two thirds |
| Arrow keys, Space, Enter, Z | Sides, maximize, center, undo |
| Right click or Esc | Close the menu without moving anything |

Holding **Right Ctrl** opens the menu too. Let go to place the window. Everything can be changed in the settings, which
open from the icon next to the clock.

## Pick your mouse button

Open the settings, choose **Record** under **Open with one click**, and press the button.

| Button | How it works |
| --- | --- |
| Middle, back, forward, or any key | Windows sees these, so they can be recorded right away. |
| Hidden buttons on Logitech mice, such as mode shift or the gesture button | LoopWin reads them from the mouse over HID++. This is meant for any Logitech mouse that lets software take over its buttons, over Bluetooth, a receiver or a cable. |
| Hidden buttons on other mice | Let the button press F13 in the app that came with the mouse, then record that. F13 to F24 are real keys that keyboards no longer have, so nothing else uses them. |

A button used as the trigger stops doing its normal job. All other buttons are left alone.

### MX Master with Mouser or Logi Options+

Only one app should control a button. To use the mode shift button behind the wheel:

1. In Mouser, set **Mode shift** to **Do Nothing**. In Logi Options+, set it to do nothing too.
2. Record the button in LoopWin.

The button then no longer switches the wheel between ratchet and free spin. In Mouser you can give that job to another
button, such as a tap on the gesture button.

If recording doesn't notice the button, set it to the custom shortcut `f13` in Mouser, and record that instead.

## Install

There are two downloads, and both keep their settings in the same place:

- **`LoopWin-<version>-setup.exe`** installs it for your account, without administrator rights, and adds it to the Start menu.
  To update, run a newer setup. To remove it, use **Installed apps** in the Windows settings.
- **`LoopWin-<version>-portable.zip`** runs without installing. Extract the folder and start `loopwin.exe`. To remove it, turn
  off **Start with Windows**, quit it, then delete the folder and `%APPDATA%\LoopWin`.

Windows may warn about an unknown publisher, because the files aren't signed.

It needs 64-bit Windows 10 or 11. It never connects to the internet, and it doesn't store or log what you type.
It counts how often each action is used, shown under **About**. The numbers stay in `%APPDATA%\LoopWin\usage.json`.
For the frosted glass it takes a small blurred picture of the screen when the menu opens. That picture stays in memory
and is dropped when the menu closes. You can turn the glass off under **Colors**.

## Limits

- Windows that run as administrator can only be moved if LoopWin runs as administrator too.
- Some apps have a smallest size, so they can end up larger than the preview.
- Loop features that are missing: stashing windows, snapping by dragging, trackpad gestures, and commands from other apps.

## Build

With [Rust](https://rustup.rs) on Windows:

```
cargo build --release -p loopwin
```

From Linux, install `mingw-w64` and the `x86_64-pc-windows-gnu` target, then add `--target x86_64-pc-windows-gnu`.

`packaging/package.sh path/to/loopwin.exe` makes both downloads in `dist`. It runs on Linux and needs `nsis`, `zip` and Python.

| Folder | What is in it |
| --- | --- |
| `crates/core` | Layouts, cycles, trigger logic, settings and HID++. Runs and is tested on any system with `cargo test`. |
| `crates/app` | The Windows app: input hooks, moving windows, drawing and the settings window. |
| `packaging` | The setup, and the script that makes the downloads. |
| `crates/e2e` | Drives the finished app with simulated input: `loopwin-e2e path\to\loopwin.exe`. |

## Credits and license

The behavior and the layouts follow [Loop](https://github.com/MrKai77/Loop) by Kai Azim and contributors.
[Mouser](https://github.com/TomBadash/Mouser) showed which HID++ messages reach the hidden buttons.

GPL-3.0-only, the same license as Loop. See [LICENSE](LICENSE).
