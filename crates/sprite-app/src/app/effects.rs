//! The dialogs for effects. The canvas shows what comes out of them.

use eframe::egui::{
    CursorIcon, Key, PointerButton, Pos2, Rect, Response, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{Adjustment, CelRange, Channels, Color, Curve, Effect, HueModel, MAX_DESPECKLE, Tiled};

use super::{App, Dialog, dialog_buttons, enter_pressed, neighbors::outline_settings, theme};
use crate::{
    color_picker::ColorPicker,
    widgets::{check_box, choices, icon_button, numbers, slider, swatch},
};

/// The effects that there is a dialog for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EffectKind {
    ReplaceColor,
    Invert,
    BrightnessContrast,
    HueSaturation,
    Curve,
    Outline,
    Matrix,
    Despeckle,
}

impl EffectKind {
    pub const ALL: [Self; 8] = [
        Self::ReplaceColor,
        Self::Invert,
        Self::BrightnessContrast,
        Self::HueSaturation,
        Self::Curve,
        Self::Outline,
        Self::Matrix,
        Self::Despeckle,
    ];

    /// Whether the pixels around one matter for its new colour.
    pub fn looks_around(self) -> bool {
        matches!(self, Self::Outline | Self::Matrix | Self::Despeckle)
    }

    /// Its entry in the menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::ReplaceColor => t!("effects.replace_color"),
            Self::Invert => t!("effects.invert_colors"),
            Self::BrightnessContrast => t!("effects.brightness_and_contrast"),
            Self::HueSaturation => t!("effects.hue_and_saturation"),
            Self::Curve => t!("effects.color_curve"),
            Self::Outline => t!("effects.outline"),
            Self::Matrix => t!("effects.blur_sharpen_and_more"),
            Self::Despeckle => t!("effects.despeckle"),
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::ReplaceColor => t!("effects.replace_color_2"),
            Self::Invert => t!("effects.invert_colors_2"),
            Self::BrightnessContrast => t!("effects.brightness_and_contrast_2"),
            Self::HueSaturation => t!("effects.hue_and_saturation_2"),
            Self::Curve => t!("effects.color_curve_2"),
            Self::Outline => t!("effects.outline_2"),
            Self::Matrix => t!("effects.blur_sharpen_and_more_2"),
            Self::Despeckle => t!("effects.despeckle_2"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::ReplaceColor => icon::PAINT_ROLLER,
            Self::Invert => icon::CIRCLE_HALF,
            Self::BrightnessContrast => icon::SUN_DIM,
            Self::HueSaturation => icon::SLIDERS_HORIZONTAL,
            Self::Curve => icon::CHART_LINE,
            Self::Outline => icon::RECTANGLE_DASHED,
            Self::Matrix => icon::DROP,
            Self::Despeckle => icon::BROOM,
        }
    }
}

/// An effect being set up.
pub(super) struct EffectDialog {
    kind: EffectKind,
    effect: Effect,
    channels: Channels,
    /// The cels that were selected.
    cels: CelRange,
    /// Whether to change all cels instead of those.
    all: bool,
    /// Whether to change the palette, in an indexed sprite.
    palette: bool,
    tiled: Tiled,
    /// Whether the canvas shows it.
    preview: bool,
    /// What the canvas shows by now.
    shown: Option<Adjustment>,
    picker: ColorPicker,
    /// Whether the picker is about the second colour, such as the new one.
    picks_new: bool,
    /// The point of the curve that was used last.
    point: usize,
}

impl EffectDialog {
    fn adjustment(&self) -> Adjustment {
        Adjustment {
            effect: self.effect.clone(),
            channels: self.channels,
            cels: (!self.all).then_some(self.cels),
            palette: self.palette,
            tiled: self.tiled,
        }
    }
}

