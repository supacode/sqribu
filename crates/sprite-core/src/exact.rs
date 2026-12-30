//! Changes to exactly one layer or frame, whichever is active and also if it is
//! locked. What is active stays that way, except that something new gets it.

use crate::{
    CanvasError, ColorMode, Document, Image, LayerKind, MAX_FRAMES, MAX_INDEXED, MAX_LAYERS, Scaling, Sprite, Transform, BlendMode, Color,
    blend, cels, document::new_layer, gray_palette, matching::{Usable, closest}, scaling,
};

/// The switches of a layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerFlag {
    Visible,
    Locked,
    Continuous,
    /// Only of groups.
    Collapsed,
}

impl LayerFlag {
    fn of(self, layer: &mut crate::Layer) -> &mut bool {
        match self {
            Self::Visible => &mut layer.visible,
            Self::Locked => &mut layer.locked,
            Self::Continuous => &mut layer.continuous,
            Self::Collapsed => &mut layer.collapsed,
        }
    }
}

impl BlendMode {
    /// Draws a color, faded by `opacity`, over another one.
    pub fn over(self, under: Color, color: Color, opacity: u8) -> Color {
        blend::blend(under, color, opacity, self)
    }
}

impl Image {
    /// Stretched to another size. Only the first way is of use for what are not
    /// colors.
    #[must_use]
    pub fn resized(&self, width: u32, height: u32, how: Scaling) -> Self {
        match how {
            Scaling::Nearest => scaling::nearest(self, width, height),
            Scaling::Bilinear => scaling::bilinear(self, width, height),
            Scaling::RotSprite => scaling::rotsprite(self, width, height),
        }
    }

    #[must_use]
    pub fn turned(&self, how: Transform) -> Self {
        how.image(self, false)
    }
}

impl Sprite {
    /// A sprite with a picture that already is what the mode wants: grays, or the
    /// numbers of palette entries. What is transparent has to be empty.
    pub fn from_picture(picture: Image, mode: ColorMode, palette: &[Color]) -> Self {
        let mut sprite = Self::from_image(picture);
        match mode {
            ColorMode::Rgb => return sprite.with_palette(palette),
            ColorMode::Gray => sprite.palette = gray_palette().into(),
            ColorMode::Indexed { .. } => sprite.palette = palette[..palette.len().min(MAX_INDEXED)].into(),
        }
        sprite.color_mode = mode;
        sprite
    }

    /// Whether groups have an opacity and blend mode of their own.
    pub fn blends_groups(&self) -> bool {
        self.blend_groups
    }

    /// The entry of a palette that is a color, or the one that is most like it.
    pub fn entry_like(palette: &[Color], color: Color) -> Option<usize> {
        let same = palette.iter().position(|entry| *entry == color);
        same.or_else(|| closest(palette, color, Usable { except: None, clear: true }))
    }

    /// All that is visible on a frame, with palette entries in an indexed sprite.
    pub fn picture(&self, frame: usize) -> Image {
        let shown = if self.frames.len() > 1 { self.on_frame(frame) } else { std::borrow::Cow::Borrowed(self) };
        shown.merged_picture(frame)
    }
}

impl Document {
    /// Whether a group of steps has been started that has not ended.
    pub fn is_grouping(&self) -> bool {
        self.groups > 0
    }

    /// Exchanges the palette in use, and nothing else. Pixels keep their entries, also
    /// those that are not there any more. Grays have none to exchange.
    pub fn exchange_palette(&mut self, colors: &[Color]) {
        let colors = &colors[..colors.len().min(MAX_INDEXED)];
        if colors.is_empty() || self.sprite().is_gray() || self.sprite().palette() == colors {
            return;
        }
        self.commit();
        self.or_named(t!("core.exact.change_palette")).edit(None, |state| {
            state.sprite.palette = colors.into();
            state.sprite.color_names = Default::default();
            state.sprite.former_colors = None;
        });
    }

    /// Adds an empty layer or group above all others.
    pub fn add_layer_on_top(&mut self, group: bool) -> Result<usize, CanvasError> {
        if self.sprite().layers.len() >= MAX_LAYERS {
            return Err(CanvasError::TooManyLayers);
        }
        let (kind, name, step) = match group {
            true => (LayerKind::Group, t!("core.exact.group"), t!("core.exact.new_group")),
            false => (LayerKind::Image, t!("core.exact.layer"), t!("core.exact.new_layer")),
        };
        self.commit();
        self.or_named(step).edit(None, |state| {
            let layer = new_layer(&state.sprite, kind, name, 0);
            state.layer = state.sprite.layers.len();
            state.sprite.layers.push(layer);
        });
        Ok(self.active_layer())
    }

