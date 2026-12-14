//! The window: tabs, menus, find/replace bar, status bar, dialogs, autosave, preview.
//! Work on text lives in buffer/editops/linetools; big files in largeview.

use crate::buffer::{self, Buffer, Coalesce};
use crate::editor::{self, View};
use crate::fileio::{self, Format};
use crate::highlight;
use crate::largeview::LargeTab;
use crate::linetools::{self, Operation};
use crate::settings::Settings;
use crate::theme::{blend, Theme, ThemeWatcher};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Key, Layout, Margin,
    Modifiers, RichText, Stroke, Vec2,
};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct EditTab {
    pub buf: Buffer,
    pub view: View,
    pub format: Format,
    pub language: String,
    last_edit: Option<Instant>,
    pub preview: bool,
    md_cache: egui_commonmark::CommonMarkCache,
    md_text: (u64, String),
    md_dirty_at: Option<Instant>,
}

pub enum TabKind {
    Edit(Box<EditTab>),
    Large(Box<LargeTab>),
}

pub struct Tab {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub kind: TabKind,
}

impl Tab {
    pub fn name(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled".into())
    }
    pub fn modified(&self) -> bool {
        match &self.kind {
            TabKind::Edit(e) => e.buf.is_modified(),
            TabKind::Large(_) => false,
        }
    }
    fn is_blank(&self) -> bool {
        matches!(&self.kind, TabKind::Edit(e) if self.path.is_none() && e.buf.len_chars() == 0 && !e.buf.is_modified())
    }
    fn edit(&mut self) -> Option<&mut EditTab> {
        match &mut self.kind {
            TabKind::Edit(e) => Some(e),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Find {
    open: bool,
    replace_open: bool,
    focus: bool,
    needle: String,
    replacement: String,
    case: bool,
    whole: bool,
    matches: Vec<Range<usize>>,
    current: Option<usize>,
    /// (tab id, buffer version, needle, case, whole) the matches were computed for.
    key: Option<(u64, u64, String, bool, bool)>,
    changed_at: Option<Instant>,
}

const FIND_LIMIT: usize = 100_000;

enum Dialog {
    None,
    GoToLine(String),
    SelectLines(String, String),
    Rename(String, Option<String>),
    SaveAs(String, Option<String>),
    /// Unsaved changes: (tab index, then quit?)
    Unsaved(u64, bool),
    Help,
    Opacity,
    ConfirmCutMarked,
}

pub struct App {
    /// Wayland file-drop listener; stopped in `on_exit` while the display is still alive.
    pub dnd: Option<crate::waylanddnd::Listener>,
    tabs: Vec<Tab>,
    current: usize,
    next_id: u64,
    settings: Settings,
    saved_settings: Settings,
    /// Fixed at start, so the settings always go back to the file they came from.
    settings_path: PathBuf,
    theme: ThemeWatcher,
    status: String,
    error: Option<String>,
    find: Find,
    dialog: Dialog,
    /// The rename dialog just opened: select the file name (without extension) once.
    rename_fresh: bool,
    wheel_zoom: WheelZoom,
    ime_echo: ImeEcho,
    sent_title: String,
    picker_rx: Option<Receiver<PickerResult>>,
    incoming: Receiver<Vec<PathBuf>>,
    launch_dir: PathBuf,
    quitting: bool,
    allow_close: bool,
    screenshot: Option<(PathBuf, u32)>,
    visuals_for: Option<(Theme, f32)>,
    /// Text for the clipboard, written through egui at the end of the frame.
    pending_copy: Option<String>,
    context_menu_open: bool,
    context_menu_pos: Option<egui::Pos2>,
    context_menu_frames: u32,
    /// SHOSAI_SHOT="menu:Title" opens that menu for a screenshot.
    shot_menu: Option<String>,
    hover_menus: menu::HoverMenus,
    /// Where a transparency preset is gliding to (the slider moves there smoothly).
    opacity_target: Option<f32>,
}

enum PickerResult {
    Open(Vec<PathBuf>),
    SaveAs(u64, Option<PathBuf>),
    Failed(String, Option<u64>),
}

/// fcitx5 on Wayland answers every "here is the text cursor" update with an empty preedit.
/// egui-winit sends that update after every frame that had input, so the empty preedit starts
/// the next frame, which sends the update again: ~140 redraws a second while a text field or
/// the editor has focus. An empty preedit only means something while composing (it clears the
/// half-typed text), so the others are dropped and the window goes idle.
#[derive(Default)]
struct ImeEcho {
    composing: bool,
}

impl ImeEcho {
    fn filter(&mut self, events: &mut Vec<egui::Event>) {
        events.retain(|e| match e {
            egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) if text.is_empty() => std::mem::take(&mut self.composing),
            egui::Event::Ime(egui::ImeEvent::Preedit { .. }) => {
                self.composing = true;
                true
            }
            egui::Event::Ime(egui::ImeEvent::Commit(_)) => {
                self.composing = false;
                true
            }
            _ => true,
        });
    }
}

/// Ctrl+wheel zoom. egui spreads one wheel notch over several frames (its smooth scrolling),
/// and the editor used to take a whole step on each of them, so one notch could jump 1 to 4
/// sizes depending on the frame rate. Here the raw wheel events are taken out before egui sees
/// them and added up: one notch (or 50 points of a touchpad / hi-res wheel) is one step.
#[derive(Default)]
struct WheelZoom {
    acc: f32,
}

impl WheelZoom {
    const POINTS_PER_STEP: f32 = 50.0;

    /// Removes Ctrl+wheel events and returns the whole zoom steps they add up to (+ is bigger).
    fn take(&mut self, events: &mut Vec<egui::Event>) -> i32 {
        let mut any = false;
        events.retain(|e| match e {
            egui::Event::MouseWheel { unit, delta, modifiers, .. } if modifiers.ctrl || modifiers.command => {
                any = true;
                let d = match unit {
                    egui::MouseWheelUnit::Line => delta.y,
                    egui::MouseWheelUnit::Point => delta.y / Self::POINTS_PER_STEP,
                    egui::MouseWheelUnit::Page => delta.y * 3.0,
                };
                // Turning the other way drops what was left over from the previous direction.
                if d * self.acc < 0.0 {
                    self.acc = 0.0;
                }
                self.acc += d;
                false
            }
            _ => true,
        });
        if !any {
            return 0;
        }
        let steps = self.acc.trunc();
        self.acc -= steps;
        steps as i32
    }
}

/// A touchpad reports how far the fingers moved (points); egui scrolls that 1:1, which on a
/// laptop touchpad, and more so on a scaled display, is far slower than the mouse wheel's 40
/// points a notch. Mouse wheels report lines and are left alone.
fn speed_up_touchpad(events: &mut [egui::Event], factor: f32) {
    let factor = if factor.is_finite() { factor.clamp(0.25, 20.0) } else { 1.0 };
    for e in events {
        if let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } = e {
            *delta *= factor;
        }
    }
}

fn exact(ctx: &egui::Context, mods: Modifiers, key: Key) -> bool {
    ctx.input_mut(|i| {
        let pos = i.events.iter().position(|e| {
            matches!(e, egui::Event::Key { key: k, pressed: true, modifiers: m, .. }
                if *k == key && m.ctrl == mods.ctrl && m.shift == mods.shift && m.alt == mods.alt)
        });
        if let Some(p) = pos {
            i.events.remove(p);
            true
        } else {
            false
        }
    })
}

const NONE: Modifiers = Modifiers::NONE;
const CTRL: Modifiers = Modifiers::CTRL;
const CTRL_SHIFT: Modifiers = Modifiers { ctrl: true, shift: true, alt: false, mac_cmd: false, command: true };
const SHIFT: Modifiers = Modifiers::SHIFT;

/// A system font file for a fontconfig pattern, when fontconfig has that family
/// (fc-match always answers, so the file name must start with the family name).
fn system_font(family: &str, style: &str) -> Option<Vec<u8>> {
    let pattern = if style.is_empty() { family.to_string() } else { format!("{family}:style={style}") };
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}", &pattern]).output().ok()?;
    let path = String::from_utf8(out.stdout).ok()?;
    let name = Path::new(&path).file_name()?.to_string_lossy().to_lowercase().replace(['-', '_', ' '], "");
    let want = family.to_lowercase().replace(' ', "");
    if !name.starts_with(&want) {
        return None;
    }
    if !style.is_empty() && !name.contains(&style.to_lowercase()) {
        return None;
    }
    std::fs::read(path).ok()
}

