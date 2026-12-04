//! Menu look: Nerd Font icons, section labels, keycap shortcuts, toggle switches, accent hover.
//! Rows are painted by hand so every menu (bar, context, tab) looks the same.

use super::*;
use std::cell::RefCell;

thread_local! {
    static THEME: RefCell<Theme> = RefCell::new(Theme::default());
}

/// The theme the menus paint with this frame.
pub fn set_theme(t: &Theme) {
    THEME.with(|c| {
        if *c.borrow() != *t {
            *c.borrow_mut() = t.clone();
        }
    });
}
fn theme() -> Theme {
    THEME.with(|c| c.borrow().clone())
}

/// Nerd Font Material Design icons (names from the Nerd Fonts glyph list).
pub mod icon {
    pub const NEW: &str = "\u{f0eed}"; // md-file_plus_outline
    pub const OPEN: &str = "\u{f0dcf}"; // md-folder_open_outline
    pub const SAVE: &str = "\u{f0818}"; // md-content_save_outline
    pub const SAVE_AS: &str = "\u{f0cfc}"; // md-content_save_edit_outline
    pub const RENAME: &str = "\u{f0455}"; // md-rename_box
    pub const AUTOSAVE: &str = "\u{f145c}"; // md-content_save_cog_outline
    pub const QUIT: &str = "\u{f0343}"; // md-logout
    pub const UNDO: &str = "\u{f054c}";
    pub const REDO: &str = "\u{f044e}";
    pub const CUT: &str = "\u{f0190}";
    pub const COPY: &str = "\u{f018f}";
    pub const PASTE: &str = "\u{f0192}";
    pub const SELECT_ALL: &str = "\u{f0486}";
    pub const FIND: &str = "\u{f0349}";
    pub const REPLACE: &str = "\u{f06d4}";
    pub const GOTO: &str = "\u{f027b}"; // md-format_list_numbered
    pub const SELECT_LINES: &str = "\u{f0485}";
    pub const COMMENT: &str = "\u{f0182}";
    pub const DUPLICATE: &str = "\u{f0191}";
    pub const UP: &str = "\u{f005d}";
    pub const DOWN: &str = "\u{f0045}";
    pub const SORT_AZ: &str = "\u{f05bd}";
    pub const SORT_ZA: &str = "\u{f05bf}";
    pub const SHORTEST: &str = "\u{f04bc}";
    pub const LONGEST: &str = "\u{f04bd}";
    pub const DEDUPE: &str = "\u{f0233}"; // md-filter_outline
    pub const REVERSE: &str = "\u{f04e2}"; // md-swap_vertical
    pub const SHUFFLE: &str = "\u{f049d}"; // md-shuffle
    pub const BOOKMARK: &str = "\u{f00c3}";
    pub const BOOKMARK_ADD: &str = "\u{f00c4}";
    pub const BOOKMARKS: &str = "\u{f0e16}";
    pub const BOOKMARK_OFF: &str = "\u{f09cf}";
    pub const NEXT: &str = "\u{f0140}"; // md-chevron_down
    pub const PREV: &str = "\u{f0143}"; // md-chevron_up
    pub const DELETE: &str = "\u{f09e7}";
    pub const MARKDOWN: &str = "\u{f0f5b}";
    pub const WRAP: &str = "\u{f05b6}";
    pub const LINE_NUMBERS: &str = "\u{f027b}";
    pub const HIGHLIGHT: &str = "\u{f0e31}";
    pub const PALETTE: &str = "\u{f0e0c}";
    pub const ZOOM_IN: &str = "\u{f06ed}";
    pub const ZOOM_OUT: &str = "\u{f06ec}";
    pub const ZOOM_RESET: &str = "\u{f120d}";
    pub const OPACITY: &str = "\u{f05cc}";
    pub const KEYBOARD: &str = "\u{f097b}";
    pub const LINES: &str = "\u{f0278}"; // md-format_line_spacing
    pub const APP: &str = "\u{f06d3}"; // md-feather
    pub const HOVER: &str = "\u{f0e79}"; // md-arrow_up_down
    pub const RECENT: &str = "\u{f02da}"; // md-history
    pub const CLEAR: &str = "\u{f0b9c}"; // md-notification_clear_all
}

