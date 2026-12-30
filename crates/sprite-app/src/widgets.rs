//! Small building blocks shared across the interface.

use eframe::egui::{
    self, Color32, Id, Painter, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{Color, calculate, number_text};

use crate::{shown::sprite_color, theme};

pub fn color32(color: Color) -> Color32 {
    let [r, g, b, a] = color;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

pub fn divider(ui: &mut Ui) {
    ui.add_space(6.0);
    let y = ui.cursor().top();
    let x = ui.max_rect().x_range().expand(theme::PANEL_PADDING.into());
    ui.painter().hline(x, y, Stroke::new(1.0, theme::colors().line));
    ui.add_space(12.0);
}

/// The number that was typed in a field, which can be a formula.
fn typed_number(text: &str) -> Option<f64> {
    let digits: String = text.chars().filter(|letter| !letter.is_whitespace()).collect();
    // Written as a result would be, or whole numbers could come out as one less.
    digits.parse().ok().filter(|number: &f64| number.is_finite()).or_else(|| number_text(calculate(text).ok()?).parse().ok())
}

/// Lets a number field take formulas.
pub fn with_math(field: egui::DragValue<'_>) -> egui::DragValue<'_> {
    field.custom_parser(typed_number)
}

/// An icon toggle placed inside a list row.
pub fn small_icon(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: &str,
    label: &str,
    strong: bool,
) -> Response {
    // Also for dragging, or the row behind it would take that as being pressed.
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let color = if strong || response.hovered() {
        theme::colors().text
    } else {
        theme::colors().muted
    };
    paint_icon(ui.painter(), rect, icon, 15.0, color);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    response.on_hover_text(label)
}

/// A square icon button. `label` is the tooltip and the accessible name.
pub fn icon_button(ui: &mut Ui, icon: &str, label: &str, hint: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(30.0), sense);
    let color = if !enabled {
        theme::colors().muted.gamma_multiply(0.45)
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().raised);
        theme::colors().text
    } else {
        theme::colors().muted
    };
    paint_icon(ui.painter(), rect, icon, 18.0, color);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    response.on_hover_text(format!("{label}  {hint}"))
}

/// Whether something was clicked twice in a row. After a quick click somewhere
/// else, that counts as three.
pub fn clicked_twice(response: &egui::Response) -> bool {
    response.double_clicked() || response.triple_clicked()
}

/// The button for deleting, at the far end of a toolbar.
pub fn trash_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        icon_button(ui, icon::TRASH, label, "", enabled).clicked()
    })
    .inner
}

/// A slider without its value. Its thumb is as large as its height allows, which
/// would be too much with that of other controls.
pub fn slider(ui: &mut Ui, slider: egui::Slider<'_>) -> Response {
    const HEIGHT: f32 = 18.0;
    let usual = std::mem::replace(&mut ui.spacing_mut().interact_size.y, HEIGHT);
    let response = ui.add(slider);
    ui.spacing_mut().interact_size.y = usual;
    response
}

/// How different colors may be to still count as the same.
pub fn tolerance_field(ui: &mut Ui, tolerance: &mut u8) {
    let label = ui.colored_label(theme::colors().muted, t!("widgets.tolerance")).id;
    // Shorter if there is little room for it and what comes next.
    ui.spacing_mut().slider_width = (ui.available_width() - 250.0).clamp(50.0, 100.0);
    slider(ui, egui::Slider::new(tolerance, 0..=255).show_value(false))
        .labelled_by(label)
        .on_hover_text(t!("widgets.how_different_colors_may_be"));
    let value = egui::DragValue::new(tolerance).range(0..=255);
    ui.add_sized([44.0, 28.0], value).labelled_by(label);
    ui.add_space(4.0);
}

/// An icon button that stays pressed while `on`.
pub fn toggle_button(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    hint: &str,
    on: bool,
    enabled: bool,
) -> Response {
    let background = ui.painter().add(egui::Shape::Noop);
    let response = icon_button(ui, icon, label, hint, enabled);
    if on {
        let fill = egui::Shape::rect_filled(response.rect, theme::RADIUS, theme::colors().hover);
        ui.painter().set(background, fill);
        paint_icon(ui.painter(), response.rect, icon, 18.0, theme::colors().text);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, label));
    response
}

