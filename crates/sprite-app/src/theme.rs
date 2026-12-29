//! Every colour, font and size the interface uses.

use std::{cell::Cell, sync::Arc};

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Frame,
    Margin, Shadow, Stroke, TextStyle, epaint::text::VariationCoords, vec2,
};

/// The colours of the interface, which differ between dark and light mode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// Behind everything: the gutters between the sections.
    pub window: Color32,
    /// Around the sprite.
    pub canvas: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    /// Around boxes to check, and switches that are off.
    pub edge: Color32,
    /// The handles on the gutters.
    pub grip: Color32,
    pub text: Color32,
    pub muted: Color32,
    /// Behind selected text and entries, which are drawn in `on_selection`.
    pub selection: Color32,
    pub on_selection: Color32,
    /// What is on or chosen, and the most important button.
    pub accent: Color32,
    pub accent_hover: Color32,
    /// On top of the accent colour.
    pub on_accent: Color32,
    /// What went wrong, as text.
    pub error: Color32,
    pub shadow: Color32,
    /// The checkerboard behind the sprite.
    pub canvas_checker: [Color32; 2],
    /// The one behind small previews.
    pub checker: [Color32; 2],
    pub tile_grid: Color32,
}

pub static DARK: Colors = Colors {
    window: Color32::from_rgb(13, 14, 17),
    canvas: Color32::from_rgb(36, 38, 45),
    panel: Color32::from_rgb(26, 27, 33),
    raised: Color32::from_rgb(38, 40, 48),
    hover: Color32::from_rgb(49, 52, 62),
    line: Color32::from_rgb(42, 44, 53),
    edge: Color32::from_rgb(78, 82, 96),
    grip: Color32::from_rgb(49, 52, 62),
    text: Color32::from_rgb(238, 239, 243),
    muted: Color32::from_rgb(142, 146, 160),
    selection: ACCENT,
    on_selection: Color32::WHITE,
    accent: ACCENT,
    accent_hover: ACCENT_HOVER,
    on_accent: Color32::WHITE,
    error: Color32::from_rgb(255, 133, 128),
    shadow: Color32::from_black_alpha(80),
    canvas_checker: [Color32::from_gray(52), Color32::from_gray(64)],
    checker: [Color32::from_gray(52), Color32::from_gray(68)],
    tile_grid: Color32::from_rgba_premultiplied(56, 56, 56, 56),
};

pub static LIGHT: Colors = Colors {
    window: Color32::from_rgb(222, 224, 230),
    canvas: Color32::from_rgb(196, 199, 208),
    panel: Color32::from_rgb(250, 250, 252),
    raised: Color32::from_rgb(234, 236, 241),
    hover: Color32::from_rgb(215, 218, 226),
    line: Color32::from_rgb(224, 226, 232),
    edge: Color32::from_rgb(184, 188, 199),
    grip: Color32::from_rgb(170, 174, 186),
    text: Color32::from_rgb(28, 30, 36),
    muted: Color32::from_rgb(92, 96, 110),
    selection: Color32::from_rgb(158, 197, 255),
    on_selection: Color32::from_rgb(28, 30, 36),
    accent: ACCENT,
    accent_hover: ACCENT_HOVER,
    on_accent: Color32::WHITE,
    error: Color32::from_rgb(190, 32, 40),
    shadow: Color32::from_black_alpha(40),
    canvas_checker: [Color32::from_gray(255), Color32::from_gray(228)],
    checker: [Color32::from_gray(255), Color32::from_gray(220)],
    tile_grid: Color32::from_black_alpha(130),
};

thread_local! {
    /// The interface lives on one thread, so this needs no passing around.
    static IS_LIGHT: Cell<bool> = const { Cell::new(false) };
    /// Those of a theme, instead of the usual ones.
    static OWN: Cell<Option<&'static Colors>> = const { Cell::new(None) };
}

/// The colours of the current mode or theme.
pub fn colors() -> &'static Colors {
    OWN.get().unwrap_or(if IS_LIGHT.get() { &LIGHT } else { &DARK })
}

/// Whether the colours are light ones, also those of a theme.
pub fn is_light() -> bool {
    OWN.get().map_or(IS_LIGHT.get(), Colors::are_light)
}

/// The mode that was chosen, which is there again without a theme.
pub fn light_mode() -> bool {
    IS_LIGHT.get()
}

pub fn has_own_colors() -> bool {
    OWN.get().is_some()
}

impl Colors {
    pub fn are_light(&self) -> bool {
        brightness(self.panel) > brightness(self.text)
    }
}

