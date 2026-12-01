# Shosai

A text editor for [Omarchy](https://omarchy.org) that opens files other editors
can't. Small files open as normal editable text. Big ones, even 20 GB, open in a
read-only view where you can still search, sort, remove duplicates and cut lines.

![Shosai](docs/demo.gif)

## Features

- Tabs, with one window per workspace
- Syntax colours for about 25 languages
- Markdown preview (Ctrl+E)
- Find and replace, and bookmarks on every line that matches a search
- Line tools: sort, sort by length, remove duplicates, reverse, keep or cut the
  bookmarked lines
- Auto save; line endings and encoding are kept as they were
- Follows your Omarchy theme live, with an optional see-through background
- Built for the keyboard: F1 lists every shortcut

## Big files

Files over 8 MB open read-only. Shosai never loads the whole file: it saves a
checkpoint every megabyte and reads only the part on screen. Sorting runs on
disk, so it works at any size, and the original is kept as `<file>.bak`.

| File | Lines | Open | Memory |
|---|---|---|---|
| 127 MB | 5,000,000 | 0.05 s | 72 MB |
| 11 GB | 400,000,000 | 13.3 s | 71 MB |

## Install

You need Qt 6 (`qt6-base`, `qt6-declarative`).

```sh
bin/build
bin/install    # into ~/.local, no sudo
```

Then open it from the app launcher or run `shosai file.txt`.
`bin/uninstall` removes it and `bin/test` runs the tests.

## Limits

- Typing slows down past about 80,000 lines, because Qt recounts every line on
  each change.
- Text is read as UTF-8, or as Latin-1 if it isn't valid UTF-8.
- The large-file view tops out at about 2.1 billion lines.

## License

MIT. Third-party code and the bundled fonts are listed in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
