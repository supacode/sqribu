//! The dialogs for the size of the sprite and of its canvas.

use eframe::egui::{
    self, Align2, FontId, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, accesskit::Role,
    pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{Bounds, CanvasError, MAX_SIZE, Scaling, Sprite};

use super::{
    App, Dialog, dialog_buttons, dialog_fields, enter_pressed, menu::Menu, size_fields,
    size_preview, theme,
};
use crate::{canvas::pixel_size, widgets::{check_box, checker, choices, numbers, paint_icon}};

/// Offered for resizing, in percent.
const PERCENTAGES: [u32; 4] = [50, 200, 300, 400];

/// Settings for stretching the sprite.
pub(super) struct SpriteSize {
    width: u32,
    height: u32,
    keep_ratio: bool,
    scaling: Scaling,
}

impl SpriteSize {
    fn new(sprite: &Sprite) -> Self {
        Self {
            width: sprite.width(),
            height: sprite.height(),
            keep_ratio: true,
            scaling: Scaling::default(),
        }
    }

    /// Makes the other side fit after one of them was changed.
    fn follow(&mut self, before: (u32, u32), old: (u32, u32)) {
        if !self.keep_ratio {
            return;
        }
        if self.width != before.0 {
            (self.width, self.height) = in_ratio(self.width, old);
        } else if self.height != before.1 {
            (self.height, self.width) = in_ratio(self.height, (old.1, old.0));
        }
    }
}

/// A side of something and what the other one has to be, as far as both are
/// possible. `old` are the same sides before.
fn in_ratio(side: u32, old: (u32, u32)) -> (u32, u32) {
    let other = |side: u32, old: (u32, u32)| (side * old.1 + old.0 / 2) / old.0;
    let wanted = other(side, old);
    if wanted > MAX_SIZE {
        (other(MAX_SIZE, (old.1, old.0)).max(1), MAX_SIZE)
    } else {
        (side, wanted.max(1))
    }
}

/// Settings for cutting or extending the canvas.
pub(super) struct CanvasSize {
    /// The new canvas, seen from the corner of the old one.
    bounds: Bounds,
    /// Which part of the canvas the artwork sticks to when its size changes: 0
    /// for the left or top, 1 for the middle and 2 for the right or bottom.
    anchor: (i32, i32),
    /// Whether to forget about artwork that is outside of it.
    cut: bool,
}

impl CanvasSize {
    fn new(sprite: &Sprite) -> Self {
        Self {
            bounds: whole(sprite),
            anchor: (1, 1),
            cut: false,
        }
    }

    /// Where the corner is with an anchor.
    fn corner(&self, anchor: (i32, i32), old: Bounds) -> (i32, i32) {
        let along = |new: i32, old: i32, anchor: i32| -((new - old) * anchor).div_euclid(2);
        (
            along(self.bounds.width, old.width, anchor.0),
            along(self.bounds.height, old.height, anchor.1),
        )
    }

    fn stick_to(&mut self, anchor: (i32, i32), old: Bounds) {
        self.anchor = anchor;
        (self.bounds.x, self.bounds.y) = self.corner(anchor, old);
    }
}

fn whole(sprite: &Sprite) -> Bounds {
    Bounds {
        x: 0,
        y: 0,
        width: sprite.width() as i32,
        height: sprite.height() as i32,
    }
}

impl App {
    pub(super) fn resize_sprite(&mut self) {
        self.dialog = Some(Dialog::SpriteSize(SpriteSize::new(self.project.doc.sprite())));
    }

    pub(super) fn resize_canvas(&mut self) {
        self.dialog = Some(Dialog::CanvasSize(CanvasSize::new(self.project.doc.sprite())));
    }

    /// The same with settings to start from.
    pub(super) fn open_sprite_size(&mut self, (width, height): (u32, u32), keep_ratio: bool, scaling: Scaling) {
        let [width, height] = [width, height].map(|side| side.clamp(1, MAX_SIZE));
        self.dialog = Some(Dialog::SpriteSize(SpriteSize { width, height, keep_ratio, scaling }));
    }

    pub(super) fn open_canvas_size(&mut self, bounds: Bounds, cut: bool) {
        let size = MAX_SIZE as i32;
        let bounds = Bounds { width: bounds.width.clamp(1, size), height: bounds.height.clamp(1, size), ..bounds };
        self.dialog = Some(Dialog::CanvasSize(CanvasSize { bounds, cut, ..CanvasSize::new(self.project.doc.sprite()) }));
    }

    /// Goes on after the size of the sprite was changed, or could not be.
    pub(super) fn reshaped(&mut self, result: Result<(), CanvasError>) {
        // The artwork is no longer where it was.
        self.project.last_point = None;
        self.project.playback = None;
        if let Err(error) = result {
            self.message(error.to_string());
        }
    }

    pub(super) fn sprite_size_dialog(&mut self, ui: &mut Ui, size: &mut SpriteSize) -> bool {
        let enter = enter_pressed(ui.ctx());
        let sprite = self.project.doc.sprite();
        let old = (sprite.width(), sprite.height());
        ui.heading(t!("resize.resize_sprite"));
        ui.add_space(4.0);
        let preview = size_preview(ui, size.width, size.height, pixel_size(sprite));
        self.project.canvas.paint_sprite(ui.painter(), preview);
        ui.add_space(4.0);

        // Those that are possible.
        let scaled = |percent: u32| (old.0 * percent / 100, old.1 * percent / 100);
        let mut offered = PERCENTAGES.to_vec();
        offered.retain(|percent| {
            let (width, height) = scaled(*percent);
            (1..=MAX_SIZE).contains(&width) && (1..=MAX_SIZE).contains(&height)
        });
        let labels: Vec<_> = offered.iter().map(|percent| format!("{percent}%")).collect();
        let labels: Vec<_> = labels.iter().map(String::as_str).collect();
        let new = (size.width, size.height);
        let selected = offered.iter().position(|percent| scaled(*percent) == new);
        if let Some(choice) = choices(ui, &labels, selected, 6.0) {
            (size.width, size.height) = scaled(offered[choice]);
        }
        ui.add_space(4.0);

        let before = (size.width, size.height);
        let fields = [(t!("resize.width"), &mut size.width), (t!("resize.height"), &mut size.height)];
        size_fields(ui, fields, MAX_SIZE);
        size.follow(before, old);
        ui.add_space(4.0);

        let before = (size.width, size.height);
        let percent = |side: u32, old: u32| f64::from(side) * 100.0 / f64::from(old);
        let shown = (percent(before.0, old.0), percent(before.1, old.1));
        let (mut across, mut down) = shown;
        let field = |value, old: u32| {
            egui::DragValue::new(value)
                .range(percent(1, old)..=percent(MAX_SIZE, old))
                .custom_formatter(|n, _| format!("{}", (n * 10.0).round() / 10.0))
                .speed(percent(1, old) * 0.2)
                .suffix(" %")
        };
        let fields = [
            (t!("resize.width_in_percent"), field(&mut across, old.0)),
            (t!("resize.height_in_percent"), field(&mut down, old.1)),
        ];
        dialog_fields(ui, fields);
        let pixels = |percent: f64, old: u32| {
            ((percent * f64::from(old) / 100.0).round() as u32).clamp(1, MAX_SIZE)
        };
        if across != shown.0 {
            size.width = pixels(across, old.0);
        } else if down != shown.1 {
            size.height = pixels(down, old.1);
        }
        size.follow(before, old);
        ui.add_space(4.0);

        if check_box(ui, &mut size.keep_ratio, t!("resize.keep_proportions")).changed() && size.keep_ratio {
            (size.width, size.height) = in_ratio(size.width, old);
        }
        ui.add_space(4.0);
        let label = ui.colored_label(theme::colors().muted, t!("resize.method")).id;
        let mut menu = Menu::default();
        for (index, scaling) in Scaling::ALL.into_iter().enumerate() {
            menu.choice(scaling.name(), scaling == size.scaling, index);
        }
        let width = ui.available_width();
        if let Some(chosen) = self.drop_down(ui, "scaling", width, label, menu) {
            size.scaling = Scaling::ALL[chosen];
        }
        ui.add_space(12.0);

        let (resize, cancel) = dialog_buttons(ui, t!("resize.resize"), enter);
        if resize {
            let SpriteSize {
                width,
                height,
                scaling,
                ..
            } = *size;
            let result = self.project.doc.resize_sprite(width, height, scaling);
            self.reshaped(result);
        }
        resize || cancel
    }

    pub(super) fn canvas_size_dialog(&mut self, ui: &mut Ui, size: &mut CanvasSize) -> bool {
        let enter = enter_pressed(ui.ctx());
        let old = whole(self.project.doc.sprite());
        ui.heading(t!("resize.resize_canvas"));
        ui.add_space(4.0);
        self.canvas_preview(ui, old, size.bounds);
        ui.add_space(4.0);

        let before = (size.bounds.width as u32, size.bounds.height as u32);
        let (mut width, mut height) = before;
        size_fields(ui, [(t!("resize.width"), &mut width), (t!("resize.height"), &mut height)], MAX_SIZE);
        if (width, height) != before {
            (size.bounds.width, size.bounds.height) = (width as i32, height as i32);
            size.stick_to(size.anchor, old);
        }
        ui.add_space(8.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.vertical(|ui| {
                ui.colored_label(theme::colors().muted, t!("resize.artwork_at"));
                anchors(ui, size, old);
            });
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.colored_label(theme::colors().muted, t!("resize.added_on_each_side"));
                ui.add_space(8.0);
                sides(ui, &mut size.bounds, old);
            });
        });
        ui.add_space(8.0);
        check_box(ui, &mut size.cut, t!("resize.cut_off_artwork_outside"))
            .on_hover_text(t!("resize.otherwise_it_is_kept_and_shows_again"));
        if self.project.doc.splits_tiles((size.bounds.x, size.bounds.y)) {
            ui.add_space(4.0);
            let note = t!("resize.tilemaps_will_not_line_up_with_their");
            ui.colored_label(theme::colors().muted, note);
        }
        ui.add_space(12.0);

        let (resize, cancel) = dialog_buttons(ui, t!("resize.resize"), enter);
        if resize {
            let doc = &mut self.project.doc;
            let result = if size.cut { doc.cut_canvas(size.bounds) } else { doc.set_canvas(size.bounds) };
            self.reshaped(result);
        }
        resize || cancel
    }

    /// The new canvas with the artwork on it, and what gets cut off.
    fn canvas_preview(&self, ui: &mut Ui, old: Bounds, new: Bounds) {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 156.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 10.0, theme::colors().canvas);
        let caption = 28.0;
        let mut room = rect.shrink(14.0);
        room.max.y = rect.bottom() - caption;

        let pixel = pixel_size(self.project.doc.sprite());
        let to_rect = |bounds: Bounds| {
            let min = vec2(bounds.x as f32, bounds.y as f32) * pixel;
            Rect::from_min_size(min.to_pos2(), vec2(bounds.width as f32, bounds.height as f32) * pixel)
        };
        let label = format!("{} × {} px", new.width, new.height);
        let (old, new) = (to_rect(old), to_rect(new));
        let all = old.union(new);
        let scale = (room.width() / all.width()).min(room.height() / all.height());
        let place = |part: Rect| {
            let min = room.center() + (part.min - all.center()) * scale;
            Rect::from_min_size(min, (part.size() * scale).max(Vec2::splat(1.0)))
        };
        let (old, new) = (place(old), place(new));
        checker(painter, new, 6.0);
        self.project.canvas.paint_sprite(painter, old);
        // Dims what is outside of the new canvas.
        let shade = theme::colors().canvas.gamma_multiply(0.75);
        let across = old.x_range();
        let kept = old.y_range().intersection(new.y_range());
        for part in [
            Rect::from_x_y_ranges(across, old.top()..=new.top().min(old.bottom())),
            Rect::from_x_y_ranges(across, new.bottom().max(old.top())..=old.bottom()),
            Rect::from_x_y_ranges(old.left()..=new.left().min(old.right()), kept),
            Rect::from_x_y_ranges(new.right().max(old.left())..=old.right(), kept),
        ] {
            if part.is_positive() {
                painter.rect_filled(part, 0.0, shade);
            }
        }
        painter.rect_stroke(new, 0.0, Stroke::new(1.5, theme::colors().accent), StrokeKind::Outside);

        let pos = pos2(rect.center().x, rect.bottom() - caption / 2.0);
        let font = FontId::proportional(12.0);
        painter.text(pos, Align2::CENTER_CENTER, &label, font, theme::colors().muted);
        response.widget_info(|| {
            WidgetInfo::labeled(Role::Label, true, t!("resize.preview_label", label = label))
        });
    }
}

