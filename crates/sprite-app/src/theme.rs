//! Every colour, font and size the interface uses.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Frame,
    Margin, Shadow, Stroke, TextStyle, epaint::text::VariationCoords, vec2,
};

/// Behind everything: the gutters between the sections.
pub const WINDOW: Color32 = Color32::from_rgb(13, 14, 17);
/// Around the sprite.
pub const CANVAS: Color32 = Color32::from_rgb(36, 38, 45);
pub const PANEL: Color32 = Color32::from_rgb(26, 27, 33);
pub const RAISED: Color32 = Color32::from_rgb(38, 40, 48);
pub const HOVER: Color32 = Color32::from_rgb(49, 52, 62);
pub const LINE: Color32 = Color32::from_rgb(42, 44, 53);
pub const TEXT: Color32 = Color32::from_rgb(238, 239, 243);
pub const MUTED: Color32 = Color32::from_rgb(142, 146, 160);
pub const ACCENT: Color32 = Color32::from_rgb(13, 110, 253);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(51, 134, 255);

pub const BAR_HEIGHT: f32 = 46.0;
/// Space between the sections, and around them.
pub const GUTTER: f32 = 8.0;
pub const CARD_RADIUS: u8 = 8;
/// Tabs are round at the top and continue into what they belong to.
pub const TAB_CORNERS: CornerRadius = CornerRadius {
    nw: CARD_RADIUS,
    ne: CARD_RADIUS,
    sw: 0,
    se: 0,
};
/// Height of the titles above the sections.
pub const TITLE_HEIGHT: f32 = 34.0;
/// Distance between what floats on the canvas and its edge.
pub const GAP: f32 = 12.0;
pub const PANEL_PADDING: i8 = 12;
pub const RADIUS: u8 = 6;

const SEMIBOLD: &str = "semibold";
const ICONS: &str = "icons";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Icons need their own family: Inter has unrelated glyphs at the same codes.
pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

/// The frame shared by the tool dock and dialogs.
pub fn floating(radius: u8, padding: i8) -> Frame {
    Frame::new()
        .fill(PANEL)
        .corner_radius(radius)
        .inner_margin(Margin::same(padding))
        .stroke(Stroke::new(1.0, LINE))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(80),
        })
}

pub fn install(ctx: &egui::Context) {
    install_fonts(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.0)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Heading, semibold(16.0)),
            (TextStyle::Monospace, FontId::monospace(12.0)),
        ]
        .into();

        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(8.0, 8.0);
        spacing.button_padding = vec2(10.0, 5.0);
        spacing.interact_size = vec2(32.0, 28.0);
        spacing.menu_margin = Margin::same(6);
        spacing.window_margin = Margin::same(20);
        spacing.slider_rail_height = 4.0;

        // Always there when something can be scrolled, wider under the pointer.
        spacing.scroll = egui::style::ScrollStyle {
            bar_width: 8.0,
            floating_width: 4.0,
            bar_outer_margin: 2.0,
            dormant_handle_opacity: 0.2,
            active_handle_opacity: 0.35,
            interact_handle_opacity: 0.6,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            ..egui::style::ScrollStyle::floating()
        };

        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL;
        visuals.window_fill = PANEL;
        visuals.extreme_bg_color = RAISED;
        visuals.faint_bg_color = RAISED;
        visuals.window_stroke = Stroke::new(1.0, RAISED);
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.weak_text_color = Some(MUTED);
        visuals.selection.bg_fill = ACCENT;
        visuals.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = egui::style::HandleShape::Circle;

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        for (state, fill) in [
            (&mut widgets.inactive, RAISED),
            (&mut widgets.hovered, HOVER),
            (&mut widgets.active, HOVER),
            (&mut widgets.open, HOVER),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.0, TEXT);
            state.corner_radius = CornerRadius::same(RADIUS);
            state.expansion = 0.0;
        }
    });
}

fn install_fonts(ctx: &egui::Context) {
    let inter = |weight: f32| {
        let data = FontData::from_static(include_bytes!("../assets/fonts/Inter.ttf"));
        Arc::new(data.tweak(FontTweak {
            coords: VariationCoords::new([(b"wght", weight), (b"opsz", 14.0)]),
            ..Default::default()
        }))
    };
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("inter".into(), inter(450.0));
    fonts.font_data.insert(SEMIBOLD.into(), inter(600.0));
    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    proportional.insert(0, "inter".into());
    let phosphor = egui_phosphor::Variant::Regular.font_data();
    fonts.font_data.insert(ICONS.into(), Arc::new(phosphor));
    fonts
        .families
        .insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);

    let mut bold = fonts.families[&FontFamily::Proportional].clone();
    bold[0] = SEMIBOLD.into();
    fonts
        .families
        .insert(FontFamily::Name(SEMIBOLD.into()), bold);
    ctx.set_fonts(fonts);
}
