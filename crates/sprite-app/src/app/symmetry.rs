//! The lines that drawing is mirrored at.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, DragValue, Painter, Popup, PopupCloseBehavior, Pos2,
    Sense, Stroke, Ui, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::Symmetry;

use super::{App, theme};
use crate::widgets::{divider, switch_row, toggle_button};

/// How far the lines reach out of the sprite, in points.
const REACH: f32 = 16.0;
const HANDLE: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    LeftRight,
    TopBottom,
    Rising,
    Falling,
}

impl Axis {
    pub(super) const ALL: [Self; 4] =
        [Self::LeftRight, Self::TopBottom, Self::Rising, Self::Falling];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::LeftRight => t!("symmetry.mirror_left_and_right"),
            Self::TopBottom => t!("symmetry.mirror_top_and_bottom"),
            Self::Rising => t!("symmetry.mirror_at_rising_diagonal"),
            Self::Falling => t!("symmetry.mirror_at_falling_diagonal"),
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::LeftRight => icon::SQUARE_SPLIT_HORIZONTAL,
            Self::TopBottom => icon::SQUARE_SPLIT_VERTICAL,
            Self::Rising => icon::ARROW_UP_RIGHT,
            Self::Falling => icon::ARROW_DOWN_RIGHT,
        }
    }

    pub(super) fn is_on(self, mut symmetry: Symmetry) -> bool {
        *self.switch(&mut symmetry)
    }

    fn switch(self, symmetry: &mut Symmetry) -> &mut bool {
        match self {
            Self::LeftRight => &mut symmetry.left_right,
            Self::TopBottom => &mut symmetry.top_bottom,
            Self::Rising => &mut symmetry.rising,
            Self::Falling => &mut symmetry.falling,
        }
    }
}

impl App {
    pub(super) fn toggle_mirror(&mut self, axis: Axis) {
        let mut symmetry = self.project.doc.symmetry();
        let on = axis.switch(&mut symmetry);
        *on = !*on;
        self.project.doc.set_symmetry(symmetry);
    }

