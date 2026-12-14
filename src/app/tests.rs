//! Keyboard-driven window tests: the real App in a headless egui harness, driven only by
//! key presses and typed text, then checked on the document and on disk.

use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::time::Instant;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("shosai-ui-{}-{name}", std::process::id()));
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

/// Tests run in parallel and share SHOSAI_SETTINGS; hold this from setting it until the
/// window has read it.
static SETTINGS_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn harness_with(files: Vec<PathBuf>, dir: &Path) -> Harness<'static, App> {
    // Settings go to the scratch folder, never the owner's config.
    let _env = SETTINGS_ENV.lock().unwrap_or_else(|e| e.into_inner());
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
    // F9 on a modified tab with autosave saves it, then closes.
    key(&mut h, NONE, Key::F9);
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
    let env = SETTINGS_ENV.lock().unwrap_or_else(|e| e.into_inner());
    unsafe { std::env::set_var("SHOSAI_SETTINGS", dir.join("settings.json")) };
    let (tx, rx) = std::sync::mpsc::channel();
    let start = files.clone();
    let mut h = Harness::builder().with_size(Vec2::new(1100.0, 760.0)).build_eframe(move |cc| {
        let mut app = App::new(cc, start, rx, None);
        app.settings.auto_save = false;
        app
    });
    drop(env);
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

fn rename_text(app: &App) -> String {
    match &app.dialog {
        Dialog::Rename(n, _) => n.clone(),
        _ => panic!("rename dialog is not open"),
    }
}