impl App {
    pub(super) fn start_effect(&mut self, kind: EffectKind) {
        self.project.playback = None;
        if let Some((effect, channels)) = self.neighbor_effect(kind) {
            return self.open_effect(kind, effect, channels, false);
        }
        let doc = &self.project.doc;
        let effect = match kind {
            EffectKind::ReplaceColor => Effect::Replace {
                from: self.primary.color,
                to: self.secondary.color,
                tolerance: 0,
            },
            EffectKind::Invert => Effect::Invert,
            EffectKind::BrightnessContrast => Effect::BrightnessContrast {
                brightness: 0,
                contrast: 0,
            },
            EffectKind::HueSaturation => Effect::HueSaturation {
                model: HueModel::default(),
                adds: false,
                hue: 0,
                saturation: 0,
                lightness: 0,
                alpha: 0,
            },
            _ => Effect::Curve(Curve::default()),
        };
        // With a selection, only that is meant.
        let palette = kind != EffectKind::ReplaceColor && doc.selection().is_none();
        let palette = palette && doc.sprite().is_indexed();
        let alpha = !matches!(kind, EffectKind::Invert | EffectKind::Curve);
        self.open_effect(kind, effect, [true, true, true, alpha], palette);
    }

    pub(super) fn open_effect(&mut self, kind: EffectKind, effect: Effect, channels: Channels, palette: bool) {
        self.dialog = Some(Dialog::Effect(Box::new(EffectDialog {
            kind,
            effect,
            channels,
            cels: self.selected_cels(),
            all: false,
            palette,
            tiled: self.project.doc.tiled(),
            preview: true,
            shown: None,
            picker: ColorPicker::default(),
            picks_new: false,
            point: 1,
        })));
    }

    pub(super) fn effect_dialog(&mut self, ui: &mut Ui, dialog: &mut EffectDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(dialog.kind.title());
        ui.add_space(8.0);
        // Small windows have no room for all of it, but the buttons always show.
        let most = ui.ctx().content_rect().height() - 150.0;
        // Without the minimum it would stay as low as the last dialog was.
        let area = ScrollArea::vertical().max_height(most).min_scrolled_height(most);
        area.show(ui, |ui| self.effect_settings(ui, dialog));
        ui.add_space(12.0);

        let (apply, cancel) = dialog_buttons(ui, t!("common.apply"), enter);
        if apply {
            self.project.doc.adjust(&dialog.adjustment());
            self.keep_effect(dialog.kind, &dialog.effect, dialog.channels);
        } else if !cancel {
            self.show_effect(dialog);
        }
        apply || cancel
    }

