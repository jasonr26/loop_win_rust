# Changelog

Each release takes its notes from here. Lines aren't wrapped, because GitHub would show every line break in the notes.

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