#[test]
fn rename_selects_the_name_and_typing_replaces_it_once() {
    let dir = scratch("rename");
    let a = dir.join("notes.txt");
    std::fs::write(&a, "hello\n").unwrap();
    let mut h = harness_with(vec![a.clone()], &dir);
    key(&mut h, CTRL, Key::R);
    h.step();
    // "notes" is selected, ".txt" is not: typing replaces only the name, each letter once.
    type_text(&mut h, "t");
    type_text(&mut h, "o");
    type_text(&mut h, "d");
    type_text(&mut h, "o");
    for _ in 0..5 {
        h.step();
    }
    assert_eq!(rename_text(h.state()), "todo.txt");
    assert_eq!(edit(h.state()).buf.line_text(0), "hello", "typing in the dialog never reaches the document");
    // Focus is requested once, not every frame (every frame resets the input method).
    let field = egui::Id::NULL.with("rename-field");
    assert!(h.ctx.memory(|m| m.has_focus(field)));
    key(&mut h, NONE, Key::Enter);
    h.step();
    assert!(matches!(h.state().dialog, Dialog::None));
    assert!(dir.join("todo.txt").exists() && !a.exists());
    assert_eq!(h.state().tabs[h.state().current].name(), "todo.txt");

    // A file with no extension: the whole name is selected.
    key(&mut h, CTRL, Key::R);
    h.step();
    type_text(&mut h, "Makefile");
    h.step();
    assert_eq!(rename_text(h.state()), "Makefile.txt");
    key(&mut h, NONE, Key::Escape);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn renamed_read_only_file_can_still_be_sorted() {
    let dir = scratch("rename-large");
    let path = dir.join("big.log");
    std::fs::write(&path, "c\nb\na\n").unwrap();
    let mut h = harness_with(vec![], &dir);
    h.state_mut().open_path(&path, true);
    for _ in 0..200 {
        h.step();
        if matches!(&h.state().tabs[h.state().current].kind, TabKind::Large(l) if l.line_count() > 0) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    h.state_mut().rename_current("sorted.log").unwrap();
    let TabKind::Large(l) = &mut h.state_mut().tabs[0].kind else { panic!("not the read-only view") };
    l.start_line_tool(Operation::SortAz).unwrap();
    let new = dir.join("sorted.log");
    for _ in 0..400 {
        h.step();
        if std::fs::read_to_string(&new).map(|s| s == "a\nb\nc\n").unwrap_or(false) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "a\nb\nc\n", "sort works on the renamed file");
    assert!(!path.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ctrl_wheel_zooms_one_step_per_notch() {
    let wheel = |unit, y: f32, ctrl: bool| egui::Event::MouseWheel {
        unit,
        delta: Vec2::new(0.0, y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: if ctrl { CTRL } else { NONE },
    };
    let mut z = WheelZoom::default();
    // One notch up, one notch down; the events are taken away from egui.
    let mut ev = vec![wheel(egui::MouseWheelUnit::Line, 1.0, true)];
    assert_eq!(z.take(&mut ev), 1);
    assert!(ev.is_empty());
    assert_eq!(z.take(&mut vec![wheel(egui::MouseWheelUnit::Line, -1.0, true)]), -1);
    // Three notches in one frame are three steps.
    let mut ev = vec![wheel(egui::MouseWheelUnit::Line, 1.0, true); 3];
    assert_eq!(z.take(&mut ev), 3);
    // Hi-res wheel / touchpad: small deltas add up to a step.
    assert_eq!(z.take(&mut vec![wheel(egui::MouseWheelUnit::Point, 20.0, true)]), 0);
    assert_eq!(z.take(&mut vec![wheel(egui::MouseWheelUnit::Point, 20.0, true)]), 0);
    assert_eq!(z.take(&mut vec![wheel(egui::MouseWheelUnit::Point, 20.0, true)]), 1);
    // Reversing direction forgets the leftover.
    assert_eq!(z.take(&mut vec![wheel(egui::MouseWheelUnit::Point, -50.0, true)]), -1);
    // Without Ctrl the wheel scrolls: the event stays, no zoom.
    let mut ev = vec![wheel(egui::MouseWheelUnit::Line, 1.0, false)];
    assert_eq!(z.take(&mut ev), 0);
    assert_eq!(ev.len(), 1);
}

#[test]
fn empty_ime_preedits_are_dropped_unless_composing() {
    let pre = |t: &str| egui::Event::Ime(egui::ImeEvent::Preedit { text: t.into(), active_range_chars: None });
    let mut f = ImeEcho::default();
    // Idle echo from the input method: dropped, typed text kept.
    let mut ev = vec![pre(""), egui::Event::Text("a".into()), pre("")];
    f.filter(&mut ev);
    assert_eq!(ev, vec![egui::Event::Text("a".into())]);
    // Composing (e.g. pinyin): the empty preedit that clears it is kept, once.
    let mut ev = vec![pre("ni"), pre("")];
    f.filter(&mut ev);
    assert_eq!(ev.len(), 2);
    let mut ev = vec![pre("")];
    f.filter(&mut ev);
    assert!(ev.is_empty());
    // A commit ends the composition too.
    let mut ev = vec![pre("ni"), egui::Event::Ime(egui::ImeEvent::Commit("你".into())), pre("")];
    f.filter(&mut ev);
    assert_eq!(ev.len(), 2);
}

fn mouse(h: &mut Harness<'static, App>, p: egui::Pos2, pressed: Option<bool>) {
    h.event(egui::Event::PointerMoved(p));
    if let Some(pressed) = pressed {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE });
    }
    h.step();
}

#[test]
fn drag_selection_starts_where_the_button_went_down() {
    let dir = scratch("dragsel");
    let path = dir.join("text.txt");
    std::fs::write(&path, (0..200).map(|i| format!("line {i} with a few more words to click on\n")).collect::<String>()).unwrap();
    // The test window is 1100 x 760; both points are inside the text area.
    let from = egui::pos2(180.0, 380.0);
    let to = egui::pos2(420.0, 500.0);

    // Where a plain click at `from` puts the caret.
    let mut h = harness_with(vec![path.clone()], &dir);
    mouse(&mut h, from, Some(true));
    mouse(&mut h, from, Some(false));
    let caret = edit(h.state()).buf.cursor;

    // Press at `from`, drag to `to` in small steps, release.
    let mut h = harness_with(vec![path], &dir);
    mouse(&mut h, from, Some(true));
    for k in 1..=12 {
        let t = k as f32 / 12.0;
        mouse(&mut h, from + (to - from) * t, None);
    }
    mouse(&mut h, to, Some(false));
    let b = &edit(h.state()).buf;
    assert!(b.has_selection(), "the drag selected something");
    assert_eq!(b.anchor, caret, "selection anchored at the press point");
    assert!(b.cursor > caret + 40, "selection reaches the drop point");
}

#[test]
fn dragging_down_the_line_numbers_selects_whole_lines() {
    let dir = scratch("guttersel");
    let path = dir.join("text.txt");
    std::fs::write(&path, (0..200).map(|i| format!("line {i} with a few more words\n")).collect::<String>()).unwrap();
    let mut h = harness_with(vec![path], &dir);
    let (from, to) = (egui::pos2(20.0, 300.0), egui::pos2(20.0, 450.0));
    mouse(&mut h, from, Some(true));
    for k in 1..=10 {
        mouse(&mut h, from + (to - from) * (k as f32 / 10.0), None);
    }
    mouse(&mut h, to, Some(false));
    let b = &edit(h.state()).buf;
    assert!(b.has_selection(), "the gutter drag selected something");
    let sel = b.selection();
    assert_eq!(sel.start, b.line_start(b.line_of(sel.start)), "starts at a line start");
    assert_eq!(sel.end, b.line_start(b.line_of(sel.end)), "ends at a line start");
    assert!(b.line_of(sel.end) - b.line_of(sel.start) >= 3, "spans several lines");
    assert!(b.bookmarks.is_empty(), "a drag does not toggle a bookmark");
}

#[test]
fn recent_files_are_remembered_and_the_status_bar_shows_the_selected_path() {
    let dir = scratch("recent");
    let a = dir.join("alpha.txt");
    let b = dir.join("beta.md");
    std::fs::write(&a, "alpha\n").unwrap();
    std::fs::write(&b, "# beta\n").unwrap();
    let mut h = harness_with(vec![a.clone(), b.clone()], &dir);
    assert_eq!(h.state().settings.recent, vec![b.clone(), a.clone()], "newest first");

    // The selected tab's full path is in the status bar, and follows tab switches.
    // (Each tab also carries its path as a tooltip, so the shown one appears once more.)
    let (ad, bd) = (a.display().to_string(), b.display().to_string());
    let count = |h: &Harness<App>, p: &str| h.query_all_by_label(p).count();
    assert_eq!(count(&h, &bd), count(&h, &ad) + 1, "beta's path shows while beta is selected");
    key(&mut h, CTRL, Key::PageUp);
    h.step();
    assert_eq!(count(&h, &ad), count(&h, &bd) + 1, "alpha's path shows after switching to alpha");

    // The list is saved: a new window lists both files, and reopening one moves it to the top.
    drop(h);
    let mut h = harness_with(vec![], &dir);
    assert_eq!(h.state().settings.recent, vec![b.clone(), a.clone()], "kept across restarts");
    h.state_mut().open_path(&a, false);
    h.step();
    assert_eq!(h.state().settings.recent, vec![a.clone(), b.clone()]);

    // A file that is gone is dropped from the list when picked.
    std::fs::remove_file(&b).unwrap();
    h.state_mut().open_path(&b, false);
    h.step();
    assert_eq!(h.state().settings.recent, vec![a.clone()]);
    assert!(h.state().error.as_deref().unwrap_or("").contains("no file"));
}

fn wheel(h: &mut Harness<'static, App>, y: f32, unit: egui::MouseWheelUnit) {
    let source = if unit == egui::MouseWheelUnit::Point { egui::MouseWheelSource::Trackpad } else { egui::MouseWheelSource::Wheel };
    h.event(egui::Event::MouseWheel { unit, delta: egui::vec2(0.0, y), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source });
}

fn set_scroll(h: &mut Harness<'static, App>, row: f64) {
    let cur = h.state().current;
    if let TabKind::Edit(e) = &mut h.state_mut().tabs[cur].kind {
        e.view.scroll_row = row;
    }
    h.step();
}

/// Which line a plain click at `p` puts the caret on.
fn line_at(h: &mut Harness<'static, App>, p: egui::Pos2) -> usize {
    mouse(h, p, Some(true));
    mouse(h, p, Some(false));
    let b = &edit(h.state()).buf;
    b.line_of(b.cursor)
}

fn numbered(name: &str, lines: usize) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let path = dir.join("t.txt");
    std::fs::write(&path, (0..lines).map(|i| format!("line {i} some words here\n")).collect::<String>()).unwrap();
    (dir, path)
}

#[test]
fn a_long_drag_selects_from_the_pressed_line_to_the_released_line() {
    let (dir, path) = numbered("longdrag", 1000);
    let mut h = harness_with(vec![path], &dir);
    let (from, to) = (egui::pos2(200.0, 300.0), egui::pos2(200.0, 400.0));
    set_scroll(&mut h, 95.0);
    let start = line_at(&mut h, from);
    // Press, drag below the editor so it scrolls by itself for a while, come back, release.
    mouse(&mut h, from, Some(true));
    for k in 1..=10 {
        mouse(&mut h, from + egui::vec2(0.0, 50.0 * k as f32), None);
    }
    for _ in 0..60 {
        mouse(&mut h, egui::pos2(200.0, 800.0), None);
    }
    mouse(&mut h, to, None);
    mouse(&mut h, to, Some(false));
    let b = &edit(h.state()).buf;
    let (a, c) = (b.line_of(b.anchor), b.line_of(b.cursor));
    let end = line_at(&mut h, to);
    assert_eq!(a, start, "anchored on the pressed line");
    assert_eq!(c, end, "ends on the line under the release");
    assert!(c > start + 100, "the drag scrolled far: {start}..{c}");
}

#[test]
fn a_press_while_the_text_still_glides_anchors_on_the_line_that_was_under_it() {
    let (dir, path) = numbered("glide", 1000);
    let mut h = harness_with(vec![path], &dir);
    let from = egui::pos2(200.0, 300.0);
    set_scroll(&mut h, 40.0);
    mouse(&mut h, from, Some(true));
    let row = edit(h.state()).view.scroll_row;
    // The text is still moving (a scroll gliding out) when egui decides this is a drag.
    for k in 1..=5 {
        wheel(&mut h, -3.0, egui::MouseWheelUnit::Line);
        mouse(&mut h, from + egui::vec2(0.0, 30.0 * k as f32), None);
    }
    mouse(&mut h, from + egui::vec2(0.0, 150.0), Some(false));
    assert!(edit(h.state()).view.scroll_row > row + 5.0, "the text moved after the press");
    let anchor = { let b = &edit(h.state()).buf; b.line_of(b.anchor) };
    // The line a click at `from` hits with the text held still where it was at the press.
    let mut still = harness_with(vec![dir.join("t.txt")], &dir);
    set_scroll(&mut still, row);
    assert_eq!(anchor, line_at(&mut still, from), "anchored on the line under the press");
}

#[test]
fn touchpad_scrolls_faster_and_the_wheel_is_unchanged() {
    let ev = |unit, y: f32| egui::Event::MouseWheel { unit, delta: egui::vec2(0.0, y), modifiers: Modifiers::NONE, phase: egui::TouchPhase::Move, source: egui::MouseWheelSource::Unknown };
    let mut events = vec![ev(egui::MouseWheelUnit::Point, -10.0), ev(egui::MouseWheelUnit::Line, -1.0)];
    speed_up_touchpad(&mut events, Settings::default().touchpad_scroll_speed);
    let dy = |e: &egui::Event| match e { egui::Event::MouseWheel { delta, .. } => delta.y, _ => 0.0 };
    assert_eq!(dy(&events[0]), -30.0, "touchpad points are multiplied");
    assert_eq!(dy(&events[1]), -1.0, "a wheel notch is unchanged");
}

/// Shift+click at `p`; returns the scroll row painted just before the button went down.
fn shift_click(h: &mut Harness<'static, App>, p: egui::Pos2) -> f64 {
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    h.event(egui::Event::PointerMoved(p));
    h.step();
    let shown = edit(h.state()).view.painted_row;
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::SHIFT });
    h.step();
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::SHIFT });
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
    shown
}

