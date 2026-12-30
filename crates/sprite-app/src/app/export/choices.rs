//! What some formats leave a choice about, in the dialogs for exports.

use eframe::egui::{DragValue, Ui};
use sprite_core::{Color, ExportArea, ImageFormat, Sprite, WriteOptions};

use super::{App, DIALOG_GAP, number_field, theme};
use crate::widgets::{check_box, choices};

/// What goes behind the artwork in files that can't be transparent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Behind {
    #[default]
    White,
    Black,
    /// The one that the right mouse button draws with.
    Right,
}

impl Behind {
    const ALL: [Self; 3] = [Self::White, Self::Black, Self::Right];

    pub(super) fn color(self, right: Color) -> Color {
        match self {
            // Nothing can't be behind anything.
            Self::Right if right[3] != 0 => right,
            Self::White | Self::Right => [255; 4],
            Self::Black => [0, 0, 0, 255],
        }
    }
}

/// Which part of the canvas gets exported.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Part {
    #[default]
    Canvas,
    /// The bounds of what is selected at that time.
    Selection,
    Slice(usize),
}

impl Part {
    pub(super) fn slice(&mut self) -> Option<&mut usize> {
        if let Self::Slice(slice) = self { Some(slice) } else { None }
    }
}

impl App {
    /// The same part, or everything if it is not there any more.
    pub(super) fn known_part(&self, part: Part) -> Part {
        let known = match part {
            Part::Canvas => true,
            Part::Selection => self.project.doc.selection().is_some(),
            Part::Slice(slice) => slice < self.project.doc.sprite().slices().len(),
        };
        if known { part } else { Part::Canvas }
    }

    pub(super) fn part_field(&mut self, ui: &mut Ui, width: f32, part: &mut Part) {
        let mut parts = vec![(Part::Canvas, t!("export.choices.canvas"))];
        if self.project.doc.selection().is_some() {
            parts.push((Part::Selection, t!("export.choices.selection")));
        }
        let names: Vec<String> = self.project.doc.sprite().slices().iter().map(|slice| slice.name.clone()).collect();
        parts.extend(names.iter().enumerate().map(|(slice, name)| (Part::Slice(slice), name.as_str())));
        let chosen = parts.iter().position(|(known, _)| known == part).unwrap_or(0);
        let names: Vec<&str> = parts.iter().map(|(_, name)| *name).collect();
        if let Some(chosen) = self.list_field(ui, width, t!("export.choices.area"), &names, chosen) {
            *part = parts[chosen].0;
        }
    }

    /// The sprite with only that part of it.
    pub(super) fn sprite_part(&self, part: Part) -> Result<Sprite, String> {
        let sprite = self.project.doc.sprite();
        let area = match part {
            Part::Canvas => ExportArea::Canvas,
            Part::Selection => {
                let selection = self.project.doc.selection().ok_or(t!("export.choices.nothing_is_selected"))?;
                let region = sprite.region_within(selection.bounds());
                ExportArea::Region(region.ok_or(t!("export.choices.nothing_on_the_canvas_is_selected"))?)
            }
            Part::Slice(slice) => ExportArea::Slice(slice),
        };
        sprite.area_alone(area).ok_or_else(|| t!("export.choices.nothing_of_the_slice_is_on_the").into())
    }

    /// The fields for a format, if it has any.
    pub(super) fn format_fields(&self, ui: &mut Ui, format: ImageFormat, options: &mut WriteOptions, behind: &mut Behind) {
        let column = (ui.available_width() - DIALOG_GAP) / 2.0;
        if format == ImageFormat::WebP {
            ui.add_space(4.0);
            check_box(ui, &mut options.lossless, t!("export.choices.lossless")).on_hover_text(t!("export.choices.keeps_the_exact_colors_without_it_files"));
        }
        if format == ImageFormat::Jpeg || format == ImageFormat::WebP && !options.lossless {
            ui.add_space(4.0);
            number_field(ui, column, t!("export.choices.quality"), DragValue::new(&mut options.quality).range(1..=100).speed(0.3).suffix(" %"));
        }
        if matches!(format, ImageFormat::Svg | ImageFormat::Css) {
            ui.add_space(4.0);
            let size = DragValue::new(&mut options.pixel_size).range(1..=1000).speed(0.1).suffix(" px");
            number_field(ui, column, t!("export.choices.pixel_size"), size);
        }
        if format == ImageFormat::Css {
            ui.add_space(4.0);
            check_box(ui, &mut options.variables, t!("export.choices.use_variables")).on_hover_text(t!("export.choices.for_the_size_and_for_the_colors"));
        }
        if format.needs_background() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, t!("export.choices.behind_what_is_transparent"));
            let selected = Behind::ALL.iter().position(|known| known == behind);
            if let Some(choice) = choices(ui, &[t!("export.choices.white"), t!("export.choices.black"), t!("export.choices.as_right_color")], selected, 6.0) {
                *behind = Behind::ALL[choice];
            }
        }
        options.background = behind.color(self.secondary.color);
    }
}