    fn effect_settings(&mut self, ui: &mut Ui, dialog: &mut EffectDialog) {
        let gray = self.project.doc.sprite().is_gray();
        match &mut dialog.effect {
            Effect::Invert => {}
            Effect::Replace { from, to, tolerance } => {
                ui.horizontal(|ui| {
                    let ends = [(t!("effects.from"), t!("effects.old_color"), *from), (t!("effects.to"), t!("effects.new_color"), *to)];
                    two_colors(ui, ends, &mut dialog.picks_new);
                    if icon_button(ui, icon::ARROWS_LEFT_RIGHT, t!("effects.swap_old_and_new"), "", true).clicked() {
                        std::mem::swap(from, to);
                    }
                });
                ui.add_space(4.0);
                dialog.picker.square_ui(ui, if dialog.picks_new { to } else { from });
                ui.add_space(4.0);
                let mut value = (*tolerance).into();
                amount(ui, t!("effects.tolerance"), &mut value, 0..=255, "");
                *tolerance = value as u8;
                ui.add_space(4.0);
                ui.colored_label(theme::colors().muted, t!("effects.click_the_canvas_to_pick_a_color"));
            }
            Effect::Outline { color, background, inside, directions } => {
                outline_settings(ui, inside, directions);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let ends = [
                        (t!("effects.line"), t!("effects.outline_color"), *color),
                        (t!("effects.background"), t!("effects.background_color"), *background),
                    ];
                    two_colors(ui, ends, &mut dialog.picks_new);
                });
                ui.add_space(4.0);
                dialog.picker.square_ui(ui, if dialog.picks_new { background } else { color });
                ui.add_space(4.0);
                let text = if dialog.picks_new {
                    t!("effects.counts_as_empty_like_what_is_transparent")
                } else {
                    t!("effects.click_the_canvas_to_pick_a_color")
                };
                ui.colored_label(theme::colors().muted, text);
            }
            Effect::Matrix(matrix) => self.matrix_settings(ui, matrix, &mut dialog.channels),
            Effect::Despeckle { width, height } => {
                for (label, size) in [(t!("effects.width"), width), (t!("effects.height"), height)] {
                    let mut value = (*size).into();
                    amount(ui, label, &mut value, 1..=MAX_DESPECKLE.into(), " px");
                    *size = value as u8;
                }
                let text = t!("effects.gives_each_pixel_the_middle_color_of");
                ui.colored_label(theme::colors().muted, text);
            }
            Effect::BrightnessContrast { brightness, contrast } => {
                amount(ui, t!("effects.brightness"), brightness, -100..=100, " %");
                amount(ui, t!("effects.contrast"), contrast, -100..=100, " %");
            }
            Effect::HueSaturation { model, adds, hue, saturation, lightness, alpha } => {
                let selected = usize::from(*model == HueModel::Hsv);
                if let Some(choice) = choices(ui, &["HSL", "HSV"], Some(selected), 6.0) {
                    *model = [HueModel::Hsl, HueModel::Hsv][choice];
                }
                ui.add_space(4.0);
                let light = if *model == HueModel::Hsl { t!("effects.lightness") } else { t!("effects.value") };
                if !gray {
                    amount(ui, t!("effects.hue"), hue, -180..=180, "°");
                    amount(ui, t!("effects.saturation"), saturation, -100..=100, " %");
                }
                amount(ui, light, lightness, -100..=100, " %");
                amount(ui, t!("effects.alpha"), alpha, -100..=100, " %");
                ui.add_space(4.0);
                check_box(ui, adds, t!("effects.add_instead_of_multiplying"))
                    .on_hover_text(t!("effects.changes_all_colors_by_as_much_and"));
            }
            Effect::Curve(curve) => curve_editor(ui, curve, &mut dialog.point),
        }
        ui.add_space(10.0);

        // An outline without some of its color would be a different color.
        if dialog.kind != EffectKind::Outline {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if gray {
                    let [red, green, blue, alpha] = &mut dialog.channels;
                    check_box(ui, red, t!("effects.gray"));
                    (*green, *blue) = (*red, *red);
                    if dialog.kind != EffectKind::BrightnessContrast {
                        check_box(ui, alpha, t!("effects.alpha"));
                    }
                    return;
                }
                let labels = [t!("effects.red"), t!("effects.green"), t!("effects.blue"), t!("effects.alpha")];
                // Brightness has nothing to do with how opaque something is.
                let count = if dialog.kind == EffectKind::BrightnessContrast { 3 } else { 4 };
                for (label, on) in labels.into_iter().zip(&mut dialog.channels).take(count) {
                    check_box(ui, on, label);
                }
            });
            ui.add_space(8.0);
        }

        if dialog.kind.looks_around() {
            let hint = t!("effects.for_patterns_what_is_at_the_opposite");
            check_box(ui, &mut dialog.tiled.x, t!("effects.repeat_left_and_right")).on_hover_text(hint);
            check_box(ui, &mut dialog.tiled.y, t!("effects.repeat_up_and_down")).on_hover_text(hint);
            ui.add_space(8.0);
        } else if self.project.doc.sprite().is_indexed() {
            check_box(ui, &mut dialog.palette, t!("effects.change_the_palette"))
                .on_hover_text(t!("effects.changes_all_artwork_at_once_otherwise_pixels"));
            ui.add_space(8.0);
        }
        ui.add_enabled_ui(!dialog.palette, |ui| {
            let labels = [t!("effects.selected_cels"), t!("effects.all_cels")];
            if let Some(choice) = choices(ui, &labels, Some(dialog.all.into()), 6.0) {
                dialog.all = choice == 1;
            }
        });
        if let Some(note) = self.effect_note(dialog) {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, note);
        }
        ui.add_space(8.0);
        check_box(ui, &mut dialog.preview, t!("effects.show_on_canvas"));
    }

    /// What may come unexpected.
    fn effect_note(&self, dialog: &EffectDialog) -> Option<&'static str> {
        let doc = &self.project.doc;
        let sprite = doc.sprite();
        if dialog.palette {
            let selected = doc.selection().is_some();
            return selected.then_some(t!("effects.the_palette_is_for_all_artwork_not"));
        }
        let cels = (!dialog.all).then_some(&dialog.cels);
        if !doc.has_cels_to_adjust(cels) {
            return Some(t!("effects.there_is_no_artwork_that_can_be"));
        }
        let mut layers = sprite.layers().iter().enumerate();
        let tiles = layers.any(|(index, layer)| {
            layer.tileset().is_some() && (dialog.all || dialog.cels.layers().contains(&index))
        });
        tiles.then_some(if dialog.kind.looks_around() {
            t!("effects.tiles_change_everywhere_that_they_are_used")
        } else {
            t!("effects.tiles_change_everywhere_that_they_are_used_2")
        })
    }

    /// Brings the canvas up to date.
    fn show_effect(&mut self, dialog: &mut EffectDialog) {
        let wanted = dialog.preview.then(|| dialog.adjustment());
        if wanted != dialog.shown {
            match &wanted {
                Some(adjustment) => self.project.doc.preview(adjustment),
                None => self.project.doc.end_preview(),
            }
            dialog.shown = wanted;
        }
    }

    /// Takes a colour from the canvas behind the dialog.
    pub(super) fn pick_for_effect(&mut self, dialog: &mut EffectDialog, behind: &Response) {
        let over = |pos: &Pos2| self.canvas_rect.contains(*pos);
        let Some(pos) = behind.hover_pos().filter(over) else {
            return;
        };
        if !matches!(dialog.kind, EffectKind::ReplaceColor | EffectKind::Outline) {
            return;
        }
        behind.ctx.set_cursor_icon(CursorIcon::Crosshair);
        if !behind.clicked() {
            return;
        }
        let doc = &self.project.doc;
        let (x, y) = doc.wrap_pixel(self.project.canvas.pixel_at(pos, self.canvas_rect));
        // As it was, or picking the same place again would find something else.
        let found = doc.without_preview().color_at(doc.active_frame(), x, y);
        let Some(found) = found else {
            return;
        };
        if let Effect::Replace { from: first, to: second, .. }
        | Effect::Outline { color: first, background: second, .. } = &mut dialog.effect
        {
            *(if dialog.picks_new { second } else { first }) = found;
            behind.ctx.request_repaint();
        }
    }

    /// Makes sure that no sprite goes on showing an effect without its dialog.
    pub(super) fn end_previews(&mut self) {
        if !matches!(self.dialog, Some(Dialog::Effect(_) | Dialog::Conversion(_))) {
            self.project.doc.end_preview();
        }
        for project in &mut self.others {
            project.doc.end_preview();
        }
    }
}