fn copied(h: &mut Harness<'static, App>) -> String {
    h.event(egui::Event::Copy);
    h.step();
    h.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    }).expect("something was copied")
}

/// The line a plain click at `p` hits with the text held still at `row`.
fn line_on_screen(dir: &Path, row: f64, p: egui::Pos2) -> usize {
    let mut still = harness_with(vec![dir.join("t.txt")], dir);
    set_scroll(&mut still, row);
    line_at(&mut still, p)
}

#[test]
fn shift_click_while_the_text_still_scrolls_ends_on_the_line_that_was_shown() {
    let (dir, path) = numbered("shiftglide", 2000);
    for notches in [0, 1, 3, 10] {
        let mut h = harness_with(vec![path.clone()], &dir);
        let from = egui::pos2(200.0, 300.0);
        set_scroll(&mut h, 95.0);
        let start = line_at(&mut h, from);
        for _ in 0..notches {
            wheel(&mut h, -3.0, egui::MouseWheelUnit::Line);
        }
        // The click lands while the wheel's smooth scroll is still moving the text.
        let to = egui::pos2(200.0, 600.0);
        let shown = shift_click(&mut h, to);
        let b = &edit(h.state()).buf;
        // Shift+click on another line selects whole lines: the pressed line through the clicked one.
        let (a, c) = (b.selected_lines().start, b.selected_lines().end - 1);
        assert_eq!(a, start, "{notches} notches: anchor kept");
        assert_eq!(c, line_on_screen(&dir, shown, to), "{notches} notches: ends on the line that was under the pointer");
    }
}

