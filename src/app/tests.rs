//! Keyboard-driven window tests: the real App in a headless egui harness, driven only by
//! key presses and typed text, then checked on the document and on disk.

use super::*;
use egui_kittest::Harness;
use std::time::Instant;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("shosai-v2-ui-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn big_text(lines: usize) -> String {
    let mut s = String::with_capacity(lines * 40);
    for i in 0..lines {
        if i % 4 == 0 {
            s.push_str(&format!("def func_{i}(x, y=\"text {i}\"):  # comment {i}\n"));
        } else {
            s.push_str(&format!("    return x + {i} * y  # line {i}\n"));
        }
    }
    s
}

fn harness_with(files: Vec<PathBuf>, dir: &Path) -> Harness<'static, App> {
    // Settings go to the scratch folder, never the owner's config.
    unsafe { std::env::set_var("SHOSAI_SETTINGS", dir.join("settings.json")) };
    let (_tx, rx) = std::sync::mpsc::channel();
    let mut h = Harness::builder().with_size(Vec2::new(1100.0, 760.0)).build_eframe(move |cc| {
        let mut app = App::new(cc, files, rx, None);
        app.settings.auto_save = false;
        app
    });
    h.step();
    h.step();
    h
}

fn type_text(h: &mut Harness<App>, s: &str) {
    h.event(egui::Event::Text(s.into()));
    h.step();
}

fn key(h: &mut Harness<App>, m: Modifiers, k: Key) {
    h.key_press_modifiers(m, k);
    h.step();
}

fn edit(app: &App) -> &EditTab {
    match &app.tabs[app.current].kind {
        TabKind::Edit(e) => e,
        _ => panic!("not an edit tab"),
    }
}