    /// Removes a layer with everything in it. As there has to be one, an empty layer
    /// takes the place of the last.
    pub fn delete_layer(&mut self, layer: usize) {
        self.commit();
        let gone = self.sprite().with_contents(&[layer]);
        self.or_named(t!("core.exact.delete_layer")).edit(None, |state| {
            if !gone.contains(&false) {
                state.sprite.layers.push(new_layer(&state.sprite, LayerKind::Image, t!("core.exact.layer"), 0));
                if let Some(new) = state.sprite.layers.last_mut() {
                    new.name = t!("core.exact.layer_1").into();
                }
            }
            let below = gone[..state.layer].iter().filter(|gone| **gone).count();
            state.layer = match gone[state.layer] {
                true => gone.iter().position(|gone| *gone).unwrap_or(0).saturating_sub(1),
                false => state.layer - below,
            };
            let gone: Vec<bool> = (0..state.sprite.layers.len()).map(|layer| gone.get(layer) == Some(&true)).collect();
            state.sprite.drop_layers(&gone);
        });
    }

    /// Moves a layer with everything in it, so that `to` others are below it.
    /// See [`Self::move_layers`].
    pub fn restack_layer(&mut self, layer: usize, to: usize, level: u16) {
        self.commit();
        let active = self.sprite().layers[self.active_layer()].key.number();
        self.move_layers(&[layer], to, level);
        self.commit();
        let active = self.sprite().layers.iter().position(|layer| layer.key.number() == active);
        self.select_layer(active.unwrap_or(0));
    }

    /// Switches something of a layer on or off. That is only an undo step as a part
    /// of others.
    pub fn set_layer_flag(&mut self, layer: usize, flag: LayerFlag, on: bool) {
        let target = &mut self.state.sprite.layers[layer];
        let on = match flag {
            LayerFlag::Collapsed => on && target.is_group(),
            LayerFlag::Continuous => on && !target.is_group(),
            _ => on,
        };
        if *flag.of(target) == on {
            return;
        }
        self.commit();
        if self.is_grouping() {
            self.or_named(t!("core.exact.layer_properties")).edit(None, |state| *flag.of(&mut state.sprite.layers[layer]) = on);
            return;
        }
        *flag.of(&mut self.state.sprite.layers[layer]) = on;
        self.revision += 1;
        self.everything_changed();
    }

    /// Adds a copy of a frame before the one that is at `before` now, or at the end.
    /// Unlike with others, it is active afterwards.
    pub fn insert_copy_of_frame(&mut self, frame: usize, before: usize) -> Result<(), CanvasError> {
        self.commit();
        match self.named(t!("core.exact.new_frame")).copy_frames(&[frame], before).is_empty() {
            true => Err(CanvasError::TooManyFrames),
            false => Ok(()),
        }
    }

    /// Adds a frame that has no cels, except on the background.
    pub fn insert_empty_frame(&mut self, before: usize) -> Result<(), CanvasError> {
        if self.sprite().frames.len() >= MAX_FRAMES {
            return Err(CanvasError::TooManyFrames);
        }
        self.commit();
        self.or_named(t!("core.exact.new_frame")).edit(None, |state| {
            let sprite = &mut state.sprite;
            let source = before.saturating_sub(1);
            sprite.frames.insert(before, sprite.frames[source].clone());
            for layer in &mut sprite.layers {
                if layer.is_reference() && layer.continuous {
                    layer.cels.insert_link(before, source);
                } else {
                    let blank = cels::blank_like(&layer.cels[source]);
                    layer.cels.insert(before, blank, 255);
                }
            }
            sprite.make_room(before, 1);
            state.loop_makes_room(before, 1);
            state.frame = before;
        });
        Ok(())
    }

