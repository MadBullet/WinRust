//! The four file views - details, list, tiles, content - and the drop
//! handling they share.

use super::commands::Command;
use super::state::{truncate_middle, ExplorerApp};
use super::tabs::{file_name_of, Special};
use super::viewmode::{SortKeySerde, ViewMode};
use eframe::egui;
use egui::Color32;
use egui::RichText;
use egui_extras::Column;
use egui_extras::TableBuilder;
use std::path::Path;
use std::path::PathBuf;
use winrust_core::disk::{self, DirEntry};
use winrust_core::t;
use winrust_core::tf;
use winrust_core::ts;

impl ExplorerApp {
    pub(super) fn file_area(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if let Some(err) = self.current().error.clone() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new("⚠")
                        .size(28.0)
                        .color(Color32::from_rgb(240, 160, 90)),
                );
                ui.label(RichText::new(&err).color(Color32::from_rgb(240, 140, 120)));
                ui.add_space(6.0);
                if ui.button(t("Retry")).clicked() {
                    self.refresh();
                }
                if ui.button(t("Up one level")).clicked() {
                    self.go_up();
                }
            });
            return;
        }

        if self.creating_folder {
            ui.horizontal(|ui| {
                ui.label(t("New folder name:"));
                let resp = ui.text_edit_singleline(&mut self.new_folder_buffer);
                if !resp.has_focus() {
                    resp.request_focus();
                }
                let commit = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(t("Create")).clicked() || commit {
                    let target =
                        disk::unique_destination(self.current().path.join(&self.new_folder_buffer));
                    match disk::create_dir_all(&target) {
                        Ok(()) => {
                            self.status = tf!("Created {}", file_name_of(&target));
                            self.creating_folder = false;
                            self.refresh();
                        }
                        Err(e) => self.status = tf!("Create failed: {}", e),
                    }
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.creating_folder = false;
                }
            });
            ui.separator();
        }

        if let Some(target) = self.rename_target.clone() {
            // Reborrow: the closure below is `FnOnce`, so capturing `self`
            // directly would move the `&mut` and lock the rest of the function.
            let this = &mut *self;
            ui.horizontal(|ui| {
                ui.label(tf!("Rename {}:", file_name_of(&target)));
                let resp = ui.text_edit_singleline(&mut this.rename_buffer);
                if !resp.has_focus() {
                    resp.request_focus();
                }
                let commit = ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(t("Rename")).clicked() || commit {
                    let new_name = this.rename_buffer.trim().to_string();
                    let dest = target.with_file_name(&new_name);
                    match disk::move_path(&target, &dest, false) {
                        Ok(()) => {
                            this.status = tf!("Renamed to {}", new_name);
                            this.rename_target = None;
                            this.refresh();
                        }
                        Err(e) => this.status = tf!("Rename failed: {}", e),
                    }
                }
                if ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    this.rename_target = None;
                }
            });
            ui.separator();
        }

        // Network and the Recycle Bin have no listing of their own yet: the
        // shell namespace that holds them is only reachable through
        // `ShellExecute`, so the tab shows what it is and hands the folder to
        // the system view instead of pretending to be an empty directory.
        // Copied out of the tab: the borrow of `self.current()` would
        // otherwise live through the closure, which writes `self.status`.
        let special = self.current().special;
        if let Some(special @ (Special::Network | Special::RecycleBin)) = special {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(ts(special.title())).size(17.0).strong());
                ui.add_space(6.0);
                ui.label(
                    RichText::new(t("This folder is shown by Windows itself."))
                        .size(13.0)
                        .weak(),
                );
                ui.add_space(10.0);
                if ui.button(t("Open in Windows Explorer")).clicked() {
                    if let Err(e) = winrust_core::shell::open_shell_path(special.shell_path()) {
                        self.status = format!("{}: {e}", t("Open failed"));
                    }
                }
            });
            return;
        }

        // "This PC" gets the Explorer home layout: folder tiles on top, then
        // Devices and drives with usage bars and the free-of-total text.
        if self.is_computer_view() && self.current().filter.is_empty() {
            egui::ScrollArea::vertical()
                // Dragging with the left button is a *selection* gesture here.
                // `drag_to_scroll` would otherwise pan the list when the pointer
                // starts on empty space between rows, which is exactly where a
                // rubber band has to start - the "мешает листать список зажатой
                // ЛКМ" report.  Wheel scrolling is untouched.
                .drag_to_scroll(false)
                .id_salt("computer_home")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    self.folders_section(ui);
                    self.drives_section(ui);
                });
            return;
        }

        let entries = self.sorted_filtered();
        if entries.is_empty() && !self.current().loading {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                if self.current().filter.is_empty() {
                    ui.label(RichText::new(t("This folder is empty")).size(15.0).weak());
                } else {
                    ui.label(
                        RichText::new(t("No items match your search"))
                            .size(15.0)
                            .weak(),
                    );
                }
            });
            return;
        }

        let before = self.current().selection.len();
        // Rows start at the pane's left edge, so on a long list there is
        // nowhere to put the pointer down that is not on a row - and a band
        // that starts on a row is a row drag, not a selection.  A narrow
        // gutter down the left edge is dead space where a band may start; the
        // views are laid out to the right of it.
        let view_mode = self.current().view;
        let gutter_w = if view_mode == ViewMode::Tiles {
            0.0
        } else {
            14.0
        };
        ui.horizontal_top(|ui| {
            if gutter_w > 0.0 {
                let (_gutter, gutter_resp) = ui.allocate_exact_size(
                    egui::vec2(gutter_w, ui.available_height()),
                    egui::Sense::click_and_drag(),
                );
                if gutter_resp.hovered() {
                    // A hint, so the strip reads as "you may start here"
                    // rather than as a stray two-pixel gap.
                    ui.painter().rect_filled(
                        gutter_resp.rect,
                        3.0,
                        Color32::from_rgba_unmultiplied(0, 120, 215, 40),
                    );
                }
                if gutter_resp.hovered()
                    && ctx.input(|i| i.pointer.primary_pressed())
                    && !self.drag_active
                {
                    // Seeds the band just like a press below the last row; the
                    // ride-along logic lives in `finish_drag_and_commands`.
                    self.band_start = ctx.input(|i| i.pointer.interact_pos());
                }
            }
            ui.vertical(|ui| match view_mode {
                ViewMode::Details => self.details_view(ui, ctx, &entries),
                ViewMode::List => self.list_view(ui, ctx, &entries),
                ViewMode::Tiles => {
                    let px = self.current().icon_px;
                    self.tiles_view(ui, ctx, &entries, px)
                }
                ViewMode::Content => self.content_view(ui, ctx, &entries),
            });
        });
        // A plain click anywhere that did not land on a row clears the
        // selection - including a click in the left pane, on the command bar,
        // or in the gap between two rows.  Windows behaves this way, and the
        // review asked for it: the selection used to survive a click on empty
        // space, so the old highlight looked stuck.
        //
        // This cannot live inside a view: each one claims only its own rect,
        // and a click outside it is invisible there.  It also must not fire on
        // the click that *created* a selection, so it only clears when the
        // selection is unchanged since the frame began.
        if self.current().selection.len() == before && before > 0 {
            if ctx.input(|i| i.pointer.primary_clicked()) {
                let pointer = ctx.input(|i| i.pointer.interact_pos());
                let on_row = pointer
                    .map(|p| {
                        self.row_rects
                            .iter()
                            .any(|(_, r)| r.expand(1.0).contains(p))
                    })
                    .unwrap_or(false);
                if !on_row {
                    self.current_mut().selection.clear();
                    self.current_mut().anchor = None;
                }
            }
        }
    }

    /// Is the active tab showing "This PC"?
    ///
    /// The tab says so itself (see [`Special`]); it is not inferred from the
    /// path.  Inferring it from the path was the 0.9.0 bug the review found:
    /// opening a drive navigated the tab to `C:\`, the view recognised the
    /// drive root as "This PC", and the same grid of drive tiles came back -
    /// so a double-click on a drive looked like it did nothing.  A virtual
    /// folder has no path of its own, so a marker on the tab is the only
    /// reliable answer.
    pub(super) fn is_computer_view(&self) -> bool {
        self.current().special == Some(Special::Computer)
    }

    /// Shared selection logic: plain click replaces, Ctrl toggles, Shift extends.
    pub(super) fn apply_click(
        &mut self,
        index: usize,
        path: &Path,
        modifiers: egui::Modifiers,
        entries: &[DirEntry],
    ) {
        let ctrl = modifiers.ctrl || modifiers.command;
        let shift = modifiers.shift;
        let tab = self.current_mut();
        if shift {
            if let Some(anchor) = tab.anchor {
                let (lo, hi) = if anchor <= index {
                    (anchor, index)
                } else {
                    (index, anchor)
                };
                tab.selection = entries[lo..=hi].iter().map(|e| e.path.clone()).collect();
                return;
            }
        }
        if ctrl {
            if let Some(pos) = tab.selection.iter().position(|p| p == path) {
                tab.selection.remove(pos);
            } else {
                tab.selection.push(path.to_path_buf());
            }
            tab.anchor = Some(index);
        } else {
            tab.selection = vec![path.to_path_buf()];
            tab.anchor = Some(index);
        }
        // The "Open with" list belongs to the file, so it is rebuilt when the
        // selection changes, not every frame.
        self.open_with = self
            .current()
            .selection
            .first()
            .filter(|p| p.extension().is_some())
            .map(|p| winrust_core::fileassoc::open_with(p))
            .unwrap_or_default();
    }

    pub(super) fn details_view(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        entries: &[DirEntry],
    ) {
        let app_list = self.open_with.clone();
        self.row_rects.clear();
        let sort_key = self.current().sort_key;
        let sort_asc = self.current().sort_asc;
        let clicked_cell = std::cell::Cell::new(None::<SortKeySerde>);
        // Both are read before `TableBuilder` takes `ui` for the rest of the
        // function, because `ui.max_rect()` is an immutable borrow.
        let table_rect = ui.max_rect();
        let (table_left, table_right) = (table_rect.left(), table_rect.right());

        // Rubber-band selection.  The background is claimed *before* the table
        // so the rows stack above it: a press that lands on a row belongs to
        // the row, and only a press on the empty strip below the last entry
        // reaches this.
        let band_rect = ui.available_rect_before_wrap();
        let bg = ui.interact(
            band_rect,
            ui.id().with("explorer_band_bg_details"),
            egui::Sense::click_and_drag(),
        );
        let band_pressed = bg.hovered() && ctx.input(|i| i.pointer.primary_pressed());
        if band_pressed && !self.drag_active {
            self.band_start = ctx.input(|i| i.pointer.interact_pos());
        }

        let table = TableBuilder::new(ui)
            .striped(false)
            .resizable(true)
            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
            .column(Column::initial(26.0).at_least(24.0).clip(true))
            .column(
                Column::initial(320.0)
                    .at_least(140.0)
                    .clip(true)
                    .resizable(true)
                    .range(120.0..=1400.0),
            )
            .column(Column::initial(170.0).at_least(110.0).clip(true))
            .column(Column::initial(160.0).at_least(100.0).clip(true))
            .column(Column::remainder().at_least(110.0).clip(true))
            .min_scrolled_height(0.0)
            .auto_shrink([false, false]);

        let table = table.header(26.0, |mut header| {
            header.col(|ui| {
                ui.label("");
            });
            // Name · Date created · Date modified · Type - the order
            // Windows 11 shows on a fresh install by default, minus the size
            // column (which lives in the status bar and preview pane).
            for key in [
                SortKeySerde::Name,
                SortKeySerde::Created,
                SortKeySerde::Modified,
                SortKeySerde::Type,
            ] {
                header.col(|ui| {
                    let active = sort_key == key;
                    let arrow = if active {
                        if sort_asc {
                            " ▾"
                        } else {
                            " ▴"
                        }
                    } else {
                        ""
                    };
                    let label = format!("{}{}", key.label(), arrow);
                    // The active column is the brighter, bolder one, with the
                    // chevron next to it - the Windows 11 sorted-column look.
                    let text = if active {
                        RichText::new(label).strong().size(12.0)
                    } else {
                        RichText::new(label).size(12.0).weak()
                    };
                    if ui
                        .add(egui::Button::new(text).frame(false))
                        .clicked()
                    {
                        clicked_cell.set(Some(key));
                    }
                });
            }
        });

        let mut clicked: Option<(usize, PathBuf)> = None;
        let mut opened: Option<DirEntry> = None;
        let mut commands: Vec<(PathBuf, Command)> = Vec::new();
        let mut drag_started: Option<PathBuf> = None;
        let mut drop_on: Option<PathBuf> = None;
        // The folder currently under the pointer during a drag (highlight only).
        let mut drag_hover: Option<PathBuf> = None;
        let mut row_rect_out: Vec<(PathBuf, egui::Rect)> = Vec::new();
        let pointer_released = ctx.input(|i| i.pointer.primary_released());

        table.body(|body| {
            // 26 px rows, not 22: a 16 px icon in a 22 px row leaves a 3 px
            // band between neighbours, which is too thin to aim at with the
            // mouse - and with the row gap filled by the selection background
            // there was nowhere at all to press between two names and start a
            // rubber band.  The extra height is the "небольшой отступ папок"
            // the review asked for.
            body.rows(26.0, entries.len(), |mut row| {
                let idx = row.index();
                let entry = &entries[idx];
                let selected = self.current().is_selected(&entry.path);
                row.set_selected(selected);

                row.col(|ui| {
                    if let Some(id) = self.icon_for(ctx, entry, 16) {
                        ui.add(egui::Image::new((id, egui::vec2(16.0, 16.0))));
                    } else {
                        ui.label(if entry.is_dir { "🗀" } else { "🗎" });
                    }
                });
                // Now that one column exists the row has a rectangle -
                // `Row::response()` panics before that.  The band is widened to
                // the table because a row's response covers only the cells laid
                // out so far.
                {
                    let r = row.response().rect;
                    row_rect_out.push((
                        entry.path.clone(),
                        egui::Rect::from_min_max(
                            egui::pos2(table_left, r.top()),
                            egui::pos2(table_right, r.bottom()),
                        ),
                    ));
                }

                row.col(|ui| {
                    let mut text = RichText::new(&entry.name);
                    if entry.hidden {
                        text = text.weak();
                    }
                    if entry.compressed {
                        text = text.color(Color32::from_rgb(120, 170, 255));
                    }
                    let resp = ui
                        .selectable_label(selected, text)
                        .interact(egui::Sense::click_and_drag());
                    if resp.drag_started() {
                        drag_started = Some(entry.path.clone());
                    }
                    // Hovering a folder only *highlights* it.  The drop is
                    // committed when the button comes up, which is what makes
                    // dragging feel right and stops a drag from "sticking": the
                    // old code armed the target on hover, so letting go anywhere
                    // could still drop into whatever folder happened to be under
                    // the pointer a moment earlier.
                    // The target test is geometric, not `resp.hovered()`: the
                    // response above covers only the *name cell*, so dragging
                    // over a row's size or date column reported "not hovered"
                    // and the folder never lit up - the "нет выделения папки,
                    // в которую собираюсь переместить" report.  It also has to
                    // accept the frame the drag starts on, when `drag_active`
                    // is still false because it is set after the loop.
                    // The row's own band: the name cell grown to the table's
                    // width and to the full row height, so anywhere on the row
                    // counts as "over this folder".
                    let over_row = ctx
                        .input(|i| i.pointer.latest_pos())
                        .map(|p| {
                            egui::Rect::from_min_max(
                                egui::pos2(table_left, resp.rect.top() - 2.0),
                                egui::pos2(table_right, resp.rect.bottom() + 2.0),
                            )
                            .contains(p)
                        })
                        .unwrap_or(false);
                    let dragging_now = self.drag_active || drag_started.is_some();
                    if entry.is_dir && over_row && dragging_now {
                        drag_hover = Some(entry.path.clone());
                        // A 1.5 px outline around the name cell was too quiet to
                        // answer "where will this land?".  Paint the whole row
                        // - a translucent fill plus a solid border - at the
                        // table's own width, which is what Explorer does.
                        // `Row::response()` panics until at least one cell has
                        // been laid out, so the row band is built from the cell
                        // we are drawing in - same height, full table width.
                        let band = ui.max_rect();
                        let row_rect = egui::Rect::from_min_max(
                            egui::pos2(band.left(), resp.rect.top()),
                            egui::pos2(band.right(), resp.rect.bottom()),
                        );
                        ui.painter().rect_filled(
                            row_rect,
                            0.0,
                            Color32::from_rgba_unmultiplied(0, 120, 215, 48),
                        );
                        ui.painter().rect_stroke(
                            row_rect,
                            0.0,
                            egui::Stroke::new(1.5_f32, Color32::from_rgb(0, 150, 255)),
                        );
                        if pointer_released {
                            drop_on = Some(entry.path.clone());
                        }
                    }
                    let mut local: Vec<Command> = Vec::new();
                    resp.context_menu(|ui| simple_context_menu(ui, entry, &app_list, &mut local));
                    for c in local {
                        commands.push((entry.path.clone(), c));
                    }
                    if resp.clicked() {
                        clicked = Some((idx, entry.path.clone()));
                    }
                    if resp.double_clicked() {
                        opened = Some(entry.clone());
                    }
                });
                row.col(|ui| {
                    ui.label(RichText::new(format_date(entry.created)).monospace());
                });
                row.col(|ui| {
                    ui.label(RichText::new(entry.modified_display()).monospace());
                });
                row.col(|ui| {
                    let t = self.type_text(entry);
                    ui.label(RichText::new(t).weak());
                });
            });
        });

        if let Some(key) = clicked_cell.get() {
            self.set_sort(key);
        }
        if let Some(path) = drag_started {
            if !self.current().is_selected(&path) {
                self.current_mut().selection = vec![path.clone()];
            }
            self.drag_paths = self.current().selection.clone();
            self.drag_active = true;
        }
        if let Some(target) = drop_on {
            self.drop_target = Some(target);
        }
        if let Some((idx, path)) = clicked {
            let mods = ctx.input(|i| i.modifiers);
            self.apply_click(idx, &path, mods, entries);
            // Explorer also selects on right-click without clearing a multi-selection.
            if !self.current().is_selected(&path) {
                self.current_mut().selection = vec![path.clone()];
            }
        }
        if let Some(entry) = opened {
            self.open_entry(&entry);
        }
        self.row_rects = std::mem::take(&mut row_rect_out);
        self.finish_drag_and_commands(ctx, entries, commands);
    }

    pub(super) fn list_view(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        entries: &[DirEntry],
    ) {
        let app_list = self.open_with.clone();

        let mut row_rect_out: Vec<(PathBuf, egui::Rect)> = Vec::new();
        // Rubber-band selection.  The background is claimed *before* the table
        // so the rows stack above it: a press that lands on a row belongs to
        // the row, and only a press on the empty strip below the last entry
        // reaches this.
        let band_rect = ui.available_rect_before_wrap();
        let bg = ui.interact(
            band_rect,
            ui.id().with("explorer_band_bg_list"),
            egui::Sense::click_and_drag(),
        );
        let band_pressed = bg.hovered() && ctx.input(|i| i.pointer.primary_pressed());
        if band_pressed && !self.drag_active {
            self.band_start = ctx.input(|i| i.pointer.interact_pos());
        }

        let mut clicked: Option<(usize, PathBuf)> = None;
        let mut opened: Option<DirEntry> = None;
        let mut commands: Vec<(PathBuf, Command)> = Vec::new();
        let mut drag_started: Option<PathBuf> = None;
        let mut drop_on: Option<PathBuf> = None;
        // The folder currently under the pointer during a drag (highlight only).
        let mut drag_hover: Option<PathBuf> = None;
        let pointer_released = ctx.input(|i| i.pointer.primary_released());
        egui::ScrollArea::both()
            // Dragging with the left button is a *selection* gesture here.
            // `drag_to_scroll` would otherwise pan the list when the pointer
            // starts on empty space between rows, which is exactly where a
            // rubber band has to start - the "мешает листать список зажатой
            // ЛКМ" report.  Wheel scrolling is untouched.
            .drag_to_scroll(false)
            .id_salt("listview")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width().max(600.0);
                let cols = ((width / 230.0).floor() as usize).max(1);
                let cell_w = width / cols as f32 - 6.0;
                for chunk_start in (0..entries.len()).step_by(cols) {
                    let chunk = &entries[chunk_start..(chunk_start + cols).min(entries.len())];
                    ui.horizontal(|ui| {
                        for (offset, entry) in chunk.iter().enumerate() {
                            let idx = chunk_start + offset;
                            let selected = self.current().is_selected(&entry.path);
                            ui.allocate_ui(egui::vec2(cell_w, 20.0), |ui| {
                                ui.horizontal(|ui| {
                                    if let Some(id) = self.icon_for(ctx, entry, 16) {
                                        ui.add(egui::Image::new((id, egui::vec2(16.0, 16.0))));
                                    }
                                    let mut text =
                                        RichText::new(truncate_middle(&entry.name, 30)).size(12.0);
                                    if entry.hidden {
                                        text = text.weak();
                                    }
                                    let mut local: Vec<Command> = Vec::new();
                                    let resp = ui.add(
                                        egui::Button::new(text).selected(selected).frame(false),
                                    );
                                    resp.context_menu(|ui| {
                                        simple_context_menu(ui, entry, &app_list, &mut local)
                                    });
                                    commands
                                        .extend(local.into_iter().map(|c| (entry.path.clone(), c)));
                                    if resp.drag_started() {
                                        drag_started = Some(entry.path.clone());
                                    }
                                    if entry.is_dir && resp.hovered() && self.drag_active {
                                        drag_hover = Some(entry.path.clone());
                                        ui.painter().rect_stroke(
                                            resp.rect.expand(1.0),
                                            2.0,
                                            egui::Stroke::new(
                                                1.5_f32,
                                                Color32::from_rgb(0, 150, 255),
                                            ),
                                        );
                                        if pointer_released {
                                            drop_on = Some(entry.path.clone());
                                        }
                                    }
                                    if resp.clicked() {
                                        clicked = Some((idx, entry.path.clone()));
                                    }
                                    if resp.double_clicked() {
                                        opened = Some(entry.clone());
                                    }
                                });
                            });
                        }
                    });
                }
            });
        if let Some((idx, path)) = clicked {
            let mods = ctx.input(|i| i.modifiers);
            self.apply_click(idx, &path, mods, entries);
        }
        if let Some(path) = drag_started {
            if !self.current().is_selected(&path) {
                self.current_mut().selection = vec![path.clone()];
            }
            self.drag_paths = self.current().selection.clone();
            self.drag_active = true;
        }
        if let Some(target) = drop_on {
            self.drop_target = Some(target);
        }
        if let Some(entry) = opened {
            self.open_entry(&entry);
        }
        self.row_rects = std::mem::take(&mut row_rect_out);
        self.finish_drag_and_commands(ctx, entries, commands);
    }

    /// Large icons (Explorer's "Large icons" view) with 48 px shell icons.
    pub(super) fn tiles_view(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        entries: &[DirEntry],
        icon: u32,
    ) {
        let app_list = self.open_with.clone();

        let mut row_rect_out: Vec<(PathBuf, egui::Rect)> = Vec::new();
        // Rubber-band selection.  The background is claimed *before* the table
        // so the rows stack above it: a press that lands on a row belongs to
        // the row, and only a press on the empty strip below the last entry
        // reaches this.
        let band_rect = ui.available_rect_before_wrap();
        let bg = ui.interact(
            band_rect,
            ui.id().with("explorer_band_bg_tiles"),
            egui::Sense::click_and_drag(),
        );
        let band_pressed = bg.hovered() && ctx.input(|i| i.pointer.primary_pressed());
        if band_pressed && !self.drag_active {
            self.band_start = ctx.input(|i| i.pointer.interact_pos());
        }

        let mut clicked: Option<(usize, PathBuf)> = None;
        let mut opened: Option<DirEntry> = None;
        let mut commands: Vec<(PathBuf, Command)> = Vec::new();
        let mut drag_started: Option<PathBuf> = None;
        let mut drop_on: Option<PathBuf> = None;
        // The folder currently under the pointer during a drag (highlight only).
        let mut drag_hover: Option<PathBuf> = None;
        let pointer_released = ctx.input(|i| i.pointer.primary_released());
        // The background context menu's "Icon spacing" slider widens the tiles.
        // Explorer has no such control, the request asks for one, so the gap the
        // user picks is added to the fixed tile width.
        let gap = self.current().spacing.clamp(0.0, 180.0);
        let cell_w = 116.0 + gap;
        let cell_h = icon as f32 + 34.0 + gap * 0.35;
        egui::ScrollArea::vertical()
            // Dragging with the left button is a *selection* gesture here.
            // `drag_to_scroll` would otherwise pan the list when the pointer
            // starts on empty space between rows, which is exactly where a
            // rubber band has to start - the "мешает листать список зажатой
            // ЛКМ" report.  Wheel scrolling is untouched.
            .drag_to_scroll(false)
            .id_salt("tiles")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let avail = ui.available_width().max(320.0);
                let cols = ((avail / cell_w).floor() as usize).max(1);
                for chunk_start in (0..entries.len()).step_by(cols) {
                    let chunk = &entries[chunk_start..(chunk_start + cols).min(entries.len())];
                    ui.horizontal(|ui| {
                        for (offset, entry) in chunk.iter().enumerate() {
                            let idx = chunk_start + offset;
                            let selected = self.current().is_selected(&entry.path);
                            ui.allocate_ui(egui::vec2(cell_w, cell_h), |ui| {
                                ui.vertical_centered(|ui| {
                                    let id = self.icon_for(ctx, entry, icon);
                                    // `ImageButton`/`Button` only sense clicks, so a
                                    // folder tile could never start a drag - which
                                    // is why dragging "worked only for shortcuts".
                                    // An explicit `interact` with `click_and_drag`
                                    // gives every tile the same drag behaviour.
                                    if let Some(id) = id {
                                        ui.add(
                                            egui::ImageButton::new(egui::Image::new((
                                                id,
                                                egui::vec2(icon as f32, icon as f32),
                                            )))
                                            .selected(selected)
                                            .frame(false),
                                        );
                                    } else {
                                        let t = if entry.is_dir { "🗀" } else { "🗎" };
                                        ui.add(
                                            egui::Button::new(
                                                RichText::new(t).size(icon as f32 * 0.7),
                                            )
                                            .selected(selected)
                                            .frame(false),
                                        );
                                    }
                                    let tile_rect = egui::Rect::from_min_size(
                                        ui.cursor().min - egui::vec2(0.0, icon as f32 + 4.0),
                                        egui::vec2(icon as f32 + 8.0, icon as f32),
                                    );
                                    let resp = ui.interact(
                                        tile_rect,
                                        egui::Id::new(("tile_drag", idx)),
                                        egui::Sense::click_and_drag(),
                                    );
                                    row_rect_out.push((entry.path.clone(), resp.rect));
                                    let mut local: Vec<Command> = Vec::new();
                                    resp.context_menu(|ui| {
                                        simple_context_menu(ui, entry, &app_list, &mut local)
                                    });
                                    commands
                                        .extend(local.into_iter().map(|c| (entry.path.clone(), c)));
                                    if resp.drag_started() {
                                        drag_started = Some(entry.path.clone());
                                    }
                                    if entry.is_dir && resp.hovered() && self.drag_active {
                                        drag_hover = Some(entry.path.clone());
                                        ui.painter().rect_stroke(
                                            resp.rect.expand(1.0),
                                            2.0,
                                            egui::Stroke::new(
                                                1.5_f32,
                                                Color32::from_rgb(0, 150, 255),
                                            ),
                                        );
                                        if pointer_released {
                                            drop_on = Some(entry.path.clone());
                                        }
                                    }
                                    if resp.clicked() {
                                        clicked = Some((idx, entry.path.clone()));
                                    }
                                    if resp.double_clicked() {
                                        opened = Some(entry.clone());
                                    }
                                    let name =
                                        RichText::new(truncate_middle(&entry.name, 16)).size(11.0);
                                    let name = if entry.hidden { name.weak() } else { name };
                                    ui.label(name);
                                });
                            });
                        }
                    });
                }
            });
        if let Some((idx, path)) = clicked {
            let mods = ctx.input(|i| i.modifiers);
            self.apply_click(idx, &path, mods, entries);
        }
        if let Some(path) = drag_started {
            if !self.current().is_selected(&path) {
                self.current_mut().selection = vec![path.clone()];
            }
            self.drag_paths = self.current().selection.clone();
            self.drag_active = true;
        }
        if let Some(target) = drop_on {
            self.drop_target = Some(target);
        }
        if let Some(entry) = opened {
            self.open_entry(&entry);
        }
        self.row_rects = std::mem::take(&mut row_rect_out);
        self.finish_drag_and_commands(ctx, entries, commands);
    }

    /// Explorer's "Content" view: rows with a larger icon, name, and metadata.
    pub(super) fn content_view(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        entries: &[DirEntry],
    ) {
        let app_list = self.open_with.clone();

        let mut row_rect_out: Vec<(PathBuf, egui::Rect)> = Vec::new();
        // Rubber-band selection.  The background is claimed *before* the table
        // so the rows stack above it: a press that lands on a row belongs to
        // the row, and only a press on the empty strip below the last entry
        // reaches this.
        let band_rect = ui.available_rect_before_wrap();
        let bg = ui.interact(
            band_rect,
            ui.id().with("explorer_band_bg_content"),
            egui::Sense::click_and_drag(),
        );
        let band_pressed = bg.hovered() && ctx.input(|i| i.pointer.primary_pressed());
        if band_pressed && !self.drag_active {
            self.band_start = ctx.input(|i| i.pointer.interact_pos());
        }

        let mut clicked: Option<(usize, PathBuf)> = None;
        let mut opened: Option<DirEntry> = None;
        let mut commands: Vec<(PathBuf, Command)> = Vec::new();
        egui::ScrollArea::vertical()
            // Dragging with the left button is a *selection* gesture here.
            // `drag_to_scroll` would otherwise pan the list when the pointer
            // starts on empty space between rows, which is exactly where a
            // rubber band has to start - the "мешает листать список зажатой
            // ЛКМ" report.  Wheel scrolling is untouched.
            .drag_to_scroll(false)
            .id_salt("content")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (idx, entry) in entries.iter().enumerate() {
                    let selected = self.current().is_selected(&entry.path);
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 52.0),
                        egui::Sense::click(),
                    );
                    row_rect_out.push((entry.path.clone(), rect));
                    if selected {
                        ui.painter()
                            .rect_filled(rect, 3.0, ui.visuals().selection.bg_fill);
                    }
                    if resp.hovered() {
                        ui.painter().rect_stroke(
                            rect,
                            3.0,
                            egui::Stroke::new(
                                1.0_f32,
                                ui.visuals().widgets.hovered.bg_stroke.color,
                            ),
                        );
                    }
                    let icon_rect = egui::Rect::from_min_size(
                        rect.min + egui::vec2(6.0, 8.0),
                        egui::vec2(36.0, 36.0),
                    );
                    if let Some(id) = self.icon_for(ctx, entry, 32) {
                        ui.put(icon_rect, egui::Image::new((id, egui::vec2(36.0, 36.0))));
                    } else {
                        ui.put(
                            icon_rect,
                            egui::Label::new(if entry.is_dir { "🗀" } else { "🗎" }),
                        );
                    }
                    let name_pos = rect.min + egui::vec2(52.0, 8.0);
                    ui.painter().text(
                        name_pos,
                        egui::Align2::LEFT_TOP,
                        &entry.name,
                        egui::FontId::proportional(13.0),
                        if selected {
                            Color32::WHITE
                        } else {
                            ui.visuals().text_color()
                        },
                    );
                    let meta = if entry.is_dir {
                        String::new()
                    } else {
                        format!(
                            "{} · {}",
                            disk::format_size(entry.size),
                            entry.modified_display()
                        )
                    };
                    ui.painter().text(
                        name_pos + egui::vec2(0.0, 18.0),
                        egui::Align2::LEFT_TOP,
                        &meta,
                        egui::FontId::proportional(11.0),
                        Color32::from_gray(160),
                    );
                    let mut local: Vec<Command> = Vec::new();
                    resp.context_menu(|ui| simple_context_menu(ui, entry, &app_list, &mut local));
                    commands.extend(local.into_iter().map(|c| (entry.path.clone(), c)));
                    if resp.clicked() {
                        clicked = Some((idx, entry.path.clone()));
                    }
                    if resp.double_clicked() {
                        opened = Some(entry.clone());
                    }
                }
            });
        if let Some((idx, path)) = clicked {
            let mods = ctx.input(|i| i.modifiers);
            self.apply_click(idx, &path, mods, entries);
        }
        if let Some(entry) = opened {
            self.open_entry(&entry);
        }
        self.row_rects = std::mem::take(&mut row_rect_out);
        self.finish_drag_and_commands(ctx, entries, commands);
    }
}

