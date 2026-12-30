//! The settings of effects that look at the pixels around one: outlines,
//! matrices and despeckling.

use eframe::egui::{
    CornerRadius, DragValue, Rect, Sense, Stroke, StrokeKind, TextStyle, Ui, Vec2, WidgetInfo,
    accesskit::Role, pos2, vec2,
};
use sprite_core::{Channels, Color, Directions, Effect, Matrix, TRANSPARENT};

use super::{
    App,
    effects::EffectKind,
    menu::Menu,
    theme,
};
use crate::widgets::{check_box, choices, numbers};

/// Directions that are used often.
const SHAPES: [(&str, Directions); 4] = {
    const N: bool = false;
    const Y: bool = true;
    [
        (key!("neighbors.round"), [N, Y, N, Y, N, Y, N, Y, N]),
        (key!("neighbors.square"), [Y, Y, Y, Y, N, Y, Y, Y, Y]),
        (key!("neighbors.horizontal"), [N, N, N, Y, N, Y, N, N, N]),
        (key!("neighbors.vertical"), [N, Y, N, N, N, N, N, Y, N]),
    ]
};

/// Sizes of matrices that there is room to edit.
const SIZES: [usize; 4] = [3, 5, 7, 9];

impl App {
    /// What to start with: the settings that were used last, but the current
    /// colour. `None` for effects that always start from nothing.
    pub(super) fn neighbor_effect(&self, kind: EffectKind) -> Option<(Effect, Channels)> {
        let used = self.used_effects.iter().find(|(used, ..)| *used == kind);
        let used = used.map(|(_, effect, channels)| (effect.clone(), *channels));
        let (mut effect, channels) = used.or_else(|| match kind {
            EffectKind::Outline => {
                let (color, background) = (TRANSPARENT, TRANSPARENT);
                let directions = SHAPES[0].1;
                Some((Effect::Outline { color, background, inside: false, directions }, [true; 4]))
            }
            EffectKind::Matrix => {
                let blur = Matrix::ready_made().into_iter().find(|made| made.name == "Blur")?;
                Some((Effect::Matrix(blur.matrix), [true, true, true, blur.alpha]))
            }
            EffectKind::Despeckle => {
                Some((Effect::Despeckle { width: 3, height: 3 }, [true, true, true, false]))
            }
            _ => None,
        })?;
        if let Effect::Outline { color, background, .. } = &mut effect {
            *color = self.primary.color;
            *background = self.background();
        }
        Some((effect, channels))
    }

    /// Remembers settings for the next time, until the app is closed.
    pub(super) fn keep_effect(&mut self, kind: EffectKind, effect: &Effect, channels: Channels) {
        if matches!(kind, EffectKind::Outline | EffectKind::Matrix | EffectKind::Despeckle) {
            self.used_effects.retain(|(used, ..)| *used != kind);
            self.used_effects.push((kind, effect.clone(), channels));
        }
    }

    /// The colour behind the artwork, if there is no empty pixel. That is what
    /// is in the corner.
    fn background(&self) -> Color {
        let doc = &self.project.doc;
        let sprite = doc.sprite();
        let cel = doc.active_cel();
        let drawn = sprite.layers()[doc.active_layer()].tileset().is_none();
        if drawn && cel.pixels().iter().all(|pixel| sprite.resolve(*pixel)[3] != 0) {
            sprite.resolve(cel.pixels()[0])
        } else {
            TRANSPARENT
        }
    }

