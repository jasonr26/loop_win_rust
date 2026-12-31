# LoopWin

<img src="assets/icon.svg" width="96" alt="">

**English** | [简体中文](README.zh-Hans.md) | [繁體中文](README.zh-Hant.md)

**Window snapping, one flick away. Built in Rust.**

LoopWin makes window management on Windows simple and elegant. Hold any mouse button or key, flick toward a side, and your
window snaps into place. Inspired by [Loop](https://github.com/MrKai77/Loop) for macOS.

![Holding a mouse button opens a ring, a flick picks a side, and letting go places the window there. This puts one window on the left half and another on the right. Then two keys stash the second one at the edge, where it slides out when the pointer touches it. Last, two keys pin a small window, which stays in front while the other one fills the screen, and two more make it transparent](docs/menu.gif)

## What it does

- **[Snap](#snap).** Hold your trigger, flick to a side or a corner, let go. A preview shows where the window will land.
- **[Stash](#stash).** Tuck a window behind a screen edge and point there to slide it out, for example for a chat or notes.
- **[Pin](#pin).** Keep a window in front of all others, for example a video, a call or your notes.
- **[Drag](#drag).** Drag a window to a screen edge to snap it. A snapped window gets its size back when you drag it away.

And it fits the way you work:

- **Any trigger.** Use the middle, back or forward button, or any key. On many Logitech mice, hidden buttons such as mode
  shift work too. A quick click still does what it always did.
- **Keyboard only.** Do it all without the mouse, and [choose your own keys](#keyboard-shortcuts).
- **Commands.** Let a script or a Stream Deck [control LoopWin](#commands).
- **Your colors.** Frosted glass in the colors of Windows, your wallpaper, one of 12 presets, or your own.
- **Your language.** English, Simplified Chinese and Traditional Chinese. [Add another](languages/README.md).

![The Snap page of the settings, with the triggers, the sides and a small demo](docs/settings.png)

## Install

Get LoopWin from the [latest release](https://github.com/jasonr26/loop_win_rust/releases/latest). It needs 64-bit Windows
10 or 11, and comes in two forms:

- **Setup** (`LoopWin-<version>-setup.exe`) installs it for your account, without administrator rights, and adds it to the
  Start menu. Remove it in the Windows settings, like any other app.
- **Portable** (`LoopWin-<version>-portable.zip`) runs without installing. Extract it and start `loopwin.exe`. To remove
  it, turn off **Start with Windows** and **Use the word loopwin in a terminal** under **General**, quit LoopWin, then
  delete its folder and `%APPDATA%\LoopWin`.

Both keep your settings in the same place, so you can switch between them. Windows may warn about an unknown publisher,
because LoopWin isn't signed.

LoopWin tells you when there is a new version. Choose **Update** on the **About** page to install it with one click. Your
settings stay, and nothing is installed without that click.

## Get started

The settings open when you start LoopWin. Later, click its icon next to the clock to open them. The **Guide** shows
everything below in small moving pictures.

![The Guide, with a moving picture for each step](docs/guide.png)

First, pick your trigger: under **Snap**, choose **Record** next to **Mouse trigger**, then press a mouse button. For the
keyboard, **Right Ctrl** is ready to use.

| To do this | Do that |
| --- | --- |
| Snap a window | Hold your mouse trigger over it, flick to a side, let go |
| Snap the window you are using | Hold **Right Ctrl**, press an arrow key, let go |
| Stash a window | Hold **Right Ctrl**, press **A**, **D** or **S**, let go |
| See a stashed window | Point at its strip |
| Bring it back for good | Point at its strip, then hold **Right Ctrl** and press **W** |
| Pin a window on top, or unpin it | Hold **Right Ctrl**, press **T**, let go |
| See through a pinned window | Hold **Right Ctrl**, press **-** for more or **+** for less |
| Undo | Hold **Right Ctrl**, press **Z**, let go |

## Snap

1. **Hold** your trigger over a window. A ring opens around the pointer.
2. **Flick** toward a side or a corner. Move just a little to maximize.
3. **Let go**, and the window glides into place.

Turn the wheel before you let go to change the size, from half to a third to two thirds of the screen. Picking the same side
again later does the same. A right click or Esc leaves the window alone.

If you would rather not hold the trigger, let go before you move. The ring stays open, and a click places the window. With
the middle, back and forward buttons, hold them for a moment first, because [a quick click keeps its usual
job](#which-buttons-work).

You can also hold **Right Ctrl**, then move the mouse or press a key, and let go. This moves the window you are working in.

| While the ring is open | |
| --- | --- |
| Mouse wheel | Change the size |
| Arrow keys | Pick a side, or press two for a corner |
| Space | Maximize |
| Enter | Center |
| Z | Undo the last move |
| A, D or S | [Stash](#stash) at the left, right or bottom edge |
| W | Bring a stashed window back |
| Shift + W | Bring all stashed windows back |
| T | [Pin](#pin) the window on top, or unpin it |
| - or + | Make a pinned window more or less transparent |
| Right click or Esc | Close the ring and leave the window alone |

Under **Snap** you can change what each side does. The keys are under **Keyboard shortcuts**.

### Which buttons work

| Button | How to use it |
| --- | --- |
| Middle, back, forward, or any key | Record it. |
| Hidden buttons on a Logitech mouse, such as mode shift or the gesture button | Record it. LoopWin reads it from the mouse itself, over Bluetooth, a receiver or a cable, if the mouse lets software take over its buttons. |
| Hidden buttons on other mice | In the app that came with your mouse, set the button to press F13. Then record it. Hardly any keyboard has an F13 key, so other shortcuts rarely use it. |

The middle, back and forward buttons keep their usual job. Click quickly, and the app under the pointer gets the click.
Hold the button for a moment or move toward a side, and it opens the ring. Under **More** next to the trigger you can set how
long that moment is, give the button to LoopWin alone, or ask for a double click.

Some mice have been [tested by people](docs/mice.md). Choose **Report your mouse** on the **About** page to add yours.

## Stash

Stash uses the same triggers as Snap. Hold **Right Ctrl** and press **A**, and the window you are working in goes behind the
left edge of the screen. Only a thin strip of it still shows, with a border in your accent color. **D** hides it at the right
edge, and **S** at the bottom.

- Point at that part of the edge to slide the window out. It hides again when you move away.
- Or hold **Right Ctrl** and press the same key again. That shows the window, and once more hides it.
- Switch to it with Alt + Tab or the taskbar, and it slides out too. It stays until you switch to another window.
- Press **W** to bring it back. It then stays at that edge, just where it slides out, and **Z** puts it where it was before
  you stashed it. If you want windows to come back to their original place right away, turn that on under **Stash**.
- Dragging a stashed window away or snapping it takes it out of the stash as well.
- Press **Shift** + **W** to bring all stashed windows back at once, from every screen. They come to the front.

You can stash several windows. If there is one at an edge already, hold **Shift** too, as in **Shift** + **A**, to put another
one there. The key without Shift then shows them one after the other. Each needs a part of the edge that no other covers, or
else the older one comes back.

With several screens, a window goes to the edge of the screen it is on, even if another screen is right behind that edge. To
use the outer edge of all screens instead, turn that on under **Stash**.

Stashed windows come back in the same way when you quit LoopWin, and when their screen is unplugged, but without covering
the window you are working in. While windows are stashed or pinned, a second LoopWin process waits in the background to bring them
back in case the first one crashes. If both were ended, start LoopWin again. You can also right-click the icon next to the
clock and choose **Bring back stashed windows**.

## Pin

Pin uses the same triggers as Snap and Stash. Hold **Right Ctrl** and press **T**, and the window you are working in stays in
front of all others. The same keys again unpin it.

- A border in your accent color shows which windows are pinned. Change its width under **Pin**, or set it to 0 to hide it.
- Hold **Right Ctrl** and press **-** to let what is behind a pinned window show through, and **+** (the **=** key) to make it
  more solid. This works right away, and also with the number pad. Unpinning makes the window solid again. Under **Pin** you
  can set how transparent a window can get, and how much each press changes.
- What is behind a transparent window is blurred, like frosted glass, so that the text in the window stays easy to read. Under
  **Pin** you can set how frosted it is, turn it off, or have a transparent window turn solid while you use it.
- You can pin several windows, and still move, snap and stash them.
- The strips of stashed windows stay in front of pinned ones, so you can always reach them. A stashed window also slides out in
  front of them.
- You can also put Pin on a side of the ring, or give it a [keyboard shortcut](#keyboard-shortcuts).

Pinned windows are unpinned when you quit LoopWin. If it crashes, the second process described under [Stash](#stash) does that.

## Drag

This is off at first, because Windows has its own version. Turn on **Snap a window by dragging it to a screen edge** under
**Drag**. The version of Windows is paused meanwhile, so you don't see two previews. It is back as soon as you turn this off
or quit LoopWin.

| Drag to | The window gets |
| --- | --- |
| Left or right edge | That half |
| Near a corner | That quarter |
| Top edge | The whole screen |
| Bottom edge | The left, center or right third |

Press Esc before you let go to leave the window alone.

## Keyboard shortcuts

Under **Keyboard shortcuts** you can set keys that place the window in use right away, without the ring, such as
Ctrl + Alt + Left. There are none at first, because other apps may use the same keys. Each needs Ctrl, Alt or Win, or an F
key.

## Commands

Scripts, a Stream Deck and other apps can control LoopWin while it runs:

```
loopwin run left-half
```

| Command | What it does |
| --- | --- |
| `loopwin run left-half` | Places the window in use |
| `loopwin run left-half left-third` | Goes through the sizes, one each time |
| `loopwin run pin` | Pins the window in use, or unpins it |
| `loopwin run more-transparent` | Makes the window in use more transparent, if it is pinned |
| `loopwin list` | Shows everything that `run` can do |
| `loopwin settings` | Opens the settings |
| `loopwin pause`, `loopwin resume` | Stops listening to the triggers and shortcuts, and starts again |
| `loopwin quit` | Brings stashed windows back, unpins the others and quits |

To use the word `loopwin` in a terminal, turn that on under **General**. Otherwise, write the whole path of `loopwin.exe`,
which you can copy there. The number a command ends with is 0 if LoopWin took it, 1 if the command has a mistake, and 2 if
LoopWin isn't running or doesn't answer.

## Privacy

- LoopWin connects to the internet only to look for updates on GitHub, when it starts and then once a day, and to get one
  when you ask for it. You can turn off the automatic look under **About**. LoopWin sends nothing about you or what you do.
  As with any website, GitHub sees your internet address.
- It doesn't store or log what you type.
- For stashed windows, it keeps the name of the program and the window's place in a file on your PC, to bring them back.
- For pinned windows, it keeps two numbers that Windows gives the window and its program, and whether the window was on top or
  see-through before, to undo that after a crash.
- It counts how often you use each action, which you can see under **About**. The count stays on your PC.
- For the frosted glass, it takes a small, blurred picture of the screen when the ring opens. The picture is never saved,
  and is gone when the ring closes. You can turn the glass off under **Appearance**.
- A report about a problem or a mouse holds only the details that LoopWin shows you first, and you submit it yourself on GitHub.

## Limits

- The strip of a stashed window lies in front of other windows, also of a maximized one, so it can cover a scroll bar
  there. It hides while a game or a video fills the screen.
- A few apps don't let LoopWin make their windows transparent.
- The frosted glass behind transparent windows needs "Transparency effects" to be on in the settings of Windows. It is off while
  the battery saver is on.
- A few apps decide for themselves whether they stay on top. If one insists, LoopWin gives up and unpins it.
- To move or pin an app that runs as administrator, LoopWin has to run as administrator too.
- Some apps can't get as small as the preview shows.
- Full-screen apps, such as games, are left alone unless you change that under **General**.
- Some apps redraw slowly while they move, so gliding can look choppy there. You can turn it off under **Appearance**.
- Loop's trackpad gestures are missing.

## Something not working?

Open the settings and choose **Report a problem** on the **About** page. LoopWin shows you the details that help to find
the cause, such as your version of Windows and the buttons of your mouse. It then opens a report on GitHub with them filled
in. You can change everything before you submit it, and nothing is public until you do.

Ideas are welcome too, as an [issue](https://github.com/jasonr26/loop_win_rust/issues).

## Built in Rust

LoopWin is written in [Rust](https://www.rust-lang.org), from the mouse and keyboard handling to the ring and the settings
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
| `languages` | The texts of LoopWin, one file per language. |
| `crates/core` | Layouts, sizes, triggers, settings, commands and the Logitech protocol. Test it on any system with `cargo test`. |
| `crates/app` | The Windows app: mouse and keyboard, moving windows, drawing, and the settings window. |
| `crates/e2e` | Tests the finished app with simulated input: `loopwin-e2e path\to\loopwin.exe`. Also tests updating. |
| `packaging` | The setup, and the scripts that make both downloads and prepare a release. |

## Credits and license

LoopWin follows the behavior and layouts of [Loop](https://github.com/MrKai77/Loop) by Kai Azim and contributors. It is a
separate project, not made or endorsed by them. [Mouser](https://github.com/TomBadash/Mouser) showed how to reach the hidden
buttons of Logitech mice. Chinese texts use [Noto Sans](https://github.com/notofonts/noto-cjk), also known as Source Han Sans,
under the [SIL Open Font License](crates/app/fonts/OFL.txt).

GPL-3.0-only, the same license as Loop. See [LICENSE](LICENSE).