/// Something to turn on or off, in the middle of other settings.
pub fn check_box(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    const BOX: f32 = 16.0;
    const GAP: f32 = 7.0;
    let colors = theme::colors();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, colors.text);
    let size = vec2(BOX + GAP + text.size().x, 28.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let filled = ui.ctx().animate_bool_with_time(response.id, *on, 0.1);
    let hot = response.hovered() || response.has_focus();
    let middle = pos2(rect.left() + BOX / 2.0, rect.center().y);
    let square = Rect::from_center_size(middle, Vec2::splat(BOX));
    let painter = ui.painter();
    let line = Stroke::new(1.0, if hot { colors.muted } else { colors.edge });
    painter.rect(square, 4.0, colors.raised, line, StrokeKind::Inside);
    let accent = if hot { theme::colors().accent_hover } else { theme::colors().accent };
    painter.rect_filled(square, 4.0, accent.gamma_multiply(filled));
    paint_icon(painter, square, icon::CHECK, 12.0, theme::colors().on_accent.gamma_multiply(filled));
    let pos = pos2(square.right() + GAP, rect.center().y - text.size().y / 2.0);
    painter.galley(pos, text, colors.text);
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    response
}

/// One of several, of which only one is on.
pub fn radio_button(ui: &mut Ui, on: bool, label: &str) -> Response {
    const SIDE: f32 = 16.0;
    const GAP: f32 = 7.0;
    let colors = theme::colors();
    let font = egui::TextStyle::Body.resolve(ui.style());
    let text = ui.painter().layout_no_wrap(label.to_owned(), font, colors.text);
    let (rect, response) = ui.allocate_exact_size(vec2(SIDE + GAP + text.size().x, 28.0), Sense::click());
    let hot = response.hovered() || response.has_focus();
    let middle = pos2(rect.left() + SIDE / 2.0, rect.center().y);
    let painter = ui.painter();
    if on {
        painter.circle_filled(middle, SIDE / 2.0, if hot { theme::colors().accent_hover } else { theme::colors().accent });
        painter.circle_filled(middle, 3.0, theme::colors().on_accent);
    } else {
        let line = Stroke::new(1.0, if hot { colors.muted } else { colors.edge });
        painter.circle(middle, SIDE / 2.0 - 0.5, colors.raised, line);
    }
    painter.galley(pos2(rect.left() + SIDE + GAP, rect.center().y - text.size().y / 2.0), text, colors.text);
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, ui.is_enabled(), on, label));
    response
}

/// A setting with a switch at the end of the row. All of the row can be clicked.
pub fn switch_row(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let size = vec2(ui.available_width(), 28.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let (colors, painter) = (theme::colors(), ui.painter());
    let font = egui::TextStyle::Body.resolve(ui.style());
    let left = rect.left_center();
    painter.text(left, egui::Align2::LEFT_CENTER, label, font, colors.text);
    paint_switch(ui, rect, &response, *on);
    response.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, label));
    response
}

/// At the right end of `row`.
fn paint_switch(ui: &Ui, row: Rect, response: &Response, on: bool) {
    let size = vec2(32.0, 18.0);
    let track = Rect::from_min_size(
        pos2(row.right() - size.x, row.center().y - size.y / 2.0),
        size,
    );
    let slid = ui.ctx().animate_bool_with_time(response.id, on, 0.12);
    let hot = response.hovered() || response.has_focus();
    let accent = if hot { theme::colors().accent_hover } else { theme::colors().accent };
    let fill = theme::colors().edge.lerp_to_gamma(accent, slid);
    let radius = size.y / 2.0;
    ui.painter().rect_filled(track, radius, fill);
    let x = egui::lerp(track.left() + radius..=track.right() - radius, slid);
    let knob = pos2(x, track.center().y);
    ui.painter().circle_filled(knob, radius - 2.0, Color32::WHITE);
}

/// A number with buttons for one less and one more. It can be dragged and
/// typed as well.
pub fn stepper(
    ui: &mut Ui,
    value: &mut usize,
    range: std::ops::RangeInclusive<usize>,
    label: Id,
    name: &str,
) {
    const SIDE: f32 = 26.0;
    let (rect, _) = ui.allocate_exact_size(vec2(92.0, 28.0), Sense::hover());
    ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().raised);
    let field = rect.shrink2(vec2(SIDE, 0.0));
    ui.put(field, with_math(egui::DragValue::new(value).range(range.clone()).speed(0.05)))
        .labelled_by(label);
    let less = Rect::from_min_max(rect.min, field.left_bottom());
    let more = Rect::from_min_max(field.right_top(), rect.max);
    for (rect, icon, what, possible, next) in [
        (less, icon::MINUS, t!("widgets.less"), *value > *range.start(), value.saturating_sub(1)),
        (more, icon::PLUS, t!("widgets.more"), *value < *range.end(), *value + 1),
    ] {
        let label = format!("{what} {name}");
        let sense = if possible { Sense::click() } else { Sense::hover() };
        let response = ui.interact(rect, ui.scope_id().with(&label), sense);
        let color = if !possible {
            theme::colors().muted.gamma_multiply(0.45)
        } else if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().hover);
            theme::colors().text
        } else {
            theme::colors().muted
        };
        paint_icon(ui.painter(), rect, icon, 12.0, color);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, possible, &label));
        if response.clicked() {
            *value = next;
        }
    }
}

