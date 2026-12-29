//! Several layers selected together, in the list or the timeline.

use eframe::egui::{Response, Ui};
use sprite_core::{CelRange, Layer};

use super::{App, timeline_clipboard::Part};

/// Several layers that were selected together. It ends as soon as another
/// layer becomes active in any other way.
pub(super) struct LayerSelection {
    /// From bottom to top.
    layers: Vec<usize>,
    /// Where it started, for extending it.
    from: usize,
    active: usize,
    /// How many layers there were. With more or less, these are others.
    count: usize,
}

impl App {
    fn layer_selection(&self) -> Option<&LayerSelection> {
        let doc = &self.project.doc;
        self.project.layers.as_ref().filter(|selection| {
            selection.active == doc.active_layer() && selection.count == doc.sprite().layers().len()
        })
    }

    /// The layers that commands are for, from bottom to top: those selected
    /// together, those of the selected cels, or the active one.
    pub fn selected_layers(&self) -> Vec<usize> {
        match self.layer_selection() {
            Some(selection) => selection.layers.clone(),
            // Frames are of all layers.
            None if self.has_several_frames() => vec![self.project.doc.active_layer()],
            None => self.selected_cels().layers().collect(),
        }
    }

    /// The cels that several selected layers have on the active frame, if there
    /// is nothing in between.
    pub(super) fn cels_of_layers(&self) -> Option<CelRange> {
        let doc = &self.project.doc;
        let within = doc.sprite().with_contents(&self.layer_selection()?.layers);
        let first = within.iter().position(|within| *within)?;
        let last = within.iter().rposition(|within| *within)?;
        let frame = doc.active_frame();
        let gapless = within[first..=last].iter().all(|within| *within);
        gapless.then(|| CelRange::between((first, frame), (last, frame)))
    }

    /// Whether something is true of any selected layer. What can be turned on and
    /// off is then turned off for all of them.
    pub(super) fn layers_are(&self, on: impl Fn(&Layer) -> bool) -> bool {
        let layers = self.project.doc.sprite().layers();
        self.selected_layers().into_iter().any(|layer| on(&layers[layer]))
    }

    /// Selects another layer, and points it out if that is wanted.
    pub(super) fn go_to_layer(&mut self, layer: usize) {
        let before = self.project.doc.active_layer();
        self.project.doc.select_layer(layer);
        if self.project.doc.active_layer() != before {
            self.flash_layer();
        }
    }

    /// Selects layers without making another one active. Without any, that is only
    /// the active one.
    pub(super) fn show_layer_selection(&mut self, layers: Vec<usize>) {
        let active = self.project.doc.active_layer();
        let count = self.project.doc.sprite().layers().len();
        let is_plain = layers.is_empty() || layers == [active];
        self.project.layers = (!is_plain).then_some(LayerSelection { layers, from: active, active, count });
    }

    /// Selects layers, one of which becomes active.
    pub(super) fn select_layers(&mut self, mut layers: Vec<usize>, from: usize, active: usize) {
        self.go_to_layer(active);
        self.project.cels = None;
        self.project.frames = None;
        layers.sort_unstable();
        let count = self.project.doc.sprite().layers().len();
        self.project.layers =
            (layers.len() > 1).then_some(LayerSelection { layers, from, active, count });
    }

    /// Selects what came out of changing the selected layers.
    pub(super) fn keep_layers(&mut self, layers: Vec<usize>) {
        let active = self.project.doc.active_layer();
        self.select_layers(layers, active, active);
    }

    /// Forgets several layers once they are not selected any more, or they would
    /// be again when going back to the active one of them.
    pub(super) fn tidy_layer_selection(&mut self) {
        if self.layer_selection().is_none() {
            self.project.layers = None;
        }
    }

    /// Selects layers by pressing and clicking on one of them in a list.
    pub(super) fn click_layer(&mut self, ui: &Ui, response: &Response, layer: usize) {
        self.take_timeline_keys(ui, response, Part::Layers);
        let (pressed, modifiers) = ui.input(|i| (i.pointer.primary_pressed(), i.modifiers));
        if modifiers.command && modifiers.alt {
            if response.clicked() {
                self.select_artwork(&[layer], modifiers.shift);
            }
            return;
        }
        let selected = self.selected_layers();
        let extends = modifiers.shift || modifiers.command;
        if response.clicked() && !extends {
            // Only now, as it could have been for dragging all of them.
            if selected.len() > 1 {
                self.select_layers(vec![layer], layer, layer);
            }
        }
        if !response.is_pointer_button_down_on() || !pressed || self.reorder.is_some() {
            return;
        }
        let active = self.project.doc.active_layer();
        if modifiers.shift {
            let from = self.layer_selection().map_or(active, |selection| selection.from);
            let rows = self.layer_rows();
            let row = |layer: usize| rows.iter().position(|row| *row == layer);
            // It may have been folded away since.
            let (Some(a), Some(b)) = (row(from).or(row(active)), row(layer)) else {
                return;
            };
            let from = rows[a];
            self.select_layers(rows[a.min(b)..=a.max(b)].to_vec(), from, layer);
        } else if modifiers.command {
            let mut layers = selected;
            if !layers.contains(&layer) {
                layers.push(layer);
                self.select_layers(layers, layer, layer);
            } else if layers.len() > 1 {
                layers.retain(|other| *other != layer);
                let closest = layers.iter().copied().min_by_key(|other| other.abs_diff(layer));
                let active = if active == layer { closest.unwrap_or(active) } else { active };
                self.select_layers(layers, active, active);
            }
        } else if !selected.contains(&layer) {
            self.select_layers(vec![layer], layer, layer);
        }
    }
}
