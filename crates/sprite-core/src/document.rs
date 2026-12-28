use std::sync::Arc;

use crate::{Color, Frame, Image, Layer, MAX_FRAMES, MAX_LAYERS, Region, Sprite};

struct PixelChange {
    index: usize,
    before: Color,
    after: Color,
}

/// The sprite together with what is selected in it.
#[derive(Clone)]
struct State {
    sprite: Sprite,
    layer: usize,
    frame: usize,
}

/// One undo step.
enum Edit {
    /// Pixel writes on one cel, in the order they happened.
    Pixels {
        layer: usize,
        frame: usize,
        changes: Vec<PixelChange>,
    },
    /// The state on the other side of a layer or frame change. Undoing and
    /// redoing swap it with the current one. Cheap, because images are shared.
    Structure(Box<State>),
}

/// Edits of the same kind merge into one undo step until the next commit, so
/// dragging a slider is a single step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Merge {
    Opacity(usize),
    Duration(usize),
    LayerOrder,
    FrameOrder,
}

/// What needs redrawing since [`Document::take_changes`] was last called.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The part of the active frame that may look different.
    pub region: Option<Region>,
    /// Whether frames other than the active one may look different too.
    pub all_frames: bool,
}

/// A sprite plus its selection and undo history.
///
/// Drawing calls accumulate until [`Document::commit`], so a whole brush
/// stroke undoes in one step. They do nothing on hidden or locked layers.
pub struct Document {
    state: State,
    current: Vec<PixelChange>,
    merge: Option<Merge>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// Undo depth that matches the file on disk; `None` once unreachable.
    saved_at: Option<usize>,
    changes: Changes,
}

impl Document {
    pub fn new(width: u32, height: u32) -> Self {
        Self::from_sprite(Sprite::new(width, height))
    }

    pub fn from_sprite(sprite: Sprite) -> Self {
        let changes = Changes {
            region: Some(sprite.full_region()),
            all_frames: true,
        };
        let layer = sprite.layers.len() - 1;
        Self {
            state: State {
                sprite,
                layer,
                frame: 0,
            },
            current: Vec::new(),
            merge: None,
            undo: Vec::new(),
            redo: Vec::new(),
            saved_at: Some(0),
            changes,
        }
    }

    pub fn sprite(&self) -> &Sprite {
        &self.state.sprite
    }

    pub fn active_layer(&self) -> usize {
        self.state.layer
    }

    pub fn active_frame(&self) -> usize {
        self.state.frame
    }

    /// The image that drawing goes to.
    pub fn active_cel(&self) -> &Image {
        self.state.sprite.layers[self.state.layer].cel(self.state.frame)
    }

    pub fn can_draw(&self) -> bool {
        let layer = &self.state.sprite.layers[self.state.layer];
        layer.visible && !layer.locked
    }

    pub fn take_changes(&mut self) -> Changes {
        std::mem::take(&mut self.changes)
    }

    // Selection. Not part of the undo history.

    pub fn select_layer(&mut self, layer: usize) {
        self.commit();
        self.state.layer = layer.min(self.state.sprite.layers.len() - 1);
    }

    pub fn select_frame(&mut self, frame: usize) {
        self.commit();
        let frame = frame.min(self.state.sprite.frames.len() - 1);
        if frame != self.state.frame {
            self.state.frame = frame;
            self.changes.region = Some(self.state.sprite.full_region());
        }
    }

    // Drawing.

    /// Writes a `size`×`size` square centred on (`x`, `y`), clipped to the
    /// sprite. Replaces pixels; does not alpha-blend.
    pub fn stamp(&mut self, x: i32, y: i32, size: i32, color: Color) {
        let (left, top) = (x - size / 2, y - size / 2);
        for y in top..top + size {
            for x in left..left + size {
                self.write(x, y, color);
            }
        }
    }

