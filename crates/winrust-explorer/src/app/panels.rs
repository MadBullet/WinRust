//! The chrome around the file area: the title bar (with tab strip), the
//! command bar and the navigation pane - the Windows 11 shape.

use super::commands::Command;
use super::state::{truncate_middle, ExplorerApp, FileClipboard};
use super::tabs::{file_name_of, Special, Tab};
use super::viewmode::{view_glyph, SortKeySerde, ViewMode};
use eframe::egui;
use egui::Color32;
use egui::RichText;
use std::path::PathBuf;
use winrust_core::disk;
use winrust_core::i18n;
use winrust_core::shell::KnownFolder;
use winrust_core::t;
use winrust_core::tf;
use winrust_core::ts;

/// A small red folder - the app icon that sits at the left edge of the title bar.
fn draw_app_icon(painter: &egui::Painter, rect: egui::Rect) {
    let tab = egui::Rect::from_min_max(
        rect.min + egui::vec2(1.0, 1.0),
        rect.min + egui::vec2(9.5, 4.5),
    );
    let body = egui::Rect::from_min_max(
        rect.min + egui::vec2(0.5, 3.5),
        rect.min + egui::vec2(rect.width() - 0.5, rect.height() - 0.5),
    );
    painter.rect_filled(tab, 1.5, Color32::from_rgb(214, 68, 52));
    painter.rect_filled(body, 2.5, Color32::from_rgb(230, 96, 66));
    painter.rect_stroke(
        body,
        2.5,
        egui::Stroke::new(1.0_f32, Color32::from_rgb(160, 50, 40)),
    );
}

/// The sidebar grid glyphs - one per quick-access folder.  Colourful emoji so
/// the grid reads like Explorer's favourites instead of a wall of text.
fn grid_glyph(folder: KnownFolder) -> &'static str {
    match folder {
        KnownFolder::Desktop => "🖥",
        KnownFolder::Downloads => "⬇️",
        KnownFolder::Documents => "📄",
        KnownFolder::Pictures => "🖼",
        KnownFolder::Music => "🎵",
        KnownFolder::Videos => "🎬",
        _ => "📁",
    }
}

impl ExplorerApp {
    // ------------------------------------------------------------------
    // Title bar: app icon, nav, tab strip, window controls
    // ------------------------------------------------------------------