/// Fallback after the bundled OpenMono Nerd: JetBrainsMono Nerd Font (Omarchy's font).
pub const UI_FONT: &str = "JetBrainsMono Nerd Font";

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("anybody".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Anybody.ttf"))));
    fonts.font_data.insert("azeret".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/AzeretMono.ttf"))));
    // OpenMono Nerd (bundled): the UI and editor font, with Nerd icons for the menus.
    fonts.font_data.insert("openmono".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/OpenMonoNerd-Regular.ttf"))));
    fonts.font_data.insert("openmono-bold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/OpenMonoNerd-Bold.ttf"))));
    fonts.font_data.insert("openmono-italic".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/OpenMonoNerd-Italic.ttf"))));
    let mut prop = vec!["openmono".to_string()];
    let mut mono = vec!["openmono".to_string()];
    let mut bold = vec!["openmono-bold".to_string()];
    let mut italic = vec!["openmono-italic".to_string()];
    if let Some(b) = system_font(UI_FONT, "") {
        fonts.font_data.insert("jbm".into(), Arc::new(FontData::from_owned(b)));
        prop.push("jbm".to_string());
        mono.push("jbm".to_string());
    }
    if let Some(b) = system_font(UI_FONT, "Bold") {
        fonts.font_data.insert("jbm-bold".into(), Arc::new(FontData::from_owned(b)));
        bold.push("jbm-bold".to_string());
    }
    if let Some(b) = system_font(UI_FONT, "Italic") {
        fonts.font_data.insert("jbm-italic".into(), Arc::new(FontData::from_owned(b)));
        italic.push("jbm-italic".to_string());
    }
    // Last-resort bundled fonts.
    prop.push("anybody".into());
    mono.push("azeret".into());
    // Colour emoji from the system, ahead of egui's monochrome emoji, so 🎁 ✅ 🚀 show
    // as real pictures. Text letters and digits still come from the fonts above.
    if let Some(bytes) = system_font("Noto Color Emoji", "") {
        fonts.font_data.insert("emoji".into(), Arc::new(FontData::from_owned(bytes)));
        for v in [&mut prop, &mut mono, &mut bold, &mut italic] {
            v.push("emoji".into());
        }
    }
    // Fallbacks for symbols and CJK text, from the system (Noto on Omarchy).
    let mut tail = vec![];
    for family in ["Noto Sans", "Noto Sans Symbols 2", "Noto Sans Symbols", "Noto Sans CJK JP"] {
        if let Some(bytes) = system_font(family, "") {
            fonts.font_data.insert(family.into(), Arc::new(FontData::from_owned(bytes)));
            tail.push(family.to_string());
        }
    }
    let defaults_prop = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let defaults_mono = fonts.families.get(&FontFamily::Monospace).cloned().unwrap_or_default();
    let chain = |head: Vec<String>, rest: &[String]| -> Vec<String> {
        let mut v = head;
        for f in rest.iter().chain(tail.iter()) {
            if !v.contains(f) {
                v.push(f.clone());
            }
        }
        v
    };
    let mono_chain = chain(mono.clone(), &defaults_mono);
    fonts.families.insert(FontFamily::Proportional, chain(prop, &defaults_prop));
    fonts.families.insert(FontFamily::Monospace, mono_chain.clone());
    // Real bold and italic for syntax colours, falling back to the regular face.
    let mut b = bold;
    b.extend(mono_chain.iter().cloned());
    let mut it = italic;
    it.extend(mono_chain.iter().cloned());
    fonts.families.insert(FontFamily::Name("mono-bold".into()), b);
    fonts.families.insert(FontFamily::Name("mono-italic".into()), it);
    ctx.set_fonts(fonts);
}

