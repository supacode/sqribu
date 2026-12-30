//! The dialog for making frames out of a sprite sheet.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Painter, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use sprite_core::{CellOrder, Grid, Loaded, SheetCells, Sprite};

use super::{
    App, DIALOG_GAP, Dialog, dialog_buttons, enter_pressed,
    export::{number_field, paint_shaped, picture_box, reduced},
    images, stem, theme,
};
use crate::disk::{self, FileDialog, Wanted};
use crate::{canvas::pixel_size, shown, widgets::check_box};

/// Most lines around cells to draw. More would only cover the picture.
const MOST_OUTLINES: usize = 4096;

pub(super) struct SheetImport {
    /// The file it comes from, if that is not the open sprite.
    file: Option<(PathBuf, Sprite)>,
    cells: SheetCells,
    texture: Option<TextureHandle>,
}

/// Cells as large as those of the grid, as far as they fit.
fn cells_of(sprite: &Sprite) -> SheetCells {
    let Grid { width, height, .. } = sprite.grid();
    SheetCells::sized((width as u32).min(sprite.width()), (height as u32).min(sprite.height()))
}

impl App {
    /// Starts with the open sprite. A file can be chosen instead.
    pub(super) fn ask_about_import(&mut self) {
        self.project.playback = None;
        let doc = &self.project.doc;
        let sprite = doc.sprite();
        let whole = Grid { x: 0, y: 0, width: sprite.width() as i32, height: sprite.height() as i32 };
        // What is selected shows where the first cell is.
        let selected = doc.selection().map(|selection| selection.bounds());
        let selected = selected.map(|bounds| bounds.intersection(whole.cell_bounds((0, 0))));
        let cells = match (selected, self.project.cells) {
            (Some(first), _) if first.width > 0 && first.height > 0 => {
                let (x, y) = (first.x as u32, first.y as u32);
                SheetCells { x, y, ..SheetCells::sized(first.width as u32, first.height as u32) }
            }
            (_, Some(last)) if last.check((sprite.width(), sprite.height())).is_ok() => last,
            _ => cells_of(sprite),
        };
        self.dialog = Some(Dialog::ImportSheet(Box::new(SheetImport { file: None, cells, texture: None })));
    }

    /// The same for a file.
    pub fn import_sheet_file(&mut self, path: PathBuf) {
        let read = disk::fs::read(&path).map_err(|e| e.to_string());
        match read.and_then(|bytes| images::read(&path, &bytes)) {
            Ok(Loaded { mut sprite, has_profile, .. }) => {
                // The dialog shows it, and there is nothing to ask twice.
                self.colors.settle(&mut sprite, has_profile);
                let cells = cells_of(&sprite);
                let import = SheetImport { file: Some((path, sprite)), cells, texture: None };
                self.dialog = Some(Dialog::ImportSheet(Box::new(import)));
            }
            Err(e) => self.fail(key!("could_not.open"), &path, &e),
        }
    }