/// Right-click menu built without touching `self`, so it can be used inside the
/// table/tile closures that already borrow the app.
pub(super) fn simple_context_menu(
    ui: &mut egui::Ui,
    entry: &DirEntry,
    app_list: &[winrust_core::fileassoc::OpenWith],
    out: &mut Vec<Command>,
) {
    if ui.button(t("Open")).clicked() {
        out.push(Command::Open);
        ui.close_menu();
    }
    if entry.is_dir {
        if ui.button(t("Open in new tab")).clicked() {
            out.push(Command::OpenNewTab);
            ui.close_menu();
        }
    } else {
        if ui.button(t("Edit")).clicked() {
            out.push(Command::Edit);
            ui.close_menu();
        }
        // "Open with": the programs this extension is actually registered
        // for, then the system chooser.  The list comes from the registry
        // (`HKCR\Applications\*\SupportedTypes`, `...\OpenWithList`), so it
        // shows whatever is installed instead of a fixed set.
        if app_list.is_empty() {
            if ui.button(t("Open with…")).clicked() {
                out.push(Command::OpenWith);
                ui.close_menu();
            }
        } else {
            ui.menu_button(t("Open with…"), |ui| {
                ui.set_min_width(220.0);
                let path = entry.path.clone();
                for app in app_list {
                    if ui.button(&app.name).clicked() {
                        out.push(Command::OpenWithProgram(app.command.clone(), path.clone()));
                        ui.close_menu();
                    }
                }
                ui.separator();
                if ui.button(t("Choose another app…")).clicked() {
                    out.push(Command::OpenWith);
                    ui.close_menu();
                }
            });
        }
        if ui.button(t("Run as administrator")).clicked() {
            out.push(Command::RunAsAdmin);
            ui.close_menu();
        }
        if matches!(
            entry.ext.as_str(),
            "zip" | "7z" | "rar" | "tar" | "gz" | "cab"
        ) && ui.button(t("Extract All…")).clicked()
        {
            out.push(Command::ExtractHere);
            ui.close_menu();
        }
    }
    ui.separator();
    if ui.button(t("Cut")).clicked() {
        out.push(Command::Cut);
        ui.close_menu();
    }
    if ui.button(t("Copy")).clicked() {
        out.push(Command::Copy);
        ui.close_menu();
    }
    if ui.button(t("Rename")).clicked() {
        out.push(Command::Rename);
        ui.close_menu();
    }
    if ui.button(t("Delete")).clicked() {
        out.push(Command::Delete);
        ui.close_menu();
    }
    if ui.button(t("Delete permanently")).clicked() {
        out.push(Command::DeletePermanent);
        ui.close_menu();
    }
    ui.separator();
    if ui.button(t("Copy as path")).clicked() {
        out.push(Command::CopyPath);
        ui.close_menu();
    }
    if ui.button(t("Properties")).clicked() {
        out.push(Command::Properties);
        ui.close_menu();
    }
}

