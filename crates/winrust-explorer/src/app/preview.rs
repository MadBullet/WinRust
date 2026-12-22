//! The preview pane and the status bar along the bottom edge.

use super::commands::Command;
use super::state::{truncate_middle, ExplorerApp};
use super::tabs::file_name_of;
use eframe::egui;
use egui::RichText;
use std::path::Path;
use winrust_core::disk;
use winrust_core::shell;
use winrust_core::t;
use winrust_core::tf;

impl ExplorerApp {
    pub(super) fn preview_pane(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let Some(path) = self.current().selected_one().cloned() else {
            ui.add_space(10.0);
            ui.label(RichText::new(t("Select a file to preview")).weak());
            return;
        };
        ui.add_space(6.0);
        let name = file_name_of(&path);

        // A big icon, the name under it — the Windows 11 preview pane.
        ui.vertical_centered(|ui| {
            let size = 64.0;
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(size, size),
                egui::Sense::hover(),
            );
            if let Some(id) = self.icon_for_path(ctx, &path, size as u32) {
                ui.painter().image(
                    id,
                    rect,
                    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    egui::Color32::from_white_alpha(255),
                );
            } else {
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    if path.is_dir() { "📁" } else { "📄" },
                    egui::FontId::proportional(36.0),
                    egui::Color32::from_rgb(230, 235, 242),
                );
            }
            ui.add_space(2.0);
            ui.label(RichText::new(&name).strong().size(14.0));
        });

        ui.add_space(4.0);
        ui.separator();

        // Quick actions under the name: open, copy path, delete, properties.
        // The Icons mimic the row of small actions in the reference pane.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new("ⓘ").size(14.0)).frame(false))
                    .on_hover_text(t("Properties"))
                    .clicked()
                {
                    self.run(path.clone(), Command::Properties);
                }
                if ui
                    .add(egui::Button::new(RichText::new("🗑").size(13.5)).frame(false))
                    .on_hover_text(t("Delete"))
                    .clicked()
                {
                    self.delete_confirm = vec![path.clone()];
                    self.delete_permanent = false;
                }
                if ui
                    .add(egui::Button::new(RichText::new("⧉").size(13.5)).frame(false))
                    .on_hover_text(t("Copy as path"))
                    .clicked()
                {
                    self.run(path.clone(), Command::CopyPath);
                }
                if ui
                    .add(egui::Button::new(RichText::new("↗").size(13.5)).frame(false))
                    .on_hover_text(t("Open"))
                    .clicked()
                {
                    self.run(path.clone(), Command::Open);
                }
            });
        });

        ui.add_space(2.0);

        // "Сведения" — the properties header with a chevron.
        ui.horizontal(|ui| {
            ui.label(RichText::new(t("Overview")).strong().size(11.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new("⌄").weak().size(12.0));
            });
        });
        ui.separator();

        let meta = std::fs::metadata(&path).ok();
        let entry = self
            .current()
            .entries
            .iter()
            .find(|e| e.path == path)
            .cloned();
        let type_text = entry
            .as_ref()
            .map(|e| self.type_text(e))
            .unwrap_or_else(|| "File".to_string());
        let size_text = entry
            .as_ref()
            .map(|e| disk::format_size(e.size))
            .unwrap_or_else(|| "—".to_string());
        let created_text = entry
            .as_ref()
            .map(|e| format_date(e.created))
            .unwrap_or_default();
        let modified_text = entry
            .as_ref()
            .map(|e| e.modified_display())
            .unwrap_or_default();

        egui::Grid::new("preview_meta")
            .num_columns(2)
            .spacing([8.0, 4.0])
            .show(ui, |ui| {
                ui.label(RichText::new("🏷").size(12.5));
                ui.label(RichText::new(t("Type")).weak().size(12.0));
                ui.end_row();
                ui.label(RichText::new("").size(1.0));
                ui.label(type_text);
                ui.end_row();

                if !path.is_dir() {
                    ui.label(RichText::new("💾").size(12.5));
                    ui.label(RichText::new(t("Size")).weak().size(12.0));
                    ui.end_row();
                    ui.label(RichText::new("").size(1.0));
                    ui.label(size_text);
                    ui.end_row();
                }

                if !created_text.is_empty() {
                    ui.label(RichText::new("🗓").size(12.5));
                    ui.label(RichText::new(t("Date created")).weak().size(12.0));
                    ui.end_row();
                    ui.label(RichText::new("").size(1.0));
                    ui.label(created_text);
                    ui.end_row();
                }

                if !modified_text.is_empty() {
                    ui.label(RichText::new("🕘").size(12.5));
                    ui.label(RichText::new(t("Date modified")).weak().size(12.0));
                    ui.end_row();
                    ui.label(RichText::new("").size(1.0));
                    ui.label(modified_text);
                    ui.end_row();
                }

                ui.label(RichText::new("📁").size(12.5));
                ui.label(RichText::new(t("File location")).weak().size(12.0));
                ui.end_row();
                ui.label(RichText::new("").size(1.0));
                ui.label(
                    RichText::new(truncate_middle(&path.display().to_string(), 56))
                        .small()
                        .weak(),
                );
                ui.end_row();
            });

        ui.separator();

        // Text preview for small text files, like Explorer's preview pane.
        if let Some(meta) = &meta {
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let is_text = matches!(
                ext.as_str(),
                "txt"
                    | "md"
                    | "log"
                    | "json"
                    | "toml"
                    | "yaml"
                    | "yml"
                    | "csv"
                    | "rs"
                    | "c"
                    | "h"
                    | "cpp"
                    | "hpp"
                    | "py"
                    | "js"
                    | "ts"
                    | "html"
                    | "css"
                    | "xml"
                    | "ini"
                    | "cfg"
                    | "conf"
                    | "sh"
                    | "bat"
                    | "ps1"
            );
            if is_text && meta.len() <= 64 * 1024 {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    let head: String = text.lines().take(60).collect::<Vec<_>>().join("\n");
                    egui::ScrollArea::vertical()
                        .max_height(260.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(head).monospace().size(11.0))
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                            );
                        });
                }
            }
        }
    }

    /// Icon for an arbitrary path (used by the preview pane).
    pub(super) fn icon_for_path(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        size: u32,
    ) -> Option<egui::TextureId> {
        let key = format!("path:{size}:{}", path.display());
        if let Some(slot) = self.icons.get(&key) {
            return slot.as_ref().map(|t| t.id());
        }
        let info = shell::file_info_sized(path, size);
        let texture = info.icon_rgba.and_then(|rgba| {
            let expected = (size * size * 4) as usize;
            if rgba.len() < expected {
                return None;
            }
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [size as usize, size as usize],
                &rgba[..expected],
            );
            Some(ctx.load_texture(key.clone(), image, egui::TextureOptions::LINEAR))
        });
        let id = texture.as_ref().map(|t| t.id());
        self.icons.insert(key, texture);
        id
    }

    // ------------------------------------------------------------------
    // Status bar: element counts and the selection, right-aligned version.
    // ------------------------------------------------------------------

    pub(super) fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.separator();
        ui.horizontal(|ui| {
            let tab = self.current();
            let files = tab.entries.iter().filter(|e| !e.is_dir).count();
            let dirs = tab.entries.iter().filter(|e| e.is_dir).count();
            let total = files + dirs;
            let selected_paths = tab.selection.clone();
            let selected: Vec<&std::path::PathBuf> = selected_paths.iter().collect();
            let selected_size: u64 = selected_paths
                .iter()
                .filter_map(|p| tab.entries.iter().find(|e| e.path == *p))
                .filter(|e| !e.is_dir)
                .map(|e| e.size)
                .sum();
            let mut text = tf!("{} items", total);
            if !selected.is_empty() {
                let n = selected.len();
                text.push_str(&format!("  ·  {}", tf!("Selected {}", n)));
                if selected_size > 0 {
                    text.push_str(&format!(" · {}", disk::format_size(selected_size)));
                }
                // The dates of a single selected file, like Explorer.
                if let Some(single) = selected.first() {
                    let entry = tab.entries.iter().find(|e| e.path == **single);
                    if let Some(e) = entry {
                        let modified = e.modified_display();
                        if !modified.is_empty() {
                            text.push_str(&format!("  ·  {}: {}", t("Modified"), modified));
                        }
                        let created = format_date(e.created);
                        if !created.is_empty() {
                            text.push_str(&format!("  ·  {}: {}", t("Created"), created));
                        }
                    }
                }
            }
            ui.label(RichText::new(text).small());

            if !self.status.is_empty() {
                ui.separator();
                ui.label(RichText::new(&self.status).small().weak());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("WinRust {}", env!("CARGO_PKG_VERSION")))
                        .small()
                        .weak(),
                );
            });
        });
    }
}

/// Format a `FILETIME` (100 ns since 1601) as a local date.
fn format_date(ft: u64) -> String {
    if ft == 0 {
        return String::new();
    }
    let unix = ft / 10_000_000u64;
    if unix < 11_644_473_600 {
        return String::new();
    }
    disk::format_local(unix - 11_644_473_600)
}