impl App {
    pub fn new(cc: &eframe::CreationContext, files: Vec<PathBuf>, incoming: Receiver<Vec<PathBuf>>, screenshot: Option<PathBuf>) -> Self {
        install_fonts(&cc.egui_ctx);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let settings_path = crate::settings::path();
        let settings = Settings::load_from(&settings_path);
        let mut app = App {
            dnd: None,
            tabs: Vec::new(),
            current: 0,
            next_id: 1,
            saved_settings: settings.clone(),
            settings_path,
            settings,
            theme: ThemeWatcher::new(),
            status: String::new(),
            error: None,
            find: Find::default(),
            dialog: Dialog::None,
            rename_fresh: false,
            wheel_zoom: WheelZoom::default(),
            ime_echo: ImeEcho::default(),
            sent_title: String::new(),
            picker_rx: None,
            incoming,
            launch_dir: std::env::current_dir().unwrap_or_default(),
            quitting: false,
            allow_close: false,
            screenshot: screenshot.map(|p| (p, 0)),
            visuals_for: None,
            pending_copy: None,
            context_menu_open: false,
            context_menu_pos: None,
            context_menu_frames: 0,
            shot_menu: None,
            hover_menus: Default::default(),
            opacity_target: None,
        };
        app.new_blank_tab();
        for f in files {
            app.open_path(&f, false);
        }
        // Screenshot states for checking screens: SHOSAI_SHOT="find:word,help,bookmark,goto:N,select:A-B".
        if app.screenshot.is_some() {
            for act in std::env::var("SHOSAI_SHOT").unwrap_or_default().split(',') {
                let (a, arg) = act.split_once(':').unwrap_or((act, ""));
                match a {
                    "find" => {
                        app.open_find(false);
                        app.find.needle = arg.into();
                        app.find.focus = false;
                        app.refresh_find(true);
                        app.find_step(true);
                    }
                    "replace" => app.find.replace_open = true,
                    "help" => app.dialog = Dialog::Help,
                    "opacity" => app.dialog = Dialog::Opacity,
                    "menu" => app.shot_menu = Some(arg.to_string()),
                    "bookmark" => app.bookmark_all(),
                    "goto" => app.go_to_line(arg.parse().unwrap_or(1)),
                    "gotobox" => app.dialog = Dialog::GoToLine(arg.to_string()),
                    "wrap" => app.settings.wrap = true,
                    // select:A-B selects lines A to B, as Select lines (Ctrl+Shift+G) does.
                    "select" => {
                        let (x, y) = arg.split_once('-').unwrap_or((arg, arg));
                        if let (Ok(x), Ok(y), Some(e)) = (x.parse::<usize>(), y.parse::<usize>(), app.tab().edit()) {
                            let n = e.buf.len_lines();
                            let (x, y) = (x.clamp(1, n) - 1, y.clamp(1, n) - 1);
                            let span = e.buf.lines_span(x.min(y)..x.max(y) + 1);
                            e.buf.select(span.start, span.end);
                            editor::center_on_line(&e.buf, &mut e.view, x.max(y));
                        }
                    }
                    "source" => {
                        if let Some(e) = app.tab().edit() {
                            e.preview = false;
                        }
                    }
                    _ => {}
                }
            }
        }
        app
    }

