//! The facts in the line at the bottom: what is under the pointer, and what is
//! measured while something is dragged.

use eframe::egui::{RichText, Sense, Stroke, StrokeKind, Ui, Vec2};
use sprite_core::{Color, Tile};

use super::{App, Drag, Tool, theme};
use crate::{shown::sprite_color, widgets::{checker, hex_code}};

pub(super) const FONT_SIZE: f32 = 12.0;
const SWATCH: f32 = 14.0;
/// What the buttons at the right end need.
pub(super) const BUTTONS: f32 = 330.0;
/// More names of slices would take too much room.
const MOST_NAMES: usize = 2;

pub(super) struct Fact {
    text: String,
    /// A color to show in front of it.
    color: Option<Color>,
    /// Those with the lowest number go first if there is no room for all.
    weight: u8,
}

impl Fact {
    pub(super) fn new(weight: u8, text: String) -> Self {
        Self { text, color: None, weight }
    }
}

/// How far it is from one place to another, both included, and in which direction.
fn way(from: (i32, i32), to: (i32, i32)) -> String {
    let (x, y) = (f64::from(to.0 - from.0), f64::from(to.1 - from.1));
    let angle = (-y).atan2(x).to_degrees().round();
    // There is no such thing as minus nothing.
    format!("{:.1} px  {:.0}°", x.hypot(y), angle + 0.0)
}

impl App {
    /// What is being dragged, in numbers.
    fn measures(&self) -> Option<String> {
        let doc = &self.project.doc;
        let size = |width: i32, height: i32| format!("{width} × {height}");
        Some(match self.drag.as_ref()? {
            Drag::Shape(drag) if self.tool == Tool::Line => {
                let (from, to) = drag.ends();
                t!("status.line_length", length = way(from, to))
            }
            Drag::Shape(drag) => drag.facts(),
            Drag::Artwork(drag) => t!("status.moved_x_y", x = drag.by.0, y = drag.by.1),
            Drag::Move(drag) => {
                let bounds = doc.selection()?.bounds();
                let by = drag.moved_by((bounds.x, bounds.y));
                t!("status.moved_x_y", x = by.0, y = by.1)
            }
            Drag::Gradient(drag) => {
                let (from, to) = drag.ends();
                t!("status.gradient_length", length = way(from, to))
            }
            Drag::Handle(_) => {
                let placement = doc.placement()?;
                let angle = -placement.angle.to_degrees().round() + 0.0;
                t!("status.size_width_height_angle", width = format_args!("{:.0}", placement.width.abs()), height = format_args!("{:.0}", placement.height.abs()), angle = format_args!("{angle:.0}"))
            }
            Drag::Reference(_) => {
                let area = doc.reference_area()?;
                t!("status.picture_width_height", width = format_args!("{:.0}", area.width), height = format_args!("{:.0}", area.height))
            }
            Drag::Select(_) => {
                let bounds = doc.selection()?.bounds();
                t!("status.from_x_y", x = bounds.x, y = bounds.y)
            }
            Drag::Slice(drag) if drag.is_changing() => {
                let bounds = self.slice_key()?.bounds;
                t!("status.slice_at_x_y_size", x = bounds.x, y = bounds.y, size = size(bounds.width, bounds.height))
            }
            Drag::TakeBrush { from, to, .. } => {
                t!("status.brush_size", size = size((to.0 - from.0).abs() + 1, (to.1 - from.1).abs() + 1))
            }
            Drag::Axis(_) => {
                let (x, y) = doc.symmetry_center();
                t!("status.center_x_y", x = f64::from(x) / 2.0, y = f64::from(y) / 2.0)
            }
            _ => return None,
        })
    }