/// Nine places for the artwork on the new canvas.
fn anchors(ui: &mut Ui, size: &mut CanvasSize, old: Bounds) {
    const CELL: f32 = 26.0;
    const GAP: f32 = 2.0;
    let icons = [
        [icon::ARROW_UP_LEFT, icon::ARROW_UP, icon::ARROW_UP_RIGHT],
        [icon::ARROW_LEFT, icon::DOT, icon::ARROW_RIGHT],
        [icon::ARROW_DOWN_LEFT, icon::ARROW_DOWN, icon::ARROW_DOWN_RIGHT],
    ];
    let names = [
        [t!("resize.top_left"), t!("resize.top"), t!("resize.top_right")],
        [t!("resize.left_edge"), t!("resize.center"), t!("resize.right_edge")],
        [t!("resize.bottom_left"), t!("resize.bottom_edge"), t!("resize.bottom_right")],
    ];
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(3.0 * CELL + 2.0 * GAP), Sense::hover());
    let colors = theme::colors();
    let current = (size.bounds.x, size.bounds.y);
    // Numbers typed for the sides may lead to somewhere else.
    let fits = size.corner(size.anchor, old) == current;
    for y in 0..3 {
        for x in 0..3 {
            let min = rect.min + vec2(x as f32, y as f32) * (CELL + GAP);
            let cell = Rect::from_min_size(min, Vec2::splat(CELL));
            let name = names[y][x];
            let anchor = (x as i32, y as i32);
            let selected = fits && size.anchor == anchor;
            let response = ui.interact(cell, ui.scope_id().with(name), Sense::click());
            let hot = response.hovered() || response.has_focus();
            let fill = if selected {
                theme::colors().accent
            } else if hot {
                colors.hover
            } else {
                colors.raised
            };
            ui.painter().rect_filled(cell, 4.0, fill);
            let color = if selected { theme::colors().on_accent } else { colors.muted };
            paint_icon(ui.painter(), cell, icons[y][x], 14.0, color);
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, name));
            if response.on_hover_text(name).clicked() {
                size.stick_to(anchor, old);
            }
        }
    }
}