/// Two colours with their labels and names, one of which the picker is about.
pub(super) fn two_colors(ui: &mut Ui, colors: [(&str, &str, Color); 2], second: &mut bool) {
    for (index, (label, name, color)) in colors.into_iter().enumerate() {
        let this = index == 1;
        let response = swatch(ui, color, 28.0, *second == this, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
        let text = ui.selectable_label(false, label);
        if response.clicked() || text.clicked() {
            *second = this;
        }
        ui.add_space(12.0);
    }
}

/// A setting with a slider, and a number next to it.
pub(super) fn amount(
    ui: &mut Ui,
    label: &str,
    value: &mut i32,
    range: std::ops::RangeInclusive<i32>,
    suffix: &str,
) {
    use eframe::egui::{DragValue, Slider};
    const NUMBER: f32 = 58.0;
    ui.horizontal(|ui| {
        let start = ui.cursor().left();
        let name = ui.colored_label(theme::colors().muted, label).id;
        ui.add_space((start + 82.0 - ui.cursor().left()).max(0.0));
        ui.spacing_mut().slider_width = ui.available_width() - NUMBER - ui.spacing().item_spacing.x;
        let response = slider(ui, Slider::new(value, range.clone()).show_value(false));
        let response = response.labelled_by(name).on_hover_text(t!("effects.double_click_to_reset"));
        if response.double_clicked() {
            *value = 0.clamp(*range.start(), *range.end());
        }
        let number = DragValue::new(value).range(range).suffix(suffix);
        ui.add_sized([NUMBER, 28.0], number).labelled_by(name);
    });
}

/// The curve with its points, which can be dragged.
fn curve_editor(ui: &mut Ui, curve: &mut Curve, point: &mut usize) {
    /// How close to a point counts as on it.
    const REACH: f32 = 12.0;
    let size = vec2(ui.available_width(), 220.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, t!("effects.curve")));
    let area = rect.shrink(8.0);
    let to_screen = |x: u8, y: u8| {
        let at = vec2(f32::from(x), 255.0 - f32::from(y)) / 255.0;
        area.min + at * area.size()
    };
    let to_point = |pos: Pos2| {
        let at = (pos - area.min) / area.size() * 255.0;
        let value = |at: f32| at.round().clamp(0.0, 255.0) as u8;
        (value(at.x), value(255.0 - at.y))
    };
    let near = |curve: &Curve, pos: Pos2| {
        let distances = curve.points().iter().map(|(x, y)| to_screen(*x, *y).distance(pos));
        let closest = distances.enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
        closest.filter(|(_, distance)| *distance <= REACH).map(|(index, _)| index)
    };

    *point = (*point).min(curve.points().len() - 1);
    let pressed = ui.input(|i| i.pointer.button_pressed(PointerButton::Primary));
    if let Some(pos) = response.interact_pointer_pos().filter(|_| response.is_pointer_button_down_on()) {
        if pressed {
            *point = near(curve, pos).unwrap_or_else(|| curve.add(to_point(pos)));
        } else if response.dragged_by(PointerButton::Primary) {
            curve.move_point(*point, to_point(pos));
        }
    }
    let typing = ui.ctx().text_edit_focused();
    let delete = |ui: &Ui| ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace));
    let clicked = response.interact_pointer_pos().filter(|_| response.secondary_clicked());
    let removed = match clicked {
        Some(pos) => near(curve, pos),
        None => (!typing && delete(ui)).then_some(*point),
    };
    if let Some(index) = removed.filter(|_| curve.can_remove()) {
        curve.remove(index);
        *point = (*point).min(curve.points().len() - 1);
    }

    let colors = theme::colors();
    let painter = ui.painter();
    painter.rect_filled(rect, 10.0, colors.canvas);
    let line = Stroke::new(1.0, colors.muted.gamma_multiply(0.25));
    for i in 0..=4 {
        let share = i as f32 / 4.0;
        painter.hline(area.x_range(), area.top() + share * area.height(), line);
        painter.vline(area.left() + share * area.width(), area.y_range(), line);
    }
    painter.line_segment([area.left_bottom(), area.right_top()], line);
    let values = curve.values();
    let path = (0..=255).map(|x| to_screen(x, values[usize::from(x)]));
    painter.add(Shape::line(path.collect(), Stroke::new(2.0, theme::colors().accent)));
    for (index, (x, y)) in curve.points().iter().enumerate() {
        let handle = Rect::from_center_size(to_screen(*x, *y), Vec2::splat(9.0));
        let fill = if index == *point { theme::colors().accent } else { colors.canvas };
        painter.rect(handle, 2.0, fill, Stroke::new(1.5, colors.text), StrokeKind::Middle);
    }
    if let Some(pos) = response.hover_pos() {
        let on = response.dragged() || near(curve, pos).is_some();
        ui.ctx().set_cursor_icon(if on { CursorIcon::Grab } else { CursorIcon::Crosshair });
        let (x, _) = to_point(pos);
        let text = format!("{x} → {}", values[usize::from(x)]);
        let font = eframe::egui::FontId::proportional(11.0);
        let place = pos2(area.left() + 6.0, area.top() + 4.0);
        painter.text(place, eframe::egui::Align2::LEFT_TOP, text, font, colors.muted);
    }
    ui.add_space(6.0);

    let (x, y) = curve.points()[*point];
    let (mut before, mut after) = (i32::from(x), i32::from(y));
    numbers(ui, &mut [(t!("effects.before"), &mut before, 0..=255), (t!("effects.after"), &mut after, 0..=255)]);
    if (before, after) != (x.into(), y.into()) {
        curve.move_point(*point, (before as u8, after as u8));
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        check_box(ui, &mut curve.smooth, t!("effects.smooth"));
        ui.add_space(8.0);
        ui.colored_label(colors.muted, t!("effects.right_click_a_point_to_remove_it"));
    });
}