    /// Removes a frame, unless it is the only one.
    pub fn delete_frame(&mut self, frame: usize) {
        self.commit();
        let active = self.active_frame();
        self.or_named(t!("core.exact.delete_frame")).remove_frames(&[frame]);
        self.select_frame(if active > frame { active - 1 } else { active });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = [255, 0, 0, 255];

    fn names(doc: &Document) -> Vec<(&str, u16)> {
        doc.sprite().layers().iter().map(|layer| (layer.name.as_str(), layer.level)).collect()
    }

    #[test]
    fn layers_go_on_top() {
        let mut doc = Document::new(4, 4);
        assert_eq!(doc.add_layer_on_top(true), Ok(1));
        assert_eq!(doc.add_layer_on_top(false), Ok(2));
        assert_eq!((names(&doc), doc.active_layer()), (vec![("Layer 1", 0), ("Group 1", 0), ("Layer 3", 0)], 2));
        // The first one goes into the group. What is active stays that.
        doc.restack_layer(0, 0, 1);
        assert_eq!((names(&doc), doc.active_layer()), (vec![("Layer 1", 1), ("Group 1", 0), ("Layer 3", 0)], 2));
        doc.delete_layer(1);
        assert_eq!((names(&doc), doc.active_layer()), (vec![("Layer 3", 0)], 0));
        // One has to be there.
        let key = doc.sprite().layers()[0].key().number();
        doc.delete_layer(0);
        assert_eq!(names(&doc), [("Layer 1", 0)]);
        assert_ne!(doc.sprite().layers()[0].key().number(), key);
        for _ in 0..5 {
            doc.undo();
        }
        assert_eq!((names(&doc), doc.can_undo()), (vec![("Layer 1", 0)], false));
    }

    #[test]
    fn switches_are_only_steps_with_others() {
        let mut doc = Document::new(4, 4);
        doc.set_layer_flag(0, LayerFlag::Visible, false);
        doc.set_layer_flag(0, LayerFlag::Collapsed, true);
        assert!(!doc.sprite().layers()[0].visible && !doc.sprite().layers()[0].collapsed && !doc.can_undo());
        let group = doc.start_group();
        doc.set_layer_flag(0, LayerFlag::Locked, true);
        doc.end_group(group, "Test");
        assert_eq!((doc.step_count(), doc.is_grouping()), (1, false));
        doc.undo();
        assert!(!doc.sprite().layers()[0].locked && !doc.sprite().layers()[0].visible);
    }

    #[test]
    fn frames_go_anywhere() {
        let mut doc = Document::new(4, 4);
        doc.stamp(0, 0, 1, RED);
        doc.set_frame_duration(0, 30);
        doc.insert_empty_frame(1).unwrap();
        assert_eq!((doc.active_frame(), doc.sprite().has_cel(0, 1)), (1, false));
        doc.insert_copy_of_frame(0, 0).unwrap();
        assert_eq!((doc.active_frame(), doc.sprite().frames().len()), (0, 3));
        assert!(doc.sprite().has_cel(0, 0) && doc.sprite().has_cel(0, 1) && !doc.sprite().has_cel(0, 2));
        assert!(doc.sprite().frames().iter().all(|frame| frame.duration_ms == 30));
        doc.select_frame(2);
        doc.delete_frame(0);
        assert_eq!((doc.active_frame(), doc.sprite().frames().len()), (1, 2));
        doc.delete_frame(1);
        assert_eq!(doc.active_frame(), 0);
        doc.delete_frame(0);
        assert_eq!(doc.sprite().frames().len(), 1);
    }

    #[test]
    fn pictures_become_sprites_as_they_are() {
        let palette = [[0, 0, 0, 255], [255, 0, 0, 255], [0, 0, 250, 255]];
        let picture = Image::from_pixels(2, 1, vec![[1, 0, 0, 255], crate::TRANSPARENT]);
        let sprite = Sprite::from_picture(picture.clone(), ColorMode::Indexed { transparent: 0 }, &palette);
        assert_eq!((sprite.picture(0), sprite.palette()), (picture.clone(), &palette[..]));
        assert_eq!(sprite.flatten(0).pixels(), [palette[1], crate::TRANSPARENT]);
        assert!(Sprite::from_picture(picture.clone(), ColorMode::Gray, &palette).is_gray());
        assert_eq!(Sprite::from_picture(picture, ColorMode::Rgb, &palette).palette(), palette);
        assert_eq!(Sprite::entry_like(&palette, [0, 0, 255, 255]), Some(2));
        assert_eq!((Sprite::entry_like(&palette, palette[1]), Sprite::entry_like(&[], palette[1])), (Some(1), None));
    }

    #[test]
    fn a_palette_is_exchanged_as_it_is() {
        let picture = Image::from_pixels(2, 1, vec![[1, 0, 0, 255], crate::TRANSPARENT]);
        let colors = [[9, 9, 9, 255], [255, 0, 0, 255]];
        let mut doc = Document::from_sprite(Sprite::from_picture(picture.clone(), ColorMode::Indexed { transparent: 0 }, &colors));
        doc.exchange_palette(&[colors[1], [0, 255, 0, 255], colors[0]]);
        assert_eq!((doc.sprite().palette().len(), doc.sprite().picture(0)), (3, picture));
        assert_eq!(doc.sprite().flatten(0).pixels(), [[0, 255, 0, 255], crate::TRANSPARENT]);
        doc.undo();
        assert_eq!(doc.sprite().palette(), colors);
    }
}