/// What a list to choose from looks like while it is closed.
pub fn drop_down_button(ui: &mut Ui, id: Id, width: f32, chosen: &str) -> Response {
    let (_, rect) = ui.allocate_space(vec2(width, 28.0));
    let response = ui.interact(rect, id, Sense::click());
    let colors = theme::colors();
    let hot = response.hovered() || response.has_focus();
    let fill = if hot { colors.hover } else { colors.raised };
    let painter = ui.painter();
    painter.rect_filled(rect, theme::RADIUS, fill);
    let arrows = rect.with_min_x(rect.right() - 28.0);
    paint_icon(painter, arrows, icon::CARET_UP_DOWN, 14.0, colors.muted);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut job =
        egui::text::LayoutJob::simple_singleline(chosen.to_owned(), font, colors.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 10.0 - 28.0);
    let text = painter.layout_job(job);
    let pos = pos2(rect.left() + 10.0, rect.center().y - text.size().y / 2.0);
    painter.galley(pos, text, colors.text);
    response.widget_info(|| {
        let mut info = WidgetInfo::new(Role::ComboBox);
        info.current_text_value = Some(chosen.to_owned());
        info
    });
    response
}

/// A row of equally wide choices. Returns the one that was clicked.
pub fn choices(ui: &mut Ui, labels: &[&str], selected: Option<usize>, gap: f32) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.visuals_mut().selection.bg_fill = theme::colors().hover;
        let count = labels.len() as f32;
        let size = vec2((ui.available_width() - gap * (count - 1.0)) / count, 30.0);
        for (index, label) in labels.iter().enumerate() {
            let selected = selected == Some(index);
            let mut button = egui::Button::new(*label).selected(selected);
            if selected {
                button = button.stroke(Stroke::new(1.5, theme::colors().accent));
            }
            if ui.add_sized(size, button).clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}

/// The area of one of several choices that are more than a text.
pub fn card(ui: &mut Ui, size: Vec2, label: &str, selected: bool) -> Response {
    let colors = theme::colors();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hot = response.hovered() || response.has_focus();
    ui.painter().rect_filled(rect, theme::RADIUS, if selected || hot { colors.hover } else { colors.raised });
    if selected {
        ui.painter().rect_stroke(rect, theme::RADIUS, Stroke::new(1.5, colors.accent), StrokeKind::Inside);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    response
}

/// Like [`choices`], with a picture above each. `paint` gets the place for it.
pub fn picture_choices(
    ui: &mut Ui,
    labels: &[&str],
    selected: Option<usize>,
    paint: impl Fn(usize, &Painter, Rect),
) -> Option<usize> {
    const GAP: f32 = 6.0;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let count = labels.len() as f32;
        let size = vec2((ui.available_width() - GAP * (count - 1.0)) / count, 54.0);
        for (index, label) in labels.iter().enumerate() {
            let response = card(ui, size, label, selected == Some(index));
            let rect = response.rect;
            paint(index, ui.painter(), Rect::from_min_max(rect.min + vec2(8.0, 7.0), pos2(rect.right() - 8.0, rect.top() + 29.0)));
            let font = egui::FontId::proportional(12.0);
            let color = theme::colors().text;
            ui.painter().text(pos2(rect.center().x, rect.bottom() - 13.0), egui::Align2::CENTER_CENTER, label, font, color);
            if response.clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}

/// Labelled number fields, two to a row.
pub fn numbers(ui: &mut Ui, fields: &mut [(&str, &mut i32, std::ops::RangeInclusive<i32>)]) {
    let width = (ui.available_width() - 8.0) / 2.0;
    for row in fields.chunks_mut(2) {
        ui.horizontal(|ui| {
            for (label, value, range) in row {
                let field = egui::DragValue::new(*value)
                    .range(range.clone())
                    .speed(0.2)
                    .prefix(format!("{label}  "));
                ui.add_sized(vec2(width, 28.0), with_math(field));
            }
        });
    }
}

/// A tool; filled with the accent colour while selected.
///
/// While something else is being held, it does not notice the pointer unless it
/// is a `target` for letting go.
pub fn tool_button(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    hint: Option<&str>,
    selected: bool,
    target: bool,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(theme::TOOL_SIZE), Sense::click());
    let hovered = response.hovered() || (target && ui.rect_contains_pointer(rect));
    let fill = if selected {
        theme::colors().accent
    } else if hovered || response.has_focus() {
        theme::colors().raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme::RADIUS, fill);
    let color = if selected {
        theme::colors().on_accent
    } else {
        theme::colors().text
    };
    paint_icon(ui.painter(), rect, icon, 20.0, color);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    match hint {
        Some(hint) => response.on_hover_text(format!("{label}  {hint}")),
        None => response,
    }
}

pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    primary_button_sized(ui, label, Vec2::ZERO)
}

