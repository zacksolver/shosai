# Shosai

A text editor with syntax colours and a Markdown preview, which also opens
files no editor will. Files up to 8 MB open as editable text; anything larger
opens in a read-only large-file view that reads an 11 GB file with 400 million
lines in 13 seconds and 71 MB of memory, and can sort it, remove its
duplicates, and find and mark lines across the whole thing.

![Shosai showing a 5,000,000 line file](screenshot.png)

## Why it can hold a 20 GB file

The file is never loaded. On open, one sequential pass records a checkpoint
every megabyte; after that any line is found by seeking to its block and
scanning it, with the current block cached so scrolling inside it costs nothing.
The index for a 20 GB file is a few hundred KB.

Sorting and deduplicating use an external merge sort: the file is cut into
sorted runs on disk, then merged once. The runs live next to the file, so they
never fill `/tmp`, and the original is kept as `<file>.bak`.

Measured on this machine:

| File | Lines | Open (index) | Peak memory |
|---|---|---|---|
| 127 MB | 5,000,000 | 0.05 s | 72 MB |
| 11 GB | 400,000,000 | 13.3 s | 71 MB |

```
shosai --stats big.txt
{"bytes":10760599200,"file":"big.txt","lines":400000000,"peakRssMb":71.0,"seconds":13.339}
```

## What it does

### Tabs, one window per workspace

- **Every file in its own tab**, in a row under the menu bar. Each tab keeps its
  own undo history, bookmarks, cursor and scroll position; switching is instant
  even on an 8 MB file (each tab has its own editor, already laid out).
- **Ctrl+T** (or Ctrl+N, or **+**) creates "New text file.txt" ("… 2.txt", …) in
  the folder of the file on screen and opens it; with no file open, in the folder
  Shosai was started in from a terminal, else ~/Documents. **Ctrl+W** close tab, **Ctrl+Tab / Ctrl+PgDn** next, **Ctrl+Shift+Tab / Ctrl+PgUp**
  previous; a middle click on a tab closes it. Quitting asks about each unsaved tab.
- **Opening a file from the file manager** while Shosai is open on the *same
  workspace* adds a tab to that window (several selected files: several tabs).
  On a workspace without a Shosai window, a new window opens there. Launching
  Shosai with no file focuses the window already on that workspace.

### The look (Readout)

- Labels in Anybody (condensed), text in Azeret Mono; both are built in
  (SIL Open Font License, `src/fonts/*-OFL.txt`).
- Every colour comes from the Omarchy theme and follows a theme switch live.
- Tabs show just the file name; right-click a tab (or Ctrl+R) to rename its file
  on disk, and the tab follows the new name.

### Editing (files up to 8 MB, and new documents)

- **Type, select, undo**: a full editor with Ctrl+Z / Ctrl+Y, cut, copy, paste,
  select all, and a right-click menu. Tab and Shift+Tab indent and outdent the
  selected lines; Enter keeps the indentation (and adds one after `:` in Python,
  or after `{`, `[`, `(`).
- **Auto save** (on by default, *File → Auto save*): every edit is written to
  its file a second after you stop typing (atomically, same encoding and line
  endings), and before a tab or the window closes. Undo still goes back past it.
  Text typed in a new untitled tab gets its own "New text file.txt".