#[test]
fn select_lines_100_to_500_copies_exactly_those_401_lines() {
    let (dir, path) = numbered("sel100", 2000);
    let mut h = harness_with(vec![path], &dir);
    key(&mut h, CTRL_SHIFT, Key::G);
    h.step();
    type_text(&mut h, "100");
    key(&mut h, Modifiers::NONE, Key::Tab);
    type_text(&mut h, "500");
    key(&mut h, Modifiers::NONE, Key::Enter);
    h.step();
    let t = copied(&mut h);
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines.len(), 401);
    assert_eq!(lines[0], "line 99 some words here", "file line 100");
    assert_eq!(lines[400], "line 499 some words here", "file line 500");
    assert_eq!(h.state().status, "Copied 401 lines (100 to 500)");
}

#[test]
fn a_long_gutter_drag_copies_every_line_from_the_pressed_to_the_released_one() {
    let (dir, path) = numbered("gutterfar", 2000);
    let mut h = harness_with(vec![path], &dir);
    set_scroll(&mut h, 95.0);
    let (from, to) = (egui::pos2(20.0, 300.0), egui::pos2(20.0, 400.0));
    let first = line_at(&mut h, egui::pos2(200.0, 300.0));
    mouse(&mut h, from, Some(true));
    for k in 1..=10 {
        mouse(&mut h, from + egui::vec2(0.0, 50.0 * k as f32), None);
    }
    for _ in 0..60 {
        mouse(&mut h, egui::pos2(20.0, 800.0), None);
    }
    mouse(&mut h, to, None);
    let shown = edit(h.state()).view.painted_row;
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.step();
    let t = copied(&mut h);
    let last = line_on_screen(&dir, shown, egui::pos2(200.0, 400.0));
    let lines: Vec<&str> = t.lines().collect();
    assert_eq!(lines.len(), last - first + 1, "every line from {} to {}", first + 1, last + 1);
    assert_eq!(lines[0], format!("line {first} some words here"));
    assert_eq!(*lines.last().unwrap(), format!("line {last} some words here"));
    assert_eq!(h.state().status, format!("Copied {} lines ({} to {})", last - first + 1, first + 1, last + 1));
}

