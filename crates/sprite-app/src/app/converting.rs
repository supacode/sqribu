//! The dialogs for converting to indexed color and to grays. The canvas shows what
//! comes out.

use eframe::egui::Ui;
use serde::{Deserialize, Serialize};
use sprite_core::{Conversion, DITHER_SIZES, DitherMatrix, Dithering, Matching, ToGray};

use super::{
    App, Command, Dialog, dialog_buttons, dither_patterns::OwnPattern, effects::amount, enter_pressed, menu::Menu, theme,
};
use crate::widgets::{check_box, choices, switch_row};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Mixing {
    #[default]
    None,
    Pattern,
    Opposite,
    Diffusion,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Closest {
    #[default]
    Weighted,
    Rgb,
    Linear,
    Xyz,
    Lab,
}

impl Closest {
    fn matching(self) -> Matching {
        match self {
            Self::Weighted => Matching::Weighted,
            Self::Rgb => Matching::Rgb,
            Self::Linear => Matching::Linear,
            Self::Xyz => Matching::Xyz,
            Self::Lab => Matching::Lab,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
enum Gray {
    #[default]
    Luminance,
    Value,
    Lightness,
}

/// What stays the same until the next time.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct ConversionSettings {
    mixing: Mixing,
    /// How wide the pattern is.
    size: u32,
    /// Whether it is the one from an image instead.
    own: bool,
    pub(super) own_pattern: Option<OwnPattern>,
    /// How much of the difference goes on to other pixels, in percent.
    amount: u8,
    closest: Closest,
    /// Whether they are compared with fewer bits.
    pub(super) rough: bool,
    add_colors: bool,
    gray: Gray,
    /// Whether the canvas shows it.
    preview: bool,
}

impl Default for ConversionSettings {
    fn default() -> Self {
        Self {
            mixing: Mixing::None,
            size: 4,
            own: false,
            own_pattern: None,
            amount: 100,
            closest: Closest::Weighted,
            rough: false,
            add_colors: true,
            gray: Gray::Luminance,
            preview: true,
        }
    }
}

impl ConversionSettings {
    /// How colors are compared, also when not converting.
    pub(super) fn matching(&self) -> (Matching, bool) {
        (self.closest.matching(), self.rough)
    }

    pub(super) fn match_by(&mut self, matching: Matching) {
        let kinds = [Closest::Weighted, Closest::Rgb, Closest::Linear, Closest::Xyz, Closest::Lab];
        self.closest = kinds.into_iter().find(|kind| kind.matching() == matching).unwrap_or_default();
    }

    fn conversion(&self) -> Conversion {
        let pattern = match &self.own_pattern {
            _ if !self.own => Some(DitherMatrix::bayer(self.size)),
            own => own.as_ref().map(|own| own.matrix.clone()),
        };
        let dithering = match (self.mixing, pattern) {
            (Mixing::Diffusion, _) => Dithering::Diffusion(self.amount),
            (Mixing::Pattern, Some(pattern)) => Dithering::Ordered(pattern),
            (Mixing::Opposite, Some(pattern)) => Dithering::Opposite(pattern),
            _ => Dithering::None,
        };
        let (matching, rough) = self.matching();
        Conversion { dithering, matching, rough, add_colors: self.add_colors }
    }

    fn grays(&self) -> ToGray {
        match self.gray {
            Gray::Luminance => ToGray::Luminance,
            Gray::Value => ToGray::Value,
            Gray::Lightness => ToGray::Lightness,
        }
    }
}

/// What a conversion would do.
#[derive(Clone, PartialEq)]
enum Change {
    Indexed(Conversion),
    Gray(ToGray),
}

pub(super) struct ConversionDialog {
    /// Whether it is about grays, not palette entries.
    gray: bool,
    /// Whether the palette has room for all colors.
    fits: bool,
    /// What the canvas shows by now.
    shown: Option<Change>,
    /// Why an image can't be the pattern.
    pub(super) problem: Option<String>,
}

impl App {
    /// How colors are matched to palettes, wherever that happens.
    pub(super) fn matching_menu(&self) -> Menu {
        let mut menu = Menu::default();
        let (matching, rough) = self.conversion.matching();
        for other in Matching::ALL {
            self.check_item(&mut menu, other == matching, Command::MatchColorsBy(other));
        }
        menu.separator();
        self.check_item(&mut menu, rough, Command::ToggleRoughMatching);
        menu
    }

    /// The same for the settings.
    pub(super) fn matching_rows(&mut self, ui: &mut Ui) {
        let names = [t!("converting.weighted_rgb"), "RGB", t!("converting.light"), "CIEXYZ", "CIELAB"];
        let mut menu = Menu::default();
        for (place, (matching, name)) in Matching::ALL.into_iter().zip(names).enumerate() {
            menu.choice(name, matching == self.conversion.matching().0, place);
        }
        if let Some(place) = self.choice_row(ui, t!("converting.compare_colors_by"), menu) {
            self.conversion.match_by(Matching::ALL[place]);
        }
        switch_row(ui, &mut self.conversion.rough, t!("converting.compare_them_roughly"))
            .on_hover_text(t!("converting.colors_that_are_almost_the_same_always"));
    }

    pub(super) fn reset_matching(&mut self) {
        let usual = ConversionSettings::default();
        (self.conversion.closest, self.conversion.rough) = (usual.closest, usual.rough);
    }

    pub(super) fn start_conversion(&mut self) {
        self.project.playback = None;
        // It may come from a file that something else has written.
        if !DITHER_SIZES.contains(&self.conversion.size) {
            self.conversion.size = ConversionSettings::default().size;
        }
        let fits = self.project.doc.fits_palette();
        self.dialog = Some(Dialog::Conversion(ConversionDialog { gray: false, fits, shown: None, problem: None }));
    }

    pub(super) fn start_gray_conversion(&mut self) {
        self.project.playback = None;
        self.dialog = Some(Dialog::Conversion(ConversionDialog { gray: true, fits: true, shown: None, problem: None }));
    }

    pub(super) fn conversion_dialog(&mut self, ui: &mut Ui, dialog: &mut ConversionDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(if dialog.gray { t!("converting.convert_to_grayscale") } else { t!("converting.convert_to_indexed_color") });
        ui.add_space(8.0);
        if dialog.gray {
            self.gray_settings(ui);
        } else {
            let patterns = self.extensions.patterns();
            self.conversion_settings(ui, dialog, &patterns);
        }
        ui.add_space(8.0);
        check_box(ui, &mut self.conversion.preview, t!("converting.show_on_canvas"));
        ui.add_space(12.0);

        let (convert, cancel) = dialog_buttons(ui, t!("converting.convert"), enter);
        let settings = &self.conversion;
        let how = if dialog.gray { Change::Gray(settings.grays()) } else { Change::Indexed(settings.conversion()) };
        if convert {
            match &how {
                Change::Indexed(how) => self.project.doc.convert_to_indexed_with(how),
                Change::Gray(how) => self.project.doc.convert_to_gray(*how),
            }
        } else if !cancel {
            let wanted = self.conversion.preview.then_some(how);
            if wanted != dialog.shown {
                match &wanted {
                    Some(Change::Indexed(how)) => self.project.doc.preview_indexed(how),
                    Some(Change::Gray(how)) => self.project.doc.preview_gray(*how),
                    None => self.project.doc.end_preview(),
                }
                dialog.shown = wanted;
            }
        }
        convert || cancel
    }

    fn gray_settings(&mut self, ui: &mut Ui) {
        let muted = theme::colors().muted;
        ui.colored_label(muted, t!("converting.each_gray_is_as_light_as"));
        let kinds = [Gray::Luminance, Gray::Value, Gray::Lightness];
        let settings = &mut self.conversion;
        let selected = kinds.iter().position(|kind| *kind == settings.gray);
        if let Some(choice) = choices(ui, &[t!("converting.luminance"), t!("converting.hsv_value"), t!("converting.hsl_lightness")], selected, 6.0) {
            settings.gray = kinds[choice];
        }
        let note = match settings.gray {
            Gray::Luminance => t!("converting.the_way_people_see_it_green_looks"),
            Gray::Value => t!("converting.the_strongest_of_red_green_and_blue"),
            Gray::Lightness => t!("converting.halfway_between_the_strongest_and_the_weakest"),
        };
        ui.colored_label(muted, note);
        if self.project.doc.without_preview().has_several_palettes() {
            ui.colored_label(muted, t!("converting.all_frames_get_the_same_palette"));
        }
    }

    fn conversion_settings(&mut self, ui: &mut Ui, dialog: &mut ConversionDialog, patterns: &[OwnPattern]) {
        let fits = dialog.fits;
        let muted = theme::colors().muted;
        let settings = &mut self.conversion;
        check_box(ui, &mut settings.add_colors, t!("converting.add_missing_colors_to_the_palette"))
            .on_hover_text(t!("converting.only_if_there_is_room_for_all"));
        let complete = fits && settings.add_colors;
        let note = match (settings.add_colors, fits) {
            (true, true) => t!("converting.there_is_room_for_all_colors_so"),
            (true, false) => t!("converting.there_are_too_many_colors_so_the"),
            (false, _) => t!("converting.pixels_take_the_closest_colors_that_the"),
        };
        ui.colored_label(muted, note);
        ui.add_space(8.0);

        ui.add_enabled_ui(!complete, |ui| {
            ui.colored_label(muted, t!("converting.compare_colors_by"))
                .on_hover_text(t!("converting.this_is_also_how_drawing_and_pasting"));
            let rows = [
                vec![(t!("converting.weighted"), Closest::Weighted), ("RGB", Closest::Rgb), (t!("converting.light"), Closest::Linear)],
                vec![("CIEXYZ", Closest::Xyz), ("CIELAB", Closest::Lab)],
            ];
            for row in rows {
                let selected = row.iter().position(|(_, kind)| *kind == settings.closest);
                let labels: Vec<&str> = row.iter().map(|(label, _)| *label).collect();
                if let Some(choice) = choices(ui, &labels, selected, 6.0) {
                    settings.closest = row[choice].1;
                }
            }
            let note = match settings.closest {
                Closest::Weighted => t!("converting.rgb_with_green_counting_most_and_red"),
                Closest::Rgb => t!("converting.red_green_and_blue_count_the_same"),
                Closest::Linear => t!("converting.rgb_as_amounts_of_light_dark_colors"),
                Closest::Xyz => t!("converting.light_as_the_eye_takes_it_in"),
                Closest::Lab => t!("converting.the_way_people_see_differences"),
            };
            ui.colored_label(muted, note);
            ui.add_space(4.0);
            check_box(ui, &mut settings.rough, t!("converting.treat_similar_colors_alike"))
                .on_hover_text(t!("converting.compares_5_bits_of_red_green_and"));
            ui.add_space(8.0);
            ui.colored_label(muted, t!("converting.dithering"));
            let kinds = [Mixing::None, Mixing::Pattern, Mixing::Opposite, Mixing::Diffusion];
            let selected = kinds.iter().position(|kind| *kind == settings.mixing);
            if let Some(choice) = choices(ui, &[t!("converting.none"), t!("converting.pattern"), t!("converting.old_pattern"), t!("converting.diffusion")], selected, 6.0) {
                settings.mixing = kinds[choice];
            }
            ui.add_space(4.0);
            match settings.mixing {
                Mixing::None => {}
                Mixing::Pattern | Mixing::Opposite => {
                    if settings.mixing == Mixing::Opposite {
                        ui.colored_label(muted, t!("converting.only_colors_close_to_halfway_between_two"));
                        ui.add_space(4.0);
                    }
                    let selected = DITHER_SIZES.iter().position(|size| *size == settings.size);
                    let selected = selected.filter(|_| !settings.own).or(Some(DITHER_SIZES.len()));
                    if let Some(choice) = choices(ui, &["2 × 2", "4 × 4", "8 × 8", t!("converting.image")], selected, 6.0) {
                        settings.own = choice == DITHER_SIZES.len();
                        settings.size = DITHER_SIZES.get(choice).copied().unwrap_or(settings.size);
                    }
                    // Those of extensions, a few in each row.
                    for row in patterns.chunks(3) {
                        let own = settings.own_pattern.as_ref().filter(|_| settings.own);
                        let selected = row.iter().position(|pattern| Some(pattern) == own);
                        let labels: Vec<&str> = row.iter().map(OwnPattern::name).collect();
                        if let Some(choice) = choices(ui, &labels, selected, 6.0) {
                            (settings.own, settings.own_pattern) = (true, Some(row[choice].clone()));
                        }
                    }
                    if settings.own {
                        settings.own_pattern_settings(ui, dialog);
                    }
                }
                Mixing::Diffusion => {
                    let mut value = settings.amount.into();
                    amount(ui, t!("converting.amount"), &mut value, 0..=100, " %");
                    settings.amount = value as u8;
                }
            }
        });
    }
}
