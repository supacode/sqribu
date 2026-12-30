//! Loading and saving palettes, and choosing one from a list.

use std::path::{Path, PathBuf};

use eframe::egui::{
    self, Align2, FontId, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{
    Color, ColorNames, ImageFormat, PaletteFormat, PaletteOrder, decode_aseprite, decode_still,
    palette::PRESETS,
    palette_from_image,
};

use super::{
    ASEPRITE, App, Command, Dialog, Project, dialog_buttons, enter_pressed, extensions::Place, has_extension, images, menu::Menu,
    stem, theme,
};
use crate::disk::{self, FileDialog, Wanted};
use crate::{shown::sprite_color, widgets::{checker, choices, hex_code, small_icon}};

const ROW: f32 = 46.0;
/// Most colours a sprite's palette can have.
const MOST: usize = sprite_core::MAX_INDEXED;

/// A palette that the user keeps for other sprites.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct OwnPreset {
    name: String,
    colors: Vec<Color>,
    /// The names of some of them, by their place.
    #[serde(default)]
    names: Vec<(usize, String)>,
}

/// To be kept in settings.
fn listed(names: &ColorNames) -> Vec<(usize, String)> {
    names.iter().map(|(place, name)| (place, name.to_owned())).collect()
}

/// The dialog for using another palette.
pub(super) struct PaletteChoice {
    /// One from a file. Otherwise there is a list to choose from.
    loaded: Option<OwnPreset>,
    /// Position in the list, with the user's own ones first and then those of extensions.
    selected: usize,
    /// Whether indexed artwork keeps its positions in the palette.
    keep_positions: bool,
}

impl App {
    pub(super) fn palette_menu(&self, menu: &mut Menu) {
        self.item(menu, Command::PalettePresets);
        self.item(menu, Command::SavePreset);
        menu.separator();
        self.item(menu, Command::LoadDefaultPalette);
        self.item(menu, Command::SaveDefaultPalette);
        menu.separator();
        self.item(menu, Command::LoadPalette);
        self.item(menu, Command::SavePalette);
        menu.separator();
        self.item(menu, Command::PaletteFromSprite);
        self.item(menu, Command::PaletteSize);
        menu.submenu(icon::SELECTION, t!("palettes.selected_colors"), self.selected_colors_menu());
        if self.project.doc.sprite().is_indexed() {
            self.check_item(menu, self.keeps_artwork, Command::ToggleKeepArtwork);
            self.item(menu, Command::RemapArtwork);
        }
        menu.submenu(icon::GRID_FOUR, t!("palettes.swatch_size"), self.swatch_size_menu());
        self.frame_palettes_item(menu);
        menu.separator();
        for order in PaletteOrder::ALL {
            self.item(menu, Command::SortPalette(order));
        }
        self.item(menu, Command::ReversePalette);
        self.added_items(menu, Place::Palette);
    }

    pub(super) fn choose_palette(&mut self) {
        self.dialog = Some(Dialog::Palette(PaletteChoice {
            loaded: None,
            // The first one that comes with the app.
            selected: self.presets.len(),
            keep_positions: false,
        }));
    }

    pub(super) fn ask_for_palette(&mut self) {
        let extensions = PaletteFormat::ALL.map(PaletteFormat::extension);
        let all: Vec<&str> = [&extensions[..], &images::extensions()].concat();
        let dialog = FileDialog::new().set_title(t!("palettes.load_palette")).add_filter(t!("palettes.palettes_sprites_and_images"), &all);
        self.ask_for_file(dialog, Wanted::File, |app, path| app.load_palette(&path));
    }

    /// Uses the palette in a file, or the colours of an image.
    pub fn load_palette(&mut self, path: &Path) {
        match read_palette(path) {
            Ok((colors, names)) => self.offer_palette(stem(path), colors, &names),
            Err(e) => self.fail(key!("could_not.load"), path, &e),
        }
    }

    /// Uses a palette, after asking about the artwork if it is indexed.
    pub(super) fn offer_palette(&mut self, name: String, mut colors: Vec<Color>, names: &ColorNames) {
        let count = colors.len();
        colors.truncate(MOST);
        if self.project.doc.sprite().is_indexed() {
            // What happens to the artwork is up to the user.
            self.dialog = Some(Dialog::Palette(PaletteChoice {
                loaded: Some(OwnPreset {
                    name,
                    colors,
                    names: listed(names),
                }),
                selected: 0,
                keep_positions: false,
            }));
            return;
        }
        self.use_palette(&colors, names, false);
        if count > MOST {
            self.message(t!("palettes.the_palette_has_count_colors_the_first", count = count, most = MOST));
        }
    }