#[test]
fn releasing_a_drag_below_the_editor_ends_on_the_last_visible_line() {
    let (dir, path) = numbered("edgerelease", 2000);
    let mut h = harness_with(vec![path], &dir);
    set_scroll(&mut h, 95.0);
    let from = egui::pos2(200.0, 300.0);
    mouse(&mut h, from, Some(true));
    for k in 1..=10 {
        mouse(&mut h, from + egui::vec2(0.0, 50.0 * k as f32), None);
    }
    // Over the status bar, below the editor: the text keeps scrolling until the release.
    let below = egui::pos2(200.0, 755.0);
    for _ in 0..5 {
        mouse(&mut h, below, None);
    }
    let (_, last_shown) = edit(h.state()).view.shown_lines().unwrap();
    h.event(egui::Event::PointerButton { pos: below, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.step();
    let b = &edit(h.state()).buf;
    assert_eq!(b.line_of(b.cursor), last_shown, "ends on the bottom line that was on screen");
}

#[test]
fn a_touchpad_drag_that_lifts_and_goes_on_keeps_the_selection_from_the_first_line() {
    let (dir, path) = numbered("liftdrag", 2000);
    let mut h = harness_with(vec![path], &dir);
    set_scroll(&mut h, 395.0);
    let from = egui::pos2(200.0, 200.0);
    let start = line_at(&mut h, from);
    // First stroke: press, drag down a few lines, the finger lifts (button released).
    let mid = egui::pos2(200.0, 400.0);
    mouse(&mut h, from, Some(true));
    for k in 1..=8 {
        mouse(&mut h, from + (mid - from) * (k as f32 / 8.0), None);
    }
    mouse(&mut h, mid, Some(false));
    // A tap in between (some touchpads send one) and the second stroke from the same spot.
    mouse(&mut h, mid, Some(true));
    mouse(&mut h, mid, Some(false));
    let to = egui::pos2(200.0, 650.0);
    mouse(&mut h, mid, Some(true));
    for k in 1..=8 {
        mouse(&mut h, mid + (to - mid) * (k as f32 / 8.0), None);
    }
    mouse(&mut h, to, Some(false));
    let b = &edit(h.state()).buf;
    let (a, c) = (b.line_of(b.anchor), b.line_of(b.cursor));
    assert_eq!(a, start, "the selection still starts on the first pressed line");
    assert!(c > start + 15, "and reaches the end of the second stroke: {start}..{c}");

    // A drag somewhere else is a new selection.
    let far = egui::pos2(200.0, 150.0);
    mouse(&mut h, far, Some(true));
    for k in 1..=8 {
        mouse(&mut h, far + egui::vec2(0.0, 12.0 * k as f32), None);
    }
    mouse(&mut h, far + egui::vec2(0.0, 96.0), Some(false));
    let b = &edit(h.state()).buf;
    assert_ne!(b.line_of(b.anchor), start, "a drag elsewhere starts afresh");
}

#[test]
fn bookmark_every_match_has_no_line_limit() {
    // 400k lines, 300k of them say "return": past the 100,000 the Find highlights stop at.
    let dir = scratch("bookmark-all");
    let path = dir.join("big.py");
    std::fs::write(&path, big_text(400_000)).unwrap();
    let mut h = harness_with(vec![path], &dir);
    key(&mut h, CTRL, Key::F);
    type_text(&mut h, "return");
    key(&mut h, CTRL_SHIFT, Key::B);
    assert_eq!(edit(h.state()).buf.bookmarks.len(), 300_000);
    assert_eq!(edit(h.state()).buf.bookmarks.iter().next_back().copied(), Some(399_999));
}

#[test]
fn f9_closes_the_tab_and_ctrl_w_does_not() {
    let dir = scratch("f9");
    let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
    std::fs::write(&a, "a\n").unwrap();
    std::fs::write(&b, "b\n").unwrap();
    let mut h = harness_with(vec![a, b], &dir);
    assert_eq!(h.state().tabs.len(), 2);
    key(&mut h, CTRL, Key::W);
    assert_eq!(h.state().tabs.len(), 2);
    key(&mut h, NONE, Key::F9);
    assert_eq!(h.state().tabs.len(), 1);
}

fn emails(name: &str, n: usize) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let path = dir.join("t.txt");
    std::fs::write(&path, (1..=n).map(|i| format!("person{i}@example{}.com\n", i % 97)).collect::<String>()).unwrap();
    (dir, path)
}

fn click_mods(h: &mut Harness<'static, App>, p: egui::Pos2, m: Modifiers) {
    h.event(egui::Event::ModifiersChanged(m));
    h.event(egui::Event::PointerMoved(p));
    h.step();
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: m });
    h.step();
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: m });
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.step();
}

