//! Pictures to go by while drawing: adding, moving and scaling them.

use std::path::Path;

use eframe::egui::{Color32, CursorIcon, Modifiers, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, vec2};
use sprite_core::{Area, Image, decode_aseprite, decode_png, is_aseprite};

use super::{App, Drag, Tool, stem, theme};

const SIZE: f32 = 8.0;
/// How far from the middle of a handle it can still be grabbed.
const REACH: f32 = 9.0;
/// By their direction: -1 or 1 across and down.
const CORNERS: [(i8, i8); 4] = [(-1, -1), (1, -1), (1, 1), (-1, 1)];

/// A corner of a reference picture being dragged.
pub(super) struct ReferenceDrag {
    corner: (i8, i8),
    /// Where it was grabbed, in pixels of the sprite.
    from: (f64, f64),
    start: Area,
    /// The layer and frame it is about.
    cel: (usize, usize),
}

fn read_picture(path: &Path) -> Result<Image, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if is_aseprite(&bytes) {
        let loaded = decode_aseprite(&bytes).map_err(|e| e.to_string())?;
        return Ok(loaded.sprite.flatten(0));
    }
    decode_png(&bytes).map_err(|e| e.to_string())
}

impl App {
    pub(super) fn ask_for_reference(&mut self) {
        let picked = rfd::FileDialog::new()
            .set_title("Add reference image")
            .add_filter("Images and sprites", &["png", "aseprite", "ase"])
            .pick_file();
        if let Some(path) = picked {
            self.add_reference(&path);
        }
    }

    /// Adds a layer with the picture in a file, ready to be put into place.
    pub fn add_reference(&mut self, path: &Path) {
        match read_picture(path) {
            Ok(image) => {
                self.project.doc.add_reference(&stem(path), &image);
                self.tool = Tool::Move;
            }
            Err(e) => self.fail("open", path, &e),
        }
    }

    /// The reference picture that has handles.
    fn handled_reference(&self) -> Option<Area> {
        self.project.doc.reference_area().filter(|_| self.tool == Tool::Move)
    }

    fn reference_rect(&self, area: Area) -> Rect {
        let place = |x, y| self.project.canvas.screen_position((x, y), self.canvas_rect);
        Rect::from_two_pos(place(area.x, area.y), place(area.x + area.width, area.y + area.height))
    }

    fn reference_corner(&self, pos: Pos2) -> Option<(i8, i8)> {
        let rect = self.reference_rect(self.handled_reference()?);
        let distance = |corner: &(i8, i8)| corner_of(rect, *corner).distance(pos);
        let closest = CORNERS.into_iter().min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        (distance(&closest) <= REACH).then_some(closest)
    }

    pub(super) fn reference_cursor(&self, pos: Pos2) -> Option<CursorIcon> {
        let corner = match &self.drag {
            Some(Drag::Reference(drag)) => drag.corner,
            Some(_) => return None,
            None => self.reference_corner(pos)?,
        };
        Some(if corner.0 == corner.1 { CursorIcon::ResizeNwSe } else { CursorIcon::ResizeNeSw })
    }

    pub(super) fn grab_reference(&mut self, pos: Pos2) -> Option<Drag> {
        let (corner, start) = (self.reference_corner(pos)?, self.handled_reference()?);
        self.project.playback = None;
        let doc = &mut self.project.doc;
        doc.commit();
        let cel = (doc.active_layer(), doc.active_frame());
        let from = self.project.canvas.position_at(pos, self.canvas_rect);
        Some(Drag::Reference(ReferenceDrag { corner, from, start, cel }))
    }

    pub(super) fn drag_reference(&mut self, drag: &ReferenceDrag, pos: Pos2, modifiers: Modifiers) {
        let doc = &self.project.doc;
        // A key may have gone to another frame meanwhile.
        if drag.cel != (doc.active_layer(), doc.active_frame()) {
            return;
        }
        let at = self.project.canvas.position_at(pos, self.canvas_rect);
        let by = (at.0 - drag.from.0, at.1 - drag.from.1);
        let area = drag.start.pulled(drag.corner, by, modifiers.alt, modifiers.shift);
        self.project.doc.set_reference_area(area);
    }

    pub(super) fn paint_reference_handles(&self, painter: &Painter) {
        let Some(area) = self.handled_reference() else {
            return;
        };
        let rect = self.reference_rect(area);
        painter.rect_stroke(rect, 0.0, Stroke::new(1.0, theme::ACCENT_HOVER), StrokeKind::Outside);
        for corner in CORNERS {
            let handle = Rect::from_center_size(corner_of(rect, corner), Vec2::splat(SIZE));
            painter.rect(handle, 2.0, Color32::WHITE, Stroke::new(1.5, theme::ACCENT), StrokeKind::Inside);
        }
    }
}

fn corner_of(rect: Rect, (x, y): (i8, i8)) -> Pos2 {
    rect.center() + vec2(f32::from(x) * rect.width() / 2.0, f32::from(y) * rect.height() / 2.0)
}
