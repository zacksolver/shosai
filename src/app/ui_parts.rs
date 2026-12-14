//! The panels of the window. Colours come only from the Omarchy theme.

use super::*;
use super::menu::{self, icon};

/// A crisp × drawn with two strokes (font glyphs for it are tiny or missing).
fn draw_x(painter: &egui::Painter, center: egui::Pos2, half: f32, color: Color32) {
    let st = Stroke::new(1.6, color);
    painter.line_segment([center + Vec2::new(-half, -half), center + Vec2::new(half, half)], st);
    painter.line_segment([center + Vec2::new(-half, half), center + Vec2::new(half, -half)], st);
}

impl App {
    pub(super) fn menu_bar(&mut self, root: &mut egui::Ui) {
        
        let large = matches!(self.tabs[self.current].kind, TabKind::Large(_));
        let fill = self.panel_fill(0.06);
        egui::Panel::top("menu")
            .exact_size(40.0)
            .frame(Frame::new().fill(fill).inner_margin(Margin::symmetric(10, 4)))
            .show(root, |ui| {
                ui.horizontal_centered(|ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        // App mark.
                        let t = self.theme.theme.clone();
                        ui.label(RichText::new(icon::APP).size(18.0).color(t.accent()));
                        ui.add_space(4.0);
                        self.bar_menu(ui, "File", |this, ui| {
                            menu::section(ui, "Document");
                            if menu::item(ui, icon::NEW, "New", "Ctrl+N") { this.new_file(); ui.close(); }
                            if menu::item(ui, icon::OPEN, "Open…", "Ctrl+O") { this.open_dialog(); ui.close(); }
                            if !large {
                                if menu::item(ui, icon::SAVE, "Save", "Ctrl+S") { this.save_current(); ui.close(); }
                                if menu::item(ui, icon::SAVE_AS, "Save as…", "Ctrl+Shift+S") { this.save_as(); ui.close(); }
                            }
                            if menu::item(ui, icon::RENAME, "Rename file…", "Ctrl+R") { this.start_rename(); ui.close(); }
                            menu::section(ui, "Recent files");
                            if this.settings.recent.is_empty() {
                                menu::note(ui, "Files you open show up here.");
                            }
                            let mut pick = None;
                            for p in &this.settings.recent {
                                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                let folder = p.parent().map(|d| tilde(d)).unwrap_or_default();
                                if menu::file_item(ui, icon::RECENT, &name, &folder, &p.display().to_string()) {
                                    pick = Some(p.clone());
                                }
                            }
                            if let Some(p) = pick { this.open_path(&p, false); ui.close(); }
                            if !this.settings.recent.is_empty() && menu::item(ui, icon::CLEAR, "Clear recent files", "") {
                                this.settings.recent.clear();
                                ui.close();
                            }
                            menu::section(ui, "Saving");
                            menu::toggle(ui, icon::AUTOSAVE, &mut this.settings.auto_save, "Auto save", "");
                            menu::sep(ui);
                            if menu::item(ui, icon::QUIT, "Quit", "Ctrl+Q") { this.continue_quit(); ui.close(); }
                        });
                        if !large {
                            self.bar_menu(ui, "Edit", |this, ui| {
                                let i = this.current;
                                let mut act: Option<&str> = None;
                                menu::section(ui, "History");
                                if menu::item(ui, icon::UNDO, "Undo", "Ctrl+Z") { act = Some("undo"); }
                                if menu::item(ui, icon::REDO, "Redo", "Ctrl+Y") { act = Some("redo"); }
                                menu::section(ui, "Clipboard");
                                if menu::item(ui, icon::CUT, "Cut", "Ctrl+X") { act = Some("cut"); }
                                if menu::item(ui, icon::COPY, "Copy", "Ctrl+C") { act = Some("copy"); }
                                if menu::item(ui, icon::PASTE, "Paste", "Ctrl+V") { act = Some("paste"); }
                                if menu::item(ui, icon::SELECT_ALL, "Select all", "Ctrl+A") { act = Some("all"); }
                                menu::section(ui, "Search and jump");
                                if menu::item(ui, icon::FIND, "Find", "Ctrl+F") { this.open_find(false); ui.close(); }
                                if menu::item(ui, icon::REPLACE, "Find and replace", "Ctrl+H") { this.open_find(true); ui.close(); }
                                if menu::item(ui, icon::GOTO, "Go to line…", "Ctrl+G") { this.dialog = Dialog::GoToLine(String::new()); ui.close(); }
                                if menu::item(ui, icon::SELECT_LINES, "Select lines…", "Ctrl+Shift+G") { this.dialog = Dialog::SelectLines(String::new(), String::new()); ui.close(); }
                                menu::section(ui, "Lines");
                                if menu::item(ui, icon::COMMENT, "Toggle comment", "Ctrl+/") { act = Some("comment"); }
                                if menu::item(ui, icon::DUPLICATE, "Duplicate line", "Ctrl+D") { act = Some("dup"); }
                                if menu::item(ui, icon::UP, "Move line up", "Alt+Up") { act = Some("up"); }
                                if menu::item(ui, icon::DOWN, "Move line down", "Alt+Down") { act = Some("down"); }
                                if let Some(a) = act {
                                    this.edit_action(ui.ctx(), i, a);
                                    ui.close();
                                }
                            });
                        }
                        self.bar_menu(ui, "Lines", |this, ui| this.lines_menu(ui));
                        self.bar_menu(ui, "View", |this, ui| {
                            let md = matches!(&this.tabs[this.current].kind, TabKind::Edit(e) if e.language == "markdown");
                            if md { menu::section(ui, "Markdown"); }
                            if md && menu::item(ui, icon::MARKDOWN, "Markdown source / preview", "Ctrl+E") { this.toggle_preview(); ui.close(); }
                            menu::section(ui, "Editor");
                            menu::toggle(ui, icon::WRAP, &mut this.settings.wrap, "Word wrap", "Alt+Z");
                            menu::toggle(ui, icon::LINE_NUMBERS, &mut this.settings.line_numbers, "Line numbers", "");
                            menu::toggle(ui, icon::HIGHLIGHT, &mut this.settings.highlight_line, "Highlight current line", "");
                            menu::toggle(ui, icon::PALETTE, &mut this.settings.vivid, "Vivid syntax colours", "");
                            menu::section(ui, "Zoom");
                            if menu::item(ui, icon::ZOOM_IN, "Zoom in", "Ctrl+=") { this.zoom(1.0); }
                            if menu::item(ui, icon::ZOOM_OUT, "Zoom out", "Ctrl+-") { this.zoom(-1.0); }
                            if menu::item(ui, icon::ZOOM_RESET, "Reset zoom", "Ctrl+0") { this.settings.font_size = 14.0; }
                        });
                        self.bar_menu(ui, "Window", |this, ui| {
                            menu::section(ui, "Window");
                            if menu::item(ui, icon::OPACITY, "Background transparency…", "") { this.dialog = Dialog::Opacity; ui.close(); }
                            if menu::item(ui, icon::KEYBOARD, "Keyboard shortcuts", "F1") { this.dialog = Dialog::Help; ui.close(); }
                            menu::toggle(ui, icon::HOVER, &mut this.settings.hover_menus, "Open menus on hover", "");
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let t = &self.theme.theme;
                        let (crect, close) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                        let close = close.on_hover_text("Close Shosai (Ctrl+Q)");
                        if close.hovered() {
                            ui.painter().rect_filled(crect, CornerRadius::same(4), t.danger().gamma_multiply(0.5));
                        }
                        draw_x(ui.painter(), crect.center(), 5.5, t.foreground());
                        if close.clicked() {
                            self.continue_quit();
                        }
                        let tab = &mut self.tabs[self.current];
                        match &mut tab.kind {
                            TabKind::Edit(e) if e.language == "markdown" => {
                                let accent = self.theme.theme.accent();
                                for (label, on) in [("Preview", true), ("Source", false)] {
                                    let selected = e.preview == on;
                                    let text = if selected { RichText::new(label).color(accent).strong() } else { RichText::new(label) };
                                    if ui.add(egui::Button::new(text).frame(selected)).clicked() {
                                        e.preview = on;
                                        self.settings.md_preview = on;
                                    }
                                }
                            }
                            TabKind::Large(l) => {
                                ui.label(RichText::new(l.details()).color(self.theme.theme.subtle()));
                            }
                            _ => {}
                        }
                    });
                });
            });
    }

    fn lines_menu(&mut self, ui: &mut egui::Ui) {
        let large = matches!(self.tabs[self.current].kind, TabKind::Large(_));
        let ops = [
            (Operation::SortAz, icon::SORT_AZ, "Sort A→Z", "Ctrl+Shift+A"),
            (Operation::SortZa, icon::SORT_ZA, "Sort Z→A", "Ctrl+Shift+E"),
            (Operation::ShortestFirst, icon::SHORTEST, "Shortest first", "Ctrl+Shift+L"),
            (Operation::LongestFirst, icon::LONGEST, "Longest first", "Ctrl+Shift+K"),
            (Operation::RemoveDuplicates, icon::DEDUPE, "Remove duplicates", "Ctrl+Shift+D"),
        ];
        menu::section(ui, "Sort and clean");
        for (op, ic, label, key) in ops {
            if menu::item(ui, ic, label, key) { self.line_tool(op); ui.close(); }
        }
        if !large && menu::item(ui, icon::REVERSE, "Reverse", "") { self.line_tool(Operation::Reverse); ui.close(); }
        if !large && menu::item(ui, icon::SHUFFLE, "Shuffle lines", "Ctrl+Shift+R") { self.line_tool(Operation::Shuffle); ui.close(); }
        menu::section(ui, "Bookmarks");
        if menu::item(ui, icon::BOOKMARK, "Bookmark line", "Ctrl+B") { self.bookmark_line(); ui.close(); }
        if menu::item(ui, icon::BOOKMARK_ADD, "Bookmark all matches", "Ctrl+Shift+B") { self.bookmark_all(); ui.close(); }
        if !large {
            if menu::item(ui, icon::NEXT, "Next bookmark", "F2") { self.jump_bookmark(true); ui.close(); }
            if menu::item(ui, icon::PREV, "Previous bookmark", "Shift+F2") { self.jump_bookmark(false); ui.close(); }
        }
        menu::section(ui, "Bookmarked lines");
        if !large {
            if menu::item(ui, icon::DELETE, "Remove bookmarked lines", "") { self.bookmark_action("remove"); ui.close(); }
            if menu::item(ui, icon::BOOKMARKS, "Keep only bookmarked lines", "") { self.bookmark_action("keep"); ui.close(); }
        }
        if menu::item(ui, icon::CUT, "Cut bookmarked lines", "Ctrl+Shift+X") { self.cut_bookmarked(); ui.close(); }
        if menu::item(ui, icon::COPY, "Copy bookmarked lines", "") { self.bookmark_action("copy"); ui.close(); }
        if menu::item(ui, icon::BOOKMARK_OFF, "Clear bookmarks", "") { self.bookmark_action("clear"); ui.close(); }
    }

    fn bookmark_action(&mut self, what: &str) {
        let i = self.current;
        match &mut self.tabs[i].kind {
            TabKind::Edit(e) => match what {
                "remove" | "keep" => {
                    let n = crate::editops::remove_bookmarked(&mut e.buf, what == "remove");
                    self.say(format!("Removed {} lines. Ctrl+Z brings them back.", group(n as u64)));
                }
                "copy" => {
                    let t = crate::editops::bookmarked_text(&e.buf);
                    let n = e.buf.bookmarks.len();
                    self.copy_to_clipboard(t);
                    self.say(format!("Copied {} bookmarked lines.", group(n as u64)));
                }
                "clear" => {
                    e.buf.bookmarks.clear();
                    self.say("Cleared the bookmarks.");
                }
                _ => {}
            },
            TabKind::Large(l) => match what {
                "copy" => match l.copy_marked() {
                    Ok((text, msg)) => {
                        if let Some(t) = text {
                            self.copy_to_clipboard(t);
                        }
                        self.say(msg);
                    }
                    Err(m) => self.fail(m),
                },
                "clear" => {
                    l.clear_marks();
                    self.say("Cleared the marks.");
                }
                _ => {}
            },
        }
    }

    fn edit_action(&mut self, ctx: &egui::Context, i: usize, what: &str) {
        let lang;
        let TabKind::Edit(e) = &mut self.tabs[i].kind else { return };
        lang = e.language.clone();
        let mut copy = None;
        let mut said = None;
        match what {
            "undo" => { e.buf.undo(); }
            "redo" => { e.buf.redo(); }
            "cut" => {
                said = Some(crate::editops::copy_summary(&e.buf, "Cut"));
                copy = Some(crate::editops::cut(&mut e.buf));
            }
            "copy" => {
                said = Some(crate::editops::copy_summary(&e.buf, "Copied"));
                copy = Some(crate::editops::copy_text(&e.buf));
            }
            "paste" => {
                // egui only hands the clipboard over as a paste event; ask the editor to paste.
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            }
            "all" => { let n = e.buf.len_chars(); e.buf.select(0, n); }
            "comment" => {
                if crate::editops::toggle_comment(&mut e.buf, highlight::line_comment(&lang)).is_err() {
                    let m = format!("{} has no line comments.", highlight::display_name(&lang));
                    self.fail(m);
                }
            }
            "dup" => crate::editops::duplicate_lines(&mut e.buf),
            "up" => crate::editops::move_lines(&mut e.buf, true),
            "down" => crate::editops::move_lines(&mut e.buf, false),
            _ => {}
        }
        if let TabKind::Edit(e) = &mut self.tabs[i].kind {
            editor::reveal(&mut e.view);
        }
        if let Some(t) = copy {
            self.copy_to_clipboard(t);
        }
        if let Some(m) = said {
            self.say(m);
        }
    }

    pub(super) fn tab_row(&mut self, root: &mut egui::Ui) {
        
        let fill = self.panel_fill(0.03);
        let t = self.theme.theme.clone();
        egui::Panel::top("tabs")
            .exact_size(34.0)
            .frame(Frame::new().fill(fill).inner_margin(Margin::symmetric(8, 3)))
            .show(root, |ui| {
                let mut select = None;
                let mut close = None;
                let mut rename = None;
                egui::ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let avail = ui.available_width();
                        let w = (avail / self.tabs.len() as f32 - 6.0).clamp(96.0, 240.0);
                        for (i, tab) in self.tabs.iter().enumerate() {
                            let selected = i == self.current;
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 27.0), egui::Sense::click());
                            let bg = if selected { blend(t.accent(), t.background(), 0.82) } else if resp.hovered() { t.lighter_background() } else { Color32::TRANSPARENT };
                            ui.painter().rect_filled(rect, CornerRadius::same(t.radius.min(6.0) as u8), bg);
                            if selected {
                                ui.painter().hline(rect.x_range().shrink(6.0), rect.bottom() - 1.0, Stroke::new(2.0, t.accent()));
                            }
                            let dot_c = rect.left_center() + Vec2::new(11.0, 0.0);
                            if tab.modified() {
                                ui.painter().circle_filled(dot_c, 4.0, t.accent());
                            } else {
                                ui.painter().circle_stroke(dot_c, 3.5, Stroke::new(1.0, t.subtle()));
                            }
                            let close_rect = egui::Rect::from_center_size(rect.right_center() - Vec2::new(13.0, 0.0), Vec2::splat(18.0));
                            let name = elide_middle(&tab.name(), ((w - 52.0) / 8.3) as usize);
                            let color = if selected { t.foreground() } else { t.subtle() };
                            ui.painter().text(rect.left_center() + Vec2::new(22.0, 0.0), egui::Align2::LEFT_CENTER, name, FontId::proportional(13.5), color);
                            let over_close = ui.rect_contains_pointer(close_rect);
                            if resp.hovered() || selected {
                                if over_close {
                                    ui.painter().rect_filled(close_rect, CornerRadius::same(4), t.danger().gamma_multiply(0.4));
                                }
                                draw_x(ui.painter(), close_rect.center(), 4.0, color);
                            }
                            if resp.clicked() {
                                if over_close { close = Some(i); } else { select = Some(i); }
                            }
                            if resp.middle_clicked() {
                                close = Some(i);
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Rename file…").clicked() { rename = Some(i); ui.close(); }
                                if ui.button("Close tab").clicked() { close = Some(i); ui.close(); }
                            });
                            if let Some(p) = &tab.path {
                                resp.on_hover_text(p.display().to_string());
                            }
                        }
                        if ui.add(egui::Button::new(RichText::new("+").size(20.0)).frame(false)).on_hover_text("New file in this folder (Ctrl+T)").clicked() {
                            self.new_file();
                        }
                    });
                });
                if let Some(i) = select { self.current = i; self.find.key = None; }
                if let Some(i) = rename { self.current = i; self.start_rename(); }
                if let Some(i) = close { self.close_tab(i); }
            });
    }

    /// A slim strip under the tabs with the selected tab's full path. Click copies it.
    pub(super) fn path_bar(&mut self, root: &mut egui::Ui) {
        let fill = self.panel_fill(0.03);
        let t = self.theme.theme.clone();
        let path = self.tabs[self.current].path.clone();
        egui::Panel::top("path")
            .exact_size(24.0)
            .frame(Frame::new().fill(fill).inner_margin(Margin { left: 14, right: 14, top: 0, bottom: 2 }))
            .show(root, |ui| {
                let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click());
                let p = ui.painter();
                let y = rect.center().y;
                p.text(egui::Pos2::new(rect.left() + 6.0, y), egui::Align2::CENTER_CENTER, menu::icon::OPEN, FontId::proportional(13.0), t.accent());
                let font = FontId::proportional(12.5);
                let x0 = rect.left() + 20.0;
                let Some(path) = path else {
                    p.text(egui::Pos2::new(x0, y), egui::Align2::LEFT_CENTER, "Untitled, not saved to a file yet", font, t.subtle());
                    return;
                };
                // Folder in quiet text, file name in full colour; a long folder is cut from the left.
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let folder = path.parent().map(|d| format!("{}/", tilde(d).trim_end_matches('/'))).unwrap_or_default();
                let hovered = resp.hovered();
                let name_c = if hovered { t.accent() } else { t.foreground() };
                let name_g = p.layout_no_wrap(name, font.clone(), name_c);
                let room = (rect.width() - 20.0 - name_g.size().x).max(0.0);
                let mut shown = folder;
                while !shown.is_empty() && p.layout_no_wrap(shown.clone(), font.clone(), t.subtle()).size().x > room {
                    let rest: String = shown.chars().skip(if shown.starts_with('…') { 2 } else { 1 }).collect();
                    shown = if rest.is_empty() { String::new() } else { format!("…{rest}") };
                }
                let folder_g = p.layout_no_wrap(shown, font, t.subtle());
                let fw = folder_g.size().x;
                p.galley(egui::Pos2::new(x0, y - folder_g.size().y / 2.0), folder_g, t.subtle());
                p.galley(egui::Pos2::new(x0 + fw, y - name_g.size().y / 2.0), name_g, name_c);
                let full = path.display().to_string();
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &full));
                if resp.on_hover_text(format!("{full}\nClick to copy the path")).clicked() {
                    self.pending_copy = Some(full);
                    self.say(format!("Copied the path of {}", self.tabs[self.current].name()));
                }
            });
    }

    pub(super) fn status_bar(&mut self, root: &mut egui::Ui) {
        
        let fill = self.panel_fill(0.06);
        let t = self.theme.theme.clone();
        egui::Panel::bottom("status")
            .exact_size(30.0)
            .frame(Frame::new().fill(fill).inner_margin(Margin::symmetric(12, 3)))
            .show(root, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 18.0;
                    ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
                    let subtle = t.subtle();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let i = self.current;
                        let zoom = self.settings.font_size;
                        if (zoom - 14.0).abs() > 0.1 && ui.add(egui::Label::new(RichText::new(format!("{:.0}%", zoom / 14.0 * 100.0)).color(subtle)).sense(egui::Sense::click())).on_hover_text("Reset zoom").clicked() {
                            self.settings.font_size = 14.0;
                        }
                        match &mut self.tabs[i].kind {
                            TabKind::Edit(e) => {
                                ui.label(RichText::new(format!("{} · {}", e.format.encoding_name(), e.format.line_ending_name())).color(subtle));
                                ui.label(RichText::new(crate::editops::indent_label(&e.view.indent_unit)).color(subtle));
                                let mut new_lang = None;
                                ui.menu_button(RichText::new(highlight::display_name(&e.language)).color(subtle), |ui| {
                                    egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                                        for (id, name) in highlight::language_list() {
                                            if ui.selectable_label(e.language == *id, *name).clicked() {
                                                new_lang = Some(*id);
                                                ui.close();
                                            }
                                        }
                                    });
                                });
                                if let Some(l) = new_lang {
                                    e.language = l.into();
                                    e.view.set_language(l);
                                }
                                // With a selection, its size takes the place of the file's line count.
                                let sel = e.buf.selection().len();
                                let total = format!("{} lines in the file", group(e.buf.len_lines() as u64));
                                if sel > 0 {
                                    let lines = e.buf.selected_lines();
                                    let n = lines.end - lines.start;
                                    let text = if n > 1 { format!("Sel {} lines", group(n as u64)) } else { format!("Sel {}", group(sel as u64)) };
                                    ui.label(RichText::new(text).color(t.foreground())).on_hover_text(format!(
                                        "Lines {} to {} selected, {} characters\n{total}",
                                        group(lines.start as u64 + 1),
                                        group(lines.end as u64),
                                        group(sel as u64)
                                    ));
                                } else {
                                    ui.label(RichText::new(format!("{} lines", group(e.buf.len_lines() as u64))).color(subtle));
                                }
                                let line = e.buf.line_of(e.buf.cursor);
                                let col = e.buf.cursor - e.buf.line_start(line) + 1;
                                if ui.add(egui::Label::new(RichText::new(format!("Ln {}, Col {}", group(line as u64 + 1), col)).color(subtle)).sense(egui::Sense::click())).on_hover_text("Go to line (Ctrl+G)").clicked() {
                                    self.dialog = Dialog::GoToLine(String::new());
                                }
                            }
                            TabKind::Large(l) => {
                                let n = l.mark_count();
                                if n > 0 {
                                    if ui.small_button("Clear marks").clicked() { l.clear_marks(); }
                                    if ui.small_button("Cut marked").clicked() { self.dialog = Dialog::ConfirmCutMarked; }
                                    if ui.small_button("Copy marked").clicked() {
                                        match l.copy_marked() {
                                            Ok((text, msg)) => {
                                                if let Some(t) = text { self.pending_copy = Some(t); }
                                                self.status = msg;
                                            }
                                            Err(m) => self.error = Some(m),
                                        }
                                    }
                                    ui.label(RichText::new(format!("{} marked", group(n as u64))).color(subtle));
                                }
                                ui.label(RichText::new(format!("{} lines", group(l.line_count()))).color(subtle));
                            }
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            if let Some(err) = &self.error {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(9.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(2), t.danger());
                                ui.add(egui::Label::new(RichText::new(err).color(t.danger()).strong()).truncate());
                            } else {
                                ui.add(egui::Label::new(RichText::new(&self.status).color(subtle)).truncate());
                            }
                        });
                    });
                });
            });
    }

    pub(super) fn find_bar(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        if !self.find.open {
            return;
        }
        let large = matches!(self.tabs[self.current].kind, TabKind::Large(_));
        self.refresh_find(false);
        if self.find.changed_at.is_some() && self.find.key.is_none() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let fill = self.panel_fill(0.04);
        let t = self.theme.theme.clone();
        let h = if self.find.replace_open && !large { 70.0 } else { 38.0 };
        egui::Panel::top("find")
            .exact_size(h)
            .frame(Frame::new().fill(fill).inner_margin(Margin::symmetric(10, 5)))
            .show(root, |ui| {
                ui.horizontal(|ui| {
                    let field_w = (ui.available_width() * 0.32).clamp(160.0, 360.0);
                    let r = ui.add(egui::TextEdit::singleline(&mut self.find.needle).hint_text("Find").desired_width(field_w));
                    if self.find.focus {
                        r.request_focus();
                        self.find.focus = false;
                    }
                    if r.changed() {
                        self.find.changed_at = Some(Instant::now());
                        self.find.key = None;
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        if large {
                            self.large_search();
                        } else {
                            let back = ui.input(|i| i.modifiers.shift);
                            self.find_step(!back);
                        }
                        r.request_focus();
                    }
                    if r.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.find.open = false;
                    }
                    if !large {
                        if ui.button("<").on_hover_text("Previous match (Shift+F3)").clicked() { self.find_step(false); }
                        if ui.button(">").on_hover_text("Next match (F3)").clicked() { self.find_step(true); }
                    }
                    let accent = t.accent();
                    let toggle = |ui: &mut egui::Ui, on: &mut bool, label: &str, tip: &str| -> bool {
                        let text = if *on { RichText::new(label).color(accent).strong() } else { RichText::new(label) };
                        let r = ui.add(egui::Button::new(text).selected(*on)).on_hover_text(tip);
                        if r.clicked() { *on = !*on; true } else { false }
                    };
                    if toggle(ui, &mut self.find.case, "Aa", "Match case") { self.find.key = None; }
                    if toggle(ui, &mut self.find.whole, "ab|", "Whole words") { self.find.key = None; }
                    if ui.button("Mark all").on_hover_text("Bookmark every line with a match (Ctrl+Shift+B)").clicked() { self.bookmark_all(); }
                    if large {
                        if ui.button("Find").on_hover_text("F3").clicked() { self.large_search(); }
                        if let TabKind::Large(l) = &mut self.tabs[self.current].kind {
                            if ui.button(if l.results_open { "Hide results" } else { "Results" }).clicked() { l.results_open = !l.results_open; }
                            ui.label(RichText::new(l.match_summary()).color(t.subtle()));
                        }
                    } else {
                        if ui.button(if self.find.replace_open { "Hide replace" } else { "Replace" }).clicked() {
                            self.find.replace_open = !self.find.replace_open;
                        }
                        let n = self.find.matches.len();
                        let label = if self.find.needle.is_empty() {
                            String::new()
                        } else if n == 0 {
                            "No matches".into()
                        } else {
                            format!("{} / {}{}", self.find.current.map(|c| c + 1).unwrap_or(0), group(n as u64), if n >= FIND_LIMIT { "+" } else { "" })
                        };
                        let color = if n == 0 && !self.find.needle.is_empty() { t.danger() } else { t.subtle() };
                        ui.label(RichText::new(label).color(color));
                    }
                });
                if self.find.replace_open && !large {
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.find.replacement).hint_text("Replace with…").desired_width((ui.available_width() * 0.32).clamp(160.0, 360.0)));
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            self.replace_one();
                            r.request_focus();
                        }
                        if ui.button("Replace").clicked() { self.replace_one(); }
                        if ui.button("Replace all").clicked() { self.replace_all(); }
                    });
                }
            });
    }

    pub(super) fn bookmark_bar(&mut self, root: &mut egui::Ui) {
        
        let n = match &self.tabs[self.current].kind {
            TabKind::Edit(e) => e.buf.bookmarks.len(),
            _ => 0,
        };
        if n == 0 {
            return;
        }
        let fill = self.panel_fill(0.04);
        egui::Panel::bottom("bookmarks")
            .exact_size(32.0)
            .frame(Frame::new().fill(fill).inner_margin(Margin::symmetric(12, 3)))
            .show(root, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.label(RichText::new(format!("{} bookmarked", group(n as u64))).color(self.theme.theme.accent()).strong());
                    if ui.button("Remove lines").clicked() { self.bookmark_action("remove"); }
                    if ui.button("Keep only these").clicked() { self.bookmark_action("keep"); }
                    if ui.button("Cut").clicked() { self.cut_bookmarked(); }
                    if ui.button("Copy").clicked() { self.bookmark_action("copy"); }
                    if ui.button("Clear").clicked() { self.bookmark_action("clear"); }
                });
            });
    }

    pub(super) fn central(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        let fill = self.panel_fill(0.0);
        let theme = self.theme.theme.clone();
        let opts = editor::Options {
            font_size: self.settings.font_size,
            wrap: self.settings.wrap,
            line_numbers: self.settings.line_numbers,
            highlight_line: self.settings.highlight_line,
            vivid: self.settings.vivid,
        };
        let modal_open = !matches!(self.dialog, Dialog::None);
        let mut out = None;
        let mut open_link: Option<PathBuf> = None;
        let mut large_msg: Option<Result<String, String>> = None;
        egui::CentralPanel::default().frame(Frame::new().fill(fill)).show(root, |ui| {
            let i = self.current;
            let id = self.tabs[i].id;
            let folder = self.tabs[i].path.as_ref().and_then(|p| p.parent().map(|p| p.to_path_buf()));
            match &mut self.tabs[i].kind {
                TabKind::Edit(e) if e.preview && e.language == "markdown" => {
                    // Rebuild the preview text a moment after edits (longer for long documents).
                    if e.md_text.0 != e.buf.version {
                        let wait = if e.buf.len_chars() > 300_000 { 1200 } else { 200 };
                        let due = e.md_dirty_at.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(wait) || e.md_text.0 == u64::MAX;
                        if due {
                            e.md_text = (e.buf.version, e.buf.text());
                            e.md_dirty_at = None;
                        } else {
                            ui.ctx().request_repaint_after(Duration::from_millis(100));
                        }
                    }
                    egui::ScrollArea::vertical().id_salt(("md", id)).auto_shrink(false).show(ui, |ui| {
                        let w = ui.available_width().min(860.0);
                        let pad = ((ui.available_width() - w) / 2.0).max(16.0);
                        Frame::new().inner_margin(Margin { left: pad as i8, right: 16, top: 16, bottom: 32 }).show(ui, |ui| {
                            ui.set_max_width(w);
                            let md_style = |ui: &mut egui::Ui| {
                                ui.style_mut().visuals.override_text_color = Some(theme.foreground());
                            };
                            md_style(ui);
                            egui_commonmark::CommonMarkViewer::new().max_image_width(Some(w as usize)).show(ui, &mut e.md_cache, &e.md_text.1);
                        });
                    });
                    // Links: relative text files open in a tab, others in the browser.
                    let cmds = ui.ctx().output_mut(|o| std::mem::take(&mut o.commands));
                    let mut keep = Vec::new();
                    for c in cmds {
                        if let egui::OutputCommand::OpenUrl(u) = &c {
                            let url = u.url.clone();
                            if !url.contains("://") && !url.starts_with('#') && !url.starts_with("mailto:") {
                                if let Some(f) = &folder {
                                    let p = f.join(url.split('#').next().unwrap_or(""));
                                    let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                                    if matches!(ext.as_str(), "md" | "markdown" | "txt") {
                                        open_link = Some(p);
                                        continue;
                                    }
                                    let _ = std::process::Command::new("xdg-open").arg(&p).spawn();
                                    continue;
                                }
                            }
                            if url.starts_with('#') {
                                continue;
                            }
                        }
                        keep.push(c);
                    }
                    ui.ctx().output_mut(|o| o.commands.extend(keep));
                }
                TabKind::Edit(e) => {
                    let matches = if self.find.open { &self.find.matches[..] } else { &[] };
                    if e.buf.len_chars() == 0 && e.buf.len_lines() == 1 {
                        let r = ui.available_rect_before_wrap();
                        ui.painter().text(
                            r.center(),
                            egui::Align2::CENTER_CENTER,
                            "Start typing, or drop a file here. Ctrl+O opens a file, F1 lists every shortcut.",
                            FontId::proportional(14.0),
                            theme.subtle(),
                        );
                    }
                    let ed_id = egui::Id::NULL.with(("editor", id));
                    if !modal_open && !self.find.open && ctx.memory(|m| m.focused().is_none()) {
                        ctx.memory_mut(|m| m.request_focus(ed_id));
                    }
                    let o = editor::show(ui, ed_id, &mut e.buf, &mut e.view, opts, &theme, matches, self.find.current, false, true);
                    if o.context_menu {
                        ui.ctx().memory_mut(|m| m.request_focus(ed_id));
                    }
                    out = Some(o);
                }
                TabKind::Large(l) => {
                    large_msg = l.ui(ui, &theme, opts);
                }
            }
        });
        if let Some(p) = open_link {
            self.open_path(&p, false);
        }
        if let Some(m) = large_msg {
            match m {
                Ok(s) => self.say(s),
                Err(s) => self.fail(s),
            }
        }
        if let Some(o) = out {
            if let Some(s) = o.status {
                self.say(s);
            }
            if let Some(e) = o.error {
                self.fail(e);
            }
            if o.changed {
                self.error = None;
                if let TabKind::Edit(e) = &mut self.tabs[self.current].kind {
                    e.last_edit = Some(Instant::now());
                }
            }
            if o.context_menu {
                self.context_menu_open = true;
            }
        }
        if self.context_menu_open {
            self.editor_context_menu(ctx);
        }
    }

    fn editor_context_menu(&mut self, ctx: &egui::Context) {
        let pos = *self.context_menu_pos.get_or_insert_with(|| ctx.input(|i| i.pointer.hover_pos()).unwrap_or_default());
        let mut close = false;
        let r = egui::Area::new(egui::Id::NULL.with("editor-ctx")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
            Frame::menu(ui.style()).fill(self.theme.theme.background()).show(ui, |ui| {
                let i = self.current;
                let mut act = None;
                if menu::item(ui, icon::UNDO, "Undo", "Ctrl+Z") { act = Some("undo"); }
                if menu::item(ui, icon::REDO, "Redo", "Ctrl+Y") { act = Some("redo"); }
                menu::sep(ui);
                if menu::item(ui, icon::CUT, "Cut", "Ctrl+X") { act = Some("cut"); }
                if menu::item(ui, icon::COPY, "Copy", "Ctrl+C") { act = Some("copy"); }
                if menu::item(ui, icon::PASTE, "Paste", "Ctrl+V") { act = Some("paste"); }
                if menu::item(ui, icon::SELECT_ALL, "Select all", "Ctrl+A") { act = Some("all"); }
                menu::sep(ui);
                if menu::item(ui, icon::COMMENT, "Toggle comment", "Ctrl+/") { act = Some("comment"); }
                ui.menu_button(RichText::new(format!("{}   Lines", icon::LINES)).size(13.5), |ui| self.lines_menu(ui));
                if let Some(a) = act {
                    self.edit_action(ui.ctx(), i, a);
                    close = true;
                }
            });
        });
        let clicked_outside = ctx.input(|i| i.pointer.any_pressed()) && !r.response.contains_pointer() 
            || ctx.input(|i| i.pointer.any_pressed()) && !r.response.rect.contains(ctx.input(|i| i.pointer.interact_pos()).unwrap_or_default()) && !ctx.input(|i| i.pointer.secondary_pressed());
        if close || ctx.input(|i| i.key_pressed(Key::Escape)) || (clicked_outside && self.context_menu_frames > 1) {
            self.context_menu_open = false;
            self.context_menu_pos = None;
            self.context_menu_frames = 0;
        } else {
            self.context_menu_frames += 1;
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &egui::Context) {
        let t = self.theme.theme.clone();
        let mut dialog = std::mem::replace(&mut self.dialog, Dialog::None);
        let mut keep = true;
        let modal = |id: &str| egui::Modal::new(egui::Id::NULL.with(id)).frame(Frame::popup(&ctx.global_style()).fill(t.background()).inner_margin(Margin::same(18)));
        match &mut dialog {
            Dialog::None => keep = false,
            Dialog::GoToLine(text) => {
                modal("goto").show(ctx, |ui| {
                    ui.heading("Go to line");
                    let r = ui.add(egui::TextEdit::singleline(text).hint_text("Line number").desired_width(220.0));
                    focus_once(&r);
                    let from = self.tabs[self.current].edit().map(|e| editor::range_start_line(&e.buf, &e.view) + 1);
                    if let Some(from) = from {
                        ui.label(RichText::new(format!("Enter: go there    Shift+Enter: select from line {} to there", group(from as u64))).color(t.subtle()).size(12.0));
                    }
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        let select = ui.input(|i| i.modifiers.shift);
                        let n: u64 = text.replace([',', ' ', '.'], "").parse().unwrap_or(0);
                        self.go_to_line_selecting(n, select);
                        keep = false;
                    }
                });
            }
            Dialog::SelectLines(from, to) => {
                let mut err = None;
                modal("sellines").show(ctx, |ui| {
                    ui.heading("Select lines");
                    ui.horizontal(|ui| {
                        ui.label("From");
                        let r = ui.add(egui::TextEdit::singleline(from).desired_width(100.0));
                        if from.is_empty() && to.is_empty() { focus_once(&r); }
                        ui.label("to");
                        ui.add(egui::TextEdit::singleline(to).desired_width(100.0));
                    });
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        let a: usize = from.replace(',', "").trim().parse().unwrap_or(0);
                        let b: usize = if to.trim().is_empty() { a } else { to.replace(',', "").trim().parse().unwrap_or(0) };
                        if let Some(e) = self.tabs[self.current].edit() {
                            let n = e.buf.len_lines();
                            if a < 1 || b < 1 || a > n || b > n {
                                err = Some(format!("Use line numbers from 1 to {}", group(n as u64)));
                            } else {
                                let (s, en) = (a.min(b) - 1, a.max(b) - 1);
                                let span = e.buf.lines_span(s..en + 1);
                                e.buf.select(span.start, span.end);
                                editor::center_on_line(&e.buf, &mut e.view, s);
                                keep = false;
                            }
                        }
                    }
                });
                if let Some(e) = err { self.fail(e); }
            }
            Dialog::Rename(name, err) => {
                modal("rename").show(ctx, |ui| {
                    ui.heading("Rename file");
                    let field = egui::Id::NULL.with("rename-field");
                    let r = ui.add(egui::TextEdit::singleline(name).id(field).desired_width(320.0));
                    if focus_once(&r) && std::mem::take(&mut self.rename_fresh) {
                        // Select the name without its extension, like a file manager does.
                        let all = name.chars().count();
                        let stem = name.rfind('.').filter(|&i| i > 0).map(|i| name[..i].chars().count()).unwrap_or(all);
                        let mut st = egui::text_edit::TextEditState::load(ui.ctx(), field).unwrap_or_default();
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(stem))));
                        st.store(ui.ctx(), field);
                    }
                    if let Some(e) = err {
                        ui.label(RichText::new(e.as_str()).color(t.danger()));
                    }
                    ui.horizontal(|ui| {
                        let go = ui.button("Rename").clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                        if ui.button("Cancel").clicked() { keep = false; }
                        if go {
                            match self.rename_current(name) {
                                Ok(()) => keep = false,
                                Err(e) => *err = Some(e),
                            }
                        }
                    });
                });
            }
            Dialog::SaveAs(path, err) => {
                modal("saveas").show(ctx, |ui| {
                    ui.heading("Save as");
                    if let Some(e) = err {
                        ui.label(RichText::new(e.as_str()).color(t.subtle()));
                    }
                    let r = ui.add(egui::TextEdit::singleline(path).desired_width(460.0));
                    focus_once(&r);
                    ui.horizontal(|ui| {
                        if ui.button("Save").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                            let id = self.tabs[self.current].id;
                            self.save_tab_to(id, PathBuf::from(path.trim()));
                            keep = false;
                        }
                        if ui.button("Cancel").clicked() { keep = false; self.quitting = false; }
                    });
                });
            }
            Dialog::Unsaved(id, quitting) => {
                let quitting = *quitting;
                let id = *id;
                let name = self.tabs.iter().find(|t| t.id == id).map(|t| t.name()).unwrap_or_default();
                modal("unsaved").show(ctx, |ui| {
                    ui.heading("Unsaved changes");
                    ui.label(format!("Save the changes to {name}?"));
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let idx = self.tabs.iter().position(|t| t.id == id);
                        if ui.button("Don't save").clicked() {
                            if let Some(i) = idx {
                                if quitting {
                                    if let TabKind::Edit(e) = &mut self.tabs[i].kind { e.buf.mark_saved(); }
                                    keep = false;
                                    self.continue_quit();
                                } else {
                                    self.remove_tab(i);
                                    keep = false;
                                }
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            keep = false;
                            self.quitting = false;
                        }
                        if ui.button(RichText::new("Save").strong()).clicked() {
                            keep = false;
                            if let Some(i) = idx {
                                self.current = i;
                                if self.tabs[i].path.is_none() {
                                    self.save_as();
                                } else if self.save_tab(i, false) {
                                    if quitting { self.continue_quit(); } else { self.remove_tab(i); }
                                }
                            }
                        }
                    });
                });
            }
            Dialog::Help => {
                modal("help").show(ctx, |ui| {
                    ui.heading("Keyboard shortcuts");
                    ui.add_space(6.0);
                    let screen = ui.ctx().content_rect();
                    let two_cols = screen.width() > 1000.0;
                    egui::ScrollArea::vertical().max_height(screen.height() - 220.0).show(ui, |ui| {
                        egui::Grid::new("keys").num_columns(if two_cols { 4 } else { 2 }).spacing([18.0, 5.0]).show(ui, |ui| {
                            let cols = if two_cols { 2 } else { 1 };
                            let rows = SHORTCUTS.len().div_ceil(cols);
                            for r in 0..rows {
                                for c in 0..cols {
                                    if let Some((k, d)) = SHORTCUTS.get(r + c * rows) {
                                        ui.label(RichText::new(*k).color(t.accent()).monospace());
                                        ui.label(*d);
                                    } else {
                                        ui.label("");
                                        ui.label("");
                                    }
                                }
                                ui.end_row();
                            }
                        });
                    });
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(RichText::new("Files up to 256 MB open as editable text; bigger ones open read-only, where search, sort, remove duplicates and cut lines still work.").color(t.subtle())).wrap());
                    if ui.button("Close").clicked() { keep = false; }
                });
            }
            Dialog::Opacity => {
                // Glide toward a preset instead of jumping.
                if let Some(target) = self.opacity_target {
                    let dt = ctx.input(|i| i.stable_dt).clamp(0.0, 0.05);
                    let o = &mut self.settings.opacity;
                    *o += (target - *o) * (dt * 12.0).min(1.0);
                    if (target - *o).abs() < 0.002 {
                        *o = target;
                        self.opacity_target = None;
                    }
                    ctx.request_repaint();
                }
                modal("opacity").show(ctx, |ui| {
                    ui.set_width(480.0);
                    ui.label(RichText::new("Background transparency").size(20.0).strong());
                    ui.add_space(4.0);
                    ui.label(RichText::new("How much of the desktop shows through the window. Drag the bar or pick a preset.").color(t.subtle()));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        let s = ui.spacing_mut();
                        s.slider_width = 380.0;
                        s.slider_rail_height = 10.0;
                        s.interact_size.y = 34.0; // also sets the handle size
                        let r = ui.add(
                            egui::Slider::new(&mut self.settings.opacity, 0.3..=1.0)
                                .show_value(false)
                                .trailing_fill(true)
                                .handle_shape(egui::style::HandleShape::Circle),
                        );
                        if r.dragged() || r.changed() {
                            self.opacity_target = None;
                        }
                        ui.label(RichText::new(format!("{:.0}%", self.settings.opacity * 100.0)).size(18.0).strong());
                    });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for p in [0.6_f32, 0.75, 0.86, 1.0] {
                            let target = self.opacity_target.unwrap_or(self.settings.opacity);
                            let on = (target - p).abs() < 0.005;
                            let b = egui::Button::new(RichText::new(format!("{:.0}%", p * 100.0)).size(16.0)).min_size(Vec2::new(105.0, 36.0)).selected(on);
                            if ui.add(b).clicked() {
                                self.opacity_target = Some(p);
                            }
                        }
                    });
                    ui.add_space(16.0);
                    if ui.add(egui::Button::new(RichText::new("Done").size(16.0)).min_size(Vec2::new(105.0, 36.0))).clicked() {
                        keep = false;
                    }
                });
                if !keep {
                    if let Some(t) = self.opacity_target.take() {
                        self.settings.opacity = t;
                    }
                }
            }
            Dialog::ConfirmCutMarked => {
                modal("cutmarked").show(ctx, |ui| {
                    ui.heading("Cut the marked lines?");
                    ui.label("The lines are removed from the file on disk. The original is kept as <file>.bak.");
                    ui.horizontal(|ui| {
                        if ui.button("Keep the file as it is").clicked() { keep = false; }
                        if ui.button(RichText::new("Cut the lines").strong()).clicked() {
                            keep = false;
                            if let TabKind::Large(l) = &mut self.tabs[self.current].kind {
                                if let Err(m) = l.cut_marked() { self.error = Some(m); }
                            }
                        }
                    });
                });
            }
        }
        if keep && matches!(self.dialog, Dialog::None) {
            self.dialog = dialog;
        }
    }

    pub(super) fn go_to_line(&mut self, n: u64) {
        self.go_to_line_selecting(n, false);
    }

    /// Go to line `n`; with `select`, also select whole lines from the clicked line to it.
    pub(super) fn go_to_line_selecting(&mut self, n: u64, select: bool) {
        let i = self.current;
        match &mut self.tabs[i].kind {
            TabKind::Edit(e) => {
                let total = e.buf.len_lines() as u64;
                if n < 1 || n > total {
                    return self.fail(format!("Use a line number from 1 to {}", group(total)));
                }
                let l = (n - 1) as usize;
                if select {
                    editor::select_to_line(&mut e.buf, &mut e.view, l);
                    let r = e.buf.selected_lines();
                    let msg = format!("Selected {} lines ({} to {})", group((r.end - r.start) as u64), group(r.start as u64 + 1), group(r.end as u64));
                    editor::center_on_line(&e.buf, &mut e.view, l);
                    return self.say(msg);
                }
                let p = e.buf.line_start(l);
                e.buf.set_cursor(p, false);
                editor::center_on_line(&e.buf, &mut e.view, l);
            }
            TabKind::Large(l) => {
                if let Err(m) = l.go_to_line(n) {
                    self.fail(m);
                }
            }
        }
    }
}

/// A path for people: the home folder shown as ~.
pub(super) fn tilde(p: &Path) -> String {
    let s = p.display().to_string();
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() && h != "/" && (s == h || s.starts_with(&format!("{h}/"))) => format!("~{}", &s[h.len()..]),
        _ => s,
    }
}

fn elide_middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max || max < 5 {
        return s.into();
    }
    let keep = max - 1;
    let a: String = s.chars().take(keep / 2).collect();
    let b: String = s.chars().skip(n - (keep - keep / 2)).collect();
    format!("{a}…{b}")
}

/// Gives a dialog field the keyboard focus once. Asking for focus again every frame also tells
/// the input method (fcitx5) to drop what it is doing every frame, which on Wayland floods the
/// window with IME events and loses or repeats typed letters. True when focus was requested.
fn focus_once(r: &egui::Response) -> bool {
    if r.has_focus() {
        return false;
    }
    r.request_focus();
    true
}