- **Save** with Ctrl+S, **Save as** with Ctrl+Shift+S (the desktop's own dialog).
  Line endings (LF or CRLF), a UTF-8 byte-order mark, and Latin-1 files are
  written back the way they were read. Closing, opening or starting a new
  document with unsaved changes asks first.
- **Syntax colours** for Python, JavaScript, TypeScript, JSON, HTML/XML, CSS,
  shell, C, C++, C#, Java, Kotlin, Go, Rust, Swift, PHP, Ruby, Lua, SQL, QML,
  YAML, TOML/INI, Makefiles, Dockerfiles, diffs and Markdown, picked from the
  file name or the `#!` line; the language can be changed in the status bar.
  *View → Vivid syntax colours* switches between a high-contrast palette and the
  terminal colours of the Omarchy theme.
- **Markdown preview**: source or preview (Ctrl+E switches). Headings
  are sized and coloured, code blocks and quotes sit on cards, tables get
  borders, links open in the browser.
- **Find and replace** (Ctrl+F, Ctrl+H) with match count, case and whole-word
  options; every match on screen is highlighted.
- **Bookmarks**: type a word in the find bar and press **Bookmark all**
  (Ctrl+Shift+B) to bookmark every line that contains it, without changing the
  text. Ctrl+B, or a click in the line numbers, bookmarks one line; F2 /
  Shift+F2 jump between them. Then, from the status bar or the Lines menu:
  **Remove lines** (delete the bookmarked lines), **Cut** (Ctrl+Shift+X: copy
  them to the clipboard, then delete them), **Keep only these** (delete
  all the others), **Copy**, or **Clear**. Ctrl+Z undoes a removal in one step.
- **Line numbers**, current-line highlight, word wrap (Alt+Z), zoom (Ctrl+=,
  Ctrl+-, Ctrl+0, Ctrl+wheel), go to line (Ctrl+G), select lines N to M
  (Ctrl+Shift+G), toggle comment (Ctrl+/),
  duplicate line (Ctrl+D), move line (Alt+↑ / Alt+↓).

### Lines (both views)

- **Sort A→Z / Z→A**. In the editor the order is natural and ignores case
  (`file2` before `file10`); in the large-file view it is byte order.
- **Sort by length**, shortest first (Ctrl+Shift+L) or longest first
  (Ctrl+Shift+K). Length is counted in characters, and lines of equal length
  keep their order.
- **Remove duplicates**. The editor keeps the first copy of each line in place;
  the large-file view sorts first (see below).
- **Reverse line order** (editor).
- In the editor these work on the selected lines when several are selected,
  otherwise on the whole document, and each is undone with one Ctrl+Z.

### Large files (read-only)

- **Line numbers** on the left, grouped with commas: `1,000`, `1,234,567`.
- **Sorts** stream from disk, so any size works; the original is kept as `.bak`.
- **Remove duplicates** sorts first, then drops adjacent repeats. At this size
  a hash set of every line is not possible, so the file comes out sorted.
- **Find** (Ctrl+F) across the whole file, case-sensitive and whole-word
  options, with a result list you can click to jump to.
- **Mark lines** (Ctrl+B), or mark every line the search found (Ctrl+Shift+B),
  then **copy** them out or **cut** them from the file. Ctrl+C copies the
  current line.

### Look

- **Menus open on hover**: rest the pointer on File, Edit, Lines, View or Window
  and its menu opens; slide to the next title and it switches; move away and it
  closes. Typing keeps going to the text. Turn it off in *Window → Open menus on
  hover* (a click always opens them).
- **See-through background**: *Window → Background transparency…* sets the
  background opacity from 30% to 100%. Text and menus stay solid; Hyprland blurs
  what is behind the window when blur is on. The setting is remembered.
- **Follows the Omarchy theme live**: accent, background, text, selection, and
  corner rounding all come from `~/.local/state/omarchy/current/theme/colors.toml`
  and Hyprland's `decoration:rounding`, re-read on every switch.

## Shortcuts

| Key | Action |
|---|---|
| Ctrl+T / Ctrl+N / Ctrl+O | New file in this folder (twice) / open a file (in a tab) |
| Ctrl+W | Close the tab (asks first when it has unsaved changes) |
| Ctrl+Tab, Ctrl+PgDn / Ctrl+Shift+Tab, Ctrl+PgUp | Next / previous tab |
| Ctrl+S / Ctrl+Shift+S | Save / save as |
| Ctrl+Z / Ctrl+Y (Ctrl+Shift+Z) | Undo / redo |
| Ctrl+X / Ctrl+C / Ctrl+V / Ctrl+A | Cut / copy / paste / select all |
| Ctrl+F / Ctrl+H | Find / find and replace |
| Enter, F3 / Shift+Enter, Shift+F3 | Next / previous match |
| Ctrl+G | Go to a line number (`1,000` works) |
| Ctrl+Shift+G | Select whole lines from N to M (From starts at the cursor line; Tab, then Enter) |
| Ctrl+/ | Toggle comment |
| Ctrl+D | Duplicate line |
| Alt+↑ / Alt+↓ | Move line up / down |
| Tab / Shift+Tab | Indent / outdent |
| Ctrl+Shift+A / Ctrl+Shift+E | Sort lines A→Z / Z→A |
| Ctrl+Shift+L / Ctrl+Shift+K | Sort by length: shortest / longest first |
| Ctrl+Shift+D | Remove duplicate lines |
| Ctrl+E | Markdown: source / preview |
| Ctrl+R | Rename the current tab's file (also: right-click the tab) |
| Alt+Z | Word wrap |
| Ctrl+= / Ctrl+- / Ctrl+0 | Zoom in / out / reset |
| Ctrl+B / Ctrl+Shift+B | Bookmark the current line / every line matching the search (large files: mark) |
| F2 / Shift+F2 | Next / previous bookmark |
| Ctrl+Shift+X | Cut the bookmarked lines: copy them to the clipboard and remove them (Ctrl+Z undoes it) |
| ↑ ↓ PgUp PgDn Home End | Move through a large file |
| Shift+wheel | Scroll long lines sideways (large files) |
| F1 | Every shortcut |
| Esc | Close a panel |
| Ctrl+Q | Quit |

## Where things go

- **Copy marked** writes `<file>.marked.txt` next to the file, and also puts the
  lines on the clipboard when they fit (under 4 MB).
- **Cut marked** rewrites the file without those lines and keeps the previous
  version as `<file>.bak`. It asks first.
- **Sort** and **Remove duplicates** also keep `<file>.bak`.
- Sorting needs about twice the file size free on the same disk.

## Build

```sh
bin/build     # qmake6 + make into build/shosai
bin/test      # 35 tests, offscreen, including the window driven by the keyboard
bin/install   # copies into ~/.local, no sudo, only your user
bin/uninstall # removes it from ~/.local again
```

Then `Super + Space` and type Shosai, or run `shosai file.txt`.

### Local only, on purpose

`bin/install` writes only inside your home folder:

- `~/.local/bin/shosai`
- `~/.local/share/applications/shosai.desktop`
- `~/.local/share/icons/hicolor/scalable/apps/shosai.svg`

It does not touch pacman, `/usr`, or any package database. `pacman -Syu` and
`yay -Syu` cannot see it, cannot update it, and cannot replace it with a package
from the web. Only your user sees it on this laptop.

`bin/install-system` still exists for an optional system-wide install through
`makepkg -fsi`; it needs sudo, and a same-named package from a repository could
then take it over. The local install is the default for that reason.

## Limits worth knowing

- Typing costs grow with the number of lines, because Qt's text editor recounts
  every line on each change: about 30 ms per key at 80,000 lines and about 75 ms
  near the 8 MB editor limit (200,000 lines). `bin/test` times every everyday key
  on both sizes and fails if one gets slower.
- Files up to 8 MB (and not binary) open in the editor; larger ones open in the
  read-only large-file view.
- Text is read as UTF-8, falling back to Latin-1 for the whole file if it is
  not valid UTF-8.
- A single line longer than 8 MB is split at 8 MB for indexing.
- In the large-file view, lines longer than 4,000 characters are shortened on
  screen with `…`; copying and saving always use the full line.
- Qt models count rows in a signed 32-bit integer, so a file with more than
  2,147,483,647 lines is out of reach (that is roughly 40 GB of very short lines).