    /// Stamps along the line between two points, both ends included.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), size: i32, color: Color) {
        let (mut x, mut y) = from;
        let (dx, dy) = ((to.0 - x).abs(), -(to.1 - y).abs());
        let (step_x, step_y) = ((to.0 - x).signum(), (to.1 - y).signum());
        let mut error = dx + dy;
        loop {
            self.stamp(x, y, size, color);
            if (x, y) == to {
                break;
            }
            let doubled = 2 * error;
            if doubled >= dy {
                error += dy;
                x += step_x;
            }
            if doubled <= dx {
                error += dx;
                y += step_y;
            }
        }
    }

    /// Replaces the 4-connected area of identical colour around (`x`, `y`) on
    /// the active layer.
    pub fn flood_fill(&mut self, x: i32, y: i32, color: Color) {
        let Some(target) = self.active_cel().get(x, y) else {
            return;
        };
        if target == color || !self.can_draw() {
            return;
        }
        let mut stack = vec![(x, y)];
        while let Some((x, y)) = stack.pop() {
            if self.active_cel().get(x, y) != Some(target) {
                continue;
            }
            self.write(x, y, color);
            stack.extend([(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)]);
        }
    }

    fn write(&mut self, x: i32, y: i32, after: Color) {
        if !self.can_draw() {
            return;
        }
        let State {
            sprite,
            layer,
            frame,
        } = &mut self.state;
        let cel = &mut sprite.layers[*layer].cels[*frame];
        let Some(index) = cel.index(x, y).filter(|i| cel.pixels()[*i] != after) else {
            return;
        };
        let before = Arc::make_mut(cel).replace(index, after);
        self.current.push(PixelChange {
            index,
            before,
            after,
        });
        let pixel = Region {
            x: x as u32,
            y: y as u32,
            width: 1,
            height: 1,
        };
        let region = &mut self.changes.region;
        *region = Some(region.map_or(pixel, |r| r.union(pixel)));
    }

    // Layers.

    /// Adds an empty layer above the active one and selects it.
    pub fn add_layer(&mut self) {
        if self.state.sprite.layers.len() >= MAX_LAYERS {
            return;
        }
        self.edit(None, |state| {
            let sprite = &mut state.sprite;
            let taken = |name: &String| sprite.layers.iter().any(|l| l.name == *name);
            let name = (sprite.layers.len() + 1..)
                .map(|n| format!("Layer {n}"))
                .find(|name| !taken(name))
                .unwrap_or_default();
            let blank = Arc::new(Image::new(sprite.width, sprite.height));
            state.layer += 1;
            let layer = Layer {
                name,
                visible: true,
                locked: false,
                opacity: 255,
                cels: vec![blank; sprite.frames.len()],
            };
            sprite.layers.insert(state.layer, layer);
        });
    }

    /// Removes the active layer, unless it is the only one.
    pub fn remove_layer(&mut self) {
        if self.state.sprite.layers.len() > 1 {
            self.edit(None, |state| {
                state.sprite.layers.remove(state.layer);
                state.layer = state.layer.saturating_sub(1);
            });
        }
    }

    /// Moves the active layer to another position, counted from the bottom.
    pub fn move_layer(&mut self, to: usize) {
        let to = to.min(self.state.sprite.layers.len() - 1);
        if to != self.state.layer {
            self.edit(Some(Merge::LayerOrder), |state| {
                let layer = state.sprite.layers.remove(state.layer);
                state.sprite.layers.insert(to, layer);
                state.layer = to;
            });
        }
    }

    pub fn rename_layer(&mut self, layer: usize, name: &str) {
        if self.state.sprite.layers[layer].name != name {
            self.edit(None, |state| {
                state.sprite.layers[layer].name = name.into();
            });
        }
    }

    pub fn toggle_layer_visible(&mut self, layer: usize) {
        self.edit(None, |state| {
            let layer = &mut state.sprite.layers[layer];
            layer.visible = !layer.visible;
        });
    }

    pub fn toggle_layer_locked(&mut self, layer: usize) {
        self.edit(None, |state| {
            let layer = &mut state.sprite.layers[layer];
            layer.locked = !layer.locked;
        });
    }

    pub fn set_layer_opacity(&mut self, layer: usize, opacity: u8) {
        if self.state.sprite.layers[layer].opacity != opacity {
            self.edit(Some(Merge::Opacity(layer)), |state| {
                state.sprite.layers[layer].opacity = opacity;
            });
        }
    }

    // Frames.

    /// Adds a frame after the active one and selects it. It starts as a copy
    /// of the active frame, or empty.
    pub fn add_frame(&mut self, copy: bool) {
        if self.state.sprite.frames.len() >= MAX_FRAMES {
            return;
        }
        self.edit(None, |state| {
            let sprite = &mut state.sprite;
            let from = state.frame;
            state.frame += 1;
            let frame = sprite.frames[from].clone();
            sprite.frames.insert(state.frame, frame);
            let blank = Arc::new(Image::new(sprite.width, sprite.height));
            for layer in &mut sprite.layers {
                let source = if copy { &layer.cels[from] } else { &blank };
                let cel = Arc::clone(source);
                layer.cels.insert(state.frame, cel);
            }
        });
    }

    /// Removes the active frame, unless it is the only one.
    pub fn remove_frame(&mut self) {
        if self.state.sprite.frames.len() > 1 {
            self.edit(None, |state| {
                state.sprite.frames.remove(state.frame);
                for layer in &mut state.sprite.layers {
                    layer.cels.remove(state.frame);
                }
                state.frame = state.frame.min(state.sprite.frames.len() - 1);
            });
        }
    }

    /// Moves the active frame to another position.
    pub fn move_frame(&mut self, to: usize) {
        let to = to.min(self.state.sprite.frames.len() - 1);
        if to != self.state.frame {
            self.edit(Some(Merge::FrameOrder), |state| {
                let frame = state.sprite.frames.remove(state.frame);
                state.sprite.frames.insert(to, frame);
                for layer in &mut state.sprite.layers {
                    let cel = layer.cels.remove(state.frame);
                    layer.cels.insert(to, cel);
                }
                state.frame = to;
            });
        }
    }

    pub fn set_frame_duration(&mut self, frame: usize, duration_ms: u16) {
        let duration_ms = duration_ms.max(1);
        if self.state.sprite.frames[frame].duration_ms != duration_ms {
            self.edit(Some(Merge::Duration(frame)), |state| {
                state.sprite.frames[frame] = Frame { duration_ms };
            });
        }
    }

    // History.

    fn edit(&mut self, merge: Option<Merge>, change: impl FnOnce(&mut State)) {
        if merge.is_none() || merge != self.merge {
            self.commit();
            self.push(Edit::Structure(Box::new(self.state.clone())));
            self.merge = merge;
        }
        change(&mut self.state);
        self.everything_changed();
    }

    /// Closes the current edit, making it one undo step.
    pub fn commit(&mut self) {
        self.merge = None;
        if !self.current.is_empty() {
            let edit = Edit::Pixels {
                layer: self.state.layer,
                frame: self.state.frame,
                changes: std::mem::take(&mut self.current),
            };
            self.push(edit);
        }
    }

    fn push(&mut self, edit: Edit) {
        if self.saved_at.is_some_and(|saved| saved > self.undo.len()) {
            self.saved_at = None;
        }
        self.redo.clear();
        self.undo.push(edit);
    }

    pub fn undo(&mut self) {
        self.commit();
        if let Some(edit) = self.undo.pop() {
            let edit = self.apply(edit, true);
            self.redo.push(edit);
        }
    }

    pub fn redo(&mut self) {
        self.commit();
        if let Some(edit) = self.redo.pop() {
            let edit = self.apply(edit, false);
            self.undo.push(edit);
        }
    }

    /// Applies an edit in either direction and returns the one that reverses it.
    fn apply(&mut self, mut edit: Edit, backwards: bool) -> Edit {
        match &mut edit {
            Edit::Structure(other) => std::mem::swap(&mut self.state, other),
            Edit::Pixels {
                layer,
                frame,
                changes,
            } => {
                // Show the user where the change happened.
                self.state.layer = *layer;
                self.state.frame = *frame;
                let cel = &mut self.state.sprite.layers[*layer].cels[*frame];
                let cel = Arc::make_mut(cel);
                if backwards {
                    for change in changes.iter().rev() {
                        cel.replace(change.index, change.before);
                    }
                } else {
                    for change in changes.iter() {
                        cel.replace(change.index, change.after);
                    }
                }
            }
        }
        self.everything_changed();
        edit
    }

    fn everything_changed(&mut self) {
        self.changes = Changes {
            region: Some(self.state.sprite.full_region()),
            all_frames: true,
        };
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty() || !self.current.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty() && self.current.is_empty()
    }

    pub fn is_modified(&self) -> bool {
        !self.current.is_empty() || self.saved_at != Some(self.undo.len())
    }

    pub fn mark_saved(&mut self) {
        self.commit();
        self.saved_at = Some(self.undo.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TRANSPARENT;

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    #[test]
    fn a_stroke_is_one_undo_step() {
        let mut doc = Document::new(8, 8);
        doc.line((0, 0), (4, 2), 1, RED);
        doc.line((4, 2), (7, 7), 3, BLUE);
        doc.commit();
        let drawn = doc.active_cel().clone();

        doc.undo();
        assert_eq!(doc.active_cel(), &Image::new(8, 8));
        assert!(!doc.can_undo());
        doc.redo();
        assert_eq!(doc.active_cel(), &drawn);
    }

    #[test]
    fn lines_reach_both_ends_in_every_direction() {
        for to in [(8, 4), (0, 4), (4, 0), (4, 8), (7, 8), (1, 0), (4, 4)] {
            let mut doc = Document::new(9, 9);
            doc.line((4, 4), to, 1, RED);
            assert_eq!(doc.active_cel().get(4, 4), Some(RED));
            assert_eq!(doc.active_cel().get(to.0, to.1), Some(RED));
        }
    }

    #[test]
    fn drawing_off_canvas_is_clipped() {
        let mut doc = Document::new(4, 4);
        doc.line((-10, -10), (20, 20), 2, RED);
        doc.flood_fill(-1, 0, RED);
        assert_eq!(doc.active_cel().get(0, 0), Some(RED));
        assert_eq!(doc.active_cel().get(3, 0), Some(TRANSPARENT));
    }

    #[test]
    fn fill_stops_at_borders() {
        let mut doc = Document::new(5, 5);
        doc.line((2, 0), (2, 4), 1, RED);
        doc.flood_fill(0, 0, BLUE);
        assert_eq!(doc.active_cel().get(1, 4), Some(BLUE));
        assert_eq!(doc.active_cel().get(2, 2), Some(RED));
        assert_eq!(doc.active_cel().get(3, 0), Some(TRANSPARENT));
    }

    #[test]
    fn modified_tracks_the_saved_state() {
        let mut doc = Document::new(4, 4);
        assert!(!doc.is_modified());
        doc.stamp(0, 0, 1, RED);
        assert!(doc.is_modified());
        doc.mark_saved();
        assert!(!doc.is_modified());
        doc.undo();
        assert!(doc.is_modified());
        doc.redo();
        assert!(!doc.is_modified());

        // Branching off below the saved state makes it unreachable.
        doc.undo();
        doc.stamp(1, 1, 1, BLUE);
        doc.commit();
        assert!(doc.is_modified());
    }

    #[test]
    fn layers_draw_separately_and_merge_in_order() {
        let mut doc = Document::new(2, 1);
        doc.stamp(0, 0, 1, RED);
        doc.stamp(1, 0, 1, RED);
        doc.add_layer();
        doc.stamp(0, 0, 1, BLUE);
        assert_eq!(doc.sprite().layers()[0].cel(0).get(0, 0), Some(RED));
        let shown = |doc: &Document| {
            let image = doc.sprite().flatten(0);
            assert_eq!(doc.sprite().color_at(0, 0, 0), image.get(0, 0));
            [image.get(0, 0).unwrap(), image.get(1, 0).unwrap()]
        };
        assert_eq!(shown(&doc), [BLUE, RED]);
        doc.move_layer(0);
        assert_eq!(shown(&doc), [RED, RED]);
        doc.toggle_layer_visible(1);
        assert_eq!(shown(&doc), [BLUE, TRANSPARENT]);
    }

    #[test]
    fn copied_frames_are_independent() {
        let mut doc = Document::new(2, 2);
        doc.stamp(0, 0, 1, RED);
        doc.add_frame(true);
        assert_eq!(doc.active_frame(), 1);
        assert_eq!(doc.active_cel().get(0, 0), Some(RED));
        doc.stamp(0, 0, 1, BLUE);
        assert_eq!(doc.sprite().color_at(0, 0, 0), Some(RED));
        assert_eq!(doc.sprite().color_at(1, 0, 0), Some(BLUE));
        doc.add_frame(false);
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn hidden_and_locked_layers_refuse_drawing() {
        let mut doc = Document::new(2, 2);
        doc.toggle_layer_locked(0);
        doc.stamp(0, 0, 1, RED);
        doc.flood_fill(0, 0, RED);
        doc.toggle_layer_locked(0);
        doc.toggle_layer_visible(0);
        doc.stamp(0, 0, 1, RED);
        assert!(doc.active_cel().is_blank());
    }

    #[test]
    fn the_last_layer_and_frame_stay() {
        let mut doc = Document::new(2, 2);
        doc.remove_layer();
        doc.remove_frame();
        assert!(!doc.can_undo());
        assert_eq!(doc.sprite(), &Sprite::new(2, 2));
    }

    #[test]
    fn slider_drags_merge_until_commit() {
        let mut doc = Document::new(2, 2);
        doc.set_layer_opacity(0, 200);
        doc.set_layer_opacity(0, 100);
        doc.commit();
        doc.set_layer_opacity(0, 50);
        doc.undo();
        assert_eq!(doc.sprite().layers()[0].opacity, 100);
        doc.undo();
        assert_eq!(doc.sprite().layers()[0].opacity, 255);
        assert!(!doc.can_undo());
    }

    /// Random edits, then all the way back and forth again.
    #[test]
    fn history_replays_exactly() {
        let mut seed = 7_u32;
        let mut random = |limit: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % limit
        };
        let mut doc = Document::new(6, 5);
        let mut states = vec![doc.sprite().clone()];
        for _ in 0..600 {
            let depth = doc.undo.len();
            let layer = random(doc.sprite().layers.len());
            let frame = random(doc.sprite().frames.len());
            match random(14) {
                0 => doc.add_layer(),
                1 => doc.remove_layer(),
                2 => doc.move_layer(layer),
                3 => doc.toggle_layer_visible(layer),
                4 => doc.toggle_layer_locked(layer),
                5 => doc.set_layer_opacity(layer, random(256) as u8),
                6 => doc.add_frame(true),
                7 => doc.add_frame(false),
                8 => doc.remove_frame(),
                9 => doc.move_frame(frame),
                10 => doc.set_frame_duration(frame, random(500) as u16),
                11 => doc.rename_layer(layer, &random(99).to_string()),
                12 => doc.flood_fill(random(6) as i32, random(5) as i32, BLUE),
                _ => {
                    doc.select_layer(layer);
                    doc.select_frame(frame);
                    let to = (random(6) as i32, random(5) as i32);
                    doc.line((random(6) as i32, 0), to, 1, [random(256) as u8, 0, 0, 255]);
                }
            }
            doc.commit();
            assert!(doc.undo.len() <= depth + 1);
            if doc.undo.len() > depth {
                states.push(doc.sprite().clone());
            }
            for layer in doc.sprite().layers() {
                assert_eq!(layer.cels.len(), doc.sprite().frames.len());
                for cel in &layer.cels {
                    let painted = cel.pixels().iter().any(|p| p[3] != 0);
                    assert_eq!(cel.is_blank(), !painted);
                }
            }
        }
        assert!(states.len() > 300);
        for state in states.iter().rev().skip(1) {
            doc.undo();
            assert_eq!(doc.sprite(), state);
        }
        assert!(!doc.can_undo() && !doc.is_modified());
        for state in &states[1..] {
            doc.redo();
            assert_eq!(doc.sprite(), state);
        }
        assert!(!doc.can_redo());
    }
}
