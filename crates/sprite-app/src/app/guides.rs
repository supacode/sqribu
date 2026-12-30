//! Lines that come and go while something is moved: how far it is from the edges
//! of the canvas, and what it lines up with. With the key that selects layers held,
//! they are about the artwork under the pointer.

use eframe::egui::{Align2, Color32, FontId, Modifiers, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use sprite_core::{Alignment, Bounds, Distance, alignments, distances};

use super::{App, Drag, theme};
use crate::widgets::color32;

const LABEL_SIZE: f32 = 11.0;

/// What the guides need to know about the sprite. Looking at every pixel takes a
/// moment, so it is kept.
#[derive(Default)]
pub(super) struct Guides {
    /// What stays in place during a drag.
    others: Option<Vec<Bounds>>,
    /// The artwork of cels, by layer and frame and where the picture is in memory.
    /// Forgotten whenever something changes.
    known: Vec<((usize, usize, usize), Option<Bounds>)>,
}

impl Guides {
    pub(super) fn forget(&mut self) {
        self.known.clear();
    }
}

impl App {
    fn guide_color(&self) -> Color32 {
        self.options.guide_color.map_or(theme::colors().accent, color32)
    }

    /// Where the thing is that is being moved, once it has.
    fn moved_bounds(&self) -> Option<Bounds> {
        match &self.drag {
            Some(Drag::Artwork(drag)) => drag.moved_bounds(),
            Some(Drag::Move(drag)) if drag.has_moved() => self.project.doc.selection().map(|selection| selection.bounds()),
            Some(Drag::Slice(drag)) if drag.is_changing() => self.slice_key().map(|key| key.bounds),
            _ => None,
        }
    }

    /// What there is to line up with.
    fn staying(&self) -> Vec<Bounds> {
        let (doc, frame) = (&self.project.doc, self.project.doc.active_frame());
        let cels = self.selected_cels();
        let slicing = matches!(self.drag, Some(Drag::Slice(_)));
        let goes_along = |layer: usize| {
            let sprite = doc.sprite();
            cels.layers().contains(&layer) || sprite.parents(layer).any(|group| cels.layers().contains(&group))
        };
        let mut others = doc.sprite().visible_artwork(frame, |layer| !slicing && goes_along(layer));
        if slicing {
            let moved = self.selected_slices();
            let slices = doc.sprite().slices().iter().enumerate().filter(|(index, _)| !moved.contains(index));
            others.extend(slices.filter_map(|(_, slice)| slice.visible_key(frame).map(|key| key.bounds)));
        }
        others.push(self.whole_canvas());
        others
    }

    pub(super) fn whole_canvas(&self) -> Bounds {
        let sprite = self.project.doc.sprite();
        Bounds { x: 0, y: 0, width: sprite.width() as i32, height: sprite.height() as i32 }
    }

    fn known_artwork(&mut self, layer: usize) -> Option<Bounds> {
        let (sprite, frame) = (self.project.doc.sprite(), self.project.doc.active_frame());
        let cel = (layer, frame, std::ptr::from_ref(sprite.layers()[layer].cel(frame)).addr());
        if let Some((_, bounds)) = self.guides.known.iter().find(|(known, _)| *known == cel) {
            return *bounds;
        }
        let bounds = sprite.artwork_bounds(layer, frame);
        self.guides.known.push((cel, bounds));
        bounds
    }

    /// `pointer` is where that is over the canvas, if there is no drag.
    pub(super) fn paint_guides(&mut self, painter: &Painter, pointer: Option<Pos2>, modifiers: Modifiers) {
        if self.drag.is_none() {
            self.guides.others = None;
        }
        if !self.display.guides {
            return;
        }
        if let Some(moved) = self.moved_bounds() {
            let others = self.guides.others.take().unwrap_or_else(|| self.staying());
            for line in alignments(moved, &others) {
                self.paint_alignment(painter, line);
            }
            self.guides.others = Some(others);
            for distance in distances(moved, self.whole_canvas()) {
                self.paint_distance(painter, distance);
            }
        } else if let Some(pos) = pointer.filter(|_| self.drag.is_none() && modifiers.command && !modifiers.alt)
            && self.move_cursor(pos, modifiers).is_some()
        {
            self.paint_layer_guides(painter, pos);
        }
    }

    /// Between the artwork of the active layer and that under the pointer.
    fn paint_layer_guides(&mut self, painter: &Painter, pos: Pos2) {
        let doc = &self.project.doc;
        let (x, y) = doc.wrap_pixel(self.project.canvas.pixel_at(pos, self.canvas_rect));
        let (active, below) = (doc.active_layer(), doc.sprite().layer_at(doc.active_frame(), x, y));
        let Some(own) = self.known_artwork(active) else {
            return;
        };
        let other = below.filter(|layer| *layer != active).and_then(|layer| self.known_artwork(layer));
        let color = self.guide_color();
        for bounds in [Some(own), other].into_iter().flatten() {
            let rect = self.project.canvas.screen_rect(bounds, self.canvas_rect);
            painter.rect_stroke(rect, 0.0, Stroke::new(1.0, color), StrokeKind::Outside);
        }
        for distance in distances(own, other.unwrap_or_else(|| self.whole_canvas())) {
            self.paint_distance(painter, distance);
        }
    }

    /// The place on screen of a position along a line and one next to it, the
    /// latter in half pixels.
    fn guide_place(&self, across: bool, along: i32, at: i32) -> Pos2 {
        let (along, at) = (f64::from(along), f64::from(at) / 2.0);
        let position = if across { (along, at) } else { (at, along) };
        self.project.canvas.screen_position(position, self.canvas_rect)
    }

    fn paint_alignment(&self, painter: &Painter, line: Alignment) {
        let ends = [line.from, line.to].map(|along| self.guide_place(line.across, along, line.at));
        paint_line(painter, ends, self.guide_color());
    }

    fn paint_distance(&self, painter: &Painter, distance: Distance) {
        let Distance { across, from, to, at, edge } = distance;
        let color = self.guide_color();
        let ends = [from, to].map(|along| self.guide_place(across, along, at));
        paint_line(painter, ends, color);
        let side = if across { vec2(0.0, 4.0) } else { vec2(4.0, 0.0) };
        for end in ends {
            paint_line(painter, [end - side, end + side], color);
        }
        // Goes on from the edge if that is not as long.
        let nearest = at.clamp(2 * edge.0, 2 * edge.1);
        if nearest != at {
            let from = self.guide_place(across, to, nearest);
            painter.extend(Shape::dashed_line(&[from, ends[1]], Stroke::new(1.0, color), 2.0, 3.0));
        }

        let text = painter.layout_no_wrap(format!("{} px", distance.length()), FontId::proportional(LABEL_SIZE), on_color(color));
        let size = text.size() + vec2(8.0, 4.0);
        let length = (ends[1] - ends[0]).length();
        let mut center = ends[0].lerp(ends[1], 0.5);
        // Next to it if there is no room.
        if across && length < size.x + 8.0 {
            center.y += size.y / 2.0 + 5.0;
        } else if !across && length < size.y + 8.0 {
            center.x += size.x / 2.0 + 5.0;
        }
        let area = self.canvas_rect.shrink2(size / 2.0 + vec2(2.0, 2.0));
        if !self.canvas_rect.intersects(Rect::from_two_pos(ends[0], ends[1]).expand(1.0)) {
            return;
        }
        let center = pos2(center.x.clamp(area.left(), area.right()), center.y.clamp(area.top(), area.bottom()));
        painter.rect_filled(Rect::from_center_size(center, size), 4.0, color);
        let corner = Align2::CENTER_CENTER.anchor_size(center, text.size()).min;
        painter.galley(corner, text, on_color(color));
    }
}

/// For texts on a color. The one of the interface is made for white.
fn on_color(color: Color32) -> Color32 {
    if color == theme::colors().accent || theme::brightness(color) < 0.4 { Color32::WHITE } else { Color32::BLACK }
}

/// A line from left to right or from top to bottom, exactly one point wide.
fn paint_line(painter: &Painter, ends: [Pos2; 2], color: Color32) {
    let line = Rect::from_two_pos(ends[0], ends[1]);
    let line = Rect::from_min_max(line.min.floor(), line.max.floor() + vec2(1.0, 1.0));
    painter.rect_filled(line, 0.0, color);
}
