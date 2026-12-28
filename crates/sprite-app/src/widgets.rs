//! Small building blocks shared across the interface.

use eframe::egui::{
    self, Align2, Color32, FontId, Id, Painter, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::Color;

use crate::theme;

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

/// An icon toggle placed inside a list row.
pub fn small_icon(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    icon: &str,
    label: &str,
    strong: bool,
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    let color = if strong || response.hovered() {
        theme::colors().text
    } else {
        theme::colors().muted
    };
    paint_icon(ui.painter(), rect, icon, 15.0, color);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    response.on_hover_text(label)
}

/// A muted label with its value to the right, filling `width`.
pub fn field(ui: &mut Ui, label: &str, value: &str, width: f32) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    let painter = ui.painter();
    let font = FontId::proportional(13.0);
    let left = rect.left_center();
    painter.text(left, Align2::LEFT_CENTER, label, font.clone(), theme::colors().muted);
    let left = left + vec2(24.0, 0.0);
    painter.text(left, Align2::LEFT_CENTER, value, font, theme::colors().text);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{label} {value}")));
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

/// The button for deleting, at the far end of a toolbar.
pub fn trash_button(ui: &mut Ui, label: &str, enabled: bool) -> bool {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        icon_button(ui, icon::TRASH, label, "", enabled).clicked()
    })
    .inner
}

/// An icon button that stays pressed while `on`.
pub fn toggle_button(ui: &mut Ui, icon: &str, label: &str, on: bool, enabled: bool) -> Response {
    let background = ui.painter().add(egui::Shape::Noop);
    let response = icon_button(ui, icon, label, "", enabled);
    if on {
        let fill = egui::Shape::rect_filled(response.rect, theme::RADIUS, theme::colors().hover);
        ui.painter().set(background, fill);
        paint_icon(ui.painter(), response.rect, icon, 18.0, theme::colors().text);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, label));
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
                button = button.stroke(Stroke::new(1.5, theme::ACCENT));
            }
            if ui.add_sized(size, button).clicked() {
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
                ui.add_sized(vec2(width, 28.0), field);
            }
        });
    }
}

/// A tool in the dock; filled with the accent colour while selected.
pub fn tool_button(ui: &mut Ui, icon: &str, label: &str, hint: &str, selected: bool) -> Response {
    let colors = (theme::ACCENT, theme::ON_ACCENT);
    dock_button(ui, icon, label, hint, selected, colors)
}

/// Shows or hides a panel. Quieter than a tool, as it is not one.
pub fn panel_button(ui: &mut Ui, icon: &str, label: &str, hint: &str, open: bool) -> Response {
    let colors = (theme::colors().hover, theme::colors().text);
    dock_button(ui, icon, label, hint, open, colors)
}

fn dock_button(
    ui: &mut Ui,
    icon: &str,
    label: &str,
    hint: &str,
    selected: bool,
    (selected_fill, selected_icon): (Color32, Color32),
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(46.0, 38.0), Sense::click());
    let fill = if selected {
        selected_fill
    } else if response.hovered() || response.has_focus() {
        theme::colors().raised
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 10.0, fill);
    let color = if selected {
        selected_icon
    } else {
        theme::colors().text
    };
    paint_icon(ui.painter(), rect, icon, 20.0, color);
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    response.on_hover_text(format!("{label}  {hint}"))
}

pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    primary_button_sized(ui, label, Vec2::ZERO)
}

/// A primary button that is at least `size`.
pub fn primary_button_sized(ui: &mut Ui, label: &str, size: Vec2) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = theme::ACCENT;
        widgets.hovered.weak_bg_fill = theme::ACCENT_HOVER;
        widgets.active.weak_bg_fill = theme::ACCENT;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            state.fg_stroke.color = theme::ON_ACCENT;
        }
        ui.spacing_mut().button_padding.x = 14.0;
        ui.add(egui::Button::new(label).min_size(size))
    })
    .inner
}

pub fn swatch(ui: &mut Ui, color: Color, size: f32, selected: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    if color[3] == 0 {
        checker(ui.painter(), rect.shrink(1.0), size / 4.0);
    }
    ui.painter().rect_filled(rect, 4.0, color32(color));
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
    let [r, g, b, _] = color;
    let hex = if color[3] == 0 {
        "Transparent".into()
    } else {
        format!("#{r:02X}{g:02X}{b:02X}")
    };
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &hex));
    response.on_hover_text(hex)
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

pub fn paint_icon(painter: &Painter, rect: Rect, icon: &str, size: f32, color: Color32) {
    let galley = painter.layout_no_wrap(icon.into(), theme::icons(size), color);
    // Centre the ink rather than the line box, which has room for descenders.
    let ink = galley.mesh_bounds.center();
    let pos = pos2(rect.center().x - ink.x, rect.center().y - ink.y);
    painter.galley(pos, galley, color);
}