/// A primary button that is at least `size`.
pub fn primary_button_sized(ui: &mut Ui, label: &str, size: Vec2) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = theme::colors().accent;
        widgets.hovered.weak_bg_fill = theme::colors().accent_hover;
        widgets.active.weak_bg_fill = theme::colors().accent;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            state.fg_stroke.color = theme::colors().on_accent;
        }
        ui.spacing_mut().button_padding.x = 14.0;
        ui.add(egui::Button::new(label).min_size(size))
    })
    .inner
}

pub fn swatch(ui: &mut Ui, color: Color, size: f32, selected: bool, sense: Sense) -> Response {
    labelled_swatch(ui, color, size, selected, sense, &hex_code(color))
}

pub fn labelled_swatch(
    ui: &mut Ui,
    color: Color,
    size: f32,
    selected: bool,
    sense: Sense,
    label: &str,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    if color[3] == 0 {
        checker(ui.painter(), rect.shrink(1.0), size / 4.0);
    }
    ui.painter().rect_filled(rect, 4.0, sprite_color(color));
    if selected {
        let painter = ui.painter();
        let ring = Stroke::new(2.0, theme::colors().text);
        painter.rect_stroke(rect, 4.0, ring, StrokeKind::Inside);
        let inner = Stroke::new(1.0, theme::colors().panel);
        painter.rect_stroke(rect.shrink(2.0), 2.0, inner, StrokeKind::Inside);
    } else if response.hovered() {
        let ring = Stroke::new(1.0, theme::colors().text);
        ui.painter()
            .rect_stroke(rect, 4.0, ring, StrokeKind::Inside);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    response.on_hover_text(label)
}

/// What a color is called.
pub fn hex_code([r, g, b, a]: Color) -> String {
    if a == 0 { t!("widgets.transparent").into() } else { format!("#{r:02X}{g:02X}{b:02X}") }
}

/// A checkerboard, for showing transparency behind small previews.
pub fn checker(painter: &Painter, rect: Rect, cell: f32) {
    let [even, odd] = theme::colors().checker;
    painter.rect_filled(rect, 0.0, even);
    let columns = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    for y in 0..rows {
        for x in (y % 2..columns).step_by(2) {
            let min = rect.min + vec2(x as f32, y as f32) * cell;
            let square = Rect::from_min_size(min, Vec2::splat(cell)).intersect(rect);
            painter.rect_filled(square, 0.0, odd);
        }
    }
}

/// A folder that is filled, unlike the icon for one.
pub fn paint_folder(painter: &Painter, rect: Rect, size: f32, open: bool, color: Color32) {
    // In parts of the size, from the center.
    let at = |x: f32, y: f32| rect.center() + vec2(x, y) * size;
    let back = if open { 0.24 } else { 0.38 };
    for (from, to) in [((-0.38, -0.30), (0.0, 0.0)), ((-0.38, -0.2), (back, 0.30))] {
        painter.rect_filled(Rect::from_min_max(at(from.0, from.1), at(to.0, to.1)), 1.0, color);
    }
    let icon = if open { icon::FOLDER_OPEN } else { icon::FOLDER };
    if open {
        let front = [(-0.38, 0.30), (-0.22, -0.06), (0.42, -0.06), (0.28, 0.30)];
        let front = front.map(|(x, y)| at(x, y)).to_vec();
        painter.add(Shape::convex_polygon(front, color, Stroke::NONE));
    }
    paint_icon(painter, rect, icon, size, color);
}

pub fn paint_icon(painter: &Painter, rect: Rect, icon: &str, size: f32, color: Color32) {
    let galley = painter.layout_no_wrap(icon.into(), theme::icons(size), color);
    // Centre the ink rather than the line box, which has room for descenders.
    let ink = galley.mesh_bounds.center();
    let pos = pos2(rect.center().x - ink.x, rect.center().y - ink.y);
    painter.galley(pos, galley, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_take_numbers_and_formulas() {
        assert_eq!(typed_number(" 1 024 "), Some(1024.0));
        assert_eq!(typed_number("−3"), Some(-3.0));
        assert_eq!(typed_number("32*2+1"), Some(65.0));
        // 28.999999999999996 would become 28.
        assert_eq!(typed_number("0.29*100"), Some(29.0));
        for text in ["", "32*", "1/0", "two", "inf", "1e999"] {
            assert_eq!(typed_number(text), None);
        }
    }
}