    pub(super) fn symmetry_button(&mut self, ui: &mut Ui) {
        let on = self.project.doc.symmetry().is_on();
        let button = toggle_button(ui, icon::BUTTERFLY, t!("symmetry.symmetry"), "", on, true);
        Popup::from_toggle_button_response(&button)
            .frame(theme::floating(12, 12))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.symmetry_settings(ui));
    }

    fn symmetry_settings(&mut self, ui: &mut Ui) {
        let before = self.project.doc.symmetry();
        let mut symmetry = before;
        ui.set_width(236.0);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (rect, _) = ui.allocate_exact_size(vec2(236.0, 24.0), Sense::hover());
        let (font, color) = (theme::semibold(13.0), theme::colors().text);
        let left = rect.left_center();
        ui.painter().text(left, Align2::LEFT_CENTER, t!("symmetry.symmetry"), font, color);

        for (axis, label) in [
            (Axis::LeftRight, t!("symmetry.left_and_right")),
            (Axis::TopBottom, t!("symmetry.top_and_bottom")),
            (Axis::Rising, t!("symmetry.rising_diagonal")),
            (Axis::Falling, t!("symmetry.falling_diagonal")),
        ] {
            switch_row(ui, axis.switch(&mut symmetry), label);
        }
        divider(ui);
        ui.add_space(-6.0);

        let sprite = self.project.doc.sprite();
        let size = (sprite.width(), sprite.height());
        let mut center = self.project.doc.symmetry_center();
        for (label, half, size) in
            [(t!("symmetry.center_x"), &mut center.0, size.0), (t!("symmetry.center_y"), &mut center.1, size.1)]
        {
            ui.horizontal(|ui| {
                let label = ui.colored_label(theme::colors().muted, label).id;
                let layout = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(layout, |ui| {
                    // Lines go between pixels, or through the middle of them.
                    let mut value = f64::from(*half) / 2.0;
                    let field = DragValue::new(&mut value)
                        .range(0.0..=f64::from(size))
                        .speed(0.1)
                        .max_decimals(1)
                        .suffix(" px");
                    if ui.add_sized([84.0, 28.0], field).labelled_by(label).changed() {
                        *half = (value * 2.0).round() as i32;
                    }
                });
            });
        }
        if center != self.project.doc.symmetry_center() {
            symmetry.center = Some(center);
        }
        ui.add_enabled_ui(symmetry.center.is_some(), |ui| {
            if ui.add_sized([236.0, 30.0], egui::Button::new(t!("symmetry.back_to_the_middle"))).clicked() {
                symmetry.center = None;
            }
        });
        if symmetry != before {
            self.project.doc.set_symmetry(symmetry);
        }
    }

    /// Where the lines meet, in half cells. Tiles are mirrored as a whole, so
    /// there this is not quite where it was asked for.
    fn mirror_center(&self) -> (i32, i32) {
        let (center, unit) = (self.project.doc.symmetry_center(), self.project.doc.cell_size());
        (center.0.div_euclid(unit.0), center.1.div_euclid(unit.1))
    }

    /// The position of a corner between cells on screen.
    fn corner_on_screen(&self, x: f32, y: f32) -> Pos2 {
        let (scale, unit) = (self.project.canvas.scale(), self.project.doc.cell_size());
        self.sprite_rect().min + vec2(x * unit.0 as f32, y * unit.1 as f32) * scale
    }

    /// What the straight lines can be dragged by: at their upper and left ends,
    /// or as close to that as is visible.
    fn handles(&self) -> Vec<(Axis, Pos2)> {
        let (x, y) = self.mirror_center();
        let center = self.corner_on_screen(x as f32 / 2.0, y as f32 / 2.0);
        let sprite = self.sprite_rect().expand(REACH);
        let room = self.canvas_rect.shrink(HANDLE + 4.0);
        let symmetry = self.project.doc.symmetry().resolved();
        let handles = [
            (Axis::LeftRight, pos2(center.x, sprite.top().max(room.top()))),
            (Axis::TopBottom, pos2(sprite.left().max(room.left()), center.y)),
        ];
        handles.into_iter().filter(|(axis, _)| axis.is_on(symmetry)).collect()
    }

    /// The line whose handle is at a screen position.
    pub(super) fn axis_at(&self, pos: Pos2) -> Option<Axis> {
        let mut handles = self.handles().into_iter();
        handles.find(|(_, handle)| handle.distance(pos) <= HANDLE + 3.0).map(|(axis, _)| axis)
    }

    pub(super) fn axis_cursor(axis: Axis) -> CursorIcon {
        match axis {
            Axis::LeftRight => CursorIcon::ResizeHorizontal,
            _ => CursorIcon::ResizeVertical,
        }
    }

    pub(super) fn drag_axis(&mut self, axis: Axis, pos: Pos2) {
        let doc = &mut self.project.doc;
        let sprite = self.project.canvas.sprite_rect(self.canvas_rect);
        let cells = (pos - sprite.min) / self.project.canvas.scale();
        let (unit, mut center) = (doc.cell_size(), doc.symmetry_center());
        // To the closest half of a cell.
        let snap = |at: f32, unit: i32, size: u32| {
            let half = (at / unit as f32 * 2.0).round() as i32 * unit;
            half.clamp(0, 2 * size as i32)
        };
        match axis {
            Axis::LeftRight => center.0 = snap(cells.x, unit.0, doc.sprite().width()),
            _ => center.1 = snap(cells.y, unit.1, doc.sprite().height()),
        }
        if center != doc.symmetry_center() {
            let center = Some(center);
            doc.set_symmetry(Symmetry { center, ..doc.symmetry() });
        }
    }

    pub(super) fn paint_symmetry(&self, painter: &Painter) {
        let chosen = self.project.doc.symmetry();
        if !chosen.is_on() {
            return;
        }
        let area = self.sprite_rect().expand(REACH);
        let lines = painter.with_clip_rect(area.intersect(self.canvas_rect));
        let (x, y) = self.mirror_center();
        let grid = self.project.doc.sprite();
        // Long enough to cross all of it from anywhere.
        let far = (grid.width() + grid.height()) as f32 * 2.0;
        let (across, along) = ((x - y).div_euclid(2) as f32, (x + y).div_euclid(2) as f32);
        let center = self.corner_on_screen(x as f32 / 2.0, y as f32 / 2.0);
        for axis in Axis::ALL {
            if !axis.is_on(chosen.resolved()) {
                continue;
            }
            let ends = match axis {
                Axis::LeftRight => [pos2(center.x, area.top()), pos2(center.x, area.bottom())],
                Axis::TopBottom => [pos2(area.left(), center.y), pos2(area.right(), center.y)],
                Axis::Rising => [
                    self.corner_on_screen(along - far, far),
                    self.corner_on_screen(along + far, -far),
                ],
                Axis::Falling => [
                    self.corner_on_screen(across - far, -far),
                    self.corner_on_screen(across + far, far),
                ],
            };
            // Fainter if it is only there because of the others.
            let strength = if axis.is_on(chosen) { 1.0 } else { 0.4 };
            for (width, color) in [(3.0, Color32::from_black_alpha(70)), (1.0, theme::colors().accent_hover)] {
                lines.line_segment(ends, Stroke::new(width, color.gamma_multiply(strength)));
            }
        }
        for (_, handle) in self.handles() {
            painter.circle(handle, HANDLE, theme::colors().accent, Stroke::new(1.5, Color32::WHITE));
        }
    }
}