    fn new_blank_tab(&mut self) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(Tab { id, path: None, kind: TabKind::Edit(Box::new(new_edit("", Format::default(), "plain"))) });
        self.current = self.tabs.len() - 1;
    }

    fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }

    fn say(&mut self, s: impl Into<String>) {
        self.status = s.into();
        self.error = None;
    }
    fn fail(&mut self, s: impl Into<String>) {
        self.error = Some(s.into());
    }

    /// Opens a file in a tab (switches to it when already open; reuses a blank current tab).
    pub fn open_path(&mut self, path: &Path, force_large: bool) {
        let path = fileio::absolute(path);
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_deref() == Some(&path)) {
            self.current = i;
            self.settings.remember(&path);
            return;
        }
        let meta = match std::fs::metadata(&path) {
            Ok(m) if m.is_file() => m,
            _ => {
                // Moved or deleted since: drop it from File → Recent files.
                self.settings.forget(&path);
                self.fail(format!("There is no file at {}", path.display()));
                return;
            }
        };
        let t0 = Instant::now();
        let kind = if force_large || meta.len() > fileio::EDIT_LIMIT {
            match LargeTab::open(&path) {
                Ok(l) => TabKind::Large(Box::new(l)),
                Err(e) => return self.fail(format!("Could not open {}: {e}", path.display())),
            }
        } else {
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(e) => return self.fail(format!("Could not read {}: {e}", path.display())),
            };
            if fileio::looks_binary(&bytes) {
                match LargeTab::open(&path) {
                    Ok(l) => TabKind::Large(Box::new(l)),
                    Err(e) => return self.fail(format!("Could not open {}: {e}", path.display())),
                }
            } else {
                let (text, format) = fileio::decode(&bytes);
                drop(bytes);
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let first = text.lines().next().unwrap_or("");
                let lang = highlight::language_for(&name, first);
                let mut e = new_edit(&text, format, lang);
                e.preview = lang == "markdown" && self.settings.md_preview;
                TabKind::Edit(Box::new(e))
            }
        };
        let id = self.next_id;
        self.next_id += 1;
        let tab = Tab { id, path: Some(path.clone()), kind };
        let lines = match &tab.kind {
            TabKind::Edit(e) => e.buf.len_lines() as u64,
            TabKind::Large(l) => l.line_count(),
        };
        if self.tabs.get(self.current).is_some_and(|t| t.is_blank()) {
            self.tabs[self.current] = tab;
        } else {
            self.tabs.push(tab);
            self.current = self.tabs.len() - 1;
        }
        // The full path is always in the status bar now; the message names the file.
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.say(format!("Opened {name} ({} lines) in {:.2} s", group(lines), t0.elapsed().as_secs_f64()));
        self.settings.remember(&path);
        self.find.key = None;
    }

    fn new_file_folder(&self) -> PathBuf {
        if let Some(d) = self.tabs.get(self.current).and_then(|t| t.path.as_ref()).and_then(|p| p.parent()) {
            return d.to_path_buf();
        }
        if let Some(d) = self.tabs.iter().filter_map(|t| t.path.as_ref()?.parent()).next() {
            return d.to_path_buf();
        }
        let home = PathBuf::from(std::env::var("HOME").unwrap_or_default());
        if self.launch_dir != home && self.launch_dir != Path::new("/") && self.launch_dir.is_dir() {
            return self.launch_dir.clone();
        }
        home.join("Documents")
    }

    /// Ctrl+N: a real empty file in the current folder.
    fn new_file(&mut self) {
        let folder = self.new_file_folder();
        let _ = std::fs::create_dir_all(&folder);
        let path = fileio::free_new_file_path(&folder);
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {
                if self.tabs.get(self.current).is_some_and(|t| t.is_blank()) {
                    self.open_path(&path, false);
                } else {
                    self.new_blank_tab();
                    self.open_path(&path, false);
                }
                self.say(format!("Created {}", path.file_name().unwrap_or_default().to_string_lossy()));
            }
            Err(e) => {
                self.new_blank_tab();
                self.fail(format!("Could not create {}: {e}", path.display()));
            }
        }
    }

    /// Saves tab `i` to its file (or a new free name for an untitled one with text when `auto`).
    fn save_tab(&mut self, i: usize, auto: bool) -> bool {
        let folder = self.new_file_folder();
        let tab = &mut self.tabs[i];
        let TabKind::Edit(e) = &mut tab.kind else { return true };
        if !e.buf.is_modified() && tab.path.is_some() {
            return true;
        }
        let path = match &tab.path {
            Some(p) => p.clone(),
            None if auto => {
                if e.buf.len_chars() == 0 {
                    return true;
                }
                let _ = std::fs::create_dir_all(&folder);
                fileio::free_new_file_path(&folder)
            }
            None => return false,
        };
        let (bytes, fmt) = fileio::encode(&e.buf.text(), e.format);
        match fileio::atomic_write(&path, &bytes) {
            Ok(()) => {
                e.format = fmt;
                e.buf.mark_saved();
                e.last_edit = None;
                let was_untitled = tab.path.is_none();
                tab.path = Some(path.clone());
                if was_untitled {
                    let name = path.file_name().unwrap().to_string_lossy().into_owned();
                    let lang = highlight::language_for(&name, &e.buf.line_text(0));
                    e.language = lang.into();
                    e.view.set_language(lang);
                }
                let now = chrono_like_now();
                self.say(format!("Saved {} at {now}", path.file_name().unwrap().to_string_lossy()));
                true
            }
            Err(err) => {
                self.fail(format!("Could not save {}: {err}", path.display()));
                false
            }
        }
    }

    fn save_current(&mut self) {
        let i = self.current;
        if matches!(self.tabs[i].kind, TabKind::Large(_)) {
            return;
        }
        if self.tabs[i].path.is_none() {
            self.save_as();
        } else {
            self.save_tab(i, false);
        }
    }

    fn save_as(&mut self) {
        let id = self.tabs[self.current].id;
        let folder = self.new_file_folder();
        let name = self.tabs[self.current].path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Untitled.txt".into());
        let (tx, rx) = std::sync::mpsc::channel();
        self.picker_rx = Some(rx);
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| rfd::FileDialog::new().set_directory(&folder).set_file_name(&name).save_file());
            let _ = tx.send(match r {
                Ok(p) => PickerResult::SaveAs(id, p),
                Err(_) => PickerResult::Failed("The desktop portal is not running, so type the path instead.".into(), Some(id)),
            });
        });
    }

    fn open_dialog(&mut self) {
        let folder = self.new_file_folder();
        let (tx, rx) = std::sync::mpsc::channel();
        self.picker_rx = Some(rx);
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(|| rfd::FileDialog::new().set_directory(&folder).pick_files());
            let _ = tx.send(match r {
                Ok(Some(p)) => PickerResult::Open(p),
                Ok(None) => PickerResult::Open(vec![]),
                Err(_) => PickerResult::Failed("The desktop portal is not running, so the file picker can't open.".into(), None),
            });
        });
    }

    fn save_tab_to(&mut self, id: u64, path: PathBuf) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return };
        let old = self.tabs[i].path.replace(path.clone());
        if let TabKind::Edit(e) = &mut self.tabs[i].kind {
            e.buf.version += 0;
            // Force a write even when unmodified.
            let (bytes, fmt) = fileio::encode(&e.buf.text(), e.format);
            match fileio::atomic_write(&path, &bytes) {
                Ok(()) => {
                    e.format = fmt;
                    e.buf.mark_saved();
                    let name = path.file_name().unwrap().to_string_lossy().into_owned();
                    let lang = highlight::language_for(&name, &e.buf.line_text(0));
                    e.language = lang.into();
                    e.view.set_language(lang);
                    self.say(format!("Saved {} at {}", path.display(), chrono_like_now()));
                    self.settings.remember(&path);
                    if self.quitting {
                        self.continue_quit();
                    }
                }
                Err(err) => {
                    self.tabs[i].path = old;
                    self.fail(format!("Could not save {}: {err}", path.display()));
                }
            }
        }
    }

    fn close_tab(&mut self, i: usize) {
        if self.settings.auto_save {
            self.save_tab(i, true);
        }
        if self.tabs[i].modified() {
            self.current = i;
            self.dialog = Dialog::Unsaved(self.tabs[i].id, false);
            return;
        }
        self.remove_tab(i);
    }

    fn remove_tab(&mut self, i: usize) {
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.new_blank_tab();
        }
        if self.current >= self.tabs.len() || self.current > i {
            self.current = self.current.saturating_sub(1).min(self.tabs.len() - 1);
        }
        self.find.key = None;
    }

    /// Ctrl+Q / window close: save what autosave can, ask about the rest one by one.
    fn continue_quit(&mut self) {
        self.quitting = true;
        if self.settings.auto_save {
            for i in 0..self.tabs.len() {
                self.save_tab(i, true);
            }
        }
        if let Some(i) = self.tabs.iter().position(|t| t.modified()) {
            self.current = i;
            self.dialog = Dialog::Unsaved(self.tabs[i].id, true);
        } else {
            self.allow_close = true;
        }
    }

    fn rename_current(&mut self, new_name: &str) -> Result<(), String> {
        let new_name = new_name.trim();
        if new_name.is_empty() || new_name.contains('/') || new_name == "." || new_name == ".." {
            return Err("Use a file name without '/'.".into());
        }
        let tab = &mut self.tabs[self.current];
        let Some(old) = tab.path.clone() else { return Err("Save the file first.".into()) };
        let new = old.with_file_name(new_name);
        if new == old {
            return Ok(());
        }
        let same_file_case_change = new.to_string_lossy().to_lowercase() == old.to_string_lossy().to_lowercase();
        if new.exists() && !same_file_case_change {
            return Err(format!("A file named {new_name} is already there."));
        }
        if let TabKind::Large(l) = &tab.kind {
            l.busy()?;
        }
        std::fs::rename(&old, &new).map_err(|e| format!("Could not rename: {e}"))?;
        tab.path = Some(new.clone());
        if let Some(i) = self.settings.recent.iter().position(|p| *p == old) {
            self.settings.recent[i] = new.clone();
        }
        let tab = &mut self.tabs[self.current];
        match &mut tab.kind {
            TabKind::Edit(e) => {
                let lang = highlight::language_for(new_name, &e.buf.line_text(0));
                e.language = lang.into();
                e.view.set_language(lang);
            }
            // The read-only view works on the file by path (sort, dedupe, cut lines).
            TabKind::Large(l) => l.set_path(new),
        }
        self.say(format!("Renamed to {new_name}"));
        Ok(())
    }

    // ---------- Find ----------
    fn refresh_find(&mut self, force: bool) {
        if !self.find.open || self.find.needle.is_empty() {
            self.find.matches.clear();
            self.find.current = None;
            self.find.key = None;
            return;
        }
        let tab = &self.tabs[self.current];
        let TabKind::Edit(e) = &tab.kind else { return };
        let key = (tab.id, e.buf.version, self.find.needle.clone(), self.find.case, self.find.whole);
        if self.find.key.as_ref() == Some(&key) {
            return;
        }
        // Debounce while typing in a big document.
        let wait = if e.buf.len_chars() > 2_000_000 { 120 } else { 40 };
        if !force {
            if let Some(t) = self.find.changed_at {
                if t.elapsed() < Duration::from_millis(wait) {
                    return;
                }
            }
        }
        let text = e.buf.text();
        self.find.matches = buffer::find_all(&text, &self.find.needle, self.find.case, self.find.whole, FIND_LIMIT);
        let cursor = e.buf.selection().start;
        self.find.current = if self.find.matches.is_empty() { None } else { Some(self.find.matches.partition_point(|m| m.start < cursor).min(self.find.matches.len() - 1)) };
        self.find.key = Some(key);
    }

    fn find_step(&mut self, forward: bool) {
        self.refresh_find(true);
        let n = self.find.matches.len();
        if n == 0 {
            return;
        }
        let i = self.current;
        let TabKind::Edit(e) = &mut self.tabs[i].kind else { return };
        let sel = e.buf.selection();
        let idx = if forward {
            let k = self.find.matches.partition_point(|m| m.start < sel.end.max(sel.start + if sel.is_empty() { 0 } else { 1 }));
            let k = if self.find.matches.get(k).is_some_and(|m| *m == sel) { k + 1 } else { k };
            if k >= n { 0 } else { k }
        } else {
            let k = self.find.matches.partition_point(|m| m.start < sel.start);
            if k == 0 { n - 1 } else { k - 1 }
        };
        let m = self.find.matches[idx].clone();
        e.buf.select(m.start, m.end);
        let line = e.buf.line_of(m.start);
        editor::center_on_line(&e.buf, &mut e.view, line);
        self.find.current = Some(idx);
    }

    fn replace_one(&mut self) {
        let needle = self.find.needle.clone();
        let rep = self.find.replacement.clone();
        let case = self.find.case;
        if let Some(e) = self.tab().edit() {
            let sel = e.buf.selected_text();
            let same = if case { sel == needle } else { sel.to_lowercase() == needle.to_lowercase() };
            if same && !needle.is_empty() {
                e.buf.insert(&rep, Coalesce::None);
            }
        }
        self.find_step(true);
    }

    fn replace_all(&mut self) {
        self.refresh_find(true);
        let matches = std::mem::take(&mut self.find.matches);
        let rep = self.find.replacement.clone();
        let n = matches.len();
        if n == 0 {
            return self.say("No matches to replace.");
        }
        if let Some(e) = self.tab().edit() {
            let text = e.buf.text();
            // Char ranges → byte ranges in one pass.
            let mut out = String::with_capacity(text.len());
            let mut chars = text.char_indices().map(|(b, _)| b).chain(std::iter::once(text.len()));
            let mut ci = 0usize;
            let mut byte_at = |c: usize, it: &mut dyn Iterator<Item = usize>| -> usize {
                let mut b = 0;
                while ci <= c {
                    b = it.next().unwrap_or(text.len());
                    ci += 1;
                }
                b
            };
            let mut last = 0usize;
            for m in &matches {
                let s = byte_at(m.start, &mut chars);
                let len_bytes: usize = text[s..].chars().take(m.len()).map(|c| c.len_utf8()).sum();
                out.push_str(&text[last..s]);
                out.push_str(&rep);
                last = s + len_bytes;
            }
            out.push_str(&text[last..]);
            let cur = e.buf.cursor;
            let all = e.buf.len_chars();
            e.buf.replace(0..all, &out, Coalesce::None);
            e.buf.set_cursor(cur, false);
        }
        self.find.key = None;
        self.say(format!("Replaced {} matches.", group(n as u64)));
    }

    // ---------- Line tools ----------
    fn line_tool(&mut self, op: Operation) {
        let i = self.current;
        let label = op_label(op);
        match &mut self.tabs[i].kind {
            TabKind::Edit(e) => {
                let lines = e.buf.selected_lines();
                let multi = e.buf.has_selection() && lines.len() > 1;
                let range = if multi { lines } else { 0..e.buf.len_lines() };
                let span = e.buf.lines_span(range.clone());
                let old = e.buf.slice(span);
                let new = linetools::transform(&old, op);
                if new == old {
                    self.say(format!("{label} — nothing changed."));
                } else {
                    e.buf.replace_lines(range, &new);
                    if !multi {
                        e.buf.set_cursor(0, false);
                    }
                    self.say(format!("{label}: done. Ctrl+Z undoes it."));
                }
            }
            TabKind::Large(l) => {
                let msg = l.start_line_tool(op);
                if let Err(m) = msg {
                    self.fail(m);
                }
            }
        }
    }

    fn apply_visuals(&mut self, ctx: &egui::Context) {
        let t = self.theme.theme.clone();
        if self.visuals_for.as_ref() == Some(&(t.clone(), self.settings.opacity)) {
            return;
        }
        self.visuals_for = Some((t.clone(), self.settings.opacity));
        let mut v = if t.is_light() { egui::Visuals::light() } else { egui::Visuals::dark() };
        let r = CornerRadius::same(t.radius.min(8.0) as u8);
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = t.background();
        v.extreme_bg_color = t.darker_background();
        v.faint_bg_color = t.lighter_background();
        v.override_text_color = Some(t.foreground());
        v.hyperlink_color = t.accent();
        v.selection.bg_fill = blend(t.accent(), t.background(), 0.55);
        v.selection.stroke = Stroke::new(1.0, t.foreground());
        v.window_corner_radius = r;
        v.menu_corner_radius = r;
        v.window_stroke = Stroke::new(1.0, blend(t.foreground(), t.background(), 0.8));
        v.error_fg_color = t.danger();
        v.warn_fg_color = t.warning();
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = r;
            w.fg_stroke.color = t.foreground();
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, blend(t.foreground(), t.background(), 0.85));
        v.widgets.inactive.weak_bg_fill = t.lighter_background();
        v.widgets.inactive.bg_fill = t.lighter_background();
        v.widgets.hovered.weak_bg_fill = blend(t.accent(), t.lighter_background(), 0.75);
        v.widgets.hovered.bg_fill = blend(t.accent(), t.lighter_background(), 0.75);
        v.widgets.active.weak_bg_fill = blend(t.accent(), t.background(), 0.5);
        v.widgets.active.bg_fill = blend(t.accent(), t.background(), 0.5);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.accent());
        ctx.set_visuals(v);
        ctx.global_style_mut(|s| {
            s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
            s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.5));
            s.text_styles.insert(egui::TextStyle::Small, FontId::proportional(12.5));
            s.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
            s.spacing.button_padding = Vec2::new(8.0, 3.0);
            s.spacing.item_spacing = Vec2::new(6.0, 4.0);
            menu::style(s, &t);
        });
    }

    fn panel_fill(&self, extra: f32) -> Color32 {
        let a = (self.settings.opacity + extra).clamp(0.0, 1.0);
        self.theme.theme.background().gamma_multiply(a)
    }
}