#[test]
fn big_file_is_editable_and_typing_stays_fast() {
    let dir = scratch("big");
    let path = dir.join("big.py");
    std::fs::write(&path, big_text(400_000)).unwrap();
    let mut h = harness_with(vec![path.clone()], &dir);
    assert_eq!(edit(h.state()).buf.len_lines(), 400_001, "400k-line file opens in the editor, not read-only");
    assert_eq!(edit(h.state()).language, "python");

    // Go to line 200,000 with Ctrl+G and type there.
    key(&mut h, CTRL, Key::G);
    type_text(&mut h, "200000");
    key(&mut h, NONE, Key::Enter);
    h.step();
    let e = edit(h.state());
    assert_eq!(e.buf.line_of(e.buf.cursor), 199_999);

    let mut worst = Duration::ZERO;
    let t_all = Instant::now();
    for c in "hello world ".chars().cycle().take(240) {
        let t = Instant::now();
        type_text(&mut h, &c.to_string());
        worst = worst.max(t.elapsed());
    }
    let per_key = t_all.elapsed() / 240;
    eprintln!("typing at line 200,000 of 400,000: {per_key:?} per key, worst frame {worst:?}");
    let e = edit(h.state());
    assert!(e.buf.line_text(199_999).starts_with("hello world hello world"));
    assert!(e.buf.is_modified());
    assert!(worst < Duration::from_millis(100), "a keystroke frame took {worst:?}");

    // Enter, Backspace, undo all of it.
    key(&mut h, NONE, Key::Enter);
    assert_eq!(edit(h.state()).buf.len_lines(), 400_002);
    key(&mut h, NONE, Key::Backspace);
    for _ in 0..300 {
        h.key_press_modifiers(CTRL, Key::Z);
    }
    h.step();
    assert!(!edit(h.state()).buf.is_modified(), "undo brings the file back to as saved");

    // Ctrl+End then scroll and type at the very end: highlight states catch up within the budget.
    key(&mut h, CTRL, Key::End);
    let t = Instant::now();
    type_text(&mut h, "# end");
    eprintln!("first frame at the end of the file: {:?}", t.elapsed());
    let e = edit(h.state());
    assert_eq!(e.buf.line_text(400_000), "# end");

    // Word wrap on a 400k-line file.
    let t = Instant::now();
    key(&mut h, Modifiers::ALT, Key::Z);
    eprintln!("turning word wrap on: {:?}", t.elapsed());
    let t = Instant::now();
    type_text(&mut h, "!");
    eprintln!("typing with wrap on: {:?}", t.elapsed());
    assert!(t.elapsed() < Duration::from_millis(100));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_keeps_crlf_and_find_replace_sort_comment_bookmarks_work() {
    let dir = scratch("ops");
    let path = dir.join("notes.txt");
    std::fs::write(&path, "pear\r\napple\r\nfig\r\napple pie\r\n").unwrap();
    let mut h = harness_with(vec![path.clone()], &dir);
    assert_eq!(edit(h.state()).format.line_ending_name(), "CRLF");

    // Sort A→Z, then save: CRLF kept.
    key(&mut h, CTRL_SHIFT, Key::A);
    assert_eq!(edit(h.state()).buf.text(), "apple\napple pie\nfig\npear\n");
    key(&mut h, CTRL, Key::S);
    assert_eq!(std::fs::read(&path).unwrap(), b"apple\r\napple pie\r\nfig\r\npear\r\n");
    assert!(!edit(h.state()).buf.is_modified());

    // Find "apple": 2 matches; bookmark them; replace all with "plum".
    key(&mut h, CTRL, Key::F);
    type_text(&mut h, "apple");
    key(&mut h, NONE, Key::F3);
    assert_eq!(h.state().find.matches.len(), 2);
    key(&mut h, CTRL_SHIFT, Key::B);
    assert_eq!(edit(h.state()).buf.bookmarks.iter().copied().collect::<Vec<_>>(), vec![0, 1]);
    h.state_mut().find.replacement = "plum".into();
    h.state_mut().replace_all();
    h.step();
    assert_eq!(edit(h.state()).buf.text(), "plum\nplum pie\nfig\npear\n");
    key(&mut h, NONE, Key::Escape);

    // Cut bookmarked lines (Ctrl+Shift+X) and undo it.
    key(&mut h, CTRL_SHIFT, Key::X);
    assert_eq!(edit(h.state()).buf.text(), "fig\npear\n");
    key(&mut h, CTRL, Key::Z);
    assert_eq!(edit(h.state()).buf.text(), "plum\nplum pie\nfig\npear\n");

    // Remove duplicates is a no-op here; Ctrl+D duplicates the line; Ctrl+Shift+D removes it again.
    key(&mut h, CTRL, Key::Home);
    key(&mut h, CTRL, Key::D);
    assert_eq!(edit(h.state()).buf.text(), "plum\nplum\nplum pie\nfig\npear\n");
    key(&mut h, CTRL_SHIFT, Key::D);
    assert_eq!(edit(h.state()).buf.text(), "plum\nplum pie\nfig\npear\n");

    // Plain text has no line comment: the window says so.
    key(&mut h, CTRL, Key::Slash);
    assert!(h.state().error.as_deref().unwrap_or("").contains("no line comments"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn new_file_tabs_and_autosave() {
    let dir = scratch("tabs");
    let a = dir.join("a.rs");
    std::fs::write(&a, "fn main() {\n}\n").unwrap();
    let mut h = harness_with(vec![a.clone()], &dir);
    h.state_mut().settings.auto_save = true;
    // Ctrl+N makes a real file next to a.rs.
    key(&mut h, CTRL, Key::N);
    assert_eq!(h.state().tabs.len(), 2);
    assert_eq!(h.state().tabs[1].path.as_deref(), Some(dir.join("New text file.txt").as_path()));
    type_text(&mut h, "hello");
    std::thread::sleep(Duration::from_millis(1100));
    h.step();
    assert_eq!(std::fs::read_to_string(dir.join("New text file.txt")).unwrap(), "hello");
    // Ctrl+Tab back to a.rs; Ctrl+/ comments in Rust; auto-indent after '{'.
    key(&mut h, CTRL, Key::Tab);
    assert_eq!(h.state().current, 0);
    key(&mut h, CTRL, Key::Slash);
    assert_eq!(edit(h.state()).buf.line_text(0), "// fn main() {");
    key(&mut h, CTRL, Key::Z);
    key(&mut h, NONE, Key::End);
    key(&mut h, NONE, Key::Enter);
    type_text(&mut h, "x");
    assert_eq!(edit(h.state()).buf.line_text(1), "    x");
    // Ctrl+W on a modified tab with autosave saves it, then closes.
    key(&mut h, CTRL, Key::W);
    assert_eq!(h.state().tabs.len(), 1);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "fn main() {\n    x\n}\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn huge_file_opens_read_only_and_searches() {
    let dir = scratch("huge");
    let path = dir.join("huge.log");
    // Force the large-file view on a modest file (the same path a >256 MB file takes).
    std::fs::write(&path, big_text(200_000)).unwrap();
    let mut h = harness_with(vec![], &dir);
    h.state_mut().open_path(&path, true);
    for _ in 0..200 {
        h.step();
        if matches!(&h.state().tabs[h.state().current].kind, TabKind::Large(l) if l.line_count() > 0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let TabKind::Large(l) = &h.state().tabs[h.state().current].kind else { panic!() };
    assert_eq!(l.line_count(), 200_000);
    key(&mut h, CTRL, Key::F);
    type_text(&mut h, "func_1000(");
    key(&mut h, NONE, Key::F3);
    for _ in 0..200 {
        h.step();
        if let TabKind::Large(l) = &h.state().tabs[h.state().current].kind {
            if l.match_summary().contains("1 matches") {
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let TabKind::Large(l) = &h.state().tabs[h.state().current].kind else { panic!() };
    assert_eq!(l.match_summary(), "1 matches");
    assert_eq!(l.current, 1000);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn shuffle_three_files_at_once_and_dropped_files_open() {
    let dir = scratch("shuffle");
    let files: Vec<PathBuf> = ["a.txt", "b.md", "c.txt"].iter().map(|n| dir.join(n)).collect();
    let body: String = (0..300).map(|i| format!("row {i}\n")).collect();
    for f in &files {
        std::fs::write(f, &body).unwrap();
    }
    // Three files on the command line (what "Open with" passes for three selected files).
    unsafe { std::env::set_var("SHOSAI_SETTINGS", dir.join("settings.json")) };
    let (tx, rx) = std::sync::mpsc::channel();
    let start = files.clone();
    let mut h = Harness::builder().with_size(Vec2::new(1100.0, 760.0)).build_eframe(move |cc| {
        let mut app = App::new(cc, start, rx, None);
        app.settings.auto_save = false;
        app
    });
    h.step();
    h.step();
    let open: Vec<_> = h.state().tabs.iter().filter_map(|t| t.path.clone()).collect();
    assert_eq!(open.len(), 3, "all three files open as tabs");

    // Ctrl+Shift+R shuffles: same lines, new order, undoable.
    key(&mut h, CTRL_SHIFT, Key::R);
    let shuffled = edit(h.state()).buf.text();
    assert_ne!(shuffled, body);
    let mut a: Vec<&str> = shuffled.lines().collect();
    a.sort();
    let mut b: Vec<&str> = body.lines().collect();
    b.sort();
    assert_eq!(a, b);
    key(&mut h, CTRL, Key::Z);
    assert_eq!(edit(h.state()).buf.text(), body, "Ctrl+Z undoes the shuffle");

    // A file dropped onto the window (the Wayland drop handler sends it down this channel).
    let d = dir.join("dropped.txt");
    std::fs::write(&d, "dropped\n").unwrap();
    tx.send(vec![d.clone()]).unwrap();
    h.step();
    h.step();
    let t = &h.state().tabs[h.state().current];
    assert_eq!(t.path.as_deref(), Some(d.as_path()), "the dropped file opens and gets focus");
    assert_eq!(h.state().tabs.iter().filter(|t| t.path.is_some()).count(), 4);
}

#[test]
fn clicking_the_scrollbar_track_jumps_there() {
    let dir = scratch("scrollbar");
    let path = dir.join("long.txt");
    std::fs::write(&path, (0..5000).map(|i| format!("line {i}\n")).collect::<String>()).unwrap();
    let mut h = harness_with(vec![path], &dir);
    assert_eq!(edit(h.state()).view.scroll_row, 0.0);
    // Click near the bottom of the scrollbar track (right edge of the editor).
    let rect = h.ctx.content_rect();
    let p = egui::pos2(rect.right() - 8.0, rect.bottom() - 120.0);
    h.event(egui::Event::PointerMoved(p));
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.step();
    let row = edit(h.state()).view.scroll_row;
    assert!(row > 3000.0, "jumped near the end, scroll_row = {row}");
}