/// How much light there is, from 0 to 1.
pub fn brightness(color: Color32) -> f32 {
    let [r, g, b, _] = egui::Rgba::from(color).to_array();
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

const ACCENT: Color32 = Color32::from_rgb(13, 110, 253);
const ACCENT_HOVER: Color32 = Color32::from_rgb(51, 134, 255);
/// On top of the colours of tags and slices.
pub const INK: Color32 = Color32::from_rgb(13, 14, 17);

/// For folders, in dark and in light mode.
pub const FOLDERS: [[Color32; 2]; 9] = [
    [Color32::from_rgb(232, 87, 82), Color32::from_rgb(208, 58, 54)],
    [Color32::from_rgb(230, 142, 76), Color32::from_rgb(210, 108, 32)],
    [Color32::from_rgb(230, 202, 88), Color32::from_rgb(190, 148, 14)],
    [Color32::from_rgb(134, 208, 88), Color32::from_rgb(78, 154, 40)],
    [Color32::from_rgb(82, 206, 170), Color32::from_rgb(18, 150, 120)],
    [Color32::from_rgb(92, 178, 232), Color32::from_rgb(28, 128, 200)],
    [Color32::from_rgb(150, 112, 240), Color32::from_rgb(112, 74, 214)],
    [Color32::from_rgb(230, 96, 156), Color32::from_rgb(206, 58, 124)],
    [Color32::from_rgb(156, 158, 166), Color32::from_rgb(118, 120, 130)],
];

pub const BAR_HEIGHT: f32 = 46.0;
/// The settings of the current tool.
pub const OPTIONS_HEIGHT: f32 = 40.0;
pub const TOOL_SIZE: f32 = 38.0;
pub const STATUS_HEIGHT: f32 = 34.0;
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
const BUILT_IN: &str = "inter";

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// The font that comes with the app, whatever was chosen.
pub fn built_in(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BUILT_IN.into()))
}

/// Icons need their own family: Inter has unrelated glyphs at the same codes.
pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}

/// The frame shared by the tools and dialogs.
pub fn floating(radius: u8, padding: i8) -> Frame {
    Frame::new()
        .fill(colors().panel)
        .corner_radius(radius)
        .inner_margin(Margin::same(padding))
        .stroke(Stroke::new(1.0, colors().line))
        .shadow(Shadow {
            offset: [0, 6],
            blur: 20,
            spread: 0,
            color: colors().shadow,
        })
}

pub fn install(ctx: &egui::Context) {
    set_font(ctx, None, 1.0);
    OWN.set(None);
    set_light(ctx, false);
}

/// Switches between light and dark mode.
pub fn set_light(ctx: &egui::Context, light: bool) {
    IS_LIGHT.set(light);
    apply(ctx);
}

/// Uses the colours of a theme, or again those of the mode.
pub fn set_own(ctx: &egui::Context, own: Option<&Colors>) {
    if own != OWN.get() {
        // They are needed everywhere, and nobody changes them often.
        OWN.set(own.map(|own| &*Box::leak(Box::new(*own))));
        apply(ctx);
    }
}

fn apply(ctx: &egui::Context) {
    let colors = colors();
    ctx.set_theme(if is_light() {
        egui::Theme::Light
    } else {
        egui::Theme::Dark
    });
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
        visuals.panel_fill = colors.panel;
        visuals.window_fill = colors.panel;
        visuals.extreme_bg_color = colors.raised;
        visuals.faint_bg_color = colors.raised;
        visuals.window_stroke = Stroke::new(1.0, colors.raised);
        visuals.window_corner_radius = CornerRadius::same(14);
        visuals.menu_corner_radius = CornerRadius::same(10);
        visuals.weak_text_color = Some(colors.muted);
        visuals.selection.bg_fill = colors.selection;
        visuals.selection.stroke = Stroke::new(1.0, colors.on_selection);
        visuals.slider_trailing_fill = true;
        visuals.handle_shape = egui::style::HandleShape::Circle;

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, colors.text);
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.line);
        for (state, fill) in [
            (&mut widgets.inactive, colors.raised),
            (&mut widgets.hovered, colors.hover),
            (&mut widgets.active, colors.hover),
            (&mut widgets.open, colors.hover),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke = Stroke::new(1.0, colors.text);
            state.corner_radius = CornerRadius::same(RADIUS);
            state.expansion = 0.0;
        }
    });
}

/// The font of the interface.
pub const INTER: &[u8] = include_bytes!("../assets/fonts/Inter.ttf");

/// Uses another font for all texts, or the built-in one, with letters that are so
/// many times as large. Icons stay as they are.
pub fn set_font(ctx: &egui::Context, font: Option<[FontData; 2]>, scale: f32) {
    let inter = |weight: f32| {
        let data = FontData::from_static(INTER);
        Arc::new(data.tweak(FontTweak {
            coords: VariationCoords::new([(b"wght", weight), (b"opsz", 14.0)]),
            scale,
            ..Default::default()
        }))
    };
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(BUILT_IN.into(), inter(450.0));
    fonts.font_data.insert(SEMIBOLD.into(), inter(600.0));
    let phosphor = egui_phosphor::Variant::Regular.font_data();
    fonts.font_data.insert(ICONS.into(), Arc::new(phosphor));
    fonts
        .families
        .insert(FontFamily::Name(ICONS.into()), vec![ICONS.into()]);

    // What the first font of each does not have comes from the next ones.
    let others = fonts.families.remove(&FontFamily::Proportional).unwrap_or_default();
    let mut regular = [vec![BUILT_IN.to_owned()], others.clone()].concat();
    let mut bold = [vec![SEMIBOLD.to_owned()], others].concat();
    fonts.families.insert(FontFamily::Name(BUILT_IN.into()), regular.clone());
    if let Some(font) = font {
        for ((name, family), mut data) in [("other", &mut regular), ("other bold", &mut bold)].into_iter().zip(font) {
            data.tweak.scale *= scale;
            fonts.font_data.insert(name.into(), Arc::new(data));
            family.insert(0, name.into());
        }
    }
    fonts.families.insert(FontFamily::Proportional, regular);
    fonts.families.insert(FontFamily::Name(SEMIBOLD.into()), bold);
    ctx.set_fonts(fonts);
}

#[cfg(test)]
pub fn icon_font() -> Vec<u8> {
    egui_phosphor::Variant::Regular.font_data().bytes().to_vec()
}
