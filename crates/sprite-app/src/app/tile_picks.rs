//! Selecting several tiles in the Tileset section, and what to do with them. It
//! works like selecting colors of the palette.

use std::{collections::HashSet, sync::Arc};

use eframe::egui::{self, Modifiers};
use egui_phosphor::regular as icon;
use sprite_core::{CopiedTiles, Image, MAX_TILES, Rearranged, Tile};

use super::{App, Command, Section, menu::Menu, picks::Picks};

/// Which tiles are selected. The empty one is never shown, so places are one less
/// than the index of a tile.
#[derive(Default)]
pub(super) struct TilePicks {
    pub(super) picks: Picks,
    /// The tileset that they were selected in, and its tiles.
    known: Option<(usize, Vec<Arc<Image>>)>,
    /// What was copied last, if that was tiles.
    pub(super) copied: Option<CopiedTiles>,
}

impl App {
    /// The indexes of the selected tiles, in order.
    pub fn selected_tiles(&self) -> Vec<usize> {
        self.tile_picks.picks.selected.iter().map(|place| place + 1).collect()
    }

    /// What is selected, or else the tile to place.
    pub(super) fn chosen_tiles(&self) -> Vec<usize> {
        let picks = &self.tile_picks.picks;
        if picks.selected.is_empty() {
            let current = Some(self.current_tile()).filter(|tile| *tile != Tile::EMPTY);
            // Once some were deleted, more of that takes selecting them.
            return current.filter(|_| !picks.has_keys).map(|tile| tile.index.into()).into_iter().collect();
        }
        self.selected_tiles()
    }

    fn active_tiles(&self) -> Option<(usize, &[Arc<Image>])> {
        let doc = &self.project.doc;
        doc.active_tileset().map(|tileset| (tileset, doc.sprite().tilesets()[tileset].tiles()))
    }

    /// The same for the tiles as they are now.
    pub(super) fn select_tiles(&mut self, tiles: impl IntoIterator<Item = usize>) {
        self.tile_picks.known = self.active_tiles().map(|(tileset, tiles)| (tileset, tiles.to_vec()));
        self.tile_picks.picks.select(tiles.into_iter().filter_map(|index| index.checked_sub(1)));
    }

    /// Selects the tiles that are placed anywhere, or all others.
    pub(super) fn select_used_tiles(&mut self, used: bool) {
        let Some((tileset, tiles)) = self.active_tiles() else {
            return;
        };
        let (count, found) = (tiles.len(), self.project.doc.used_tiles(tileset));
        let mut wanted = vec![!used; count];
        found.into_iter().for_each(|index| wanted[index] = used);
        self.select_tiles((1..count).filter(|index| wanted[*index]));
        self.swatches.drop_keys();
        self.layout.set_open(Section::Tileset, true);
        if self.tile_picks.picks.selected.is_empty() {
            let which = if used { t!("tile_picks.no_tile_is_used") } else { t!("tile_picks.all_tiles_are_used") };
            self.message(which.into());
        }
    }

    pub(super) fn click_tile(&mut self, place: usize, ring: Option<usize>, modifiers: Modifiers) {
        if self.tile_picks.picks.click(place, ring, modifiers) {
            self.project.tile.index = place as u16 + 1;
            self.project.doc.set_tile_mode(true);
        }
    }

    pub(super) fn delete_tiles(&mut self) {
        let which = self.chosen_tiles();
        if let Some(tileset) = self.project.doc.active_tileset().filter(|_| !which.is_empty()) {
            let moved = self.project.doc.remove_tiles(tileset, &which);
            self.follow_tiles(&moved);
            let has_keys = self.tile_picks.picks.has_keys;
            self.select_tiles([]);
            self.tile_picks.picks.has_keys = has_keys;
        }
    }

    pub(super) fn copy_tiles(&mut self) {
        let doc = &self.project.doc;
        let which = self.chosen_tiles();
        if let Some((clip, copied)) = doc.active_tileset().and_then(|tileset| doc.copy_tiles(tileset, &which)) {
            self.keep_clip(clip);
            self.tile_picks.copied = Some(copied);
        }
    }

    pub(super) fn cut_tiles(&mut self) {
        self.copy_tiles();
        self.delete_tiles();
    }

    /// Puts what is selected before the tile at an index.
    pub(super) fn place_tiles(&mut self, before: usize, copy: bool) {
        let which = self.selected_tiles();
        let doc = &mut self.project.doc;
        let Some(tileset) = doc.active_tileset() else {
            return;
        };
        if copy {
            if let Some((clip, copied)) = doc.copy_tiles(tileset, &which) {
                let (moved, wanted) = doc.paste_tiles(tileset, &clip, Some(&copied), before);
                self.select_added_tiles(moved, wanted);
            }
            return;
        }
        let moved = doc.move_tiles(tileset, &which, before);
        self.follow_tiles(&moved);
        self.select_tiles(which.iter().filter_map(|index| moved.places[*index]));
    }

    fn select_added_tiles(&mut self, moved: Rearranged, wanted: usize) {
        self.follow_tiles(&moved);
        let added = moved.added.len();
        self.select_tiles(moved.added);
        if added < wanted {
            self.message(t!("tile_picks.there_was_only_room_for_added_of", added = added, wanted = wanted));
        }
    }

    /// Adds what is on the clipboard, after what is selected.
    pub(super) fn paste_tiles(&mut self) {
        let (Some((tileset, tiles)), Some(clip)) = (self.active_tiles(), &self.clip) else {
            return;
        };
        let last = self.selected_tiles().last().copied();
        let before = last.map_or(tiles.len(), |index| index + 1);
        let copied = self.tile_picks.copied.as_ref();
        let (moved, wanted) = self.project.doc.paste_tiles(tileset, clip, copied, before);
        self.select_added_tiles(moved, wanted);
        if wanted == 0 {
            self.message(t!("tile_picks.there_is_nothing_to_make_tiles_of").into());
        }
        self.ctx.request_repaint();
    }