    pub(super) fn import_dialog(&mut self, ui: &mut Ui, import: &mut SheetImport) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("import.import_sprite_sheet"));
        ui.add_space(4.0);
        let size = {
            let sprite = import.file.as_ref().map_or(self.project.doc.sprite(), |(_, sprite)| sprite);
            (sprite.width(), sprite.height())
        };
        let mut choose = false;
        let gap = 20.0;
        let half = (ui.available_width() - gap) / 2.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(half);
                self.cells_preview(ui, import, size);
                ui.add_space(4.0);
                let name = match &import.file {
                    Some((path, _)) => path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                    None => t!("import.file_name_open", file_name = self.project.file_name()),
                };
                ui.add(egui::Label::new(egui::RichText::new(name).color(theme::colors().muted)).truncate());
                choose = ui.add_sized(vec2(half, 30.0), egui::Button::new(t!("import.choose_file"))).clicked();
            });
            ui.vertical(|ui| {
                ui.set_width(half);
                self.cells_fields(ui, &mut import.cells, size);
            });
        });
        ui.add_space(12.0);

        let (confirm, cancel) = dialog_buttons(ui, t!("import.import"), enter && !choose);
        if choose {
            let dialog = FileDialog::new().add_filter(t!("import.sprites_and_images"), &images::extensions());
            self.ask_from_dialog(dialog, Wanted::File, |app, mut paths| app.import_sheet_file(paths.remove(0)));
            // Either way, this goes on: with the file, or as it was.
            return false;
        }
        if confirm && import.cells.check(size).is_ok() {
            self.import_cells(import);
            return true;
        }
        cancel
    }

    fn import_cells(&mut self, import: &SheetImport) {
        let imported = match &import.file {
            Some((path, sprite)) => sprite.frames_from_sheet(0, &import.cells).map(|sprite| {
                self.recent.add_file(path);
                let name = self.free_name(&stem(path));
                self.add_unsaved(sprite, Some(name));
            }),
            None => {
                let imported = self.project.doc.import_sheet(&import.cells);
                if imported.is_ok() {
                    self.project.forget_places();
                    if self.project.doc.sprite().frames().len() > 1 {
                        self.show_timeline(true);
                    }
                }
                imported
            }
        };
        match imported {
            // They are still right if this gets undone.
            Ok(()) if import.file.is_none() => self.project.cells = Some(import.cells),
            Ok(()) => {}
            Err(e) => self.message(e.to_string()),
        }
    }

    fn cells_fields(&mut self, ui: &mut Ui, cells: &mut SheetCells, size: (u32, u32)) {
        let whole = ui.available_width();
        let column = (whole - DIALOG_GAP) / 2.0;
        let names = CellOrder::ALL.map(CellOrder::name);
        let chosen = CellOrder::ALL.iter().position(|order| *order == cells.order).unwrap_or(0);
        if let Some(chosen) = self.list_field(ui, whole, t!("import.arranged_as"), &names, chosen) {
            cells.order = CellOrder::ALL[chosen];
        }
        ui.add_space(4.0);
        let (mut columns, mut rows) = cells.grid(size);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            let field = egui::DragValue::new(&mut columns).range(0..=size.0).speed(0.05);
            if number_field(ui, column, t!("import.columns"), field).changed() {
                cells.fit_columns(columns.max(1), size.0);
            }
            let field = egui::DragValue::new(&mut rows).range(0..=size.1).speed(0.05);
            if number_field(ui, column, t!("import.rows"), field).changed() {
                cells.fit_rows(rows.max(1), size.1);
            }
        });
        let pixels = |value, least, most| egui::DragValue::new(value).range(least..=most).speed(0.1).suffix(" px");
        for fields in [
            [(t!("import.tile_width"), &mut cells.width, 1, size.0), (t!("import.tile_height"), &mut cells.height, 1, size.1)],
            [(t!("import.offset_x"), &mut cells.x, 0, size.0 - 1), (t!("import.offset_y"), &mut cells.y, 0, size.1 - 1)],
            [(t!("import.padding_x"), &mut cells.gap_x, 0, size.0), (t!("import.padding_y"), &mut cells.gap_y, 0, size.1)],
        ] {
            ui.add_space(4.0);
            let mut changed = [false; 2];
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = DIALOG_GAP;
                for (changed, (label, value, least, most)) in changed.iter_mut().zip(fields) {
                    let field = number_field(ui, column, label, pixels(value, least, most));
                    *changed = field.changed();
                    if label.starts_with("Padding") {
                        field.on_hover_text(t!("import.space_between_tiles"));
                    }
                }
            });
            // Again as many as there is room for.
            if changed[0] {
                cells.columns = None;
            }
            if changed[1] {
                cells.rows = None;
            }
        }
        ui.add_space(4.0);
        if check_box(ui, &mut cells.partial, t!("import.include_partial_tiles"))
            .on_hover_text(t!("import.those_that_the_right_or_the_bottom"))
            .clicked()
        {
            (cells.columns, cells.rows) = (None, None);
        }
    }

    /// The sheet with lines around its cells.
    fn cells_preview(&self, ui: &mut Ui, import: &mut SheetImport, size: (u32, u32)) {
        let SheetImport { file, cells, texture } = import;
        let texture = texture.get_or_insert_with(|| {
            let image = match file {
                Some((_, sprite)) => shown::like_sprite(&sprite.flatten(0), sprite.color_profile(), sprite.is_gray()).into_owned(),
                None => self.project.doc.sprite().flatten(self.project.doc.active_frame()),
            };
            ui.ctx().load_texture("sheet to import", reduced(&image), TextureOptions::NEAREST)
        });
        let count = cells.check(size);
        let caption = match count {
            Ok(1) => t!("import.width_height_px_1_frame", width = size.0, height = size.1),
            Ok(count) => t!("import.width_height_px_count_frames", width = size.0, height = size.1, count = count),
            Err(e) => e.to_string(),
        };
        let room = picture_box(ui, 244.0, &caption);
        let sprite = file.as_ref().map_or(self.project.doc.sprite(), |(_, sprite)| sprite);
        let target = paint_shaped(ui, room, texture, pixel_size(sprite));
        if let Ok(count) = count {
            paint_cells(&ui.painter().with_clip_rect(target), target, cells, size, count);
        }
    }
}

fn paint_cells(painter: &Painter, target: Rect, cells: &SheetCells, size: (u32, u32), count: usize) {
    let scale = target.size() / vec2(size.0 as f32, size.1 as f32);
    let place = |column, row| {
        let cell = cells.cell(column, row);
        let corner = target.min + vec2(cell.x as f32, cell.y as f32) * scale;
        Rect::from_min_size(corner, vec2(cell.width as f32, cell.height as f32) * scale)
    };
    let (columns, rows) = cells.grid(size);
    let first = place(0, 0);
    let all = first.union(place(columns - 1, rows - 1)).intersect(target);
    // What is around all of them is darker.
    let shade = Color32::from_black_alpha(150);
    for (from, to) in [
        (target.min, pos2(target.right(), all.top())),
        (pos2(target.left(), all.bottom()), target.max),
        (pos2(target.left(), all.top()), pos2(all.left(), all.bottom())),
        (pos2(all.right(), all.top()), pos2(target.right(), all.bottom())),
    ] {
        painter.rect_filled(Rect::from_min_max(from, to), 0.0, shade);
    }
    let line = Stroke::new(1.0, theme::colors().accent);
    if count > MOST_OUTLINES || first.size().min_elem() < 3.0 {
        painter.rect_stroke(all, 0.0, line, StrokeKind::Inside);
        return;
    }
    for row in 0..rows {
        for column in 0..columns {
            painter.rect_stroke(place(column, row), 0.0, line, StrokeKind::Inside);
        }
    }
}