    pub(super) fn save_default_palette(&mut self) {
        let sprite = self.project.doc.sprite();
        let palette = sprite.palette().iter().enumerate();
        // An indexed sprite gets an entry for what is transparent anyway.
        let colors: Vec<Color> = palette.filter(|(i, _)| !sprite.is_transparent_index(*i)).map(|(_, c)| *c).collect();
        if !colors.is_empty() {
            self.default_palette = colors;
            self.message(t!("palettes.new_sprites_start_with_this_palette_from").into());
        }
    }

    /// For the empty sprite that is there before the settings are.
    pub(super) fn start_with_default_palette(&mut self) {
        if self.project.is_unused() {
            self.project = Project::placeholder(&self.ctx, self.project.id(), &self.default_palette);
        }
    }

    pub(super) fn use_palette(&mut self, colors: &[Color], names: &ColorNames, keep_positions: bool) {
        self.project.doc.set_named_palette(colors, names, keep_positions);
        self.palette_moved();
    }

    /// The drawing colors stay, but their entries may be elsewhere.
    pub(super) fn palette_moved(&mut self) {
        self.primary.index = None;
        self.secondary.index = None;
        self.deselect_swatches();
    }

    pub(super) fn ask_where_to_save_palette(&mut self) {
        let name = stem(Path::new(&self.project.file_name()));
        let mut dialog = FileDialog::new()
            .set_title(t!("palettes.save_palette"))
            .set_file_name(format!("{name}.gpl"));
        for format in PaletteFormat::ALL {
            dialog = dialog.add_filter(format.name(), &[format.extension()]);
        }
        for format in writable_images() {
            dialog = dialog.add_filter(t!("palettes.name_image", name = format.name()), format.extensions());
        }
        self.ask_for_file(dialog, Wanted::Save, Self::save_palette);
    }

    /// Writes the palette in the format that the name asks for.
    pub fn save_palette(&mut self, path: PathBuf) {
        let sprite = self.project.doc.sprite();
        let written = write_palette(&path, sprite.palette(), sprite.color_names());
        match written {
            Ok(()) => self.wrote(&path),
            Err(e) => self.fail(key!("could_not.save"), &path, &e),
        }
    }

    pub(super) fn palette_dialog(&mut self, ui: &mut Ui, choice: &mut PaletteChoice) -> bool {
        let enter = enter_pressed(ui.ctx());
        let mut accept = false;
        if let Some(loaded) = &choice.loaded {
            ui.heading(t!("palettes.load_palette"));
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            paint_preset(ui, rect, &loaded.name, "", &loaded.colors);
        } else {
            ui.heading(t!("palettes.palette_presets"));
            ui.add_space(8.0);
            accept = self.preset_list(ui, &mut choice.selected);
        }
        if self.project.doc.sprite().is_indexed() {
            ui.add_space(12.0);
            ui.colored_label(theme::colors().muted, t!("palettes.what_the_artwork_gets"));
            ui.add_space(2.0);
            let selected = usize::from(choice.keep_positions);
            let labels = [t!("palettes.closest_colors"), t!("palettes.colors_at_the_same_positions")];
            if let Some(picked) = choices(ui, &labels, Some(selected), 6.0) {
                choice.keep_positions = picked == 1;
            }
        }
        ui.add_space(12.0);
        let (confirm, cancel) = dialog_buttons(ui, t!("palettes.use_palette"), enter);
        if confirm || accept {
            let own = choice.loaded.as_ref().or(self.presets.get(choice.selected));
            let others = self.extensions.palettes();
            // Not one of the user's own.
            let place = choice.selected.saturating_sub(self.presets.len());
            let (colors, names) = match (own, others.get(place)) {
                (Some(own), _) => (own.colors.clone(), own.names.iter().cloned().collect()),
                (None, Some(other)) => (other.colors.clone(), other.names.clone()),
                (None, None) => {
                    let preset = &PRESETS[place - others.len()];
                    (preset.colors.to_vec(), preset.color_names())
                }
            };
            self.use_palette(&colors, &names, choice.keep_positions);
        }
        confirm || accept || cancel
    }