/// Line `n` (1-based) of the `emails` file, as the pointer sees it with the view scrolled so
/// that line sits on the third row.
fn row_of(h: &mut Harness<'static, App>, n: usize) -> egui::Pos2 {
    set_scroll(h, (n - 3) as f64);
    let y = edit(h.state()).view.line_y(n - 1).expect("line on screen");
    egui::pos2(110.0, y + 5.0)
}

/// Copies after: start-click on line `a` (with `first` modifiers), scroll far, Shift+click line `b`
/// at the x given (start of the line, middle, past the end), then Ctrl+C.
fn range_copy(dir: &Path, path: &Path, first: Modifiers, a: usize, b: usize, x: f32) -> (String, String) {
    let mut h = harness_with(vec![path.to_path_buf()], dir);
    let p = row_of(&mut h, a);
    click_mods(&mut h, egui::pos2(x, p.y), first);
    // Scroll there with the wheel, the way a hand does it, then let it settle.
    let notches = (b as f32 - a as f32) / 3.0;
    for _ in 0..notches.abs() as usize { wheel(&mut h, -notches.signum() * 1.0, egui::MouseWheelUnit::Line); h.step(); }
    for _ in 0..30 { h.step(); }
    let q = row_of(&mut h, b);
    click_mods(&mut h, egui::pos2(x, q.y), Modifiers::SHIFT);
    let t = copied(&mut h);
    (t, h.state().status.clone())
}