fn new_edit(text: &str, format: Format, lang: &str) -> EditTab {
    let mut view = View::new(lang);
    view.indent_unit = crate::editops::detect_indent(text, lang);
    EditTab {
        buf: Buffer::new(text),
        view,
        format,
        language: lang.into(),
        last_edit: None,
        preview: false,
        md_cache: Default::default(),
        md_text: (u64::MAX, String::new()),
        md_dirty_at: None,
    }
}

fn op_label(op: Operation) -> &'static str {
    match op {
        Operation::SortAz => "Sort A→Z",
        Operation::SortZa => "Sort Z→A",
        Operation::ShortestFirst => "Shortest first",
        Operation::LongestFirst => "Longest first",
        Operation::RemoveDuplicates => "Remove duplicates",
        Operation::Reverse => "Reverse",
        Operation::Shuffle => "Shuffle lines",
    }
}

pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn chrono_like_now() -> String {
    // Local HH:MM via libc-free `date`-less path: use the TZ-aware system clock through std is not
    // possible, so ask /etc/localtime offset via the `date` command once per save (cheap).
    std::process::Command::new("date")
        .arg("+%H:%M")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Ctrl+N / Ctrl+T", "New file in this folder"),
    ("Ctrl+O", "Open a file"),
    ("Ctrl+S", "Save"),
    ("Ctrl+Shift+S", "Save as"),
    ("Ctrl+R", "Rename the file"),
    ("F9", "Close the tab"),
    ("Ctrl+Tab / Ctrl+PgDn", "Next tab"),
    ("Ctrl+Shift+Tab / Ctrl+PgUp", "Previous tab"),
    ("Ctrl+Q", "Quit"),
    ("Ctrl+F", "Find"),
    ("Ctrl+H", "Find and replace"),
    ("F3 / Shift+F3", "Next / previous match"),
    ("Ctrl+G", "Go to line (Shift+Enter selects to it)"),
    ("Ctrl+Shift+G", "Select lines N to M"),
    ("Ctrl+/", "Toggle comment"),
    ("Ctrl+D", "Duplicate line"),
    ("Alt+Up / Alt+Down", "Move lines"),
    ("Tab / Shift+Tab", "Indent / outdent"),
    ("Ctrl+Z / Ctrl+Y", "Undo / redo"),
    ("Ctrl+Shift+A", "Sort A→Z"),
    ("Ctrl+Shift+E", "Sort Z→A"),
    ("Ctrl+Shift+L", "Shortest lines first"),
    ("Ctrl+Shift+K", "Longest lines first"),
    ("Ctrl+Shift+D", "Remove duplicate lines"),
    ("Ctrl+Shift+R", "Shuffle the lines (random order)"),
    ("Ctrl+B", "Bookmark the line"),
    ("Ctrl+Shift+B", "Bookmark every match"),
    ("F2 / Shift+F2", "Next / previous bookmark"),
    ("Ctrl+Shift+X", "Cut the bookmarked lines"),
    ("Ctrl+E", "Markdown source / preview"),
    ("Alt+Z", "Word wrap"),
    ("Ctrl+= / Ctrl+- / Ctrl+0", "Zoom in / out / reset"),
    ("Ctrl+click, Shift+click", "Mark a line, then select whole lines to it"),
    ("Click, F3, Shift+click", "Select from the clicked line to a found one"),
    ("Ctrl+Shift+click", "Select whole lines from the caret's line"),
    ("F1", "This list"),
    ("Esc", "Close the dialog or the find bar"),
];

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.ime_echo.filter(&mut raw.events);
        let steps = self.wheel_zoom.take(&mut raw.events);
        if steps != 0 {
            self.zoom(steps as f32);
        }
        speed_up_touchpad(&mut raw.events, self.settings.touchpad_scroll_speed);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // winit frees the wl_display right after this; the drop listener must be gone first.
        if let Some(mut l) = self.dnd.take() {
            l.stop();
        }
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &root.ctx().clone();
        if self.theme.poll() {
            self.visuals_for = None;
        }
        ctx.request_repaint_after(Duration::from_secs(1));
        self.apply_visuals(ctx);
        menu::set_theme(&self.theme.theme);

        // Files from other launches / the picker.
        while let Ok(paths) = self.incoming.try_recv() {
            for p in paths {
                self.open_path(&p, false);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some(rx) = &self.picker_rx {
            if let Ok(r) = rx.try_recv() {
                self.picker_rx = None;
                match r {
                    PickerResult::Open(paths) => {
                        for p in paths {
                            self.open_path(&p, false);
                        }
                    }
                    PickerResult::SaveAs(id, Some(p)) => self.save_tab_to(id, p),
                    PickerResult::SaveAs(_, None) => self.quitting = false,
                    PickerResult::Failed(msg, id) => {
                        if id.is_some() {
                            let folder = self.new_file_folder().join("Untitled.txt");
                            self.dialog = Dialog::SaveAs(folder.to_string_lossy().into_owned(), Some(msg));
                        } else {
                            self.fail(msg);
                        }
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }

        // Dropped files.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for p in dropped {
            self.open_path(&p, false);
        }

        // Window close.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.continue_quit();
        }
        if self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        self.shortcuts(ctx);
        self.autosave();

        // Title.
        let title = {
            let t = &self.tabs[self.current];
            format!("{}{} — Shosai", if t.modified() { "● " } else { "" }, t.name())
        };
        // Only on change: every viewport command asks for another frame, so sending the title
        // each frame kept the window redrawing nonstop (~140 frames a second at idle).
        if self.sent_title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.sent_title = title;
        }

        self.menu_bar(root);
        self.tab_row(root);
        self.path_bar(root);
        self.status_bar(root);
        self.find_bar(root);
        self.bookmark_bar(root);
        self.central(root);
        self.dialogs(ctx);
        if let Some(t) = self.pending_copy.take() {
            ctx.copy_text(t);
        }

        if self.settings != self.saved_settings && self.screenshot.is_none() {
            self.settings.save_to(&self.settings_path);
            self.saved_settings = self.settings.clone();
        }

        // --screenshot: grab after a few frames, then quit.
        let self_shot_menu = self.shot_menu.is_some();
        let working = self.tabs.iter().any(|t| matches!(&t.kind, TabKind::Large(l) if l.is_busy()));
        if let Some((path, n)) = &mut self.screenshot {
            if !working {
                *n += 1;
            }
            if *n == if self_shot_menu { 45 } else { 12 } {
                let p = path.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                    match crate::shot::save_png(&p, &img) {
                        Ok(()) => println!("Saved {}", p.display()),
                        Err(e) => eprintln!("screenshot failed: {e}"),
                    }
                    std::process::exit(0);
                })));
            }
            ctx.request_repaint();
        }
    }
}