    /// The dark title bar the window wears: icon, back/forward/refresh, the
    /// tab strip and the minimize/maximize/close controls - the Windows 11
    /// top strip, not the native frame.  The whole strip is a drag handle,
    /// like a real caption bar; double-clicking it toggles the maximize.
    pub(super) fn title_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        // Drag handle: pressed over the strip (not over a button) and moved.
        let rect = ui.max_rect();
        let drag_resp = ui.interact(
            rect,
            ui.id().with("title_bar_drag"),
            egui::Sense::click_and_drag(),
        );
        if drag_resp.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag_resp.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }

        let mut activate: Option<usize> = None;
        let mut close: Option<usize> = None;

        ui.horizontal(|ui| {
            // App icon.
            let (icon_rect, _) = ui.allocate_exact_size(
                egui::vec2(30.0, ui.available_height()),
                egui::Sense::hover(),
            );
            draw_app_icon(ui.painter(), icon_rect);

            // Navigation glyphs.
            if ui
                .add_enabled(
                    self.current().can_back(),
                    egui::Button::new(RichText::new("◀").size(12.0)).frame(false),
                )
                .on_hover_text(t("Back (Alt+←)"))
                .clicked()
            {
                self.go_back();
            }
            if ui
                .add_enabled(
                    self.current().can_forward(),
                    egui::Button::new(RichText::new("▶").size(12.0)).frame(false),
                )
                .on_hover_text(t("Forward (Alt+→)"))
                .clicked()
            {
                self.go_forward();
            }
            if ui
                .add(egui::Button::new(RichText::new("↻").size(14.0)).frame(false))
                .on_hover_text(t("Refresh (F5)"))
                .clicked()
            {
                self.refresh();
            }
            // Edit/jump by path, like the pencil in the reference.
            if ui
                .add(egui::Button::new(RichText::new("✎").size(13.0)).frame(false))
                .on_hover_text(t("Edit address (Ctrl+L)"))
                .clicked()
            {
                let p = self.current().path.display().to_string();
                self.current_mut().address_edit = Some(p);
            }

            // Tab strip (the workspace).
            for (idx, tab) in self.tabs.iter().enumerate() {
                let selected = idx == self.active;
                let title = truncate_middle(&tab.title(), 22);
                let btn =
                    egui::Button::new(RichText::new(format!("  {}  ", title)).size(12.0).strong())
                        .frame(selected)
                        .rounding(6.0)
                        .min_size(egui::vec2(0.0, 26.0));
                let resp = ui.add(btn);
                if resp.clicked() {
                    activate = Some(idx);
                }
                if resp.middle_clicked() {
                    close = Some(idx);
                }
                resp.on_hover_text(tab.path.display().to_string());
                if selected && self.tabs.len() > 1 {
                    if ui.small_button("✕").clicked() {
                        close = Some(idx);
                    }
                }
            }
            if ui
                .add(egui::Button::new(RichText::new("+").size(15.0).strong()).frame(false))
                .on_hover_text(t("New tab (Ctrl+T)"))
                .clicked()
            {
                let p = self.current().path.clone();
                self.tabs.push(Tab::new(p));
                activate = Some(self.tabs.len() - 1);
            }

            // Window controls, right at the edge.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut close_now = false;
                let mut max_now: Option<bool> = None;
                let mut min_now = false;
                // Close
                if ui
                    .add(
                        egui::Button::new(RichText::new("✕").size(13.0))
                            .frame(false)
                            .min_size(egui::vec2(44.0, 30.0)),
                    )
                    .on_hover_text(t("Close"))
                    .clicked()
                {
                    close_now = true;
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(if maximized { "❐" } else { "□" }).size(13.0),
                        )
                        .frame(false)
                        .min_size(egui::vec2(44.0, 30.0)),
                    )
                    .on_hover_text(t("Maximize"))
                    .clicked()
                {
                    max_now = Some(!maximized);
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("—").size(13.0))
                            .frame(false)
                            .min_size(egui::vec2(44.0, 30.0)),
                    )
                    .on_hover_text(t("Minimize"))
                    .clicked()
                {
                    min_now = true;
                }
                if close_now {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if let Some(m) = max_now {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(m));
                }
                if min_now {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            });
        });

        if let Some(idx) = activate {
            self.active = idx;
            self.remember_prefs();
            self.start_load(self.active);
        }
        if let Some(idx) = close {
            if self.tabs.len() > 1 {
                self.tabs.remove(idx);
                self.active = self.active.min(self.tabs.len() - 1);
                self.start_load(self.active);
            }
        }
    }

    // ------------------------------------------------------------------
    // Command bar: one compact row
    // ------------------------------------------------------------------

    pub(super) fn command_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(6.0);

            // ---- New ▾
            let entries = self.sorted_filtered();
            let multiselection = self.current().selection.clone();
            let has_sel = !multiselection.is_empty();
            ui.menu_button(RichText::new("+ New ▾").strong().size(12.0), |ui| {
                if ui.button(format!("📁 {}", t("Folder"))).clicked() {
                    self.creating_folder = true;
                    self.new_folder_buffer = t("New folder");
                    ui.close_menu();
                }
                if ui.button(format!("📄 {}", t("Text document"))).clicked() {
                    let target = disk::unique_destination(
                        self.current().path.join(t("New Text Document.txt")),
                    );
                    match std::fs::write(&target, b"") {
                        Ok(()) => {
                            self.status = tf!("Created {}", file_name_of(&target));
                            self.refresh();
                        }
                        Err(e) => self.status = tf!("Create failed: {}", e),
                    }
                    ui.close_menu();
                }
                if ui
                    .button(format!("🗜 {}", t("Compressed (zipped) folder")))
                    .clicked()
                {
                    self.status = t("Use right-click → Send to → Compressed folder");
                    ui.close_menu();
                }
            });

            ui.separator();

            // ---- The framed address strip: breadcrumbs, jump ▾, search.
            let editing = self.current().address_edit.is_some();
            let search_w = 132.0;
            let strip_w = (ui.available_width() - search_w - 12.0).max(220.0);
            let mut target: Option<PathBuf> = None;
            let mut special: Option<Special> = None;
            let mut start_edit = false;
            egui::Frame::group(ui.style())
                .rounding(7.0)
                .inner_margin(egui::vec2(8.0, 3.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_max_width(strip_w);
                        if editing {
                            let mut buf = self.current().address_edit.clone().unwrap_or_default();
                            let response = ui.add_sized(
                                [strip_w - 26.0, 22.0],
                                egui::TextEdit::singleline(&mut buf)
                                    .hint_text(t("Type a path or URL and press Enter"))
                                    .margin(egui::vec2(2.0, 0.0)),
                            );
                            self.current_mut().address_edit = Some(buf.clone());
                            if response.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                self.current_mut().address_edit = None;
                                let p = PathBuf::from(buf.trim());
                                if p.exists() {
                                    self.navigate(p);
                                } else {
                                    self.status = tf!("Path not found: {}", p.display());
                                }
                            }
                            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                self.current_mut().address_edit = None;
                            }
                        } else {
                            // Crumbs
                            if let Some(special) = self.current().special {
                                ui.label(RichText::new(ts(special.title())).size(13.0));
                                return;
                            }
                            let path = self.current().path.clone();
                            let mut acc = PathBuf::new();
                            for (idx, comp) in path.components().enumerate() {
                                acc.push(comp);
                                let label = comp.as_os_str().to_string_lossy().to_string();
                                let text = if label.is_empty() {
                                    path.display().to_string()
                                } else if idx == 0 {
                                    label.trim_end_matches('\\').to_string()
                                } else {
                                    label
                                };
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(text).size(12.5))
                                            .frame(false),
                                    )
                                    .clicked()
                                {
                                    target = Some(acc.clone());
                                }
                                if acc != path {
                                    ui.label(RichText::new("›").weak().size(11.0));
                                }
                            }
                            // Quick-jump dropdown at the right edge of the strip.
                            ui.menu_button(RichText::new("▾").size(11.0).weak(), |ui| {
                                ui.set_min_width(210.0);
                                if ui.button(t("Home")).clicked() {
                                    if let Some(p) = KnownFolder::Profile.path() {
                                        target = Some(p);
                                    }
                                    ui.close_menu();
                                }
                                if ui.button(t("This PC")).clicked() {
                                    special = Some(Special::Computer);
                                    ui.close_menu();
                                }
                                ui.separator();
                                if ui.button(t("Edit address")).clicked() {
                                    start_edit = true;
                                    ui.close_menu();
                                }
                            })
                            .response
                            .on_hover_text(t("Jump to path"));
                        }
                    });
                });
            if let Some(p) = target {
                self.navigate(p);
            }
            if let Some(special) = special {
                self.navigate_special(special);
            }
            if start_edit {
                let p = self.current().path.display().to_string();
                self.current_mut().address_edit = Some(p);
            }

            // ---- Search (right of the strip)
            let mut needle = self.current().filter.clone();
            let resp = ui.add_sized(
                [search_w, 26.0],
                egui::TextEdit::singleline(&mut needle)
                    .hint_text(format!("🔍 {}", t("Search")))
                    .margin(egui::vec2(6.0, 3.0)),
            );
            if resp.changed() {
                self.start_search(needle.clone());
            }
            if needle.is_empty() && self.search_results.is_some() {
                self.search_results = None;
            }

            ui.separator();

            // ---- File commands, icon-only like the reference.
            if ui
                .add_enabled(
                    has_sel,
                    egui::Button::new(RichText::new("✂").size(13.0)).rounding(13.0),
                )
                .on_hover_text(format!("{} (Ctrl+X)", t("Cut")))
                .clicked()
            {
                self.clipboard = Some(FileClipboard {
                    paths: multiselection.clone(),
                    cut: true,
                });
                self.status = tf!("Cut {} item(s)", multiselection.len());
            }
            if ui
                .add_enabled(
                    has_sel,
                    egui::Button::new(RichText::new("⧉").size(13.0)).rounding(13.0),
                )
                .on_hover_text(format!("{} (Ctrl+C)", t("Copy")))
                .clicked()
            {
                self.clipboard = Some(FileClipboard {
                    paths: multiselection.clone(),
                    cut: false,
                });
                self.status = tf!("Copied {} item(s)", multiselection.len());
            }
            if ui
                .add_enabled(
                    has_sel,
                    egui::Button::new(RichText::new("✎").size(12.5)).rounding(13.0),
                )
                .on_hover_text(format!("{} (F2)", t("Rename")))
                .clicked()
            {
                if let Some(one) = multiselection.first() {
                    self.rename_buffer = file_name_of(one);
                    self.rename_target = Some(one.clone());
                }
            }
            if ui
                .add_enabled(
                    has_sel,
                    egui::Button::new(RichText::new("🗑").size(13.0)).rounding(13.0),
                )
                .on_hover_text(format!("{} (Delete / Shift+Delete)", t("Delete")))
                .clicked()
            {
                self.delete_confirm = multiselection.clone();
                self.delete_permanent = false;
            }

            ui.separator();

            // ---- Sort: a compact ↑↓ ▾ menu.
            let sort_key = self.current().sort_key;
            let sort_asc = self.current().sort_asc;
            ui.menu_button(
                RichText::new(if sort_asc { "⇅" } else { "⇅" }).size(13.0),
                |ui| {
                    ui.set_min_width(180.0);
                    for k in SortKeySerde::ALL {
                        let selected = sort_key == k;
                        if ui.selectable_label(selected, k.label()).clicked() {
                            self.set_sort(k);
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    if ui.selectable_label(sort_asc, t("Ascending")).clicked() {
                        self.current_mut().sort_asc = true;
                        self.remember_prefs();
                        ui.close_menu();
                    }
                    if ui.selectable_label(!sort_asc, t("Descending")).clicked() {
                        self.current_mut().sort_asc = false;
                        self.remember_prefs();
                        ui.close_menu();
                    }
                },
            )
            .response
            .on_hover_text(format!(
                "{}: {}{}",
                t("Sort"),
                sort_key.label(),
                if sort_asc { " ▲" } else { " ▼" }
            ));

            // ---- View: a segmented control, the Windows 11 shape.
            let mut view = self.current().view;
            ui.horizontal(|ui| {
                for v in ViewMode::ALL {
                    let active = view == v;
                    let btn = egui::Button::new(RichText::new(view_glyph(v)).size(12.5))
                        .frame(false)
                        .rounding(4.0)
                        .min_size(egui::vec2(28.0, 22.0));
                    let resp = ui.add(btn);
                    if active {
                        let rect = resp.rect;
                        let painter = ui.painter();
                        painter.rect_filled(rect, 4.0, Color32::from_rgb(62, 64, 74));
                        painter.rect_stroke(
                            rect,
                            4.0,
                            egui::Stroke::new(1.0_f32, Color32::from_rgb(96, 176, 255)),
                        );
                    }
                    if resp.on_hover_text(v.label()).clicked() {
                        view = v;
                        self.current_mut().view = v;
                        self.remember_prefs();
                    }
                }
            });

            // ---- Preview pane toggle + sidebar toggle.
            let preview_active = self.preview_open;
            if ui
                .add(
                    egui::Button::new(RichText::new("▐▮").size(13.0))
                        .frame(preview_active)
                        .rounding(4.0),
                )
                .on_hover_text(t("Preview pane"))
                .clicked()
            {
                self.preview_open = !self.preview_open;
            }
            let sidebar_active = self.sidebar_open;
            if ui
                .add(
                    egui::Button::new(RichText::new("▮▮").size(13.0))
                        .frame(sidebar_active)
                        .rounding(4.0),
                )
                .on_hover_text(t("Navigation pane"))
                .clicked()
            {
                self.sidebar_open = !self.sidebar_open;
            }

            ui.add_space(6.0);
        });
    }

    // ------------------------------------------------------------------
    // Navigation pane: Home, Favorites grid, Recycle bin, This PC / tree, gear
    // ------------------------------------------------------------------

    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let mut nav: Option<PathBuf> = None;
        let cur_path = self.current().path.clone();
        let mut nav_special: Option<Special> = None;
        let mut background_cmd: Option<Command> = None;
        let pinned = self.pinned.clone();
        let mut unpin_now: Option<PathBuf> = None;
        let mut pin_now: Vec<PathBuf> = Vec::new();
        let fav_drag_id = egui::Id::new("explorer_fav_drag");
        let fav_drag: Option<usize> = ctx.data(|d| d.get_temp(fav_drag_id));
        let mut fav_drop: Option<usize> = None;
        let dragged: Vec<PathBuf> = self.drag_paths.clone();
        let dragging = self.drag_active;
        let strip =
            ui.allocate_response(egui::vec2(ui.available_width(), 10.0), egui::Sense::click());
        let mut refresh_now = false;
        let mut new_folder = false;
        strip.context_menu(|ui| {
            ui.set_min_width(220.0);
            if ui.button(t("Refresh")).clicked() {
                refresh_now = true;
                ui.close_menu();
            }
            if ui.button(t("Paste")).clicked() {
                background_cmd = Some(Command::Paste);
                ui.close_menu();
            }
            if ui.button(t("New folder")).clicked() {
                new_folder = true;
                ui.close_menu();
            }
        });

        // The bottom strip hosts the settings menu; allocate its height up
        // front so the scroll area fills what is left.
        let bottom_h = 34.0;
        let total_h = ui.available_height();
        let scroll_h = (total_h - bottom_h - 4.0).max(140.0);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(scroll_h)
            .show(ui, |ui| {
                ui.add_space(4.0);

                // ---- Главная: a single row that reads as "home".
                let home_active = self.current().special == Some(Special::Computer);
                let home_resp = ui.add(
                    egui::Button::new(
                        RichText::new(format!("🏡  {}", t("Main page")))
                            .size(13.0)
                            .strong(),
                    )
                    .rounding(5.0)
                    .min_size(egui::vec2(ui.available_width(), 24.0))
                    .frame(home_active),
                );
                if home_resp.clicked() {
                    nav_special = Some(Special::Computer);
                }

                ui.add_space(10.0);

                // ---- Избранное: the quick-access icon grid.
                ui.label(RichText::new(t("FAVOURITES")).small().weak());
                ui.add_space(3.0);
                let grid: Vec<KnownFolder> = vec![
                    KnownFolder::Desktop,
                    KnownFolder::Downloads,
                    KnownFolder::Documents,
                    KnownFolder::Pictures,
                    KnownFolder::Music,
                    KnownFolder::Videos,
                ];
                let per_row = 3;
                let cell_w = (ui.available_width() - 4.0 * 2.0) / per_row as f32;
                for chunk in grid.chunks(per_row) {
                    ui.horizontal(|ui| {
                        for folder in chunk {
                            if let Some(path) = folder.path() {
                                let active = cur_path == path;
                                let (rect, resp) = ui.allocate_exact_size(
                                    egui::vec2(cell_w - 2.0, 54.0),
                                    egui::Sense::click(),
                                );
                                let painter = ui.painter();
                                if active {
                                    painter.rect_filled(
                                        rect,
                                        6.0,
                                        Color32::from_rgb(96, 176, 255).gamma_multiply(0.35),
                                    );
                                } else if resp.hovered() {
                                    painter.rect_filled(rect, 6.0, Color32::from_rgb(40, 42, 52));
                                }
                                let center = rect.center();
                                painter.text(
                                    egui::pos2(center.x, rect.top() + 15.0),
                                    egui::Align2::CENTER_CENTER,
                                    grid_glyph(*folder),
                                    egui::FontId::proportional(19.0),
                                    Color32::from_rgb(230, 234, 242),
                                );
                                let name = i18n::end(&folder.label(), 14);
                                painter.text(
                                    egui::pos2(center.x, rect.bottom() - 12.0),
                                    egui::Align2::CENTER_CENTER,
                                    name,
                                    egui::FontId::proportional(10.5),
                                    if active {
                                        Color32::from_rgb(230, 235, 244)
                                    } else {
                                        Color32::from_rgb(158, 168, 184)
                                    },
                                );
                                if resp.clicked() {
                                    nav = Some(path.clone());
                                }
                                resp.on_hover_text(format!(
                                    "{}\n{}",
                                    folder.label(),
                                    path.display()
                                ));
                            }
                        }
                    });
                }

                ui.add_space(10.0);

                // ---- Корзина
                let bin_active = self.current().special == Some(Special::RecycleBin);
                let bin_resp = ui.add(
                    egui::Button::new(RichText::new(format!("🗑  {}", t("Recycle bin"))).size(13.0))
                        .rounding(5.0)
                        .min_size(egui::vec2(ui.available_width(), 24.0))
                        .frame(bin_active),
                );
                if bin_resp.clicked() {
                    nav_special = Special::of(KnownFolder::RecycleBin);
                }

                ui.add_space(10.0);

                // ---- Этот компьютер: a collapsible profile tree.
                ui.horizontal(|ui| {
                    let home_hit = ui.add(
                        egui::Button::new(
                            RichText::new(format!("💻  {}", t("This PC")))
                                .strong()
                                .size(12.5),
                        )
                        .frame(self.current().special == Some(Special::Computer))
                        .rounding(5.0)
                        .min_size(egui::vec2(ui.available_width() - 30.0, 24.0)),
                    );
                    if home_hit.clicked() {
                        nav_special = Some(Special::Computer);
                    }
                    if let Some(p) = KnownFolder::Profile.path() {
                        if ui
                            .small_button(if self.tree_open.contains(&p) {
                                "▾"
                            } else {
                                "▸"
                            })
                            .on_hover_text(if self.tree_open.contains(&p) {
                                t("Collapse")
                            } else {
                                t("Expand")
                            })
                            .clicked()
                        {
                            if self.tree_open.contains(&p) {
                                self.tree_open.remove(&p);
                            } else {
                                self.tree_open.insert(p);
                            }
                        };
                    }
                });

                if let Some(profile) = KnownFolder::Profile.path() {
                    // The user root row: a person glyph and the name of the
                    // home folder, collapsible.
                    let user_name = profile
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| ts("Profile").to_string());
                    let user_active = cur_path == profile;
                    let user_open = self.tree_open.contains(&profile);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        let resp = ui.add(
                            egui::Button::new(
                                RichText::new(format!("👤  {}", user_name)).size(12.5),
                            )
                            .frame(user_active)
                            .rounding(5.0)
                            .min_size(egui::vec2(ui.available_width(), 24.0)),
                        );
                        if resp.clicked() {
                            nav = Some(profile.clone());
                        }
                        resp.on_hover_text(profile.display().to_string());
                    });
                    if user_open {
                        self.render_tree(ui, &profile, 1, &cur_path, &mut nav);
                    }
                }

                ui.add_space(10.0);

                // ---- Pinned: user-pinned folders (drag a folder here).
                ui.label(RichText::new(t("PINNED")).small().weak());
                if pinned.is_empty() {
                    ui.label(
                        RichText::new(t("   drag a folder here to pin it"))
                            .size(11.0)
                            .weak(),
                    );
                }
                let mut unpin: Option<PathBuf> = None;
                for (idx, path) in pinned.iter().enumerate() {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| path.display().to_string());
                    let here = *path == cur_path;
                    let resp = ui.add(
                        egui::Button::new(RichText::new(format!("📌  {name}")).size(12.0))
                            .frame(here)
                            .sense(egui::Sense::click_and_drag()),
                    );
                    if resp.clicked() {
                        nav = Some(path.clone());
                    }
                    if resp.drag_started() {
                        ui.ctx().data_mut(|d| d.insert_temp(fav_drag_id, idx));
                        ui.ctx().request_repaint();
                    }
                    if resp.hovered() && fav_drag.is_some() {
                        let line_y = if fav_drag < Some(idx) {
                            resp.rect.bottom()
                        } else {
                            resp.rect.top()
                        };
                        ui.painter().hline(
                            resp.rect.x_range(),
                            line_y,
                            egui::Stroke::new(2.0_f32, Color32::from_rgb(96, 176, 255)),
                        );
                        if ui.ctx().input(|i| i.pointer.primary_released()) {
                            fav_drop = Some(idx);
                        }
                    }
                    if resp.secondary_clicked() {
                        unpin = Some(path.clone());
                    }
                    resp.on_hover_text(format!(
                        "{}\n{}",
                        path.display(),
                        t("Right-click to unpin")
                    ));
                }
                if ui.ctx().input(|i| i.pointer.primary_released()) {
                    ui.ctx().data_mut(|d| d.remove_temp::<usize>(fav_drag_id));
                }
                if let Some(path) = unpin {
                    unpin_now = Some(path);
                }

                // Drop zone accepts "pin this folder" drags.
                let drop_rect = egui::Rect::from_min_max(
                    ui.cursor().min,
                    egui::pos2(
                        ui.max_rect().right(),
                        (ui.cursor().top() + 60.0).max(ui.max_rect().bottom()),
                    ),
                );
                if dragging {
                    let hovering = ui.rect_contains_pointer(drop_rect);
                    ui.painter().rect_filled(
                        drop_rect,
                        3.0,
                        Color32::from_rgba_unmultiplied(
                            0,
                            120,
                            215,
                            if hovering { 56 } else { 20 },
                        ),
                    );
                    ui.painter().rect_stroke(
                        drop_rect,
                        3.0,
                        egui::Stroke::new(1.0_f32, Color32::from_rgb(0, 150, 255)),
                    );
                    if hovering {
                        ui.painter().text(
                            drop_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            t("Drop to pin"),
                            egui::FontId::proportional(11.0),
                            Color32::from_rgb(200, 230, 255),
                        );
                    }
                    if hovering && ui.input(|i| i.pointer.primary_released()) {
                        for path in &dragged {
                            if path.is_dir() && !pinned.iter().any(|p| p == path) {
                                pin_now.push(path.clone());
                            }
                        }
                    }
                }
            });

        // Bottom strip: the settings menu.
        ui.add_space(2.0);
        ui.menu_button(
            RichText::new(format!("⚙  {}", t("Settings")))
                .size(13.0)
                .strong(),
            |ui| {
                ui.set_min_width(210.0);
                let mut hidden = self.current().show_hidden;
                if ui.checkbox(&mut hidden, t("Hidden items")).changed() {
                    self.current_mut().show_hidden = hidden;
                    self.remember_prefs();
                    self.refresh();
                }
                let mut prev = self.preview_open;
                if ui.checkbox(&mut prev, t("Preview pane")).changed() {
                    self.preview_open = prev;
                }
                let mut sidebar = self.sidebar_open;
                if ui.checkbox(&mut sidebar, t("Navigation pane")).changed() {
                    self.sidebar_open = sidebar;
                }
                ui.separator();
                if ui.button(t("Refresh (F5)")).clicked() {
                    self.refresh();
                    ui.close_menu();
                }
                if ui.button(t("Select all (Ctrl+A)")).clicked() {
                    let paths: Vec<PathBuf> = self
                        .sorted_filtered()
                        .iter()
                        .map(|e| e.path.clone())
                        .collect();
                    self.current_mut().selection = paths;
                    ui.close_menu();
                }
            },
        )
        .response
        .on_hover_text(t("Settings"));

        if let Some(idx) = fav_drop {
            if let Some(from) = fav_drag {
                if from < self.pinned.len() && idx < self.pinned.len() && from != idx {
                    let moved = self.pinned.remove(from);
                    self.pinned.insert(idx, moved);
                }
            }
        }
        if let Some(p) = unpin_now {
            self.pinned.retain(|x| x != &p);
            self.status = format!("{}: {}", t("Unpinned"), p.display());
        }
        if !pin_now.is_empty() {
            let count = pin_now.len();
            for p in pin_now {
                if !self.pinned.contains(&p) {
                    self.pinned.push(p);
                }
            }
            self.status = format!("{} {}", count, t("folder(s) pinned"));
        }
        if let Some(p) = nav {
            self.navigate(p);
        }
        if let Some(special) = nav_special {
            self.navigate_special(special);
        }
        if new_folder {
            self.creating_folder = true;
            self.new_folder_buffer = t("New folder");
        }
        if refresh_now {
            self.refresh();
        }
        if let Some(cmd) = background_cmd {
            let here = self.current().path.clone();
            self.run(here, cmd);
        }
        let _ = ctx;
    }

    /// Render the subfolders of `path`, indented, one row per folder, each
    /// expandable.  This is the user's own tree, not the drive tree, so it
    /// never shows the drives themselves.
    fn render_tree(
        &mut self,
        ui: &mut egui::Ui,
        path: &PathBuf,
        depth: usize,
        active: &PathBuf,
        nav: &mut Option<PathBuf>,
    ) {
        if depth > 4 {
            return;
        }
        let subdirs = read_subdirs(path);
        if subdirs.is_empty() {
            return;
        }
        let indent = depth as f32 * 18.0;
        for sub in subdirs {
            let name = sub
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| sub.display().to_string());
            let has_sub = !read_subdirs(&sub).is_empty();
            let open = self.tree_open.contains(&sub);
            let is_active = active == &sub;
            ui.horizontal(|ui| {
                ui.add_space(indent);
                if has_sub {
                    let chev = if open { "▾" } else { "▸" };
                    if ui
                        .small_button(chev)
                        .on_hover_text(if open { t("Collapse") } else { t("Expand") })
                        .clicked()
                    {
                        if open {
                            self.tree_open.remove(&sub);
                        } else {
                            self.tree_open.insert(sub.clone());
                        }
                    };
                } else {
                    ui.add_space(22.0);
                }
                let resp = ui.add(
                    egui::Button::new(RichText::new(format!("📁  {}", name)).size(12.5))
                        .frame(is_active)
                        .rounding(5.0),
                );
                if resp.clicked() {
                    *nav = Some(sub.clone());
                }
                resp.on_hover_text(sub.display().to_string());
            });
            if open && has_sub {
                self.render_tree(ui, &sub, depth + 1, active, nav);
            }
        }
    }
}

fn read_subdirs(path: &PathBuf) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort_by_key(|p| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    out.truncate(40);
    out
}