const ROW_H: f32 = 30.0;
const MIN_W: f32 = 340.0;

fn row_rect(ui: &mut egui::Ui) -> (egui::Rect, egui::Response) {
    // Popups have unbounded width: rows are a fixed width (wider only if the menu already is).
    let w = ui.min_rect().width().max(MIN_W);
    ui.allocate_exact_size(Vec2::new(w, ROW_H), egui::Sense::click())
}

fn paint_row_base(ui: &egui::Ui, rect: egui::Rect, resp: &egui::Response, t: &Theme, icon: &str) -> Color32 {
    let p = ui.painter();
    let hovered = resp.hovered();
    if hovered {
        let r = CornerRadius::same(t.radius.clamp(0.0, 8.0) as u8);
        p.rect_filled(rect, r, blend(t.accent(), t.background(), 0.84));
        p.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 7.0), Vec2::new(3.0, ROW_H - 14.0)),
            CornerRadius::same(2),
            t.accent(),
        );
    }
    let icon_color = if hovered { t.accent() } else { t.subtle() };
    p.text(rect.left_center() + Vec2::new(16.0, 0.0), egui::Align2::CENTER_CENTER, icon, FontId::proportional(17.0), icon_color);
    if hovered { t.foreground() } else { blend(t.foreground(), t.background(), 0.08) }
}

/// Keyboard shortcut as little keycaps: Ctrl  Shift  S.
fn paint_keys(ui: &egui::Ui, right: egui::Pos2, shortcut: &str, t: &Theme, hovered: bool) {
    if shortcut.is_empty() {
        return;
    }
    let p = ui.painter();
    let font = FontId::monospace(11.0);
    let text_c = if hovered { t.foreground() } else { t.subtle() };
    let cap_fill = blend(t.foreground(), t.background(), 0.9);
    let cap_stroke = Stroke::new(1.0, blend(t.foreground(), t.background(), 0.78));
    let mut x = right.x;
    for key in shortcut.split('+').collect::<Vec<_>>().into_iter().rev() {
        let key = match key {
            "Up" => "↑",
            "Down" => "↓",
            k => k,
        };
        let g = p.layout_no_wrap(key.to_string(), font.clone(), text_c);
        let w = g.size().x + 10.0;
        let r = egui::Rect::from_min_size(egui::Pos2::new(x - w, right.y - 9.0), Vec2::new(w, 18.0));
        p.rect(r, CornerRadius::same(4), cap_fill, cap_stroke, egui::StrokeKind::Inside);
        p.galley(egui::Pos2::new(r.left() + 5.0, r.center().y - g.size().y / 2.0), g, text_c);
        x -= w + 4.0;
    }
}

/// A menu row: icon, label, shortcut keycaps. True when clicked.
pub fn item(ui: &mut egui::Ui, icon: &str, label: &str, shortcut: &str) -> bool {
    let t = theme();
    let (rect, resp) = row_rect(ui);
    let label_c = paint_row_base(ui, rect, &resp, &t, icon);
    ui.painter().text(rect.left_center() + Vec2::new(36.0, 0.0), egui::Align2::LEFT_CENTER, label, FontId::proportional(13.5), label_c);
    paint_keys(ui, rect.right_center() - Vec2::new(8.0, 0.0), shortcut, &t, resp.hovered());
    resp.clicked()
}