    /// Returns whether one was double-clicked.
    fn preset_list(&mut self, ui: &mut Ui, selected: &mut usize) -> bool {
        let mut accept = false;
        let mut removed = None;
        let height = (ui.ctx().content_rect().height() - 320.0).clamp(ROW, 8.5 * ROW);
        let list = ScrollArea::vertical().max_height(height).min_scrolled_height(height);
        list.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let own = self.presets.iter().map(|own| (own.name.as_str(), "", &own.colors[..]));
            let ours = PRESETS.iter().map(|preset| (preset.name, preset.author, preset.colors));
            let others = self.extensions.palettes().iter().map(|other| (other.id.as_str(), other.from.as_str(), &other.colors[..]));
            for (index, (name, author, colors)) in own.chain(others).chain(ours).enumerate() {
                // Leaves room for the scroll bar.
                let size = vec2(ui.available_width() - 14.0, ROW);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let on = *selected == index;
                if on || response.hovered() || response.has_focus() {
                    let fill = if on { theme::colors().hover } else { theme::colors().raised };
                    ui.painter().rect_filled(rect, theme::RADIUS, fill);
                }
                if on {
                    let line = Stroke::new(1.5, theme::colors().accent);
                    ui.painter().rect_stroke(rect, theme::RADIUS, line, StrokeKind::Inside);
                }
                paint_preset(ui, rect, name, author, colors);
                response.widget_info(|| {
                    let label = t!("palettes.name_palette", name = name);
                    WidgetInfo::selected(Role::Button, true, on, label)
                });
                if response.clicked() {
                    *selected = index;
                }
                accept |= response.double_clicked();
                if index < self.presets.len() {
                    let corner = pos2(rect.right() - 28.0, rect.top() + 2.0);
                    let area = Rect::from_min_size(corner, vec2(24.0, 22.0));
                    let id = ui.scope_id().with(("remove", index));
                    let label = t!("palettes.delete_preset_name", name = name);
                    if small_icon(ui, area, id, icon::TRASH, &label, false).clicked() {
                        removed = Some(index);
                    }
                }
            }
        });
        if let Some(index) = removed {
            self.presets.remove(index);
            *selected -= usize::from(*selected > index);
            return false;
        }
        accept
    }

    pub(super) fn save_preset_dialog(&mut self, ui: &mut Ui, name: &mut String) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("palettes.save_as_preset"));
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, t!("palettes.name")).id;
        let field = egui::TextEdit::singleline(name)
            .char_limit(60)
            .desired_width(f32::INFINITY);
        ui.add(field).labelled_by(label);
        let trimmed = name.trim();
        let existing = self.presets.iter().position(|own| own.name == trimmed);
        if existing.is_some() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, t!("palettes.replaces_your_preset_with_that_name"));
        }
        ui.add_space(12.0);
        let (save, cancel) = dialog_buttons(ui, t!("palettes.save"), enter);
        // Without a name there would be nothing to choose it by.
        let save = save && !trimmed.is_empty();
        if save {
            self.keep_preset(trimmed.to_owned());
        }
        save || cancel
    }

    /// Keeps the palette, in place of one that has the same name.
    pub(super) fn keep_preset(&mut self, name: String) {
        let sprite = self.project.doc.sprite();
        let preset = OwnPreset { name, colors: sprite.palette().to_vec(), names: listed(sprite.color_names()) };
        match self.presets.iter().position(|own| own.name == preset.name) {
            Some(index) => self.presets[index] = preset,
            None => self.presets.push(preset),
        }
    }

    /// One of the presets by its name, one of an extension, or the default palette.
    pub(super) fn preset(&self, name: &str) -> Option<(Vec<Color>, ColorNames)> {
        if let Some(own) = self.presets.iter().find(|own| own.name == name) {
            return Some((own.colors.clone(), own.names.iter().cloned().collect()));
        }
        if name == "default" {
            return Some((self.default_palette.clone(), ColorNames::default()));
        }
        if let Some(other) = self.extensions.palettes().iter().find(|other| other.id == name) {
            return Some((other.colors.clone(), other.names.clone()));
        }
        let preset = PRESETS.iter().find(|preset| preset.name.eq_ignore_ascii_case(name))?;
        Some((preset.colors.to_vec(), preset.color_names()))
    }

    pub(super) fn save_preset(&mut self) {
        let name = stem(Path::new(&self.project.file_name()));
        self.dialog = Some(Dialog::SavePreset(name));
    }

    /// For a color of the palette, or the one that is chosen.
    pub(super) fn ask_for_color_name(&mut self, place: Option<usize>) {
        if let Some(place) = place.or(self.chosen_colors().first().copied()) {
            let name = self.project.doc.sprite().color_names().get(place).unwrap_or_default().to_owned();
            self.dialog = Some(Dialog::ColorName(place, name));
        }
    }

    pub(super) fn color_name_dialog(&mut self, ui: &mut Ui, place: usize, name: &mut String) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("palettes.name_color"));
        ui.add_space(8.0);
        let palette = self.project.doc.sprite().palette();
        let color = palette.get(place).copied().unwrap_or_default();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
            checker(ui.painter(), rect, 4.0);
            ui.painter().rect_filled(rect, 0.0, sprite_color(color));
            ui.colored_label(theme::colors().muted, t!("palettes.hex_code_number_place", hex_code = hex_code(color), place = place));
        });
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, t!("palettes.name")).id;
        let field = egui::TextEdit::singleline(name)
            .char_limit(60)
            .desired_width(f32::INFINITY);
        let field = ui.add(field).labelled_by(label);
        if ui.memory(|memory| memory.focused().is_none()) {
            field.request_focus();
        }
        ui.add_space(12.0);
        let (set, cancel) = dialog_buttons(ui, t!("palettes.set"), enter);
        if set {
            self.project.doc.set_color_name(place, name);
        }
        set || cancel
    }

    pub(super) fn palette_from_sprite_dialog(&mut self, ui: &mut Ui, limit: &mut usize) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("palettes.palette_from_sprite"));
        ui.add_space(8.0);
        ui.label(t!("palettes.replaces_the_palette_with_the_colors_of"));
        if self.project.doc.sprite().is_indexed() {
            ui.label(t!("palettes.if_there_are_more_than_the_limit"));
        }
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, t!("palettes.colors_at_most")).id;
        let most = MOST - usize::from(self.project.doc.sprite().is_indexed());
        let field = egui::DragValue::new(limit).range(1..=most).speed(0.5);
        ui.add_sized(vec2(ui.available_width(), 32.0), field).labelled_by(label);
        ui.add_space(12.0);
        let (create, cancel) = dialog_buttons(ui, t!("common.create"), enter);
        if create {
            self.project.doc.palette_from_artwork(*limit);
            self.palette_moved();
        }
        create || cancel
    }

    pub(super) fn palette_size_dialog(&mut self, ui: &mut Ui, count: &mut usize) -> bool {
        let enter = enter_pressed(ui.ctx());
        let sprite = self.project.doc.sprite();
        let (now, indexed) = (sprite.palette().len(), sprite.is_indexed());
        ui.heading(t!("palettes.number_of_colors"));
        ui.add_space(8.0);
        ui.label(t!("palettes.new_ones_are_black_and_go_to"));
        if indexed {
            ui.label(t!("palettes.artwork_with_a_removed_color_takes_the"));
        }
        ui.add_space(8.0);
        let label = ui.colored_label(theme::colors().muted, t!("palettes.colors_now_now", now = now)).id;
        let field = egui::DragValue::new(count).range(self.project.doc.palette_sizes()).speed(0.5);
        ui.add_sized(vec2(ui.available_width(), 32.0), field).labelled_by(label);
        ui.add_space(12.0);
        let (set, cancel) = dialog_buttons(ui, t!("palettes.set"), enter);
        if set {
            self.resize_palette(*count);
        }
        set || cancel
    }
}

