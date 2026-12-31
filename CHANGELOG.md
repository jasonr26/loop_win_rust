# Changelog

Each release takes its notes from here. Lines aren't wrapped, because GitHub would show every line break in the notes.

## 0.10.0

- **Pin.** Keep a window in front of all others, such as a video, a call or your notes. While you hold **Right Ctrl**, or while the ring is open, press **T** to pin the window, and the same again to unpin it. A border in your accent color shows which windows are pinned. You can still move, snap and stash them. If you already use **T** for something else, that stays, and you can choose another key.
- **Transparency.** Let what is behind a pinned window show through. Hold **Right Ctrl** and press **-** for more, or **+** for less. It changes right away, a label shows how transparent the window is, and **Esc** takes it back. You can set how transparent a window can get, and how much each press changes. Unpinning the window makes it solid again.
- **Easy to read.** What is behind a transparent window is blurred, like frosted glass, and you can set how dense that is. A transparent window can also turn solid while you use it.
- **Settings for it** are on the new page **Pin**, with the keys, the width of the border and the limits for transparency. Pin can also be on a side of the ring, have a shortcut of its own, or run as the command `loopwin run pin`. The Guide shows how it works.
- **Together with Stash.** The strips of stashed windows stay in front of pinned windows, so you can always reach them. A stashed window slides out in front of them too.
- **Nothing stays pinned by accident.** When you quit LoopWin, or if it crashes, all windows it pinned go back to normal.

## 0.9.0

- **Clearer settings.** The pages now follow what LoopWin does: the **Guide** comes first, then **Snap**, **Stash** and **Drag**, then the pages about LoopWin itself. Snap and Stash look alike and start with the triggers, which they share. Details that you rarely need are behind **More**. The trigger is now set under **Snap** or **Stash**, colors, speed and spacing are under **Appearance**, and tested mice are under **About**. All your settings stay as they are.
- **Explanations.** Options whose name doesn't say it all now have a short explanation below them.
- **Apps to leave alone.** Under **General**, **Browse** lets you choose the program of an app, so that you don't have to type its name.
- **Chinese.** LoopWin speaks Simplified and Traditional Chinese, and so do its setup and its README. It follows the language of Windows, and you can choose another one under **General**. The texts of each language are in one simple file, so anyone can correct them or add a language on GitHub. Both kinds of Chinese use the same clear font, Source Han Sans, which comes with LoopWin.
- **Commands.** Scripts, a Stream Deck and other apps can control LoopWin while it runs, such as with `loopwin run left-half`. `loopwin list` shows everything it can do. Under **General** you can copy a command that works anywhere, or turn on the word `loopwin` for terminals.
- **Update reminder.** While a new version waits, the icon next to the clock has a red dot, and the settings show **Update to** with the new version below the pages. Both stay until you update. There is still only one notification for each version, and nothing is installed without your click.
- **The ring** is the new name of the circle that opens around the pointer. The Guide shows Snap, Stash and Drag in the same order as the settings, and its moving pictures show the mouse button and the keys that you really set.
- **Fixed:** a snapped window that you dragged away quickly could end up a little behind the pointer.

## 0.8.0

- **Stash.** Tuck a window behind the left, right or bottom edge of the screen, so that only a thin strip of it shows. A border in your accent color and a soft shadow make the strip easy to find, and the border stays on while the window is out. The strip shows in front of maximized windows too, but not in front of a full-screen game or video. Point at the strip, and the window slides out. Move away, and it hides again. This suits a chat, music or notes. While you hold **Right Ctrl**, or while the menu is open, press **A**, **D** or **S** to hide the window at the left, right or bottom, and **W** to bring it back. The same key again shows or hides the window that is stashed there, and **Shift** with the key stashes one more at that edge.
- **Coming back.** A window that you bring back stays at the edge where it slides out, at its own size, in front of the others. Undo puts it where it was before. A setting brings windows back to their original place right away.
- **Hidden windows never get lost.** All of them come back when you quit LoopWin, when it crashes, and when the screen they are on is unplugged, and then they don't cover the window you are working in. **Shift** + **W** or **Bring back stashed windows** in the menu of the icon next to the clock does it at any time.
- **Settings for it** are under **Behavior**: how wide the strip and its border are, whether LoopWin switches to a window that slides out, and whether several screens count as one, so that windows go to the outer edge of all of them instead of the edge of their own screen. The keys are on the **Keyboard** page, and any side of the menu can stash too.
- **Guide.** A new page in the settings shows how to use LoopWin, with a small moving picture for each part: the menu, the keys, Stash, shortcuts and snapping by dragging. It opens by itself when you use LoopWin for the first time.
- **More time for a click.** A mouse button that keeps its normal job now has to be held for 250 ms instead of 150 ms to open the menu, because a normal click often takes longer than that. Moving toward a side still opens it right away. If you had set your own time, it stays.
- **Fixed:** a snapped window flickered between two sizes while you dragged it away. It now glides to its original size once, right under the pointer, and keeps it.
- **Smoother settings.** The moving pictures in the settings pause while windows move, so that they don't slow the other animations down.

## 0.7.0

- **Mouse buttons keep their normal job.** With the middle, back or forward button as the trigger, a quick click still does what it always did, such as closing a browser tab. Hold the button or move toward a side for the menu. If you opened the menu with one quick click of such a button until now, turn off **Keep the button's normal job** on the **Trigger** page to go on that way. There you can also set how long to hold it.
- **Double click.** The menu can open with a double click of a mouse button, or with two quick presses of a key. Turn it on under **Trigger**.
- **Shortcuts without the menu.** Place the window in use with keys such as Ctrl + Alt + Left, without opening the menu first. Add them on the **Keyboard** page.
- **Tested mice.** The **Trigger** page lists mice that people have tried. **Report your mouse** opens a form on GitHub with its details filled in, so yours can join the list.
- **Restore defaults.** Each settings page can go back to its defaults, and so can each slider on its own. If you restore a page by mistake, choose **Undo**.

## 0.6.0

- **Gliding.** Windows slide into place instead of jumping, as fast as the preview. You can turn it off under **Behavior**, where the speed of all animations is now too.
- **Snap by dragging.** Drag a window to a screen edge to snap it, with LoopWin's own preview: the sides for halves, near the corners for quarters, the top to maximize, and the bottom for thirds. It is off at first, because Windows has its own version. Turn it on under **Behavior**. The one of Windows is then paused, and comes back when you turn this off or quit LoopWin.
- **Original size.** Drag a window that LoopWin snapped, and it goes back to the size it had before. You can turn that off too.
- **Settings** are easier to find: the trigger comes first, the pages about looks come last, and options for the keyboard are on the **Keyboard** page.
- **Looking for updates** no longer fails when many people share one network, such as on a campus.

## 0.5.0

- **Updates.** LoopWin looks for a new version when it starts and then once a day, and tells you when there is one. The **About** page shows what changed, and **Update** installs it with one click, for both the setup and the portable version. Your settings stay. You can turn the automatic look off. This version still has to be installed by hand.
- **Report a problem.** A new button on the **About** page collects the details that help to find a problem, such as your version of Windows and the buttons of your mouse. It shows them to you first, then opens a report on GitHub with them filled in. Your name, files and apps aren't in them.
- The links on the **About** page now open, and copy and paste work in the settings.

## 0.4.0

The first public release of LoopWin: window snapping, one flick away. Built in Rust.