#[test]
fn click_then_shift_click_copies_whole_lines_a_to_b() {
    let (dir, path) = emails("rangecopy", 10_000);
    let all = std::fs::read_to_string(&path).unwrap();
    let want = |a: usize, b: usize| all.lines().skip(a.min(b) - 1).take(a.abs_diff(b) + 1).map(|l| format!("{l}\n")).collect::<String>();
    // x = 70 is the start of the text, 150 the middle of an address, 600 past its end.
    for first in [Modifiers::NONE, Modifiers::CTRL] {
        for x in [70.0, 150.0, 600.0] {
            for (a, b) in [(200, 700), (2000, 7000), (700, 200)] {
                let (t, status) = range_copy(&dir, &path, first, a, b, x);
                assert_eq!(t, want(a, b), "first={first:?} x={x} {a}..{b}");
                let (lo, hi) = (a.min(b), a.max(b));
                assert_eq!(status, format!("Copied {} lines ({lo} to {hi})", hi - lo + 1));
            }
        }
    }
}

#[test]
fn a_partial_copy_says_so() {
    let mut b = crate::buffer::Buffer::new("one\ntwo\nthree\n");
    b.select(1, 9);
    assert_eq!(crate::editops::copy_summary(&b, "Copied"), "Copied 3 lines (1 to 3), part of the first and last line");
    b.select(0, 8);
    assert_eq!(crate::editops::copy_summary(&b, "Copied"), "Copied 2 lines (1 to 2)");
    b.select(0, 7);
    assert_eq!(crate::editops::copy_summary(&b, "Copied"), "Copied 2 lines (1 to 2)");
}

