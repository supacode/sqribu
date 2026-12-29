//! What scripts can know about the interface, for their own to fit in: its colors, a
//! few sizes, and how large the window is.

use eframe::egui::Color32;
use kurbo::{RoundedRect, Shape as _};
use mlua::{MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sprite_core::Bounds;

use super::{
    color::Color,
    host,
    surface::{Clip, Mode, Paint, Surface},
};
use crate::theme::{self, ACCENT, ACCENT_HOVER, ON_ACCENT};

/// The colors and sizes of the interface.
pub(super) struct Theme;

struct Colors;
struct Dimensions;

/// What an old name for a color stands for here.
fn color(name: &str) -> Option<Color32> {
    let colors = theme::colors();
    Some(match name {
        "text" | "window_titlebar_text" | "entry_suffix" | "button_normal_text" | "button_hot_text" => colors.text,
        "disabled" | "separator_label" | "slider_empty_text" | "tab_normal_text" | "status_bar_text" => colors.muted,
        "filelist_disabled_row_text" | "workspace_text" | "timeline_normal_text" => colors.muted,
        "face" | "background" | "window_face" | "window_titlebar_face" | "tooltip_face" | "tab_active_face" => colors.panel,
        "menuitem_normal_face" | "listitem_normal_face" | "filelist_even_row_face" | "filelist_odd_row_face" => colors.panel,
        "timeline_normal" | "timeline_padding" | "timeline_band_bg" | "flag_normal" => colors.panel,
        "textbox_face" | "textbox_code_face" => colors.raised,
        "hot_face" | "check_hot_face" | "check_focus_face" | "radio_hot_face" | "radio_focus_face" => colors.hover,
        "menuitem_hot_face" | "menuitem_highlight_face" | "timeline_hover" => colors.hover,
        "selected" | "listitem_selected_face" | "filelist_selected_row_face" => colors.selection,
        "selected_text" | "listitem_selected_text" | "filelist_selected_row_text" => colors.on_selection,
        "button_selected_text" | "slider_full_text" => ON_ACCENT,
        "timeline_active" | "timeline_clicked" | "flag_active" | "flag_clicked" | "link_text" | "workspace_link" => ACCENT,
        "timeline_active_text" | "timeline_active_hover_text" | "timeline_clicked_text" | "timeline_focused_text" => ON_ACCENT,
        "timeline_active_hover" | "link_hover" | "workspace_link_hover" | "timeline_band_highlight" => ACCENT_HOVER,
        "editor_face" | "editor_view_face" => colors.canvas,
        "workspace" | "status_bar_face" => colors.window,
        "editor_sprite_border" | "editor_sprite_bottom_border" | "popup_window_border" => colors.line,
        "palette_entries_separator" | "select_box_ruler" | "select_box_grid" => colors.line,
        _ if name.ends_with("_text") => colors.text,
        _ => return None,
    })
}

/// A size in points, or 0 if there is no such thing.
fn dimension(name: &str) -> i32 {
    match name {
        "scrollbar_size" => 10,
        "context_bar_height" => theme::OPTIONS_HEIGHT as i32,
        "mini_scrollbar_size" => 6,
        "tabs_height" | "docked_tabs_height" => theme::TITLE_HEIGHT as i32,
        "tabs_width" => 160,
        "tabs_close_icon_width" | "tabs_close_icon_height" | "tabs_icon_width" => 16,
        "timeline_base_size" => 24,
        "timeline_top_border" | "timeline_outline_width" | "palette_outline_width" => 2,
        "timeline_tags_area_height" => 4,
        "palette_entries_separator" => 1,
        "color_slider_height" => 18,
        "color_bar_buttons_height" => 28,
        "brush_type_width" => 28,
        "color_selector_bar_size" => 14,
        _ => 0,
    }
}

/// How much is around what is in something: left, top, right and bottom.
fn borders(name: &str) -> [i32; 4] {
    match name {
        _ if name.contains("separator") => [0, 4, 0, 4],
        _ if name.contains("button") => [14, 6, 14, 6],
        _ if name.contains("textedit") || name.contains("entry") || name.contains("combobox") => [8, 5, 8, 5],
        "window_with_title" | "window" => [16, 40, 16, 16],
        "window_without_title" | "dialog" => [16; 4],
        _ if name.contains("menu") => [6; 4],
        _ => [0; 4],
    }
}

impl Theme {
    /// Draws what is behind a button and so on.
    pub(super) fn draw_rect(surface: &mut Surface, name: &str, rect: Bounds, clip: &Clip) {
        const KNOWN: [&str; 12] =
            ["sunken", "button", "buttonset", "toolbutton", "check", "menu", "window", "tooltip", "timeline", "tab", "slider", "listitem"];
        if rect.is_empty() || !KNOWN.iter().any(|known| name.starts_with(known)) {
            return;
        }
        let colors = theme::colors();
        let is_chosen = ["selected", "clicked", "active", "full"].iter().any(|part| name.contains(part));
        let is_ground = ["window", "tooltip", "menu"].iter().any(|part| name.starts_with(part));
        let inside = if is_chosen {
            ACCENT
        } else if name.contains("hot") || name.contains("hover") {
            colors.hover
        } else if is_ground {
            colors.panel
        } else {
            colors.raised
        };
        let edge = if name.contains("focus") { ACCENT } else { colors.line };
        let side = |place: i32| f64::from(place).clamp(-1e6, 1e6);
        let whole = kurbo::Rect::new(
            side(rect.x),
            side(rect.y),
            side(rect.x) + side(rect.width),
            side(rect.y) + side(rect.height),
        );
        let radius = (whole.width().min(whole.height()) / 2.0).min(4.0);
        let mut fill = |rect: kurbo::Rect, radius: f64, color: Color32| {
            let paint = Paint { color: color.to_srgba_unmultiplied(), mode: Mode::OVER, smooth: true, clip: clip.clone() };
            surface.fill(&RoundedRect::from_rect(rect, radius).to_path(0.05), &paint);
        };
        if inside != ACCENT {
            fill(whole, radius, edge);
        }
        let around = if inside == ACCENT || whole.width().min(whole.height()) < 3.0 { 0.0 } else { 1.0 };
        fill(whole.inset(-around), (radius - around).max(0.0), inside);
    }
}

/// The name that something was asked for by.
fn name(value: &Value, what: &str) -> mlua::Result<String> {
    match value {
        Value::String(name) => Ok(name.to_string_lossy()),
        Value::Integer(_) | Value::Number(_) => value.to_string(),
        _ => Err(mlua::Error::runtime(format!("id in app.theme.{what}.id must be a string"))),
    }
}

impl UserData for Theme {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Theme");
        fields.add_field_method_get("color", |_, _| Ok(Colors));
        fields.add_field_method_get("dimension", |_, _| Ok(Dimensions));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_method("styleMetrics", |lua, _, id: Value| {
            let Ok(name) = name(&id, "style") else {
                return Ok(Value::Nil);
            };
            let [left, top, right, bottom] = borders(&name);
            let border = lua.create_table_from([("left", left), ("top", top), ("right", right), ("bottom", bottom)])?;
            Ok(Value::Table(lua.create_table_from([("border", border)])?))
        });
    }
}