/// A recent file: its name, then its folder in quieter text. Hover shows the full path.
pub fn file_item(ui: &mut egui::Ui, icon: &str, name: &str, folder: &str, full: &str) -> bool {
    let t = theme();
    let (rect, resp) = row_rect(ui);
    let label_c = paint_row_base(ui, rect, &resp, &t, icon);
    let p = ui.painter();
    let font = FontId::proportional(13.5);
    let name_g = p.layout_no_wrap(name.to_string(), font, label_c);
    let name_w = name_g.size().x;
    let x0 = rect.left() + 36.0;
    p.galley(egui::Pos2::new(x0, rect.center().y - name_g.size().y / 2.0), name_g, label_c);
    // The folder fills what is left of the row, cut from the left so the end stays readable.
    let room = rect.right() - 10.0 - (x0 + name_w + 12.0);
    let folder_font = FontId::proportional(12.0);
    let mut shown = folder.to_string();
    while !shown.is_empty() && p.layout_no_wrap(shown.clone(), folder_font.clone(), t.subtle()).size().x > room {
        let rest: String = shown.chars().skip(if shown.starts_with('…') { 2 } else { 1 }).collect();
        shown = format!("…{rest}");
        if shown.chars().count() <= 2 {
            shown.clear();
        }
    }
    if !shown.is_empty() {
        p.text(rect.right_center() - Vec2::new(10.0, 0.0), egui::Align2::RIGHT_CENTER, shown, folder_font, t.subtle());
    }
    resp.on_hover_text(full).clicked()
}

/// A greyed line of text inside a menu (nothing to click).
pub fn note(ui: &mut egui::Ui, text: &str) {
    let t = theme();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.min_rect().width().max(MIN_W), 26.0), egui::Sense::hover());
    ui.painter().text(rect.left_center() + Vec2::new(36.0, 0.0), egui::Align2::LEFT_CENTER, text, FontId::proportional(12.5), t.subtle());
}

/// A setting with a toggle switch on the right. Clicking flips it; the menu stays open.
pub fn toggle(ui: &mut egui::Ui, icon: &str, value: &mut bool, label: &str, shortcut: &str) -> bool {
    let t = theme();
    let (rect, resp) = row_rect(ui);
    let label_c = paint_row_base(ui, rect, &resp, &t, icon);
    let p = ui.painter();
    p.text(rect.left_center() + Vec2::new(36.0, 0.0), egui::Align2::LEFT_CENTER, label, FontId::proportional(13.5), label_c);
    // Switch.
    let how_on = ui.ctx().animate_bool(resp.id.with("sw"), *value);
    let sw = egui::Rect::from_center_size(rect.right_center() - Vec2::new(24.0, 0.0), Vec2::new(30.0, 16.0));
    let track = blend(blend(t.foreground(), t.background(), 0.75), t.accent(), how_on);
    p.rect_filled(sw, CornerRadius::same(8), track);
    let knob_x = egui::lerp(sw.left() + 8.0..=sw.right() - 8.0, how_on);
    p.circle_filled(egui::Pos2::new(knob_x, sw.center().y), 6.0, if *value { t.accent_foreground() } else { t.background() });
    if !shortcut.is_empty() {
        paint_keys(ui, sw.left_center() - Vec2::new(10.0, 0.0), shortcut, &t, resp.hovered());
    }
    if resp.clicked() {
        *value = !*value;
        true
    } else {
        false
    }
}

/// A small heading inside a menu.
pub fn section(ui: &mut egui::Ui, title: &str) {
    let t = theme();
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.min_rect().width().max(MIN_W), 18.0), egui::Sense::hover());
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &title.to_uppercase(),
        0.0,
        egui::TextFormat { font_id: FontId::proportional(10.5), color: blend(t.accent(), t.subtle(), 0.35), extra_letter_spacing: 1.2, ..Default::default() },
    );
    let g = ui.painter().layout_job(job);
    ui.painter().galley(egui::Pos2::new(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, t.subtle());
}

pub fn sep(ui: &mut egui::Ui) {
    let t = theme();
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.min_rect().width().max(MIN_W), 1.0), egui::Sense::hover());
    ui.painter().hline(rect.x_range().shrink(8.0), rect.center().y, Stroke::new(1.0, blend(t.foreground(), t.background(), 0.86)));
    ui.add_space(3.0);
}

