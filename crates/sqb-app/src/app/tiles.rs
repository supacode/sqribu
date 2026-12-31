//! Working with tilemap layers: the tile list and the new tilemap dialog.

use eframe::egui::{
    self, Color32, ColorImage, Context, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use sqb_core::{MAX_TILE_SIZE, NewTileset, Sprite, Tile, TileFlips};

use super::{App, Command, dialog_buttons, enter_pressed, size_fields, theme, menu::Menu, picks::{CarriedNames, Grid}, stamps, tilesets};
use crate::{canvas::pixel_size, shown, widgets::{checker, choices, color32, icon_button, toggle_button, trash_button}};

const CARRIED: CarriedNames = CarriedNames {
    copying: (key!("tiles.copy.one"), key!("tiles.copy.many")),
    moving: (key!("tiles.move.one"), key!("tiles.move.many")),
};

/// Tiles in a row, or more if there is room.
const COLUMNS: usize = 5;
const GAP: f32 = 4.0;
const SIZE_PRESETS: [u32; 4] = [8, 16, 24, 32];

/// The active tileset as one texture.
#[derive(Default)]
pub(super) struct Atlas {
    pub(super) tileset: Option<usize>,
    texture: Option<TextureHandle>,
    count: usize,
}

impl Atlas {
    const COLUMNS: usize = 64;
    /// Bigger tiles are shrunk to this many pixels.
    const MAX_SIDE: u32 = 32;
    /// More than this would not fit into a texture.
    const MAX_TILES: usize = 1 << 14;

    pub(super) fn update(&mut self, ctx: &Context, sprite: &Sprite, tileset: Option<usize>) {
        self.tileset = tileset;
        let Some(tileset) = tileset else {
            self.texture = None;
            return;
        };
        let set = &sprite.tilesets()[tileset];
        self.count = set.tiles().len().min(Self::MAX_TILES);
        let (width, height) = (set.tile_width(), set.tile_height());
        let cell = (width.min(Self::MAX_SIDE), height.min(Self::MAX_SIDE));
        let (columns, rows) = (Self::COLUMNS, self.count.div_ceil(Self::COLUMNS));
        let size = [columns * cell.0 as usize, rows * cell.1 as usize];
        let mut image = ColorImage::filled(size, Color32::TRANSPARENT);
        for index in 0..self.count {
            let tile = sprite.tile_image(tileset, index);
            let tile = shown::sprite_image(&tile);
            let left = index % columns * cell.0 as usize;
            let top = index / columns * cell.1 as usize;
            for y in 0..cell.1 {
                for x in 0..cell.0 {
                    let from_x = (2 * x + 1) * width / (2 * cell.0);
                    let from_y = (2 * y + 1) * height / (2 * cell.1);
                    image[(left + x as usize, top + y as usize)] =
                        color32(tile.get(from_x as i32, from_y as i32).unwrap_or_default());
                }
            }
        }
        match &mut self.texture {
            Some(texture) => texture.set(image, TextureOptions::NEAREST),
            None => {
                self.texture = Some(ctx.load_texture("tiles", image, TextureOptions::NEAREST));
            }
        }
    }

    pub(super) fn paint(&self, painter: &Painter, rect: Rect, tile: Tile) {
        let index = usize::from(tile.index);
        let Some(texture) = self.texture.as_ref().filter(|_| index < self.count) else {
            return;
        };
        let rows = self.count.div_ceil(Self::COLUMNS);
        let cell = vec2(1.0 / Self::COLUMNS as f32, 1.0 / rows as f32);
        let corner = vec2((index % Self::COLUMNS) as f32, (index / Self::COLUMNS) as f32);
        let mut mesh = Mesh::with_texture(texture.id());
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let mut from: Pos2 = pos2(x, y);
            if tile.flip_x {
                from.x = 1.0 - from.x;
            }
            if tile.flip_y {
                from.y = 1.0 - from.y;
            }
            if tile.swap_axes {
                from = pos2(from.y, from.x);
            }
            mesh.vertices.push(egui::epaint::Vertex {
                pos: rect.min + rect.size() * vec2(x, y),
                uv: ((corner + from.to_vec2()) * cell).to_pos2(),
                color: Color32::WHITE,
            });
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(Shape::mesh(mesh));
    }
}

impl App {
    /// The tile that drawing places, if the active tileset has it.
    pub(super) fn current_tile(&self) -> Tile {
        let count = self
            .project
            .doc
            .active_tileset()
            .map_or(0, |i| self.project.doc.sprite().tilesets()[i].tiles().len());
        if usize::from(self.project.tile.index) < count {
            self.project.tile
        } else {
            Tile::EMPTY
        }
    }

    /// Chooses between drawing pixels and placing tiles.
    pub(super) fn tile_mode_switch(&mut self, ui: &mut Ui) {
        let selected = usize::from(self.project.doc.places_tiles());
        if let Some(choice) = choices(ui, &[t!("tiles.pixels"), t!("tiles.tiles")], Some(selected), 6.0) {
            self.project.doc.set_tile_mode(choice == 1);
            if self.current_tile() == Tile::EMPTY {
                self.project.tile.index = 1;
            }
        }
    }

    pub(super) fn tileset_buttons(&mut self, ui: &mut Ui) {
        let Some(tileset) = self.project.doc.active_tileset() else {
            return;
        };
        let menu = icon_button(ui, icon::GRID_FOUR, t!("tiles.tileset_menu"), "", true);
        self.button_menu(&menu, Self::tileset_menu);
        if toggle_button(ui, icon::SQUARES_FOUR, t!("shelf.title"), t!("shelf.title.hint"), self.shows_shelf, true).clicked() {
            self.toggle_shelf();
        }
        ui.add_space(6.0);
        let name = &self.project.doc.sprite().tilesets()[tileset].name;
        let name = egui::RichText::new(name).color(theme::colors().muted);
        ui.add(egui::Label::new(name).truncate());
        let several = self.chosen_tiles().len() > 1;
        let label = if several { t!("tiles.delete_selected_tiles") } else { t!("tiles.delete_tile") };
        if trash_button(ui, label, self.can_run(Command::DeleteTiles)) {
            self.delete_tiles();
        }
    }

    pub(super) fn tileset_section(&mut self, ui: &mut Ui) {
        let Some(tileset) = self.project.doc.active_tileset() else {
            let hint = t!("tiles.no_tilemap.hint");
            ui.colored_label(theme::colors().muted, hint);
            return;
        };
        let set = &self.project.doc.sprite().tilesets()[tileset];
        let count = set.tiles().len();
        let size = vec2(set.tile_width() as f32, set.tile_height() as f32) * pixel_size(self.project.doc.sprite());
        let square = set.tile_width() == set.tile_height();
        let current = self.current_tile();

        if count < 2 {
            let hint = t!("tiles.empty.hint");
            ui.colored_label(theme::colors().muted, hint);
            return;
        }

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
            checker(ui.painter(), rect, 6.5);
            let several = self.stamp().cloned();
            match &several {
                Some(image) => stamps::paint_tiles(ui.painter(), &self.project.atlas, rect.shrink(2.0), size, image),
                None => self.project.atlas.paint(ui.painter(), fit(rect, size), current),
            }
            ui.add_space(4.0);
            // Would leave holes in tiles that are not square.
            self.project.tile.swap_axes &= square;
            let tile = if several.is_some() { Tile::EMPTY } else { self.project.tile };
            for (icon, label, on, enabled, command) in [
                (icon::FLIP_HORIZONTAL, t!("tiles.flip_tile_horizontally"), tile.flip_x, true, Command::FlipTileX),
                (icon::FLIP_VERTICAL, t!("tiles.flip_tile_vertically"), tile.flip_y, true, Command::FlipTileY),
                (icon::SWAP, t!("tiles.swap_rows_and_columns"), tile.swap_axes, square, Command::SwapTileAxes),
            ] {
                if toggle_button(ui, icon, label, "", on, enabled).clicked() {
                    self.turn_tiles(command);
                }
            }
        });

        let width = ui.available_width();
        let columns = ((width / 48.0) as usize).max(COLUMNS);
        let side = (width - (columns - 1) as f32 * GAP) / columns as f32;
        ui.spacing_mut().item_spacing = Vec2::splat(GAP);
        if self.shows_shelf {
            // At least one row of the list stays in sight.
            let height = ui.available_height();
            let list = (height * 0.36).clamp(side + GAP, 3.0 * (side + GAP));
            self.shelf_area(ui, (height - list - GAP).max(40.0).round(), size, columns);
        }
        // Tile 0 is the empty one; the eraser does its job.
        let rows = (count - 1).div_ceil(columns);
        egui::ScrollArea::vertical()
            .id_salt("tiles")
            .auto_shrink(false)
            .show_rows(ui, side, rows, |ui, rows| {
                ui.spacing_mut().interact_size.y = side;
                let corner = ui.cursor().min - vec2(0.0, rows.start as f32 * (side + GAP));
                let grid = Grid { corner, columns, size: side, gap: GAP, count: count - 1 };
                self.tile_picks.picks.begin(ui, &grid);
                for row in rows {
                    ui.horizontal(|ui| {
                        for index in (row * columns + 1..count).take(columns) {
                            self.tile_button(ui, index as u16, side, size);
                        }
                    });
                }
                self.tile_picks.picks.follow_free_space(ui, &grid, "next to the tiles");
                if let Some(place) = self.tile_picks.picks.follow_sweep(ui, &grid) {
                    self.click_tile(place, None, egui::Modifiers::NONE);
                }
                let room = self.has_room_for_tiles();
                if !self.is_over_shelf(ui)
                    && let Some((place, copy)) = self.tile_picks.picks.follow_carried(ui, &grid, &CARRIED, room)
                {
                    self.place_tiles(place + 1, copy);
                }
            });
    }

    fn tile_button(&mut self, ui: &mut Ui, index: u16, side: f32, size: Vec2) {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
        let selected = self.project.tile.index == index && self.stamp().is_none();
        checker(ui.painter(), rect, side / 6.0);
        let tile = Tile {
            index,
            ..Tile::EMPTY
        };
        self.project.atlas.paint(ui.painter(), fit(rect, size), tile);
        if selected || response.hovered() {
            // Not the color of the band around several that are selected.
            let color = if selected { theme::colors().text } else { theme::colors().muted };
            let ring = Stroke::new(2.0, color);
            ui.painter().rect_stroke(rect, 2.0, ring, StrokeKind::Inside);
        }
        let place = usize::from(index) - 1;
        let chosen = self.tile_picks.picks.selected.contains(&place);
        if response.clicked() {
            let ring = usize::from(self.project.tile.index).checked_sub(1);
            self.click_tile(place, ring, ui.input(|i| i.modifiers));
        }
        self.tile_picks.picks.follow_drag(ui, &response, place, selected);
        if response.secondary_clicked() && !chosen {
            self.tile_picks.picks.deselect();
            self.use_tile(Tile { index, ..self.project.tile });
        }
        if chosen && self.tile_picks.picks.selected.len() > 1 {
            self.context_menu(&response, Self::tiles_menu);
        } else {
            self.context_menu(&response, Self::tile_menu);
        }
        let set = self.project.doc.active_tileset().map(|tileset| &self.project.doc.sprite().tilesets()[tileset]);
        let label = t!("tiles.label", map_or = set.map_or(0, |set| set.number(index.into())));
        let notes = set.map(|set| set.tile_user_data(index.into()));
        if let Some(color) = notes.and_then(|notes| notes.color) {
            let corner = Rect::from_min_size(rect.right_top() - vec2(10.0, -3.0), Vec2::splat(7.0));
            ui.painter().rect_filled(corner.expand(1.0), 3.0, theme::colors().panel);
            ui.painter().rect_filled(corner, 2.5, color32(color));
        }
        let text = notes.map(|notes| notes.text.trim()).filter(|text| !text.is_empty());
        let hint = text.map_or(label.clone(), |text| format!("{label}\n{text}"));
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected || chosen, &label));
        response.on_hover_text(hint);
    }

    pub(super) fn tilemap_dialog(
        &mut self,
        ui: &mut Ui,
        convert: bool,
        tileset: &mut Option<usize>,
        width: &mut u32,
        height: &mut u32,
        flips: &mut TileFlips,
    ) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.heading(if convert { t!("tiles.convert_to_tilemap") } else { t!("tiles.new_tilemap_layer") });
        ui.add_space(8.0);

        let tilesets = self.project.doc.sprite().tilesets();
        if !tilesets.is_empty() {
            // The first one is for a new tileset.
            let mut menu = Menu::default();
            menu.choice(t!("tiles.new_tileset"), tileset.is_none(), 0);
            menu.separator();
            for (index, set) in tilesets.iter().enumerate() {
                let (width, height) = (set.tile_width(), set.tile_height());
                let label = format!("{} ({width} × {height})", set.name);
                menu.choice(&label, *tileset == Some(index), index + 1);
            }
            let heading = ui.colored_label(theme::colors().muted, t!("tiles.tileset")).id;
            let room = ui.available_width();
            if let Some(chosen) = self.drop_down(ui, "tileset", room, heading, menu) {
                *tileset = chosen.checked_sub(1);
            }
            ui.add_space(4.0);
        }
        if tileset.is_none() {
            let labels = SIZE_PRESETS.map(|size| size.to_string());
            let selected = SIZE_PRESETS
                .iter()
                .position(|size| (*width, *height) == (*size, *size));
            let labels = labels.each_ref().map(String::as_str);
            if let Some(choice) = choices(ui, &labels, selected, 6.0) {
                (*width, *height) = (SIZE_PRESETS[choice], SIZE_PRESETS[choice]);
            }
            ui.add_space(4.0);
            let fields = [(t!("tiles.tile_width"), &mut *width), (t!("tiles.tile_height"), &mut *height)];
            size_fields(ui, fields, MAX_TILE_SIZE);
            ui.add_space(4.0);
            tilesets::flip_boxes(ui, flips, width == height);
        }
        ui.add_space(12.0);
        let (create, cancel) = dialog_buttons(ui, if convert { t!("tiles.convert") } else { t!("common.create") }, enter);
        if create {
            let doc = &mut self.project.doc;
            let new = NewTileset { tile_width: *width, tile_height: *height, flips: *flips };
            if convert {
                if let Err(error) = doc.convert_to_tilemap_with(doc.active_layer(), *tileset, new) {
                    // In place of this dialog.
                    self.message(error.to_string());
                    return false;
                }
                // The artwork goes on being drawn as before.
                doc.set_tile_mode(false);
            } else {
                doc.add_tilemap_with(*tileset, new);
                // A new tileset has nothing to place yet.
                doc.set_tile_mode(tileset.is_some());
            }
            self.project.tile = Tile {
                index: 1,
                ..Tile::EMPTY
            };
        }
        create || cancel
    }
}

/// The largest rectangle of the given proportions inside `rect`.
pub(super) fn fit(rect: Rect, size: Vec2) -> Rect {
    Rect::from_center_size(rect.center(), size * (rect.size() / size).min_elem())
}
