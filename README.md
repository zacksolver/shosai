# Shosai

Shosai rewritten in Rust. Same editor, same keys, same Omarchy look, but built on a
rope buffer that only draws the lines on screen, so big files stay fast **and editable**.

| File | Lines | Before (Qt Shosai) | Shosai (Rust) |
|---|---|---|---|
| 17 MB | 400,000 | opened read-only (over 8 MB) | editable; opens in 0.03 s, 58 MB memory |
| 17 MB | 400,000 | — | typing at line 200,000: ~1 ms per key, worst frame 13 ms |
| 301 MB | 7,200,000 | read-only view | read-only view; indexed in 0.18 s, 13 MB memory |

Files up to **256 MB** open in the editor. Bigger ones (or binary files) open in the
read-only view, where search, sort, remove duplicates and cut lines still work on disk
(the original is kept as `<file>.bak`).

## Build, test, install

You need Rust (`rustup`, stable).

```sh
bin/build      # target/release/shosai
bin/test       # unit tests + keyboard-driven window tests (headless)
bin/shot out.png file.txt   # screenshot of the real window
bin/install    # into ~/.local only, no sudo; also links `shosai` and makes it the default for text/.md
bin/uninstall
```

Run `shosai file…`. A second launch on the same Hyprland workspace hands its files to
the window already there. `shosai --stats <file>` prints open time and memory as JSON.

## What changed from Shosai (Qt)

- Editable limit 8 MB → 256 MB; syntax colours up to 64 M characters (worked out
  incrementally, only as far as you scroll).
- Sort / dedupe / cut on huge files keep CRLF line endings (the Qt app wrote LF).
- Search in Latin-1 huge files finds accented text.
- Settings live in `~/.config/shosai/settings.json`.
- File → Recent files lists the last 10 files you opened (newest first; a file that is
  gone drops off when picked). "Clear recent files" empties it.
- The selected tab's full path shows in a strip under the tabs; click it to copy the path.
- Lines → Shuffle lines (Ctrl+Shift+R) puts the lines in a random order; Ctrl+Z undoes it.
- Drop files onto the window to open them (native Wayland drop support; winit has none).
- Wider scrollbar: click the track to jump, drag the thumb.
- Font: OpenMono Nerd, bundled.

## Not ported yet

- Menus open on click, not on hover.
- Translations (the Qt app shipped English only).
- Word wrap breaks lines by character cells; very wide characters (CJK) can drift a little.
- Bold in syntax colours shows as colour only (the mono font has one weight).

## License

MIT. Fonts and borrowed code are listed in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
Built with egui/eframe, ropey, egui_commonmark, rfd (MIT/Apache-2.0).
