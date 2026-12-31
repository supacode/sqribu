//! The shelf above the tiles of a tileset, where they can be laid out in any way, to
//! draw with one or several of them.

use std::collections::BTreeSet;

use eframe::egui::{
    self, Align2, CursorIcon, FontId, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, vec2,
};
use sqb_core::{Bounds, BrushImage, Clip, MAX_SHELF, Shelf, Tile};

use super::{App, Command, menu::Menu, picks, theme};

/// How large a tile can be, in points.
const SCALES: std::ops::RangeInclusive<f32> = 6.0..=160.0;
/// The largest that is chosen by itself.
const LARGEST: f32 = 40.0;
/// Below this, lines between the tiles would be all there is to see.
const LINES: f32 = 12.0;
/// How far one step of a wheel zooms.
const ZOOM: f32 = 1.2;
/// Height of what is above the shelf in its section, with the title.
const ABOVE: f32 = 110.0;

type Place = (i32, i32);

/// How the shelf of a tileset is looked at, and what is selected there.
pub(super) struct ShelfView {
    /// The key of the tileset that all of this is about.
    set: Option<u64>,
    /// From the corner of the area to that of the place in the middle of the shelf.
    offset: Vec2,
    /// The longer side of a tile, in points. 0 until it has been fitted.
    scale: f32,
    /// How large one place is.
    cell: Vec2,
    selected: BTreeSet<Place>,
    /// Whether keys such as those to delete and copy are for them.
    has_keys: bool,
    area: Rect,
    drag: Option<Drag>,
    /// Where the menu was opened, until something is put there.
    menu_at: Option<Place>,
}

enum Drag {
    Sweep { from: Place, before: BTreeSet<Place> },
    Carry { from: Place },
    Pan,
}

impl Default for ShelfView {
    fn default() -> Self {
        Self {
            set: None,
            offset: Vec2::ZERO,
            scale: 0.0,
            cell: Vec2::splat(1.0),
            selected: BTreeSet::new(),
            has_keys: false,
            area: Rect::NOTHING,
            drag: None,
            menu_at: None,
        }
    }
}

impl ShelfView {
    fn place_at(&self, pos: Pos2) -> Place {
        let at = (pos - self.area.min - self.offset) / self.cell;
        (at.x.floor() as i32, at.y.floor() as i32)
    }

    fn rect(&self, (x, y): Place) -> Rect {
        Rect::from_min_size(self.area.min + self.offset + vec2(x as f32, y as f32) * self.cell, self.cell)
    }

    /// Shows all of `bounds`, in the middle.
    fn fit(&mut self, bounds: Option<Bounds>, shape: Vec2) {
        let bounds = bounds.unwrap_or(Bounds { x: 0, y: 0, width: 1, height: 1 });
        // With a free place all around.
        let count = vec2(bounds.width as f32 + 2.0, bounds.height as f32 + 2.0);
        let room = self.area.size() / (count * shape);
        self.scale = room.min_elem().clamp(*SCALES.start(), LARGEST);
        self.cell = shape * self.scale;
        let middle = vec2(bounds.x as f32, bounds.y as f32) + vec2(bounds.width as f32, bounds.height as f32) / 2.0;
        self.offset = (self.area.size() / 2.0 - middle * self.cell).round();
    }

    fn zoom_by(&mut self, factor: f32, anchor: Pos2) {
        let scale = (self.scale * factor).clamp(*SCALES.start(), *SCALES.end());
        let from = anchor - self.area.min;
        self.offset = from - (from - self.offset) * (scale / self.scale);
        self.cell *= scale / self.scale;
        self.scale = scale;
    }

    /// Has some places in sight.
    fn reveal(&mut self, places: &BTreeSet<Place>) {
        let all = places.iter().map(|place| self.rect(*place)).reduce(Rect::union);
        if let Some(all) = all.filter(|all| !self.area.contains_rect(*all)) {
            self.offset += (self.area.center() - all.center()).round();
        }
    }
}