impl App {
    fn autosave(&mut self) {
        if !self.settings.auto_save {
            return;
        }
        for i in 0..self.tabs.len() {
            let due = match &mut self.tabs[i].kind {
                TabKind::Edit(e) => {
                    if e.buf.is_modified() {
                        let t = *e.last_edit.get_or_insert_with(Instant::now);
                        t.elapsed() >= Duration::from_millis(1000)
                    } else {
                        e.last_edit = None;
                        false
                    }
                }
                _ => false,
            };
            if due {
                let status = self.status.clone();
                if self.save_tab(i, true) {
                    // Autosave is quiet; keep whatever the status said.
                    self.status = status;
                } else if let TabKind::Edit(e) = &mut self.tabs[i].kind {
                    e.last_edit = Some(Instant::now() + Duration::from_secs(5));
                }
            }
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if !matches!(self.dialog, Dialog::None) {
            if exact(ctx, NONE, Key::Escape) {
                self.dialog = Dialog::None;
                self.quitting = false;
            }
            return;
        }
        let large = matches!(self.tabs[self.current].kind, TabKind::Large(_));
        // Most specific first.
        if exact(ctx, CTRL_SHIFT, Key::S) { self.save_as(); }
        if exact(ctx, CTRL, Key::S) { self.save_current(); }
        if exact(ctx, CTRL, Key::N) || exact(ctx, CTRL, Key::T) { self.new_file(); }
        if exact(ctx, CTRL, Key::O) { self.open_dialog(); }
        if exact(ctx, NONE, Key::F9) { self.close_tab(self.current); }
        if exact(ctx, CTRL, Key::Q) { self.continue_quit(); }
        if exact(ctx, CTRL, Key::R) { self.start_rename(); }
        if exact(ctx, CTRL_SHIFT, Key::Tab) || exact(ctx, CTRL, Key::PageUp) {
            self.current = (self.current + self.tabs.len() - 1) % self.tabs.len();
            self.find.key = None;
        }
        if exact(ctx, CTRL, Key::Tab) || exact(ctx, CTRL, Key::PageDown) {
            self.current = (self.current + 1) % self.tabs.len();
            self.find.key = None;
        }
        if exact(ctx, NONE, Key::F1) { self.dialog = Dialog::Help; }
        if exact(ctx, CTRL, Key::F) { self.open_find(false); }
        if exact(ctx, CTRL, Key::H) && !large { self.open_find(true); }
        if exact(ctx, SHIFT, Key::F3) { self.find_step(false); }
        if exact(ctx, NONE, Key::F3) {
            if large { self.large_search(); } else { self.find_step(true); }
        }
        if exact(ctx, NONE, Key::Escape) && self.find.open {
            self.find.open = false;
            self.find.key = None;
            self.find.matches.clear();
        }
        if exact(ctx, CTRL_SHIFT, Key::G) && !large { self.dialog = Dialog::SelectLines(String::new(), String::new()); }
        if exact(ctx, CTRL, Key::G) { self.dialog = Dialog::GoToLine(String::new()); }
        if exact(ctx, CTRL_SHIFT, Key::A) { self.line_tool(Operation::SortAz); }
        if exact(ctx, CTRL_SHIFT, Key::E) { self.line_tool(Operation::SortZa); }
        if exact(ctx, CTRL_SHIFT, Key::L) { self.line_tool(Operation::ShortestFirst); }
        if exact(ctx, CTRL_SHIFT, Key::K) { self.line_tool(Operation::LongestFirst); }
        if exact(ctx, CTRL_SHIFT, Key::D) { self.line_tool(Operation::RemoveDuplicates); }
        if exact(ctx, CTRL_SHIFT, Key::R) { self.line_tool(Operation::Shuffle); }
        if exact(ctx, CTRL_SHIFT, Key::B) { self.bookmark_all(); }
        if exact(ctx, CTRL, Key::B) { self.bookmark_line(); }
        if exact(ctx, SHIFT, Key::F2) { self.jump_bookmark(false); }
        if exact(ctx, NONE, Key::F2) { self.jump_bookmark(true); }
        if exact(ctx, CTRL_SHIFT, Key::X) { self.cut_bookmarked(); }
        if exact(ctx, CTRL, Key::E) { self.toggle_preview(); }
        if exact(ctx, Modifiers::ALT, Key::Z) { self.settings.wrap = !self.settings.wrap; }
        if exact(ctx, CTRL, Key::Equals) || exact(ctx, CTRL, Key::Plus) || exact(ctx, CTRL_SHIFT, Key::Equals) || exact(ctx, CTRL_SHIFT, Key::Plus) {
            self.zoom(1.0);
        }
        if exact(ctx, CTRL, Key::Minus) { self.zoom(-1.0); }
        if exact(ctx, CTRL, Key::Num0) { self.settings.font_size = 14.0; }
    }

    fn zoom(&mut self, d: f32) {
        self.settings.font_size = (self.settings.font_size + d).clamp(8.0, 40.0);
    }

    fn start_rename(&mut self) {
        if self.tabs[self.current].path.is_none() {
            self.save_as();
        } else {
            self.dialog = Dialog::Rename(self.tabs[self.current].name(), None);
            self.rename_fresh = true;
        }
    }

    fn open_find(&mut self, replace: bool) {
        self.find.open = true;
        self.find.replace_open = replace || (self.find.replace_open && self.find.open);
        self.find.focus = true;
        if let Some(e) = self.tab().edit() {
            let s = e.buf.selected_text();
            if !s.is_empty() && s.chars().count() <= 200 && !s.contains('\n') {
                self.find.needle = s;
                self.find.key = None;
            }
        }
    }

    fn toggle_preview(&mut self) {
        if let Some(e) = self.tab().edit() {
            if e.language == "markdown" {
                e.preview = !e.preview;
                let p = e.preview;
                self.settings.md_preview = p;
            } else {
                self.say("The preview is for Markdown files.");
            }
        }
    }

    fn bookmark_line(&mut self) {
        let msg = match &mut self.tabs[self.current].kind {
            TabKind::Edit(e) => {
                let l = e.buf.line_of(e.buf.cursor);
                if e.buf.toggle_bookmark(l) { format!("Bookmarked line {}", l + 1) } else { format!("Removed the bookmark on line {}", l + 1) }
            }
            TabKind::Large(l) => l.toggle_mark_current(),
        };
        self.say(msg);
    }

    fn bookmark_all(&mut self) {
        if self.find.needle.is_empty() {
            self.open_find(false);
            return self.say("Type what to look for, then press Ctrl+Shift+B again.");
        }
        if matches!(self.tabs[self.current].kind, TabKind::Large(_)) {
            let (n, c, w) = (self.find.needle.clone(), self.find.case, self.find.whole);
            if let TabKind::Large(l) = &mut self.tabs[self.current].kind {
                l.mark_all_matches(&n, c, w);
            }
            return;
        }
        // Find highlights stop at FIND_LIMIT; bookmarking looks at every match in the file.
        let (needle, case, whole) = (self.find.needle.clone(), self.find.case, self.find.whole);
        if let Some(e) = self.tab().edit() {
            let matches = buffer::find_all(&e.buf.text(), &needle, case, whole, usize::MAX);
            let added = crate::editops::bookmark_matches(&mut e.buf, &matches);
            let total = e.buf.bookmarks.len();
            self.say(format!("Bookmarked {} more lines ({} in all).", group(added as u64), group(total as u64)));
        }
    }

    fn jump_bookmark(&mut self, forward: bool) {
        if let Some(e) = self.tab().edit() {
            let l = e.buf.line_of(e.buf.cursor);
            if let Some(t) = e.buf.next_bookmark(l, forward) {
                let p = e.buf.line_start(t);
                e.buf.set_cursor(p, false);
                editor::center_on_line(&e.buf, &mut e.view, t);
            } else {
                self.say("No bookmarks yet. Ctrl+B bookmarks a line.");
            }
        }
    }

    fn cut_bookmarked(&mut self) {
        if matches!(self.tabs[self.current].kind, TabKind::Large(_)) {
            self.dialog = Dialog::ConfirmCutMarked;
            return;
        }
        let mut copied = None;
        if let Some(e) = self.tab().edit() {
            let text = crate::editops::bookmarked_text(&e.buf);
            let n = crate::editops::remove_bookmarked(&mut e.buf, true);
            if n > 0 {
                copied = Some((text, n));
            }
        }
        match copied {
            Some((text, n)) => {
                self.copy_to_clipboard(text);
                self.say(format!("Cut {} bookmarked lines to the clipboard.", group(n as u64)));
            }
            None => self.say("No bookmarked lines."),
        }
    }

    fn copy_to_clipboard(&mut self, text: String) {
        self.pending_copy = Some(text);
    }

    fn large_search(&mut self) {
        let (n, c, w) = (self.find.needle.clone(), self.find.case, self.find.whole);
        if let TabKind::Large(l) = &mut self.tabs[self.current].kind {
            if n.is_empty() {
                self.find.open = true;
                self.find.focus = true;
            } else {
                l.search(&n, c, w);
            }
        }
    }
}

mod menu;
mod ui_parts;

#[cfg(test)]
mod tests;