    /// Has the tile to place be the same one as before, or the one in front of it.
    fn follow_tiles(&mut self, moved: &Rearranged) {
        let now = usize::from(self.project.tile.index);
        if now >= moved.places.len() {
            return;
        }
        let place = moved.places[now].or_else(|| moved.places[..now].iter().rev().find_map(|place| *place));
        self.project.tile.index = place.unwrap_or(0).max(1) as u16;
    }

    /// The keys are for the selected tiles until something else is clicked.
    pub(super) fn follow_tile_keys(&mut self, ctx: &egui::Context, popup_open: bool) {
        let now = self.active_tiles();
        let known = self.tile_picks.known.as_ref().map(|(tileset, tiles)| (*tileset, tiles.as_slice()));
        let (other, moved) = match (known, now) {
            (None, None) => (false, false),
            (Some((a, old)), Some((b, new))) if a == b => (false, old.len() != new.len() || are_moved(old, new)),
            _ => (true, true),
        };
        if moved || known.is_some_and(|(_, old)| now.is_some_and(|(_, new)| !is_same(old, new))) {
            self.tile_picks.known = now.map(|(tileset, tiles)| (tileset, tiles.to_vec()));
        }
        if other {
            self.tile_picks.picks.deselect();
        } else if moved {
            self.tile_picks.picks.selected.clear();
            self.tile_picks.picks.anchor = None;
        }
        self.tile_picks.picks.follow_keys(ctx, popup_open || self.dialog.is_some());
    }

    /// Whether a command would do anything for the selected tiles, if it is for
    /// them.
    pub(super) fn can_run_on_tiles(&self, command: Command) -> Option<bool> {
        let picks = &self.tile_picks.picks;
        if !picks.has_keys {
            return None;
        }
        Some(match command {
            Command::Clear => self.can_run(Command::DeleteTiles),
            Command::Copy => self.can_run(Command::CopyTiles),
            Command::Cut => self.can_run(Command::CutTiles),
            Command::Paste => self.can_run(Command::PasteTiles),
            Command::SelectAll => true,
            Command::Deselect => !picks.selected.is_empty(),
            _ => return None,
        })
    }

    /// Runs a command for the selected tiles if they have the keys.
    pub(super) fn run_for_tiles(&mut self, command: Command) -> bool {
        match self.can_run_on_tiles(command) {
            Some(true) => {}
            Some(false) => return true,
            None => {
                // Any other one is about the sprite, and so is what comes after it.
                self.tile_picks.picks.has_keys &= matches!(command, Command::Undo | Command::Redo);
                return false;
            }
        }
        match command {
            Command::Clear => self.delete_tiles(),
            Command::Copy => self.copy_tiles(),
            Command::Cut => self.cut_tiles(),
            Command::Paste => self.request_paste_for(Command::PasteTiles),
            Command::SelectAll => {
                let count = self.active_tiles().map_or(0, |(_, tiles)| tiles.len());
                self.select_tiles(1..count);
            }
            // The keys stay with the tiles, as this is often done before selecting others.
            _ => self.select_tiles([]),
        }
        self.ctx.request_repaint();
        true
    }

    pub(super) fn has_room_for_tiles(&self) -> bool {
        self.active_tiles().is_some_and(|(_, tiles)| tiles.len() < MAX_TILES)
    }

    /// For the selected tiles, or the one to place.
    pub(super) fn tiles_menu(&self, menu: &mut Menu) {
        let count = self.chosen_tiles().len();
        let several = |one, many| if count > 1 { t!(many, count = count) } else { t!(one).to_owned() };
        self.item_as(menu, &several(key!("tile_picks.cut_tile"), key!("tile_picks.cut_tiles")), Command::CutTiles);
        self.item_as(menu, &several(key!("tile_picks.copy_tile"), key!("tile_picks.copy_tiles")), Command::CopyTiles);
        self.item(menu, Command::PasteTiles);
        menu.separator();
        self.item_as(menu, &several(key!("tile_picks.delete_tile"), key!("tile_picks.delete_tiles")), Command::DeleteTiles);
        menu.separator();
        self.item(menu, Command::TileProperties);
    }

    pub(super) fn add_selected_tiles_menu(&self, menu: &mut Menu) {
        let mut inside = Menu::default();
        self.item(&mut inside, Command::SelectTiles { used: true });
        self.item(&mut inside, Command::SelectTiles { used: false });
        inside.separator();
        self.tiles_menu(&mut inside);
        menu.submenu(icon::SELECTION, t!("tile_picks.selected_tiles"), inside);
    }
}

fn is_same(old: &[Arc<Image>], new: &[Arc<Image>]) -> bool {
    old.len() == new.len() && std::iter::zip(old, new).all(|(old, new)| Arc::ptr_eq(old, new))
}

/// Whether there may be other tiles at the same places now, as after undoing
/// something. Drawing only changes them where they are.
fn are_moved(old: &[Arc<Image>], new: &[Arc<Image>]) -> bool {
    let changed: Vec<_> = std::iter::zip(old, new).filter(|(old, new)| !Arc::ptr_eq(old, new)).collect();
    let before: HashSet<_> = changed.iter().map(|(old, _)| Arc::as_ptr(old)).collect();
    changed.iter().any(|(_, new)| before.contains(&Arc::as_ptr(new)))
}
