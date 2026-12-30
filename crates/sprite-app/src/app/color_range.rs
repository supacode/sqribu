//! Selecting everything of a color. The canvas shows what that is while trying
//! settings.

use std::sync::Arc;

use eframe::egui::{CursorIcon, Response, ScrollArea, Ui};
use sprite_core::{Color, Combine, PickSource, Selection};

use super::{App, Dialog, dialog_buttons, effects::amount, enter_pressed, theme};
use crate::{
    color_picker::ColorPicker,
    widgets::{check_box, choices},
};

/// What stays the same until the next time.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct RangeSettings {
    tolerance: u8,
    /// Whether to look at everything visible, instead of the active layer.
    all_layers: bool,
    /// Whether the canvas shows it.
    preview: bool,
}

impl Default for RangeSettings {
    fn default() -> Self {
        Self { tolerance: 0, all_layers: false, preview: true }
    }
}

pub(super) struct ColorRange {
    color: Color,
    how: Combine,
    settings: RangeSettings,
    /// The selection that would come out of it, and what that was made for.
    found: Option<Arc<Selection>>,
    found_for: Option<(Color, Combine, RangeSettings)>,
    picker: ColorPicker,
}

impl ColorRange {
    /// What to show on the canvas instead of the selection there is.
    pub(super) fn preview(&self) -> Option<Option<&Arc<Selection>>> {
        self.settings.preview.then_some(self.found.as_ref())
    }
}

impl App {
    pub(super) fn start_color_range(&mut self) {
        self.project.playback = None;
        // Without a selection, there is nothing to add to.
        let selected = self.project.doc.selection().is_some();
        let mut dialog = ColorRange {
            color: self.primary.color,
            how: if selected { self.combine } else { Combine::Replace },
            settings: self.color_range,
            found: None,
            found_for: None,
            picker: ColorPicker::default(),
        };
        self.find_range(&mut dialog);
        self.dialog = Some(Dialog::ColorRange(Box::new(dialog)));
    }

    /// Looks again if anything has changed.
    fn find_range(&self, dialog: &mut ColorRange) {
        let ColorRange { color, how, settings, .. } = *dialog;
        if dialog.found_for.replace((color, how, settings)) == Some((color, how, settings)) {
            return;
        }
        let doc = &self.project.doc;
        let new = doc.color_range(color, settings.tolerance, settings.all_layers);
        let found = Selection::combine(doc.selection().map(Arc::as_ref), new, how);
        dialog.found = found.map(Arc::new);
        self.ctx.request_repaint();
    }

    pub(super) fn color_range_dialog(&mut self, ui: &mut Ui, dialog: &mut ColorRange) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("color_range.select_color_range"));
        ui.add_space(8.0);
        // Small windows have no room for all of it, but the buttons always show.
        let most = ui.ctx().content_rect().height() - 150.0;
        let area = ScrollArea::vertical().max_height(most).min_scrolled_height(most);
        area.show(ui, |ui| self.color_range_settings(ui, dialog));
        ui.add_space(12.0);

        let (select, cancel) = dialog_buttons(ui, t!("color_range.select"), enter);
        self.find_range(dialog);
        if select {
            self.project.doc.select(dialog.found.as_deref().cloned());
            self.project.doc.commit();
            self.color_range = dialog.settings;
        }
        select || cancel
    }

    fn color_range_settings(&self, ui: &mut Ui, dialog: &mut ColorRange) {
        dialog.picker.square_ui(ui, &mut dialog.color);
        ui.add_space(4.0);
        let settings = &mut dialog.settings;
        let mut value = settings.tolerance.into();
        amount(ui, t!("color_range.tolerance"), &mut value, 0..=255, "");
        settings.tolerance = value as u8;
        ui.add_space(4.0);
        ui.colored_label(theme::colors().muted, t!("color_range.click_the_canvas_to_pick_a_color"));
        ui.add_space(8.0);
        ui.add_enabled_ui(self.project.doc.selection().is_some(), |ui| {
            let all = [Combine::Replace, Combine::Add, Combine::Subtract, Combine::Intersect];
            let selected = all.iter().position(|how| *how == dialog.how);
            if let Some(choice) = choices(ui, &[t!("color_range.replace"), t!("color_range.add"), t!("color_range.subtract"), t!("color_range.intersect")], selected, 4.0) {
                dialog.how = all[choice];
            }
        });
        ui.add_space(8.0);
        check_box(ui, &mut settings.all_layers, t!("color_range.look_at_all_visible_layers"))
            .on_hover_text(t!("color_range.goes_by_the_colors_that_you_see"));
        check_box(ui, &mut settings.preview, t!("color_range.show_on_canvas"));
        if dialog.found.is_none() {
            ui.add_space(4.0);
            ui.colored_label(theme::colors().muted, t!("color_range.nothing_would_be_selected"));
        }
    }

    /// Takes a color from the canvas behind the dialog, from where that looks for it.
    pub(super) fn pick_for_range(&self, dialog: &mut ColorRange, behind: &Response) {
        let Some(pos) = behind.hover_pos().filter(|pos| self.canvas_rect.contains(*pos)) else {
            return;
        };
        behind.ctx.set_cursor_icon(CursorIcon::Crosshair);
        if !behind.clicked() {
            return;
        }
        let doc = &self.project.doc;
        let (x, y) = doc.wrap_pixel(self.project.canvas.pixel_at(pos, self.canvas_rect));
        let source = if dialog.settings.all_layers { PickSource::AllLayers } else { PickSource::CurrentLayer };
        let at = (f64::from(x) + 0.5, f64::from(y) + 0.5);
        if let Some((color, _)) = doc.sprite().find_color(source, doc.active_layer(), doc.active_frame(), at) {
            dialog.color = color;
            behind.ctx.request_repaint();
        }
    }
}