    /// The color, tile and slices at a pixel.
    fn facts_about(&self, (x, y): (i32, i32), facts: &mut Vec<Fact>) {
        let (doc, sprite) = (&self.project.doc, self.project.doc.sprite());
        let (layer, frame) = (doc.active_layer(), doc.active_frame());
        if doc.places_tiles() {
            let set = doc.active_tileset().map(|index| &sprite.tilesets()[index]);
            if let (Some(set), Some(tile)) = (set, sprite.tile_at(layer, frame, x, y)) {
                let flips = [(tile.flip_x, "X"), (tile.flip_y, "Y"), (tile.swap_axes, "D")];
                let flips: String = flips.iter().filter(|(on, _)| *on).map(|(_, name)| *name).collect();
                facts.push(Fact::new(6, match tile {
                    Tile::EMPTY => t!("status.no_tile").to_owned(),
                    tile if flips.is_empty() => t!("status.on_tile_number", number = set.number(tile.index.into())),
                    tile => t!("status.on_tile_number_flips", number = set.number(tile.index.into()), flips = flips),
                }));
            }
        } else if let Some(color) = sprite.color_at(frame, x, y) {
            let mut text = hex_code(color);
            if !matches!(color[3], 0 | 255) {
                text += &format!("  {:.0}%", f32::from(color[3]) / 2.55);
            }
            if let Some(index) = sprite.index_at(layer, frame, x, y) {
                text += &t!("status.index_index", index = index);
            }
            facts.push(Fact { color: Some(color), ..Fact::new(6, text) });
        }
        if self.tool == Tool::Slice || self.display.slices {
            let there = sprite.slices().iter().filter(|slice| {
                slice.visible_key(frame).is_some_and(|key| key.bounds.contains(x, y))
            });
            let names: Vec<_> = there.map(|slice| slice.name.as_str()).collect();
            if !names.is_empty() {
                let more = if names.len() > MOST_NAMES { ", …" } else { "" };
                facts.push(Fact::new(4, t!("status.in_names_more", names = names[..names.len().min(MOST_NAMES)].join(", "), more = more)));
            }
        }
    }

    /// What comes and goes, after the facts that are always there.
    pub(super) fn more_facts(&self, facts: &mut Vec<Fact>) {
        let doc = &self.project.doc;
        let frames = doc.sprite().frames();
        if frames.len() > 1 {
            facts.push(Fact::new(0, format!("{} ms", frames[doc.active_frame()].duration_ms)));
        }
        if let Some(selection) = doc.selection() {
            let bounds = selection.bounds();
            facts.push(Fact::new(5, t!("status.selected_width_height", width = bounds.width, height = bounds.height)));
        }
        facts.extend(self.measures().map(|text| Fact::new(9, text)));
        if let Some(at) = self.hover {
            facts.push(Fact::new(8, format!("X {}  Y {}", at.0, at.1)));
            if self.grid_view.grid.on {
                let (column, row) = doc.layer_grid().cell(at);
                facts.push(Fact::new(4, t!("status.cell_column_row", column = column, row = row)));
            }
            self.facts_about(at, facts);
        }
    }

    /// Shows as many of them as there is room for, next to the buttons.
    pub(super) fn show_facts(ui: &mut Ui, mut facts: Vec<Fact>, buttons: f32) {
        let gap = ui.spacing().item_spacing.x;
        let font = eframe::egui::FontId::proportional(FONT_SIZE);
        let mut widths: Vec<_> = facts
            .iter()
            .map(|fact| {
                let text = ui.painter().layout_no_wrap(fact.text.clone(), font.clone(), theme::colors().muted).size().x;
                text + gap + if fact.color.is_some() { SWATCH + 6.0 } else { 0.0 }
            })
            .collect();
        while widths.iter().sum::<f32>() > ui.available_width() - buttons && facts.len() > 1 {
            let least = (0..facts.len()).min_by_key(|index| facts[*index].weight).unwrap_or(0);
            facts.remove(least);
            widths.remove(least);
        }
        for fact in facts {
            if let Some(color) = fact.color {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::hover());
                if color[3] != 255 {
                    checker(ui.painter(), rect, SWATCH / 2.0);
                }
                ui.painter().rect_filled(rect, 3.0, sprite_color(color));
                ui.painter().rect_stroke(rect, 3.0, Stroke::new(1.0, theme::colors().line), StrokeKind::Inside);
            }
            ui.spacing_mut().item_spacing.x = gap;
            ui.label(RichText::new(fact.text).size(FONT_SIZE).color(theme::colors().muted));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directions_go_counterclockwise() {
        assert_eq!(way((0, 0), (3, -4)), "5.0 px  53°");
        assert_eq!(way((2, 2), (2, 2)), "0.0 px  0°");
        assert_eq!(way((0, 0), (0, 7)), "7.0 px  -90°");
        assert_eq!(way((0, 0), (5, 0)), "5.0 px  0°");
    }
}