impl UserData for Colors {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "ThemeColor");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_function(MetaMethod::Index, |_, (_, id): (Value, Value)| {
            let found = color(&name(&id, "color")?);
            Ok(Color::Rgb(found.map_or([0; 4], |color| color.to_srgba_unmultiplied())))
        });
    }
}

impl UserData for Dimensions {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "ThemeDimension");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_meta_function(MetaMethod::Index, |_, (_, id): (Value, Value)| Ok(dimension(&name(&id, "dimension")?)));
    }
}

/// The window of the app.
pub(super) struct AppWindow;

impl UserData for AppWindow {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Window");
        for (name, place) in [("width", 0), ("height", 1)] {
            fields.add_field_method_get(name, move |_, _| host::with(|app| Ok(app.ctx.content_rect().size()[place] as i32)));
        }
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_colors_and_sizes() {
        assert_eq!(color("text"), Some(theme::colors().text));
        assert_eq!((color("some_new_text"), color("no such thing")), (Some(theme::colors().text), None));
        assert!(dimension("scrollbar_size") < dimension("context_bar_height"));
        assert_eq!((dimension("mini_scrollbar_size"), dimension("no such thing")), (6, 0));
        assert_eq!((borders("window_with_title")[1], borders("no such thing")), (40, [0; 4]));
    }
}
