# Notepad

A text viewer and reshapers for files no editor will open. It reads an 11 GB
file with 400 million lines in 13 seconds and 71 MB of memory, and it can sort
it, remove its duplicates, and find and mark lines across the whole thing.

![Notepad showing a 5,000,000 line file](screenshot.png)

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
notepad --stats big.txt
{"bytes":10760599200,"file":"big.txt","lines":400000000,"peakRssMb":71.0,"seconds":13.339}
```

## What it does

- **Open** a file by button, by dropping it on the window, or as an argument.
- **Line numbers** on the left, grouped with commas: `1,000`, `1,234,567`.
- **Sort A→Z / Z→A**, byte-lexicographic, streaming.
- **Remove duplicates** — sorts first, then drops adjacent repeats. At this size
  a hash set of every line is not possible, so the file comes out sorted.
- **Find** (Ctrl+F) across the whole file, case-sensitive and whole-word
  options, with a result list you can click to jump to.
- **Mark lines** (Ctrl+B), or mark every line the search found (Ctrl+Shift+B),
  then **copy** them out or **cut** them from the file.
- **Follows the Omarchy theme live**: accent, background, text, selection, and
  corner rounding all come from `~/.local/state/omarchy/current/theme/colors.toml`
  and Hyprland's `decoration:rounding`, re-read on every switch.

## Shortcuts

| Key | Action |
|---|---|
| Ctrl+O | Open a file |
| Ctrl+F | Find in the file |
| Ctrl+B | Mark or unmark the current line |
| Ctrl+Shift+B | Mark every line the search found |
| Ctrl+Shift+A | Sort lines A→Z |
| Ctrl+Shift+E | Sort lines Z→A |
| Ctrl+Shift+D | Remove duplicate lines |
| Ctrl+G | Go to a line number (`1,000` works) |
| ↑ ↓ PgUp PgDn Home End | Move through the file |
| Shift+wheel | Scroll long lines sideways |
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
bin/build     # qmake6 + make into build/notepad
bin/test      # 19 tests, offscreen
bin/install   # makepkg -fsi, lands in the app launcher
```

Then `Super + Space` and type Notepad, or run `notepad file.txt`.

## Limits worth knowing

- Text is read as UTF-8, falling back to Latin-1 for the whole file if the first
  block is not valid UTF-8.
- A single line longer than 8 MB is split at 8 MB for indexing.
- Lines longer than 4,000 characters are shortened on screen with `…`; copying
  and saving always use the full line.
- Qt models count rows in a signed 32-bit integer, so a file with more than
  2,147,483,647 lines is out of reach (that is roughly 40 GB of very short lines).