/// The name of a palette, with all of its colours below.
fn paint_preset(ui: &Ui, rect: Rect, name: &str, author: &str, colors: &[Color]) {
    let inner = rect.shrink2(vec2(10.0, 6.0));
    let painter = ui.painter();
    let text = FontId::proportional(13.0);
    let shown = painter.with_clip_rect(inner.with_max_x(inner.right() - 24.0));
    let name = shown.text(inner.left_top(), Align2::LEFT_TOP, name, text, theme::colors().text);
    let count = match colors.len() {
        1 => t!("palettes.1_color").to_owned(),
        count => t!("palettes.count_colors", count = count),
    };
    let details = if author.is_empty() { count } else { t!("palettes.count_by_author", count = count, author = author) };
    let pos = pos2(name.right() + 8.0, name.center().y);
    let small = FontId::proportional(11.0);
    shown.text(pos, Align2::LEFT_CENTER, details, small, theme::colors().muted);

    let strip = inner.with_min_y(inner.bottom() - 13.0);
    if colors.iter().any(|color| color[3] != 255) {
        checker(painter, strip, 4.0);
    }
    let edge = |i: usize| strip.left() + strip.width() * i as f32 / colors.len() as f32;
    for (i, color) in colors.iter().enumerate() {
        let part = Rect::from_x_y_ranges(edge(i)..=edge(i + 1), strip.y_range());
        painter.rect_filled(part, 0.0, sprite_color(*color));
    }
}