/// The owner's flow: a list with `^^` markers on lines 1798 and 5001. Find `^^`, click the
/// line under the first marker, Find next (to the second marker), Shift+click the line above
/// it: the selection is that click's line through the Shift+clicked line, not the found `^^`.
#[test]
fn click_find_next_then_shift_click_selects_from_the_clicked_line() {
    let dir = scratch("findrange");
    let path = dir.join("t.txt");
    let lines: Vec<String> = (1..=8795).map(|i| if i == 1798 || i == 5001 { "^^".to_string() } else { format!("person{i}@mail{}.com", i % 31) }).collect();
    std::fs::write(&path, lines.iter().map(|l| format!("{l}\n")).collect::<String>()).unwrap();
    let want: String = lines[1798..5000].iter().map(|l| format!("{l}\n")).collect(); // lines 1799..=5000
    for first in [Modifiers::NONE, Modifiers::CTRL] {
        for x in [70.0, 150.0, 600.0] {
            let mut h = harness_with(vec![path.clone()], &dir);
            key(&mut h, Modifiers::CTRL, Key::F);
            type_text(&mut h, "^^");
            h.step();
            let p = row_of(&mut h, 1799);
            click_mods(&mut h, egui::pos2(x, p.y), first);
            key(&mut h, Modifiers::NONE, Key::F3);
            for _ in 0..5 { h.step(); }
            { let b = &edit(h.state()).buf; assert_eq!(b.line_of(b.cursor), 5000, "find next went to the second ^^ (line 5001)"); }
            let q = row_of(&mut h, 5000);
            click_mods(&mut h, egui::pos2(x, q.y), Modifiers::SHIFT);
            let t = copied(&mut h);
            assert_eq!(t, want, "first={first:?} x={x}");
            assert_eq!(h.state().status, "Copied 3202 lines (1799 to 5000)");
        }
    }
}

#[test]
fn a_keyboard_move_after_a_click_makes_shift_click_grow_from_the_caret() {
    let (dir, path) = emails("kbanchor", 500);
    let mut h = harness_with(vec![path], &dir);
    let p = row_of(&mut h, 100);
    click_mods(&mut h, egui::pos2(150.0, p.y), Modifiers::NONE);
    for _ in 0..3 { key(&mut h, Modifiers::NONE, Key::ArrowDown); }
    let q = row_of(&mut h, 120);
    click_mods(&mut h, egui::pos2(150.0, q.y), Modifiers::SHIFT);
    let r = edit(h.state()).buf.selected_lines();
    assert_eq!((r.start + 1, r.end), (103, 120), "from the caret's line after the arrow keys");
}

#[test]
fn click_then_go_to_line_selects_the_range_with_shift_enter_or_shift_click() {
    let (dir, path) = emails("gotorange", 10_000);
    let all = std::fs::read_to_string(&path).unwrap();
    let want: String = all.lines().skip(1999).take(4001).map(|l| format!("{l}\n")).collect(); // 2000..=6000
    for how in ["shift-enter", "enter-then-shift-click"] {
        let mut h = harness_with(vec![path.clone()], &dir);
        let p = row_of(&mut h, 2000);
        click_mods(&mut h, egui::pos2(150.0, p.y), Modifiers::NONE);
        key(&mut h, Modifiers::CTRL, Key::G);
        h.step();
        type_text(&mut h, "6000");
        if how == "shift-enter" {
            key(&mut h, Modifiers::SHIFT, Key::Enter);
            h.step();
            assert_eq!(h.state().status, "Selected 4,001 lines (2,000 to 6,000)");
        } else {
            key(&mut h, Modifiers::NONE, Key::Enter);
            for _ in 0..3 { h.step(); }
            { let b = &edit(h.state()).buf; assert_eq!(b.line_of(b.cursor), 5999, "went to line 6000"); }
            let y = edit(h.state()).view.line_y(5999).expect("line 6000 on screen");
            click_mods(&mut h, egui::pos2(150.0, y + 5.0), Modifiers::SHIFT);
        }
        assert_eq!(copied(&mut h), want, "{how}");
        assert_eq!(h.state().status, "Copied 4001 lines (2000 to 6000)");
    }
}