/// Menu look applied to the global style once per theme change.
pub fn style(s: &mut egui::Style, t: &Theme) {
    let r = CornerRadius::same((t.radius + 4.0).clamp(0.0, 12.0) as u8);
    s.visuals.menu_corner_radius = r;
    s.spacing.menu_margin = Margin::same(6);
    s.spacing.menu_spacing = 0.0;
    s.visuals.window_shadow = egui::epaint::Shadow { offset: [0, 10], blur: 28, spread: 0, color: Color32::from_black_alpha(110) };
    s.visuals.popup_shadow = s.visuals.window_shadow;
    s.visuals.window_stroke = Stroke::new(1.0, blend(t.foreground(), t.background(), 0.82));
}

/// Hover-to-open bookkeeping for the menu bar (the Qt app's "Open menus on hover").
#[derive(Default)]
pub struct HoverMenus {
    dwell: Option<(egui::Id, Instant)>,
    /// A menu opened by hovering, and when the pointer was last over its title or panel.
    opened: Option<(egui::Id, Instant)>,
}

impl App {
    /// A menu-bar title. Rest on it for 150 ms to open it; a hover-opened menu closes
    /// 400 ms after the pointer leaves both the title and the menu.
    pub(super) fn bar_menu(&mut self, ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let t = theme();
        let popup_open_before = egui::Popup::is_any_open(ui.ctx());
        let text = RichText::new(title).size(14.0);
        ui.add_space(8.0);
        let (resp, inner) = egui::containers::menu::MenuButton::from_button(egui::Button::new(text).frame(false).min_size(Vec2::new(0.0, 28.0)))
            .ui(ui, |ui| {
                content(self, ui);
            });
        let popup_id = egui::Popup::default_response_id(&resp);
        let open = inner.is_some();
        if open {
            ui.painter().hline(resp.rect.x_range().shrink(2.0), resp.rect.bottom() - 1.0, Stroke::new(2.0, t.accent()));
        }
        // Forced open for screenshots (SHOSAI_SHOT="menu:Lines").
        if self.shot_menu.as_deref() == Some(title) && !open {
            egui::Popup::open_id(ui.ctx(), popup_id);
        }
        if !self.settings.hover_menus {
            return;
        }
        let now = Instant::now();
        let moving = ui.input(|i| i.pointer.velocity().length() > 0.0 || i.pointer.delta().length() > 0.0);
        if resp.hovered() && !open && !popup_open_before {
            match self.hover_menus.dwell {
                Some((id, since)) if id == popup_id => {
                    if now.duration_since(since) >= Duration::from_millis(150) {
                        egui::Popup::open_id(ui.ctx(), popup_id);
                        self.hover_menus.opened = Some((popup_id, now));
                        self.hover_menus.dwell = None;
                    } else {
                        ui.ctx().request_repaint_after(Duration::from_millis(40));
                    }
                }
                _ => {
                    if moving || self.hover_menus.dwell.is_none() {
                        self.hover_menus.dwell = Some((popup_id, now));
                        ui.ctx().request_repaint_after(Duration::from_millis(160));
                    }
                }
            }
        } else if self.hover_menus.dwell.is_some_and(|(id, _)| id == popup_id) {
            self.hover_menus.dwell = None;
        }
        if let Some((id, last)) = self.hover_menus.opened {
            if id == popup_id {
                if !open && now.duration_since(last) > Duration::from_millis(50) {
                    self.hover_menus.opened = None;
                } else if let Some(inner) = &inner {
                    let pointer = ui.input(|i| i.pointer.hover_pos());
                    let inside = pointer.is_some_and(|p| resp.rect.expand(4.0).contains(p) || inner.response.rect.expand(8.0).contains(p));
                    if inside {
                        self.hover_menus.opened = Some((id, now));
                    } else if now.duration_since(last) > Duration::from_millis(400) {
                        egui::Popup::close_id(ui.ctx(), popup_id);
                        self.hover_menus.opened = None;
                    } else {
                        ui.ctx().request_repaint_after(Duration::from_millis(60));
                    }
                }
            }
        }
    }
}