/// Formats for saving the colors as an image.
fn writable_images() -> impl Iterator<Item = ImageFormat> {
    ImageFormat::ALL.into_iter().filter(|format| format.can_write())
}

fn palette_format(path: &Path) -> Option<PaletteFormat> {
    PaletteFormat::from_extension(path.extension()?.to_str()?)
}

/// Writes a palette in the format that the name asks for.
pub(super) fn write_palette(path: &Path, colors: &[Color], names: &ColorNames) -> Result<(), String> {
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    let bytes = if let Some(format) = palette_format(path) {
        format.encode_named(colors, names, &stem(path))
    } else if let Some(format) = writable_images().find(|format| ImageFormat::from_extension(extension) == Some(*format)) {
        format.encode_palette(colors).map_err(|e| e.to_string())?
    } else {
        let known = PaletteFormat::ALL.into_iter().map(PaletteFormat::extension);
        let known = known.chain(writable_images().map(|format| format.extensions()[0]));
        let known: Vec<String> = known.map(|extension| format!(".{extension}")).collect();
        return Err(t!("palettes.the_name_has_to_end_in_one", known = known.join(", ")));
    };
    disk::fs::write(path, bytes).map_err(|e| e.to_string())
}

/// Has colors for an indexed sprite, where one has to be transparent, keep their
/// places. No pixel uses that one.
pub(crate) fn keep_places(sprite: &sprite_core::Sprite, colors: &mut [Color]) {
    if let sprite_core::ColorMode::Indexed { transparent } = sprite.color_mode()
        && colors.iter().all(|color| color[3] != 0)
        && let Some(color) = colors.get_mut(usize::from(transparent))
    {
        color[3] = 0;
    }
}

pub(crate) fn read_palette(path: &Path) -> Result<(Vec<Color>, ColorNames), String> {
    let bytes = disk::fs::read(path).map_err(|e| e.to_string())?;
    if let Some(format) = palette_format(path) {
        return format.decode_named(&bytes).map_err(|e| e.to_string());
    }
    if has_extension(path, ASEPRITE) {
        let loaded = decode_aseprite(&bytes).map_err(|e| e.to_string())?;
        return Ok((loaded.sprite.palette().to_vec(), loaded.sprite.color_names().clone()));
    }
    let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
    let sprite = decode_still(&bytes, extension).map_err(|e| e.to_string())?;
    if !sprite.is_indexed() {
        let colors = palette_from_image(&sprite.flatten(0)).map_err(|e| e.to_string())?;
        return Ok((colors, ColorNames::default()));
    }
    // Images have palettes too, where the last entry may only be there for what
    // is transparent.
    let colors = sprite.palette();
    let last = colors.len() - 1;
    let extra = last > 0 && sprite.is_transparent_index(last) && colors[last][3] == 0;
    Ok((colors[..if extra { last } else { last + 1 }].to_vec(), ColorNames::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_can_be_used() {
        assert_eq!(PRESETS[0].colors, sprite_core::palette::DEFAULT);
        for (index, preset) in PRESETS.iter().enumerate() {
            assert!((2..=MOST).contains(&preset.colors.len()), "{}", preset.name);
            assert!([0, preset.colors.len()].contains(&preset.names.len()), "{}", preset.name);
            let mut colors = preset.colors.to_vec();
            colors.sort_unstable();
            colors.dedup();
            assert_eq!(colors.len(), preset.colors.len(), "{}", preset.name);
            assert!(PRESETS[..index].iter().all(|other| other.name != preset.name));
        }
    }
}