    pub(super) fn matrix_settings(&mut self, ui: &mut Ui, matrix: &mut Matrix, channels: &mut Channels) {
        let made = Matrix::ready_made();
        let chosen = made.iter().position(|made| made.matrix == *matrix);
        let mut menu = Menu::default();
        if chosen.is_none() {
            menu.choice(t!("neighbors.custom"), true, made.len());
            menu.separator();
        }
        for (index, made) in made.iter().enumerate() {
            menu.choice(made.label, Some(index) == chosen, index);
        }
        ui.horizontal(|ui| {
            let label = ui.colored_label(theme::colors().muted, t!("neighbors.matrix")).id;
            let width = ui.available_width();
            let picked = self.drop_down(ui, "matrix", width, label, menu);
            if let Some(made) = picked.and_then(|index| made.into_iter().nth(index)) {
                *matrix = made.matrix;
                channels[3] = made.alpha;
            }
        });
        ui.add_space(6.0);

        let size = SIZES.iter().position(|size| *size == matrix.size());
        let labels = ["3 × 3", "5 × 5", "7 × 7", "9 × 9"];
        if let Some(size) = choices(ui, &labels, size, 6.0) {
            *matrix = matrix.resized(SIZES[size]);
        }
        ui.add_space(6.0);
        if size.is_some() {
            matrix_grid(ui, matrix);
        } else {
            ui.colored_label(theme::colors().muted, t!("neighbors.this_one_is_too_large_to_edit"));
        }
        ui.add_space(6.0);
        let mut by_sum = matrix.divisor.is_none();
        let before = matrix.divides_by();
        let (mut divisor, mut bias) = (before, matrix.bias);
        numbers(ui, &mut [(t!("neighbors.divide_by"), &mut divisor, -9999..=9999), (t!("neighbors.add"), &mut bias, -255..=255)]);
        matrix.bias = bias;
        if divisor != before {
            matrix.divisor = Some(divisor);
        }
        let hint = t!("neighbors.keeps_the_picture_as_bright_as_it");
        if check_box(ui, &mut by_sum, t!("neighbors.divide_by_the_sum")).on_hover_text(hint).changed() {
            matrix.divisor = (!by_sum).then_some(before);
        }
    }
}

/// The values, in rows.
fn matrix_grid(ui: &mut Ui, matrix: &mut Matrix) {
    const GAP: f32 = 3.0;
    let size = matrix.size();
    let width = (ui.available_width() - GAP * (size as f32 - 1.0)) / size as f32;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        ui.spacing_mut().button_padding.x = 1.0;
        ui.spacing_mut().interact_size.x = 0.0;
        if size > 5 {
            let small = TextStyle::Small.resolve(ui.style());
            ui.style_mut().override_font_id = Some(small);
        }
        for (row, values) in matrix.values_mut().chunks_mut(size).enumerate() {
            ui.horizontal(|ui| {
                for (column, value) in values.iter_mut().enumerate() {
                    let field = DragValue::new(value).range(-999..=999).speed(0.1);
                    let response = ui.add_sized(vec2(width, 26.0), field);
                    response.on_hover_text(t!("neighbors.row_row_column_column", row = row + 1, column = column + 1));
                }
            });
        }
    });
}

pub(super) fn outline_settings(ui: &mut Ui, inside: &mut bool, directions: &mut Directions) {
    if let Some(choice) = choices(ui, &[t!("neighbors.outside"), t!("neighbors.inside")], Some((*inside).into()), 6.0) {
        *inside = choice == 1;
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        direction_grid(ui, directions);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            for shapes in SHAPES.chunks(2) {
                let labels = [t!(shapes[0].0), t!(shapes[1].0)];
                let selected = shapes.iter().position(|(_, shape)| shape == directions);
                if let Some(choice) = choices(ui, &labels, selected, 6.0) {
                    *directions = shapes[choice].1;
                }
                ui.add_space(4.0);
            }
        });
    });
}

/// The artwork as one pixel, and the ones around it to turn on and off.
fn direction_grid(ui: &mut Ui, directions: &mut Directions) {
    const CELL: f32 = 24.0;
    const NAMES: [&str; 9] =
        [key!("neighbors.up_left"), key!("neighbors.up"), key!("neighbors.up_right"), key!("neighbors.left"), "", key!("neighbors.right"), key!("neighbors.down_left"), key!("neighbors.down"), key!("neighbors.down_right")];
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(CELL * 3.0), Sense::hover());
    let colors = theme::colors();
    for (index, name) in NAMES.into_iter().enumerate() {
        let corner = rect.min + vec2((index % 3) as f32, (index / 3) as f32) * CELL;
        let cell = Rect::from_min_size(pos2(corner.x, corner.y), Vec2::splat(CELL)).shrink(1.0);
        if index == 4 {
            ui.painter().rect_filled(cell, CornerRadius::same(3), colors.muted);
            continue;
        }
        let name = t!(name);
        let on = &mut directions[index];
        let mut response = ui.interact(cell, ui.scope_id().with(("direction", index)), Sense::click());
        if response.clicked() {
            *on = !*on;
            response.mark_changed();
        }
        let hot = response.hovered() || response.has_focus();
        let fill = match (*on, hot) {
            (true, true) => theme::colors().accent_hover,
            (true, false) => theme::colors().accent,
            (false, _) => colors.raised,
        };
        let line = Stroke::new(1.0, if hot { colors.muted } else { colors.edge });
        ui.painter().rect(cell, 3.0, fill, line, StrokeKind::Inside);
        response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, name));
        response.on_hover_text(name);
    }
}