impl App {
    fn shelf(&self) -> Option<(usize, &Shelf)> {
        let doc = &self.project.doc;
        doc.active_tileset().map(|tileset| (tileset, doc.sprite().tilesets()[tileset].shelf()))
    }

    /// Where a place of the shelf is on screen.
    pub fn shelf_place(&self, x: i32, y: i32) -> Rect {
        self.project.shelf.rect((x, y))
    }

    /// What is selected there.
    pub fn selected_on_shelf(&self) -> Vec<(i32, i32)> {
        self.project.shelf.selected.iter().copied().collect()
    }

    pub(super) fn shelf_has_keys(&self) -> bool {
        self.shows_shelf && self.project.shelf.has_keys && !self.project.shelf.selected.is_empty()
    }

    /// The shelf itself. `columns` is how many tiles there are in a row of the list below.
    pub(super) fn shelf_area(&mut self, ui: &mut Ui, height: f32, size: Vec2, columns: usize) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let label = t!("shelf.title");
        response.widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Group, true, label));
        let shape = size / size.max_elem();
        let (set, Some((_, shelf))) = (self.active_set(), self.shelf()) else {
            return;
        };
        let shelf = shelf.clone();
        let view = &mut self.project.shelf;
        view.area = rect;
        if view.set != set {
            *view = ShelfView { set, area: rect, ..ShelfView::default() };
        }
        if view.scale == 0.0 {
            view.fit(shelf.bounds(), shape);
        }
        view.cell = shape * view.scale;
        // Undoing may have taken them away.
        view.selected.retain(|(x, y)| shelf.get(*x, *y).is_some());

        if response.contains_pointer() {
            self.look_around_shelf(ui);
        }
        self.follow_shelf_pointer(ui, &response, &shelf);
        self.context_menu(&response, Self::shelf_menu);
        self.paint_shelf(ui, &response, &shelf);
        self.drop_on_shelf(ui, columns);
    }

    /// Zooming and moving the view, like that of the canvas.
    fn look_around_shelf(&mut self, ui: &Ui) {
        let view = &mut self.project.shelf;
        let (events, pointer) = ui.input(|i| (i.events.clone(), i.pointer.hover_pos()));
        let anchor = pointer.unwrap_or(view.area.center());
        for event in events {
            match event {
                egui::Event::Zoom(by) => view.zoom_by(by, anchor),
                egui::Event::MouseWheel { unit: MouseWheelUnit::Point, delta, modifiers, .. } if !modifiers.command => view.offset += delta,
                egui::Event::MouseWheel { unit: MouseWheelUnit::Point, delta, .. } => view.zoom_by((delta.y / 100.0).exp(), anchor),
                egui::Event::MouseWheel { delta, .. } if delta.y != 0.0 => view.zoom_by(ZOOM.powf(delta.y), anchor),
                egui::Event::MouseWheel { delta, .. } => view.offset.x += delta.x * 40.0,
                _ => {}
            }
        }
    }

    fn follow_shelf_pointer(&mut self, ui: &Ui, response: &egui::Response, shelf: &Shelf) {
        let (origin, pos, delta, space, modifiers) = ui.input(|i| {
            (i.pointer.press_origin(), i.pointer.interact_pos(), i.pointer.delta(), i.key_down(Key::Space), i.modifiers)
        });
        let view = &mut self.project.shelf;
        if response.secondary_clicked() && let Some(pos) = pos {
            let at = view.place_at(pos);
            view.menu_at = Some(at);
            if !view.selected.contains(&at) {
                view.selected = shelf.get(at.0, at.1).map(|_| at).into_iter().collect();
            }
            self.take_shelf_keys();
            return;
        }
        if response.clicked() || response.drag_started() {
            view.menu_at = None;
        }
        if response.clicked() && let Some(pos) = pos {
            let at = view.place_at(pos);
            return self.click_shelf(at, shelf, modifiers);
        }
        if let Some(from) = origin.filter(|_| response.drag_started()) {
            let at = view.place_at(from);
            view.drag = if response.drag_started_by(PointerButton::Middle) || space {
                Some(Drag::Pan)
            } else if !response.drag_started_by(PointerButton::Primary) {
                None
            } else if view.selected.contains(&at) {
                Some(Drag::Carry { from: at })
            } else {
                let more = modifiers.shift || modifiers.command;
                Some(Drag::Sweep { from: at, before: if more { view.selected.clone() } else { BTreeSet::new() } })
            };
            self.take_shelf_keys();
        }
        let view = &mut self.project.shelf;
        let Some(pos) = pos else {
            return;
        };
        let to = view.place_at(pos);
        match &view.drag {
            Some(Drag::Pan) => {
                view.offset += delta;
                ui.set_cursor_icon(CursorIcon::Grabbing);
            }
            Some(Drag::Sweep { from, before }) => {
                let area = Bounds::around(*from, to);
                let inside = shelf.iter().map(|(at, _)| at).filter(|at| area.contains(at.0, at.1));
                view.selected = before.iter().copied().chain(inside).collect();
            }
            Some(Drag::Carry { .. }) if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) => view.drag = None,
            Some(Drag::Carry { .. }) => {
                ui.set_cursor_icon(if copies(modifiers) { CursorIcon::Copy } else { CursorIcon::Grabbing });
            }
            None => {}
        }
        if !ui.input(|i| i.pointer.any_down()) {
            match view.drag.take() {
                Some(Drag::Carry { from }) => self.move_on_shelf((to.0 - from.0, to.1 - from.1), copies(modifiers)),
                Some(Drag::Sweep { .. }) => self.draw_from_shelf(),
                _ => {}
            }
        }
    }

    fn click_shelf(&mut self, at: Place, shelf: &Shelf, modifiers: Modifiers) {
        let selected = &mut self.project.shelf.selected;
        let there = shelf.get(at.0, at.1).is_some();
        if !(modifiers.shift || modifiers.command) {
            selected.clear();
        }
        if there && !selected.remove(&at) {
            selected.insert(at);
        }
        self.take_shelf_keys();
        self.draw_from_shelf();
    }

    /// Keys are for the shelf now, and no longer for the list.
    fn take_shelf_keys(&mut self) {
        self.tile_picks.picks.deselect();
        self.project.shelf.has_keys = true;
    }

    /// Draws with what is selected there from now on.
    fn draw_from_shelf(&mut self) {
        if let Some(image) = self.selected_shelf_tiles() {
            self.use_tiles(image);
        }
    }

    fn selected_shelf_tiles(&self) -> Option<BrushImage> {
        self.shelf()?.1.take(self.project.shelf.selected.iter().copied())
    }

    /// Lays something out with its corner at a place, and selects it.
    fn put_on_shelf(&mut self, image: &BrushImage, mut shelf: Shelf, at: Place) {
        let Some((tileset, _)) = self.shelf() else {
            return;
        };
        let (width, height) = image.size();
        let within = |at: i32, size: i32| at.clamp(-MAX_SHELF, MAX_SHELF + 1 - size);
        let at = (within(at.0, width), within(at.1, height));
        shelf.put(image, at);
        self.project.doc.set_shelf(tileset, shelf);
        self.project.shelf.selected = image.tiles().map(|((x, y), _)| (x + at.0, y + at.1)).collect();
        self.take_shelf_keys();
    }

    fn move_on_shelf(&mut self, by: (i32, i32), copy: bool) {
        let (Some(image), Some((_, shelf))) = (self.selected_shelf_tiles(), self.shelf()) else {
            return;
        };
        if by == (0, 0) {
            return;
        }
        let mut shelf = shelf.clone();
        if !copy {
            shelf.clear(self.project.shelf.selected.iter().copied());
        }
        let from = image.source();
        self.put_on_shelf(&image, shelf, (from.0 + by.0, from.1 + by.1));
        self.draw_from_shelf();
    }

    /// Turns what is selected there over, in its place. Returns whether anything is.
    pub(super) fn turn_on_shelf(&mut self, turn: impl Fn(&BrushImage) -> BrushImage) -> bool {
        let (Some(image), Some((_, shelf))) = (self.selected_shelf_tiles(), self.shelf()) else {
            return false;
        };
        let mut shelf = shelf.clone();
        shelf.clear(self.project.shelf.selected.iter().copied());
        self.put_on_shelf(&turn(&image), shelf, image.source());
        self.draw_from_shelf();
        true
    }

    /// Tiles that are dragged here from the list.
    fn drop_on_shelf(&mut self, ui: &Ui, columns: usize) {
        let Some(pos) = ui.input(|i| i.pointer.interact_pos()).filter(|pos| self.project.shelf.area.contains(*pos)) else {
            return;
        };
        let list = &mut self.tile_picks.picks;
        // One that was not selected comes along alone, without those on the way here.
        if let Some(picks::Drag::Sweep { from, free: false, .. }) = &list.drag {
            list.selected = BTreeSet::from([*from]);
            list.has_keys = true;
            list.drag = Some(picks::Drag::Carry);
        }
        if !matches!(list.drag, Some(picks::Drag::Carry)) {
            return;
        }
        // As they are in the list, next to each other.
        let place = |place: &usize| ((place % columns) as i32, (place / columns) as i32);
        let tiles = list.selected.iter().map(|at| (place(at), Tile { index: *at as u16 + 1, ..Tile::EMPTY }));
        let Some(image) = BrushImage::of_tiles(tiles) else {
            return;
        };
        let at = self.project.shelf.place_at(pos);
        ui.set_cursor_icon(CursorIcon::Copy);
        if ui.input(|i| i.pointer.any_released()) {
            self.tile_picks.picks.drag = None;
            if let Some((_, shelf)) = self.shelf() {
                let shelf = shelf.clone();
                self.put_on_shelf(&image, shelf, at);
                self.draw_from_shelf();
            }
        } else {
            self.paint_carried(ui, &image, at);
        }
    }

    /// Whether something from the list would go here.
    pub(super) fn is_over_shelf(&self, ui: &Ui) -> bool {
        let pos = ui.input(|i| i.pointer.interact_pos());
        self.shows_shelf && pos.is_some_and(|pos| self.project.shelf.area.contains(pos))
    }

    fn paint_carried(&self, ui: &Ui, image: &BrushImage, (x, y): Place) {
        let view = &self.project.shelf;
        let painter = ui.painter().with_clip_rect(view.area);
        for (at, tile) in image.tiles() {
            let rect = view.rect((at.0 + x, at.1 + y));
            painter.rect_filled(rect, 0.0, theme::colors().panel);
            self.project.atlas.paint(&painter, rect, tile);
            painter.rect_stroke(rect, 0.0, Stroke::new(1.5, theme::colors().accent), StrokeKind::Inside);
        }
    }

    fn paint_shelf(&self, ui: &Ui, response: &egui::Response, shelf: &Shelf) {
        let view = &self.project.shelf;
        let (area, colors) = (view.area, theme::colors());
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(area, theme::RADIUS, colors.canvas);
        if view.cell.min_elem() >= LINES {
            let line = Stroke::new(1.0, colors.muted.gamma_multiply(0.18));
            let (first, last) = (view.place_at(area.min), view.place_at(area.max));
            for x in first.0..=last.0 {
                painter.vline(view.rect((x, 0)).left(), area.y_range(), line);
            }
            for y in first.1..=last.1 {
                painter.hline(area.x_range(), view.rect((0, y)).top(), line);
            }
        }
        let carried = matches!(view.drag, Some(Drag::Carry { .. })) && !copies(ui.input(|i| i.modifiers));
        for (at, tile) in shelf.iter() {
            let rect = view.rect(at);
            if area.intersects(rect) && !(carried && view.selected.contains(&at)) {
                self.project.atlas.paint(&painter, rect, tile);
            }
        }
        if shelf.is_empty() {
            let font = FontId::proportional(13.0);
            let text = painter.layout(t!("shelf.empty.hint").into(), font, colors.muted, area.width() - 24.0);
            painter.galley(Align2::CENTER_CENTER.anchor_size(area.center(), text.size()).min, text, colors.muted);
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if let (Some(Drag::Carry { from }), Some(pos), Some(image)) = (&view.drag, pointer, self.selected_shelf_tiles()) {
            let (to, corner) = (view.place_at(pos), image.source());
            return self.paint_carried(ui, &image, (corner.0 + to.0 - from.0, corner.1 + to.1 - from.1));
        }
        let color = if view.has_keys { colors.accent } else { colors.muted };
        for (x, y) in &view.selected {
            // Only the edges that have nothing selected next to them.
            let rect = view.rect((*x, *y));
            let ends = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
            for (side, next) in [(*x, y - 1), (x + 1, *y), (*x, y + 1), (x - 1, *y)].into_iter().enumerate() {
                if !view.selected.contains(&next) {
                    painter.line_segment([ends[side], ends[(side + 1) % 4]], Stroke::new(2.0, color));
                }
            }
        }
        if let (Some(Drag::Sweep { from, .. }), Some(pos)) = (&view.drag, pointer) {
            let band = view.rect(*from).union(view.rect(view.place_at(pos)));
            painter.rect_stroke(band, 0.0, Stroke::new(1.0, colors.text), StrokeKind::Inside);
        } else if let Some(pos) = response.hover_pos().filter(|_| view.drag.is_none()) {
            let at = view.place_at(pos);
            if shelf.get(at.0, at.1).is_some() && !view.selected.contains(&at) {
                painter.rect_stroke(view.rect(at), 0.0, Stroke::new(1.5, colors.muted), StrokeKind::Inside);
            }
        }
    }

    fn shelf_menu(&self, menu: &mut Menu) {
        if !self.project.shelf.selected.is_empty() {
            self.item(menu, Command::FlipTileX);
            self.item(menu, Command::FlipTileY);
            self.item(menu, Command::SwapTileAxes);
            menu.separator();
            self.item(menu, Command::Cut);
            self.item(menu, Command::Copy);
        }
        self.item(menu, Command::Paste);
        if !self.project.shelf.selected.is_empty() {
            self.item_as(menu, t!("shelf.take_off"), Command::Clear);
        }
        menu.separator();
        self.item(menu, Command::PutOnShelf);
        self.item(menu, Command::FitShelf);
    }

    /// Where the menu was opened or the pointer is, or else next to everything.
    fn place_to_put(&mut self, shelf: &Shelf) -> Place {
        let view = &mut self.project.shelf;
        if let Some(at) = view.menu_at.take() {
            return at;
        }
        let pointer = self.ctx.input(|i| i.pointer.hover_pos()).filter(|pos| view.area.contains(*pos));
        pointer.map_or_else(|| shelf.free_place(), |pos| view.place_at(pos))
    }

    /// Lays out what is on the clipboard, if those are tiles of the tileset.
    pub(super) fn paste_on_shelf(&mut self, clip: &Clip) {
        let Some((tileset, shelf)) = self.shelf().map(|(tileset, shelf)| (tileset, shelf.clone())) else {
            return;
        };
        let Some(image) = clip.stamp_for(self.project.doc.sprite(), tileset) else {
            return self.message(t!("shelf.other_tiles").into());
        };
        let at = self.place_to_put(&shelf);
        self.put_on_shelf(&image, shelf, at);
        let selected = self.project.shelf.selected.clone();
        self.project.shelf.reveal(&selected);
        self.draw_from_shelf();
    }

    /// The keys are for the shelf until something else is clicked. `busy` is while a menu
    /// or dialog has them.
    pub(super) fn follow_shelf_keys(&mut self, busy: bool) {
        let view = &mut self.project.shelf;
        if !self.shows_shelf {
            (view.has_keys, view.drag) = (false, None);
        }
        if !view.has_keys || busy {
            return;
        }
        let pressed = self.ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        // With the buttons that turn tiles over.
        let mut area = view.area;
        area.min.y -= ABOVE;
        if pressed.is_some_and(|pos| pos.y > theme::BAR_HEIGHT && !area.contains(pos)) {
            view.has_keys = false;
        }
    }

    /// Whether a command would do anything for the shelf, if it is for that.
    pub(super) fn can_run_on_shelf(&self, command: Command) -> Option<bool> {
        if !self.shows_shelf || !self.project.shelf.has_keys {
            return None;
        }
        let any = !self.project.shelf.selected.is_empty();
        match command {
            Command::Clear | Command::Copy | Command::Cut | Command::Deselect => Some(any),
            Command::Paste => Some(true),
            Command::SelectAll => Some(self.shelf().is_some_and(|(_, shelf)| !shelf.is_empty())),
            _ => None,
        }
    }

    /// Runs a command for the shelf if it has the keys.
    pub(super) fn run_for_shelf(&mut self, command: Command) -> bool {
        match self.can_run_on_shelf(command) {
            Some(true) => {}
            Some(false) => return true,
            None => {
                let stays = matches!(
                    command,
                    Command::Undo | Command::Redo | Command::FlipTileX | Command::FlipTileY | Command::SwapTileAxes | Command::TransformBrush(_) | Command::FitShelf | Command::PutOnShelf
                );
                self.project.shelf.has_keys &= stays;
                return false;
            }
        }
        match command {
            Command::Clear => self.clear_shelf_places(),
            Command::Copy | Command::Cut => {
                let tileset = self.project.doc.active_tileset();
                let clip = tileset.zip(self.selected_shelf_tiles()).and_then(|(tileset, image)| self.project.doc.copy_stamp(tileset, &image));
                if let Some(clip) = clip {
                    self.keep_clip(clip);
                    if command == Command::Cut {
                        self.clear_shelf_places();
                    }
                }
            }
            Command::Paste => self.request_paste_for(Command::Paste),
            Command::SelectAll => {
                let all = self.shelf().map(|(_, shelf)| shelf.iter().map(|(at, _)| at).collect());
                self.project.shelf.selected = all.unwrap_or_default();
                self.draw_from_shelf();
            }
            _ => self.project.shelf.selected.clear(),
        }
        self.ctx.request_repaint();
        true
    }

    fn clear_shelf_places(&mut self) {
        if let Some((tileset, shelf)) = self.shelf() {
            let mut shelf = shelf.clone();
            shelf.clear(self.project.shelf.selected.iter().copied());
            self.project.doc.set_shelf(tileset, shelf);
            self.project.shelf.selected.clear();
        }
    }

    /// Lays out the tiles that are placed at the moment.
    pub(super) fn put_down_on_shelf(&mut self) {
        if let (Some(image), Some((_, shelf))) = (self.tiles_to_place(), self.shelf()) {
            let shelf = shelf.clone();
            let at = self.place_to_put(&shelf);
            self.put_on_shelf(&image, shelf, at);
        }
    }

    pub(super) fn fit_shelf(&mut self) {
        // The next time that it is drawn.
        self.project.shelf.scale = 0.0;
    }

    /// Shows or hides it.
    pub(super) fn toggle_shelf(&mut self) {
        self.shows_shelf ^= true;
        if self.shows_shelf {
            self.fit_shelf();
            self.layout.set_open(super::Section::Tileset, true);
        }
    }
}

fn copies(modifiers: Modifiers) -> bool {
    modifiers.alt || modifiers.command || modifiers.ctrl
}