/// How much the canvas grows on each side. Less than nothing cuts it off.
fn sides(ui: &mut Ui, bounds: &mut Bounds, old: Bounds) {
    let right = |bounds: &Bounds| bounds.x + bounds.width - old.width;
    let bottom = |bounds: &Bounds| bounds.y + bounds.height - old.height;
    let mut added = [-bounds.x, right(bounds), -bounds.y, bottom(bounds)];
    let before = added;
    // Something has to be left, and not too much.
    let range = |added: i32, length: i32| added + 1 - length..=added + MAX_SIZE as i32 - length;
    let ranges = [
        range(added[0], bounds.width),
        range(added[1], bounds.width),
        range(added[2], bounds.height),
        range(added[3], bounds.height),
    ];
    let [left_side, right_side, top_side, bottom_side] = &mut added;
    let [left_range, right_range, top_range, bottom_range] = ranges;
    numbers(
        ui,
        &mut [
            (t!("resize.left"), left_side, left_range),
            (t!("resize.right"), right_side, right_range),
            (t!("resize.top"), top_side, top_range),
            (t!("resize.bottom"), bottom_side, bottom_range),
        ],
    );
    if added != before {
        let [left, right, top, bottom] = added;
        *bounds = Bounds {
            x: -left,
            y: -top,
            width: old.width + left + right,
            height: old.height + top + bottom,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proportions_are_kept_within_the_limits() {
        assert_eq!(in_ratio(64, (32, 16)), (64, 32));
        assert_eq!(in_ratio(1, (100, 10)), (1, 1));
        assert_eq!(in_ratio(4096, (10, 20)), (2048, 4096));
        assert_eq!(in_ratio(4096, (4096, 1)), (4096, 1));
    }

    #[test]
    fn the_artwork_sticks_to_its_anchor() {
        let old = whole(&Sprite::new(10, 10));
        let mut size = CanvasSize::new(&Sprite::new(10, 10));
        (size.bounds.width, size.bounds.height) = (16, 4);
        for (anchor, corner) in [((0, 0), (0, 0)), ((1, 1), (-3, 3)), ((2, 2), (-6, 6))] {
            size.stick_to(anchor, old);
            assert_eq!((size.bounds.x, size.bounds.y), corner);
        }
    }
}
