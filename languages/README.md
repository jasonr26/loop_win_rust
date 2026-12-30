# Languages

Each file here holds the texts of LoopWin in one language. [en.txt](en.txt) is the one that the others follow.

A line is a name, ` = ` and a text:

```
update.found = LoopWin {version} is out
```

- Translate the text on the right, and leave the name on the left as it is.
- Keep words in braces, such as `{version}`. LoopWin fills them in. They can move to another place in the sentence.
- Lines that start with `#` are notes.
- A text that is missing shows in English.

## Correct a text

Change it in its file and send a pull request. If you would rather not use Git, [open an issue](https://github.com/jasonr26/loop_win_rust/issues/new) with the old and the new text.

## Add a language

1. Copy `en.txt` to a file named after the language, such as `de.txt`, and translate it. `language.name` is the name in the language itself, such as Deutsch.
2. Add one line to `LANGUAGES` in [crates/core/src/text.rs](../crates/core/src/text.rs).
3. Run `cargo test -p loopwin-core`. It names every text that is missing or has lost a word in braces.

Languages that the font Segoe UI can't show also need a font, which is chosen in `crates/app/src/ui/fonts.rs`.

## Chinese

The Chinese fonts of LoopWin have only the letters that its texts use. A test fails when a text has a new one. Then run [packaging/fonts.py](../packaging/fonts.py), or leave that to us.
