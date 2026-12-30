# LoopWin

<img src="assets/icon.svg" width="96" alt="">

**Window snapping, one flick away. Built in Rust.**

LoopWin makes window management on Windows simple and elegant. Open a radial menu with any mouse button or key, flick toward
a side, and your window snaps into place. Inspired by [Loop](https://github.com/MrKai77/Loop) for macOS.

![Holding a mouse button opens the radial menu, a flick picks a side, and letting go places the window there. This puts one window on the left half and another on the right. Then two keys stash the second one at the edge, where it slides out when the pointer touches it](docs/menu.gif)

## Features

- **Radial menu.** Snap a window to any side or corner, or maximize it, with a flick of the mouse.
- **Preview.** See where the window will land before you commit to it.
- **Any trigger.** Use the middle, back or forward button, or any key. On many Logitech mice, hidden buttons such as mode
  shift work too.
- **Normal clicks stay.** A quick click of the middle button still closes a browser tab. Hold it or flick for the menu.
- **Double click.** Open the menu with a double click or two quick presses, if you like that better.
- **Sizes.** Pick the same side again to go from half to a third to two thirds of the screen.
- **Gliding.** Windows slide into place instead of jumping. You can turn that off under **Behavior**.
- **Snap by dragging.** Drag a window to a screen edge and let go. Turn it on under **Behavior**.
- **Original size.** Drag a snapped window, and it goes back to the size it had before.
- **Stash.** Tuck a window behind a screen edge and point there to slide it out, for example for a chat or notes.
- **Keyboard shortcuts.** Do it all without the mouse, with or without the menu, and choose your own keys.
- **Your colors.** Frosted glass in the colors of Windows, your wallpaper, one of 12 presets, or your own.

The settings show every change right away in a small demo.

![The settings window, with a demo of the menu and the preview on the right](docs/settings.png)

## Install

Get LoopWin from the [latest release](https://github.com/jasonr26/loop_win_rust/releases/latest). It needs 64-bit Windows
10 or 11, and comes in two forms:

- **Setup** (`LoopWin-<version>-setup.exe`) installs it for your account, without administrator rights, and adds it to the
  Start menu. Remove it in the Windows settings, like any other app.
- **Portable** (`LoopWin-<version>-portable.zip`) runs without installing. Extract it and start `loopwin.exe`. To remove
  it, turn off **Start with Windows**, quit LoopWin, then delete its folder and `%APPDATA%\LoopWin`.

Both keep your settings in the same place, so you can switch between them. Windows may warn about an unknown publisher,
because LoopWin isn't signed.

LoopWin tells you when there is a new version. Choose **Update** on the **About** page to install it with one click. Your
settings stay, and nothing is installed without that click.

## Get started

The settings open when you start LoopWin. Later, click its icon next to the clock to open them. The **Guide** page shows
everything below in small moving pictures. It opens by itself the first time.

![The Guide page, with a moving picture for each step](docs/guide.png)

| To do this | Do that |
| --- | --- |
| Place a window | Hold your trigger over it, flick to a side, let go |
| Place the window you are using | Hold **Right Ctrl**, press an arrow key, let go |
| Hide a window at the edge | Hold **Right Ctrl**, press **A**, **D** or **S**, let go |
| See a hidden window | Point at its strip |
| Bring it back for good | Point at its strip, then hold **Right Ctrl** and press **W** |
| Undo | Hold **Right Ctrl**, press **Z**, let go |

First, pick your trigger. On the **Trigger** page, choose **Record** under **Your trigger**, then press a mouse
button or key. Now try it:

1. **Hold** your trigger over a window. The menu opens around the pointer.
2. **Flick** toward a side or a corner. Move just a little to maximize.
3. **Let go**, and the window snaps into place.

If you would rather not hold it, let go before you move. The menu stays open, and a click places the window. With the
middle, back and forward buttons, hold them for a moment first, because
[a quick click keeps its usual job](#which-buttons-work).

You can also hold **Right Ctrl**, then move the mouse or press an arrow key, and let go. This moves the window you are
working in, and is ready to use without any setup.

| While the menu is open | |
| --- | --- |
| Mouse wheel | Change the size |
| Arrow keys | Pick a side, or press two for a corner |
| Space | Maximize |
| Enter | Center |
| Z | Undo the last move |
| A, D or S | [Stash](#stash) at the left, right or bottom edge |
| W | Bring a stashed window back |
| Shift + W | Bring all stashed windows back |
| Right click or Esc | Close the menu and leave the window alone |

### Snap by dragging

This is off at first, because Windows has its own version. Turn on **Snap a window by dragging it to a screen edge** under
**Behavior**. The version of Windows is paused meanwhile, so you don't see two previews. It is back as soon as you turn
this off or quit LoopWin.

| Drag to | The window gets |
| --- | --- |
| Left or right edge | That half |
| Near a corner | That quarter |
| Top edge | The whole screen |
| Bottom edge | The left, center or right third |

Press Esc before you let go to leave the window alone.

### Stash

Hold **Right Ctrl** and press **A**, and the window you are working in goes behind the left edge of the screen. Only a thin
strip of it still shows, with a border in your accent color. **D** hides it at the right edge, and **S** at the bottom.

- Point at that part of the edge to slide the window out. It hides again when you move away. The border stays on while
  the window is out, and you can set how wide it is under **Behavior**.
- Or hold **Right Ctrl** and press the same key again. That shows the window, and once more hides it.
- Switch to it with Alt + Tab or the taskbar, and it slides out too. It stays until you switch to another window.
- Press **W** to bring it back. It then stays at that edge, just where it slides out, and **Z** puts it where it was before
  you stashed it. If you want windows to come back to their original place right away, turn that on under **Behavior**.
- Dragging a stashed window away or snapping it takes it out of the stash as well.
- Press **Shift** + **W** to bring all stashed windows back at once, from every screen. They come to the front.

You can stash several windows. If there is one at an edge already, hold **Shift** too, as in **Shift** + **A**, to put another
one there. The key without Shift then shows them one after the other. Each needs a part of the edge that no other covers, or
else the older one comes back.

With several screens, a window goes to the edge of the screen it is on, even if another screen is right behind that edge. To
use the outer edge of all screens instead, turn that on under **Behavior**.

Hidden windows come back in the same way when you quit LoopWin, and when their screen is unplugged, but without covering
the window you are working in. While windows are stashed, a second LoopWin process waits in the background to bring them
back in case the first one crashes. If both were ended, start LoopWin again. You can also choose **Bring back stashed
windows** in the menu of the icon next to the clock.

### Which buttons work

| Button | How to use it |
| --- | --- |
| Middle, back, forward, or any key | Record it. |
| Hidden buttons on a Logitech mouse, such as mode shift or the gesture button | Record it. LoopWin reads it from the mouse itself, over Bluetooth, a receiver or a cable, if the mouse lets software take over its buttons. |
| Hidden buttons on other mice | In the app that came with your mouse, set the button to press F13. Then record it. Hardly any keyboard has an F13 key, so nothing else uses it. |

The middle, back and forward buttons keep their usual job. Click quickly, and the app under the pointer gets the click.
Hold the button for a moment or move toward a side, and it opens the menu. Under **Trigger** you can set how long that
moment is, or give the button to LoopWin alone, so that one quick click opens the menu.

Some mice have been [tested by people](docs/mice.md). Choose **Report your mouse** on the **Trigger** page to add yours.

### Shortcuts without the menu

Under **Keyboard** you can also set keys that place the window in use right away, such as Ctrl + Alt + Left. There are none
at first, because other apps may use the same keys. Each needs Ctrl, Alt or Win, or an F key.

## Privacy

- LoopWin connects to the internet only to look for updates on GitHub, when it starts and then once a day, and to get one
  when you ask for it. You can turn off the automatic look under **About**. LoopWin sends nothing about you or what you do.
  As with any website, GitHub sees your internet address.
- It doesn't store or log what you type.
- For stashed windows, it keeps the name of the program and the window's place in a file on your PC, to bring them back.
- It counts how often you use each action, which you can see under **About**. The count stays on your PC.
- For the frosted glass, it takes a small, blurred picture of the screen when the menu opens. The picture is never saved,
  and is gone when the menu closes. You can turn the glass off under **Colors**.
- A report about a problem or a mouse holds only the details that LoopWin shows you first, and you submit it yourself on GitHub.

## Limits

- The strip of a stashed window lies in front of other windows, also of a maximized one, so it can cover a scroll bar
  there. It hides while a game or a video fills the screen.
- To move an app that runs as administrator, LoopWin has to run as administrator too.
- Some apps can't get as small as the preview shows.
- Full-screen apps, such as games, are left alone unless you change that under **Behavior**.
- Some apps redraw slowly while they move, so gliding can look choppy there.
- Some features of Loop are missing: trackpad gestures and control from other apps.

## Something not working?

Open the settings and choose **Report a problem** on the **About** page. LoopWin shows you the details that help to find
the cause, such as your version of Windows and the buttons of your mouse. It then opens a report on GitHub with them filled
in. You can change everything before you submit it, and nothing is public until you do.

Ideas are welcome too, as an [issue](https://github.com/jasonr26/loop_win_rust/issues).

## Built in Rust

LoopWin is written in [Rust](https://www.rust-lang.org), from the mouse and keyboard handling to the menu and the settings
window. It is a single program that needs nothing else installed.

To build it on Windows, install [Rust](https://rustup.rs) and run:

```
cargo build --release -p loopwin
```

On Linux, install `mingw-w64` and the Rust target `x86_64-pc-windows-gnu`, and add `--target x86_64-pc-windows-gnu`.
There, `packaging/package.sh path/to/loopwin.exe` also makes the setup and the portable zip. It needs `nsis`, `zip` and
Python.

| Folder | What is in it |
| --- | --- |
| `crates/core` | Layouts, sizes, triggers, settings and the Logitech protocol. Test it on any system with `cargo test`. |
| `crates/app` | The Windows app: mouse and keyboard, moving windows, drawing, and the settings window. |
| `crates/e2e` | Tests the finished app with simulated input: `loopwin-e2e path\to\loopwin.exe`. Also tests updating. |
| `packaging` | The setup, and the scripts that make both downloads and prepare a release. |

## Credits and license

LoopWin follows the behavior and layouts of [Loop](https://github.com/MrKai77/Loop) by Kai Azim and contributors. It is a
separate project, not made or endorsed by them. [Mouser](https://github.com/TomBadash/Mouser) showed how to reach the hidden
buttons of Logitech mice.

GPL-3.0-only, the same license as Loop. See [LICENSE](LICENSE).