/// Format a `FILETIME` (100 ns since 1601) as a local date.
pub(super) fn format_date(ft: u64) -> String {
    if ft == 0 {
        return String::new();
    }
    let unix = ft / 10_000_000u64;
    if unix < 11_644_473_600 {
        return String::new();
    }
    disk::format_local(unix - 11_644_473_600)
}

impl ExplorerApp {
    /// Runs after any view: applies queued context-menu commands, handles
    /// drag-and-drop between rows/folders and repaints while a job runs.
    pub(super) fn finish_drag_and_commands(
        &mut self,
        ctx: &egui::Context,
        _entries: &[DirEntry],
        commands: Vec<(PathBuf, Command)>,
    ) {
        // Context-menu commands (the path is the row they were invoked on).
        for (path, cmd) in commands {
            // Explorer acts on the whole selection when the clicked row is part
            // of it; otherwise it acts on just that row.
            if self.current().is_selected(&path) {
                self.run_selection(cmd);
            } else {
                self.current_mut().selection = vec![path.clone()];
                self.run_selection(cmd);
            }
        }

        // Rubber band.  The band is drawn while the button is down and turns
        // into a selection on release: every entry whose row rectangle it
        // touches gets selected, exactly like the desktop's box.  The row
        // rectangles come from `row_rects`, which the views fill while they
        // draw, so the test uses what was actually on screen.
        if let Some(start) = self.band_start {
            let pointer = ctx.input(|i| i.pointer.interact_pos());
            if let Some(p) = pointer {
                let band = egui::Rect::from_two_pos(start, p);
                if band.width() > 3.0 || band.height() > 3.0 {
                    let painter = ctx.layer_painter(egui::LayerId::new(
                        egui::Order::Foreground,
                        egui::Id::new("explorer_rubber_band"),
                    ));
                    painter.rect_filled(
                        band,
                        0.0,
                        Color32::from_rgba_unmultiplied(0, 120, 215, 48),
                    );
                    painter.rect_stroke(
                        band,
                        0.0,
                        egui::Stroke::new(1.0_f32, Color32::from_rgb(0, 150, 255)),
                    );
                }
            }
            if ctx.input(|i| i.pointer.primary_released()) {
                if let Some(p) = pointer {
                    let band = egui::Rect::from_two_pos(start, p);
                    let add = ctx.input(|i| i.modifiers.ctrl || i.modifiers.command);
                    let mut hits: Vec<PathBuf> = Vec::new();
                    for (path, rect) in &self.row_rects {
                        if band.intersects(*rect) {
                            hits.push(path.clone());
                        }
                    }
                    if !hits.is_empty() || band.width() > 3.0 || band.height() > 3.0 {
                        if add {
                            let mut sel = self.current().selection.clone();
                            for h in hits {
                                if !sel.contains(&h) {
                                    sel.push(h);
                                }
                            }
                            self.current_mut().selection = sel;
                        } else {
                            self.current_mut().selection = hits;
                        }
                    }
                }
                self.band_start = None;
            }
        }

        // Drag & drop (driven by per-row responses, see `register_drop_zone`).
        if let Some(dest) = self.drop_target.take() {
            let src = self.drag_paths.clone();
            let into_self = src.iter().any(|p| p == &dest);
            if !src.is_empty() && !into_self {
                let mut jobs = Vec::new();
                for s in &src {
                    let target = disk::unique_destination(dest.join(file_name_of(s)));
                    jobs.push((s.clone(), target));
                }
                let tab = self.active;
                // Dragging is a *move*, the way Explorer does it on the same
                // volume, and holding Ctrl is what makes it a copy.  This
                // passed `false` unconditionally, so every drag copied and the
                // source stayed behind - the reported bug.  Shift forces a move
                // even across volumes; without it the job falls back to
                // copy-then-delete, which is still a move from the user's side.
                let copy = ctx.input(|i| i.modifiers.command || i.modifiers.ctrl);
                self.start_file_job(jobs, !copy, tab);
                self.status = if copy {
                    format!("Copied {} item(s) → {}", src.len(), dest.display())
                } else {
                    format!("Moved {} item(s) → {}", src.len(), dest.display())
                };
            }
            self.drag_paths.clear();
            self.drag_active = false;
        }
        // A drag ends when the button comes up, wherever the pointer is.  Without
        // this, releasing outside a folder left `drag_active` set for ever: the
        // ghost kept following the cursor and the next click was swallowed as
        // a drop, which is exactly the "перетаскивание залипает" the report
        // saw.
        if ctx.input(|i| i.pointer.primary_released()) && self.drag_active {
            self.drag_active = false;
            self.drag_paths.clear();
            self.drag_ghost = None;
            self.drop_target = None;
        }
        if self.current().selection.is_empty() && self.drag_active {
            self.drag_active = false;
            self.drag_paths.clear();
        }
        if self.job.is_some() || self.current().loading {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }
}
