//! The arrangement of the interface: sections that can be resized, moved next
//! to each other, stacked as tabs, and hidden.

use std::collections::HashMap;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, HighlightState, Id, Key, LayerId,
    Margin, Order, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Style, Ui, Vec2, Visuals,
    WidgetInfo, WidgetText, accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use egui_tiles::{
    Behavior, Container, Linear, LinearDir, SimplificationOptions, TabState, Tabs,
    Tile, TileId, Tiles, Tree, UiResponse,
};
use serde::{Deserialize, Serialize};

use super::{App, theme};
use crate::widgets::paint_icon;

mod named;
mod picker;
pub(super) use named::Layouts;
use picker::SectionAction;

const GUTTER: f32 = theme::GUTTER;
/// Sections cannot be dragged smaller than this.
const MIN_SIZE: f32 = 72.0;
/// How much the sections around the canvas have to leave for it.
const MIN_CANVAS: f32 = 200.0;
/// Space on both sides of a title.
const TITLE_PADDING: f32 = 12.0;
/// Columns narrower than this have no room for their contents.
const MIN_WIDTH: f32 = 184.0;
const SIDE_WIDTH: f32 = 252.0;
/// How close to the edge of the window makes a section span all of that edge.
const WINDOW_EDGE: f32 = 6.0;

/// Goes up when the original arrangement changes. See [`Layout::updated`].
const VERSION: u32 = 1;

const SIMPLIFICATION: SimplificationOptions = SimplificationOptions {
    prune_empty_tabs: true,
    prune_empty_containers: true,
    prune_single_child_tabs: true,
    prune_single_child_containers: true,
    all_panes_must_have_tabs: true,
    join_nested_linear_containers: true,
    flatten_tabs_in_tabs: true,
};

/// A part of the interface that can be moved around.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Section {
    Canvas,
    Layers,
    Palette,
    Timeline,
    Color,
    Tileset,
    Slices,
    Preview,
    Files,
    History,
}

impl Section {
    /// Those that benefit most from more space come first.
    pub(super) const ALL: [Self; 10] = [
        Self::Canvas,
        Self::Layers,
        Self::Files,
        Self::Palette,
        Self::Timeline,
        Self::Color,
        Self::Tileset,
        Self::Slices,
        Self::Preview,
        Self::History,
    ];

    /// The ones that can be hidden, grouped by where they are at first.
    pub(super) const MENU: &[&[Self]] = &[
        &[Self::Files],
        &[Self::Palette, Self::Color, Self::Tileset],
        &[Self::Layers, Self::Slices, Self::History, Self::Preview],
        &[Self::Timeline],
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Canvas => t!("layout.canvas"),
            Self::Layers => t!("layout.layers"),
            Self::Palette => t!("layout.palette"),
            Self::Timeline => t!("layout.timeline"),
            Self::Color => t!("layout.color"),
            Self::Tileset => t!("layout.tileset"),
            Self::Slices => t!("layout.slices"),
            Self::Preview => t!("layout.preview"),
            Self::Files => t!("layout.files"),
            Self::History => t!("layout.history"),
        }
    }

    pub(super) fn icon(self) -> &'static str {
        match self {
            Self::Canvas => icon::IMAGE,
            Self::Layers => icon::STACK,
            Self::Palette => icon::PALETTE,
            Self::Timeline => icon::FILM_STRIP,
            Self::Color => icon::DROP_HALF,
            Self::Tileset => icon::GRID_FOUR,
            Self::Slices => icon::BOUNDING_BOX,
            Self::Preview => icon::MONITOR_PLAY,
            Self::Files => icon::TREE_VIEW,
            Self::History => icon::CLOCK_COUNTER_CLOCKWISE,
        }
    }

    /// For those that fill the space they have: how much they need at least.
    fn fills(self) -> Option<f32> {
        match self {
            Self::Layers => Some(super::layers::MIN_HEIGHT),
            Self::Preview => Some(64.0),
            Self::Tileset => Some(150.0),
            Self::Timeline | Self::Files => Some(120.0),
            _ => None,
        }
    }

    /// The height it gets above or below others.
    fn height(self) -> f32 {
        match self {
            Self::Canvas | Self::Files | Self::Layers | Self::Tileset | Self::Slices | Self::History => 320.0,
            Self::Color => 308.0,
            Self::Palette => 204.0,
            Self::Timeline => 232.0,
            Self::Preview => 214.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// A place that a section can be moved to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    /// Among the tabs of a stack of sections.
    Stack { tabs: TileId, index: usize },
    /// Next to any tile.
    Beside { tile: TileId, side: Side },
}

/// A section on its way to another place.
pub(super) struct Moving {
    section: Section,
    /// From the corner of its title to the pointer.
    grab: Vec2,
    /// The highlight, which glides to where the section would go.
    highlight: Rect,
    /// How visible the highlight is.
    strength: f32,
}

/// A gutter on its way to another place.
pub(super) struct Resizing {
    row: TileId,
    /// The tiles of the row when it started, with their size and how small
    /// they can get. Sizes always follow from these, so that sections pushed
    /// together on the way come back when the pointer does.
    tiles: Vec<(TileId, f32, f32)>,
    /// How many of the tiles are before the gutter.
    before: usize,
    /// Where the pointer took hold.
    from: Pos2,
}

/// Where the sections are and how large.
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Layout {
    tree: Tree<Section>,
    /// Which arrangement it started from. The first one had no number.
    #[serde(default)]
    version: u32,
    /// Where every tile that takes up space is on screen.
    #[serde(skip)]
    rects: HashMap<TileId, Rect>,
}

impl Default for Layout {
    fn default() -> Self {
        let mut tiles = Tiles::default();
        let mut tabs = |sections: &[Section]| {
            let panes = sections.iter().map(|s| tiles.insert_pane(*s)).collect();
            tiles.insert_tab_tile(panes)
        };
        // What to draw with is on the left, next to the tools. What the sprite
        // consists of is on the right, and time runs below the canvas. What
        // cannot be needed at the same time shares a place. Choosing from the
        // palette changes the color, so that is below.
        let left = [
            tabs(&[Section::Palette]),
            tabs(&[Section::Color, Section::Tileset]),
        ];
        let middle = [Section::Canvas, Section::Timeline].map(|s| tabs(&[s]));
        let right = [
            tabs(&[Section::Layers, Section::Slices]),
            tabs(&[Section::Preview]),
        ];
        let left = tiles.insert_vertical_tile(left.into());
        let middle = tiles.insert_vertical_tile(middle.into());
        let right = tiles.insert_vertical_tile(right.into());
        let root = tiles.insert_horizontal_tile(vec![left, middle, right]);
        let mut layout = Self {
            tree: Tree::new(Id::unique("sections"), root, tiles),
            version: VERSION,
            rects: HashMap::new(),
        };
        // Drawing comes first; animating is one click away.
        layout.set_open(Section::Timeline, false);
        layout.add_files();
        layout.add_history();
        layout
    }
}

impl Layout {
    /// Adds the files all along the left edge, hidden until a folder is opened.
    fn add_files(&mut self) {
        let Some(root) = self.tree.root() else {
            return;
        };
        // Finds its way into the tree by its section.
        let _ = self.tree.tiles.insert_pane(Section::Files);
        self.place(Section::Files, Place::Beside { tile: root, side: Side::Left });
        self.set_open(Section::Files, false);
    }

    /// Adds the undo steps behind the layers, hidden until they are asked for.
    fn add_history(&mut self) {
        let Some(tabs) = self.stack_of(Section::Layers) else {
            return;
        };
        let front = self.showing_at(Section::Layers);
        let index = self.tree.tiles.get_container(tabs).map_or(0, Container::num_children);
        let _ = self.tree.tiles.insert_pane(Section::History);
        self.place(Section::History, Place::Stack { tabs, index });
        self.set_open(Section::History, false);
        if let Some(front) = front {
            self.bring_up(front);
        }
    }

    /// Whether every section is in there once. A saved layout may come from a
    /// version that had other ones.
    pub(super) fn is_complete(&self) -> bool {
        let mut found = Vec::new();
        if let Some(root) = self.tree.root() {
            collect(&self.tree.tiles, root, &mut found);
        }
        found.len() == Section::ALL.len() && Section::ALL.iter().all(|s| found.contains(s))
    }

    /// A saved layout with what has changed in the original one since. The color
    /// used to be right above the palette; now it is below, unless the user has
    /// moved them elsewhere. The files and the undo steps have not always been
    /// there.
    pub(super) fn updated(mut self) -> Self {
        let before = std::mem::replace(&mut self.version, VERSION);
        let stacks = (self.stack_of(Section::Color), self.stack_of(Section::Palette));
        if let (0, (Some(color), Some(palette))) = (before, stacks)
            && let Some(column) = self.tree.tiles.parent_of(color)
            && let Some(Tile::Container(Container::Linear(linear))) = self.tree.tiles.get_mut(column)
            && linear.dir == LinearDir::Vertical
            && let Some(place) = linear.children.windows(2).position(|pair| pair == [color, palette])
        {
            linear.children.swap(place, place + 1);
        }
        if self.tree.tiles.find_pane(&Section::Files).is_none() {
            self.add_files();
        }
        if self.tree.tiles.find_pane(&Section::History).is_none() {
            self.add_history();
        }
        self
    }

    pub(super) fn is_open(&self, section: Section) -> bool {
        let tile = self.tree.tiles.find_pane(&section);
        tile.is_some_and(|tile| self.tree.is_visible(tile))
    }

    /// Whether it is open and not behind another one.
    pub(super) fn shows(&self, section: Section) -> bool {
        self.is_open(section) && self.showing_at(section) == Some(section)
    }

    /// Hidden sections keep their place.
    pub(super) fn set_open(&mut self, section: Section, open: bool) {
        if let Some(tile) = self.tree.tiles.find_pane(&section) {
            self.tree.set_visible(tile, open);
        }
        if open {
            self.bring_up(section);
        }
    }

    /// Selects the section's tab.
    fn bring_up(&mut self, section: Section) {
        self.tree
            .make_active(|_, tile| matches!(tile, Tile::Pane(pane) if *pane == section));
    }

    /// The section showing in the place of this one, which can be itself.
    fn showing_at(&self, section: Section) -> Option<Section> {
        let tiles = &self.tree.tiles;
        let Container::Tabs(tabs) = tiles.get_container(self.stack_of(section)?)? else {
            return None;
        };
        tiles.get_pane(&tabs.active?).copied()
    }

    /// Whether two sections are tabs in the same place.
    fn are_stacked(&self, a: Section, b: Section) -> bool {
        let tiles = &self.tree.tiles;
        let parent = |section| tiles.parent_of(tiles.find_pane(&section)?);
        parent(a).is_some() && parent(a) == parent(b)
    }

    /// Prepares the tree for being shown in that space.
    fn arrange(&mut self, area: Rect) {
        self.tree.simplify(&SIMPLIFICATION);
        self.rects.clear();
        if let Some(root) = self.tree.root() {
            distribute(&mut self.tree.tiles, root, area, &mut self.rects);
        }
    }

    /// Takes hold of the gutter after the first `before` visible tiles of a row.
    fn take_gutter(&self, row: TileId, before: usize, from: Pos2) -> Option<Resizing> {
        let tiles = &self.tree.tiles;
        let Container::Linear(linear) = tiles.get_container(row)? else {
            return None;
        };
        let horizontal = linear.dir == LinearDir::Horizontal;
        let rect = self.rects.get(&row)?;
        let along = if horizontal { rect.width() } else { rect.height() };
        let visible = visible_children(tiles, linear);
        let flexible = flexible(tiles, &visible);
        let min_size = if horizontal { MIN_WIDTH } else { MIN_SIZE };
        let sizes = visible.iter().map(|child| {
            let size = linear.shares[*child];
            let min = if Some(*child) == flexible {
                min_flexible(room(along, visible.len()))
            } else {
                min_size
            };
            (*child, size, min.min(size))
        });
        Some(Resizing {
            row,
            tiles: sizes.collect(),
            before,
            from,
        })
    }

    /// Resizes the tiles around a gutter for where the pointer is now.
    fn move_gutter(&mut self, resizing: &Resizing, pos: Pos2) {
        let row = self.tree.tiles.get_mut(resizing.row);
        let Some(Tile::Container(Container::Linear(linear))) = row else {
            return;
        };
        let moved = pos - resizing.from;
        let moved = match linear.dir {
            LinearDir::Horizontal => moved.x,
            LinearDir::Vertical => moved.y,
        };
        let mut sizes: Vec<f32> = resizing.tiles.iter().map(|(_, size, _)| *size).collect();
        // Those in the way shrink, the closest first.
        let (grows, shrink): (usize, Vec<usize>) = if moved < 0.0 {
            (resizing.before, (0..resizing.before).rev().collect())
        } else {
            (resizing.before - 1, (resizing.before..sizes.len()).collect())
        };
        let mut left = moved.abs();
        for index in shrink {
            let taken = left.min(sizes[index] - resizing.tiles[index].2);
            sizes[index] -= taken;
            sizes[grows] += taken;
            left -= taken;
        }
        for ((tile, ..), size) in resizing.tiles.iter().zip(sizes) {
            linear.shares.set_share(*tile, size);
        }
    }

    /// The stack of tabs a section is in.
    fn stack_of(&self, section: Section) -> Option<TileId> {
        let tiles = &self.tree.tiles;
        tiles.parent_of(tiles.find_pane(&section)?)
    }

    /// The stacks that are on screen.
    fn stacks(&self) -> impl Iterator<Item = (TileId, &Tabs, Rect)> {
        self.rects.iter().filter_map(|(id, rect)| {
            match self.tree.tiles.get_container(*id) {
                Some(Container::Tabs(tabs)) => Some((*id, tabs, *rect)),
                _ => None,
            }
        })
    }

    /// Where a section goes when it is dropped at a position. `titles` are the
    /// tabs on screen. `None` if it would stay where it is.
    fn place_at(
        &self,
        section: Section,
        pos: Pos2,
        area: Rect,
        titles: &HashMap<TileId, Rect>,
    ) -> Option<Place> {
        let root = self.tree.root()?;
        if !area.expand(GUTTER).contains(pos) {
            return None;
        }
        for (distance, side) in [
            (pos.x - area.left(), Side::Left),
            (area.right() - pos.x, Side::Right),
            (area.bottom() - pos.y, Side::Bottom),
        ] {
            if distance < WINDOW_EDGE {
                return Some(Place::Beside { tile: root, side });
            }
        }

        let (stack, tabs, rect) = self
            .stacks()
            .find(|(_, _, rect)| rect.expand(GUTTER / 2.0).contains(pos))?;
        let is_canvas = self.stack_of(Section::Canvas) == Some(stack);
        let own = self.stack_of(section) == Some(stack);
        let visible = |id: &&TileId| self.tree.is_visible(**id);
        let alone = tabs.children.iter().filter(visible).count() == 1;
        if own && alone {
            return None;
        }
        if pos.y < rect.top() + theme::TITLE_HEIGHT && !is_canvas {
            let before = |id: &TileId| titles.get(id).is_some_and(|r| pos.x < r.center().x);
            let index = tabs.children.iter().position(before);
            let index = index.unwrap_or(tabs.children.len());
            return Some(Place::Stack { tabs: stack, index });
        }

        // Near an edge it goes next to what is there, else on top of it.
        let body = rect.with_min_y(rect.top() + theme::TITLE_HEIGHT);
        let (x, y) = (
            (pos.x - body.left()) / body.width(),
            (pos.y - body.top()) / body.height(),
        );
        let (distance, side) = [
            (x / 0.22, Side::Left),
            ((1.0 - x) / 0.22, Side::Right),
            (y / 0.3, Side::Top),
            ((1.0 - y) / 0.3, Side::Bottom),
        ]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
        if distance >= 1.0 && !is_canvas {
            let index = tabs.children.len();
            return (!own).then_some(Place::Stack { tabs: stack, index });
        }
        let mut tile = stack;
        let sideways = matches!(side, Side::Left | Side::Right);
        if sideways && !is_canvas && rect.width() < 2.0 * MIN_WIDTH + GUTTER {
            // Too narrow to share, so it gets a column of its own.
            while let Some(parent) = self.tree.tiles.parent_of(tile)
                && !is_row(&self.tree.tiles, parent, LinearDir::Horizontal)
            {
                tile = parent;
            }
        }
        Some(Place::Beside { tile, side })
    }

    /// Sections share the space of the one they are put next to. This is how
    /// much each gets, or `None` if the canvas makes room instead.
    fn half(&self, tile: TileId, side: Side) -> Option<f32> {
        let mut inside = Vec::new();
        collect(&self.tree.tiles, tile, &mut inside);
        let rect = self.rects.get(&tile)?;
        let sideways = matches!(side, Side::Left | Side::Right);
        let length = if sideways { rect.width() } else { rect.height() };
        let half = (length - GUTTER) / 2.0;
        let enough = !sideways || half >= MIN_WIDTH;
        (enough && !inside.contains(&Section::Canvas)).then_some(half)
    }

    /// What to highlight for a place: the part of the current arrangement that
    /// will be taken, or where the section ends up if room is made for it.
    fn highlight(&self, place: Place, result: Rect) -> Rect {
        let (tile, side) = match place {
            Place::Stack { tabs, .. } => return *self.rects.get(&tabs).unwrap_or(&result),
            Place::Beside { tile, side } => (tile, side),
        };
        let (Some(rect), Some(half)) = (self.rects.get(&tile), self.half(tile, side)) else {
            return result;
        };
        match side {
            Side::Left => rect.with_max_x(rect.left() + half),
            Side::Right => rect.with_min_x(rect.right() - half),
            Side::Top => rect.with_max_y(rect.top() + half),
            Side::Bottom => rect.with_min_y(rect.bottom() - half),
        }
    }

    /// Moves a section. Needs [`Self::arrange`] before it is shown again.
    fn place(&mut self, section: Section, place: Place) {
        let tiles = &mut self.tree.tiles;
        let Some(pane) = tiles.find_pane(&section) else {
            return;
        };
        let (tile, side) = match place {
            Place::Stack { tabs, index } => {
                self.tree.move_tile_to_container(pane, tabs, index, false);
                return;
            }
            Place::Beside { tile, side } => (tile, side),
        };
        let half = self.half(tile, side);
        let tiles = &mut self.tree.tiles;

        if let Some(old) = tiles.parent_of(pane)
            && let Some(Tile::Container(container)) = tiles.get_mut(old)
        {
            container.remove_child(pane);
            if let Container::Tabs(tabs) = container
                && tabs.active == Some(pane)
            {
                tabs.active = tabs.children.first().copied();
            }
        }
        let new = tiles.insert_tab_tile(vec![pane]);
        let (dir, after) = match side {
            Side::Left => (LinearDir::Horizontal, false),
            Side::Right => (LinearDir::Horizontal, true),
            Side::Top => (LinearDir::Vertical, false),
            Side::Bottom => (LinearDir::Vertical, true),
        };
        let parent = tiles.parent_of(tile);
        let row = [Some(tile), parent]
            .into_iter()
            .flatten()
            .find(|id| is_row(tiles, *id, dir));
        if let Some(row) = row
            && let Some(Tile::Container(Container::Linear(linear))) = tiles.get_mut(row)
        {
            let index = linear.children.iter().position(|child| *child == tile);
            let index = match index {
                Some(index) => index + usize::from(after),
                // The tile is the row itself.
                None if after => linear.children.len(),
                None => 0,
            };
            linear.children.insert(index, new);
            if let Some(half) = half.filter(|_| row != tile) {
                linear.shares.set_share(tile, half);
                linear.shares.set_share(new, half);
            }
            return;
        }
        let children = if after { vec![tile, new] } else { vec![new, tile] };
        let mut linear = Linear::new(dir, children);
        if let Some(half) = half {
            linear.shares.set_share(tile, half);
            linear.shares.set_share(new, half);
        }
        let wrapper = tiles.insert_container(linear);
        match parent {
            Some(parent) => {
                if let Some(Tile::Container(container)) = tiles.get_mut(parent) {
                    let _ = container.replace_child(tile, wrapper);
                }
            }
            None => self.tree.root = Some(wrapper),
        }
    }

    /// Moves a section and shows it there.
    fn move_to(&mut self, section: Section, place: Place) {
        self.place(section, place);
        self.set_open(section, true);
    }
}

/// Whether a tile puts others next to each other in that direction.
fn is_row(tiles: &Tiles<Section>, tile: TileId, dir: LinearDir) -> bool {
    matches!(tiles.get_container(tile), Some(Container::Linear(linear)) if linear.dir == dir)
}

/// The sections inside a tile.
fn collect(tiles: &Tiles<Section>, tile: TileId, found: &mut Vec<Section>) {
    match tiles.get(tile) {
        Some(Tile::Pane(section)) => found.push(*section),
        Some(Tile::Container(container)) => {
            for child in container.children() {
                collect(tiles, *child, found);
            }
        }
        None => {}
    }
}

fn visible_children(tiles: &Tiles<Section>, linear: &Linear) -> Vec<TileId> {
    let mut visible = linear.children.clone();
    visible.retain(|child| tiles.is_visible_in_layout(*child));
    visible
}

/// The tile of a row that takes up what the others leave.
fn flexible(tiles: &Tiles<Section>, visible: &[TileId]) -> Option<TileId> {
    visible.iter().copied().min_by_key(|child| {
        let mut found = Vec::new();
        collect(tiles, *child, &mut found);
        Section::ALL.iter().position(|s| found.contains(s))
    })
}

/// What a number of tiles can share, without the gutters between them.
fn room(along: f32, count: usize) -> f32 {
    along - GUTTER * count.saturating_sub(1) as f32
}

/// How much of that the others have to leave for the flexible one.
fn min_flexible(room: f32) -> f32 {
    MIN_CANVAS.min(room / 2.0)
}

/// Makes the shares of the space in every row and column add up to its size,
/// so that they are sizes in points. One tile per row or column takes up what
/// the others leave: the canvas grows with the window, not everything else.
fn distribute(
    tiles: &mut Tiles<Section>,
    tile: TileId,
    rect: Rect,
    rects: &mut HashMap<TileId, Rect>,
) {
    if tiles.is_visible_in_layout(tile) {
        rects.insert(tile, rect);
    }
    let Some(container) = tiles.get_container(tile) else {
        return;
    };
    let Container::Linear(linear) = container else {
        return;
    };
    let mut linear = linear.clone();
    let sections = |child: TileId| {
        let mut found = Vec::new();
        collect(tiles, child, &mut found);
        found
    };
    let horizontal = linear.dir == LinearDir::Horizontal;
    let along = if horizontal { rect.width() } else { rect.height() };

    let visible = visible_children(tiles, &linear);
    let flexible = flexible(tiles, &visible);
    let mut used = 0.0;
    for child in linear.children.clone() {
        // Tiles that were just put here have no size yet.
        if !linear.shares.iter().any(|(id, _)| *id == child) {
            let heights = sections(child).into_iter().map(Section::height);
            let height = heights.fold(0.0, f32::max);
            let size = if horizontal { SIDE_WIDTH } else { height };
            linear.shares.set_share(child, size);
        }
        if visible.contains(&child) && Some(child) != flexible {
            if horizontal {
                linear.shares[child] = linear.shares[child].max(MIN_WIDTH);
            }
            used += linear.shares[child];
        }
    }
    if let Some(flexible) = flexible {
        let room = room(along, visible.len());
        let shrink = ((room - min_flexible(room)) / used).clamp(0.0, 1.0);
        for child in &visible {
            linear.shares[*child] *= if *child == flexible { 1.0 } else { shrink };
        }
        let rest = room - used * if used > 0.0 { shrink } else { 0.0 };
        linear.shares.set_share(flexible, rest.max(1.0));
    }

    let shares = linear.shares.clone();
    let children = linear.children.clone();
    tiles.insert(tile, Tile::Container(Container::Linear(linear)));
    let mut corner = rect.min;
    for child in children {
        let shown = visible.contains(&child);
        let length = if shown { shares[child] } else { 0.0 };
        let size = if horizontal {
            vec2(length, rect.height())
        } else {
            vec2(rect.width(), length)
        };
        if shown {
            distribute(tiles, child, Rect::from_min_size(corner, size), rects);
            if horizontal {
                corner.x += length + GUTTER;
            } else {
                corner.y += length + GUTTER;
            }
        }
    }
}

/// Shows the sections of an [`App`] in their tiles.
struct Sections<'a> {
    app: &'a mut App,
    popup_open: bool,
    canvas: Option<TileId>,
    /// Where the titles are, to drop others between them.
    titles: HashMap<TileId, Rect>,
    /// Chosen in a menu, for when the tiles have been shown.
    action: Option<(Section, SectionAction)>,
}

impl Sections<'_> {
    fn menu(&mut self, popup: egui::Popup<'_>, section: Section) {
        if let Some(action) = self.app.layout.show_picker(popup, section) {
            self.action = Some((section, action));
        }
    }
}

impl Behavior<Section> for Sections<'_> {
    fn pane_ui(&mut self, ui: &mut Ui, tile: TileId, section: &mut Section) -> UiResponse {
        if *section == Section::Canvas {
            self.app.canvas_card(ui, self.popup_open);
            return UiResponse::None;
        }
        let card = ui.max_rect();
        // The title's tab continues into the card where they meet.
        let title = self.titles.get(&tile);
        let meets = title.is_some_and(|title| title.left() <= card.left() + 1.0);
        let mut corners = CornerRadius::same(theme::CARD_RADIUS);
        if meets {
            corners.nw = 0;
        }
        ui.painter().rect_filled(card, corners, theme::colors().panel);
        self.app.card(ui, *section);
        UiResponse::None
    }

    fn tab_title_for_pane(&mut self, section: &Section) -> WidgetText {
        self.app.section_title(*section).into()
    }

    fn tab_ui(
        &mut self,
        tiles: &mut Tiles<Section>,
        ui: &mut Ui,
        id: Id,
        tile: TileId,
        state: &TabState,
    ) -> Response {
        let Some(section) = tiles.get_pane(&tile).copied() else {
            return ui.label("");
        };
        let title = self.app.section_title(section);
        let font = theme::semibold(13.0);
        let galley = ui
            .painter()
            .layout_no_wrap(title.to_owned(), font, Color32::PLACEHOLDER);
        let size = vec2(galley.size().x + 2.0 * TITLE_PADDING, ui.available_height());
        let (_, rect) = ui.allocate_space(size);
        self.titles.insert(tile, rect);
        // Not the id that the tree expects, as that has its own idea of dragging.
        let response = ui.interact(rect, id.with("title"), Sense::click_and_drag());
        response.widget_info(|| WidgetInfo::selected(Role::Tab, true, state.active, title));

        let moving = self.app.moving.as_ref().is_some_and(|m| m.section == section);
        let hover = ui
            .ctx()
            .animate_bool_with_time(response.id, response.hovered() || moving, 0.1);
        let fill = if state.active {
            theme::colors().panel
        } else {
            theme::colors().panel.gamma_multiply(0.7 * hover)
        };
        let color = if state.active {
            theme::colors().text
        } else {
            theme::colors().muted.lerp_to_gamma(theme::colors().text, hover)
        };
        ui.painter().rect_filled(rect, theme::TAB_CORNERS, fill);
        let pos = Align2::CENTER_CENTER.align_size_within_rect(galley.size(), rect);
        ui.painter().galley(pos.min, galley, color);

        if response.drag_started_by(egui::PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            self.app.moving = Some(Moving {
                section,
                grab: origin.map_or(rect.size() / 2.0, |pos| pos - rect.min),
                highlight: rect,
                strength: 0.0,
            });
        }
        self.menu(egui::Popup::context_menu(&response), section);
        if self.app.moving.is_some() {
            return response;
        }
        response
            .on_hover_cursor(CursorIcon::Grab)
            .on_hover_text(t!("layout.drag_to_move_right_click_for_more"))
    }

    /// The button for the shown section's menu.
    fn top_bar_right_ui(
        &mut self,
        tiles: &Tiles<Section>,
        ui: &mut Ui,
        _: TileId,
        tabs: &Tabs,
        _: &mut f32,
    ) {
        ui.spacing_mut().item_spacing.x = 0.0;
        let section = tabs.active.and_then(|tile| tiles.get_pane(&tile));
        let Some(section) = section.copied() else {
            return;
        };
        let (rect, response) = ui.allocate_exact_size(vec2(24.0, 28.0), Sense::click());
        let open = egui::Popup::menu(&response).is_open();
        let color = if response.hovered() || open {
            ui.painter().rect_filled(rect, theme::RADIUS, theme::colors().panel);
            theme::colors().text
        } else {
            theme::colors().muted
        };
        paint_icon(ui.painter(), rect, icon::DOTS_THREE_VERTICAL, 18.0, color);
        let label = t!("layout.title_options", title = section.title());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        self.menu(egui::Popup::menu(&response), section);
    }

    fn is_tab_bar_visible(&self, _: TileId, tabs: &Tabs) -> bool {
        // The canvas has the open sprites up there.
        tabs.children.first().copied() != self.canvas
    }

    fn is_tile_draggable(&self, _: &Tiles<Section>, _: TileId) -> bool {
        false
    }

    /// Resizing is up to [`App::gutters`].
    fn is_container_resizable(&self, _: &Tiles<Section>, _: TileId) -> bool {
        false
    }

    fn tab_bar_height(&self, _: &Style) -> f32 {
        theme::TITLE_HEIGHT
    }

    fn tab_bar_color(&self, _: &Visuals) -> Color32 {
        theme::colors().window
    }

    fn gap_width(&self, _: &Style) -> f32 {
        GUTTER
    }

    fn resize_stroke(&self, _: &Ui, _: Id, _: HighlightState) -> Stroke {
        Stroke::NONE
    }

    fn simplification_options(&self) -> SimplificationOptions {
        SIMPLIFICATION
    }

    /// Ctrl+Tab goes through the open sprites instead.
    fn cycle_tabs_with_keyboard(&self) -> bool {
        false
    }
}

impl App {
    pub(super) fn sections(&mut self, ui: &mut Ui, popup_open: bool) {
        let area = ui.available_rect_before_wrap();
        self.follow_gutter(ui);
        self.layout.arrange(area);
        // A copy, so that the sections can use the rest of the app. What they
        // want changed about the layout has to wait until they are done.
        let mut tree = self.layout.tree.clone();
        let mut sections = Sections {
            canvas: tree.tiles.find_pane(&Section::Canvas),
            app: self,
            popup_open,
            titles: HashMap::new(),
            action: None,
        };
        tree.ui(&mut sections, ui);
        let Sections { titles, action, .. } = sections;
        self.layout.tree = tree;
        self.gutters(ui);
        match action {
            Some((section, SectionAction::Hide)) => self.layout.set_open(section, false),
            Some((section, SectionAction::Shift(step))) => self.layout.shift(section, step),
            Some((section, SectionAction::Move(place))) => self.layout.move_to(section, place),
            None => {}
        }
        self.move_section(ui, area, &titles);
    }

    /// Resizes the sections next to the gutter being dragged.
    fn follow_gutter(&mut self, ui: &Ui) {
        let Some(resizing) = self.resizing.take() else {
            return;
        };
        let (pos, down, escape) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.key_pressed(Key::Escape),
            )
        });
        // Escape puts everything back.
        let pos = pos.filter(|_| !escape);
        self.layout.move_gutter(&resizing, pos.unwrap_or(resizing.from));
        if down && pos.is_some() {
            self.resizing = Some(resizing);
        }
    }

    /// Lets the user take hold of the gutters, and marks them for that.
    fn gutters(&mut self, ui: &Ui) {
        let tiles = &self.layout.tree.tiles;
        for (row, area) in &self.layout.rects {
            let Some(Container::Linear(linear)) = tiles.get_container(*row) else {
                continue;
            };
            let rects = linear.children.iter().filter_map(|c| self.layout.rects.get(c));
            let rects: Vec<_> = rects.collect();
            for (index, pair) in rects.windows(2).enumerate() {
                let before = index + 1;
                let (center, grip, line, cursor) = match linear.dir {
                    LinearDir::Horizontal => (
                        pos2(pair[0].right() + GUTTER / 2.0, area.center().y),
                        vec2(3.0, 28.0),
                        vec2(2.0, area.height()),
                        CursorIcon::ResizeHorizontal,
                    ),
                    LinearDir::Vertical => (
                        pos2(area.center().x, pair[0].bottom() + GUTTER / 2.0),
                        vec2(28.0, 3.0),
                        vec2(area.width(), 2.0),
                        CursorIcon::ResizeVertical,
                    ),
                };
                let line = Rect::from_center_size(center, line);
                let id = ui.scope_id().with(("gutter", row, index));
                // A little wider than what is seen.
                let reach = line.expand2(match linear.dir {
                    LinearDir::Horizontal => vec2(GUTTER / 2.0, 0.0),
                    LinearDir::Vertical => vec2(0.0, GUTTER / 2.0),
                });
                let response = ui.interact(reach, id, Sense::drag());
                if response.drag_started_by(egui::PointerButton::Primary) {
                    let from = ui.input(|i| i.pointer.press_origin());
                    self.resizing =
                        from.and_then(|from| self.layout.take_gutter(*row, before, from));
                }
                let held = self.resizing.as_ref();
                let held = held.map(|r| r.row == *row && r.before == before);
                let on = held.unwrap_or(response.hovered());
                if on {
                    ui.ctx().set_cursor_icon(cursor);
                }

                let grip = Rect::from_center_size(center, grip);
                ui.painter().rect_filled(grip, 1.5, theme::colors().grip);
                let strength = ui.ctx().animate_bool_with_time(id, on, 0.12);
                let color = theme::colors().accent.gamma_multiply(strength);
                ui.painter().rect_filled(line, 0.0, color);
            }
        }
    }

    /// Follows the pointer with the section being moved, showing where it goes.
    fn move_section(&mut self, ui: &Ui, area: Rect, titles: &HashMap<TileId, Rect>) {
        let Some(mut moving) = self.moving.take() else {
            return;
        };
        let (pos, down, escape, dt) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.key_pressed(Key::Escape),
                i.stable_dt.min(0.05),
            )
        });
        let ctx = ui.ctx();
        let Some(pos) = pos.filter(|_| !escape) else {
            ctx.stop_dragging();
            return;
        };
        let section = moving.section;
        // Tried out on a copy, to know how much room is made for it.
        let place = self.layout.place_at(section, pos, area, titles);
        let result = place.and_then(|place| {
            let mut layout = self.layout.clone();
            layout.place(section, place);
            layout.arrange(area);
            let rect = *layout.rects.get(&layout.stack_of(section)?)?;
            let rect = self.layout.highlight(place, rect);
            Some((place, layout, rect))
        });
        if !down {
            if let Some((_, layout, _)) = result {
                self.layout = layout;
            }
            ctx.request_repaint();
            return;
        }

        let (target, strength) = match &result {
            Some((_, _, rect)) => (*rect, 1.0),
            None => (moving.highlight, 0.0),
        };
        let step = 1.0 - (-22.0 * dt).exp();
        moving.highlight = moving.highlight.lerp_towards(&target, step);
        moving.strength += (strength - moving.strength) * step;
        let off = (moving.highlight.min - target.min).abs() + (moving.highlight.max - target.max).abs();
        if off.max_elem() > 0.5 || (moving.strength - strength).abs() > 0.02 {
            ctx.request_repaint();
        } else {
            moving.highlight = target;
            moving.strength = strength;
        }

        let layer = LayerId::new(Order::Foreground, Id::unique("moving section"));
        let painter = ctx.layer_painter(layer);
        // What is being moved steps back.
        if let Some(stack) = self.layout.stack_of(section)
            && let Some(rect) = self.layout.rects.get(&stack)
            && let Some(Container::Tabs(tabs)) = self.layout.tree.tiles.get_container(stack)
            && tabs.active == self.layout.tree.tiles.find_pane(&section)
        {
            let shade = theme::colors().window.gamma_multiply(0.55);
            painter.rect_filled(*rect, theme::CARD_RADIUS, shade);
        }
        let accent = theme::colors().accent.gamma_multiply(moving.strength);
        let rect = moving.highlight;
        painter.rect(
            rect,
            theme::CARD_RADIUS,
            accent.gamma_multiply(0.2),
            Stroke::new(2.0, accent),
            StrokeKind::Inside,
        );
        if let Some((Place::Stack { tabs, index }, ..)) = &result
            && let Some(Container::Tabs(stack)) = self.layout.tree.tiles.get_container(*tabs)
        {
            // Between which titles it goes.
            let title = |id: &TileId| titles.get(id);
            let next = stack.children[*index..].iter().find_map(title);
            let last = stack.children[..*index].iter().rev().find_map(title);
            let x = next.map(|r| r.left()).or(last.map(|r| r.right()));
            if let (Some(x), Some(stack)) = (x, self.layout.rects.get(tabs)) {
                let top = stack.top() + 5.0;
                let line = Rect::from_min_size(
                    pos2(x.max(stack.left() + 1.5) - 1.5, top),
                    vec2(3.0, theme::TITLE_HEIGHT - 10.0),
                );
                painter.rect_filled(line, 1.5, theme::colors().text);
            }
        }

        let font = theme::semibold(13.0);
        let title = self.section_title(section).to_owned();
        let galley = painter.layout_no_wrap(title, font, theme::colors().text);
        let size = vec2(galley.size().x + 2.0 * TITLE_PADDING, theme::TITLE_HEIGHT - 4.0);
        let chip = Rect::from_min_size(pos - moving.grab, size);
        let frame = theme::floating(theme::CARD_RADIUS, 0);
        painter.add(frame.shadow.as_shape(chip, frame.corner_radius));
        let line = Stroke::new(1.0, theme::colors().accent);
        let fill = theme::colors().raised;
        painter.rect(chip, theme::CARD_RADIUS, fill, line, StrokeKind::Inside);
        let text = Align2::CENTER_CENTER.align_size_within_rect(galley.size(), chip);
        painter.galley(text.min, galley, theme::colors().text);

        ctx.set_cursor_icon(if area.expand(GUTTER).contains(pos) {
            CursorIcon::Grabbing
        } else {
            CursorIcon::NoDrop
        });
        self.moving = Some(moving);
    }

    /// Brings up the section that goes with what the user is doing now.
    pub(super) fn follow_tool(&mut self) {
        let section = if self.tool == super::Tool::Slice {
            Section::Slices
        } else if self.project.doc.places_tiles() {
            Section::Tileset
        } else {
            Section::Color
        };
        let before = std::mem::replace(&mut self.tool_section, section);
        if section == before {
            return;
        }
        // Goes back to what was there, unless something else has been chosen.
        if let Some(covered) = self.covered.take()
            && self.layout.showing_at(before) == Some(before)
            && self.layout.are_stacked(before, covered)
            && self.layout.is_open(covered)
        {
            self.layout.bring_up(covered);
        }
        // Colors are always useful, so they do not push others aside.
        if section != Section::Color && self.layout.is_open(section) {
            self.covered = self.layout.showing_at(section).filter(|s| *s != section);
            self.layout.bring_up(section);
        }
        self.ctx.request_repaint();
    }

    fn section_title(&self, section: Section) -> &'static str {
        if section == Section::Palette && self.project.doc.sprite().is_indexed() {
            t!("layout.palette_indexed")
        } else {
            section.title()
        }
    }

    /// The buttons that stay in place above what scrolls.
    fn toolbar(&mut self, ui: &mut Ui, section: Section) {
        match section {
            Section::Layers => self.layers_buttons(ui),
            Section::Palette => self.palette_buttons(ui),
            Section::Tileset => self.tileset_buttons(ui),
            Section::Slices => self.slices_buttons(ui),
            Section::Files => self.files_buttons(ui),
            Section::Preview => self.preview_buttons(ui),
            _ => {}
        }
    }

    fn has_toolbar(&self, section: Section) -> bool {
        match section {
            Section::Layers | Section::Palette | Section::Preview => true,
            Section::Tileset => self.project.doc.active_tileset().is_some(),
            Section::Files => self.files.folder().is_some(),
            Section::Slices => !self.project.doc.sprite().slices().is_empty(),
            _ => false,
        }
    }

    /// Everything below a section's title.
    fn card(&mut self, ui: &mut Ui, section: Section) {
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut margin = Margin::same(theme::PANEL_PADDING);
        if self.has_toolbar(section) {
            let toolbar = Margin {
                // The icons have some space around them already.
                left: 6,
                right: 6,
                top: 6,
                bottom: 0,
            };
            egui::Frame::new().inner_margin(toolbar).show(ui, |ui| {
                let size = vec2(ui.available_width(), 30.0);
                let layout = egui::Layout::left_to_right(Align::Center);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.set_min_size(size);
                    self.toolbar(ui, section);
                });
            });
            margin.top = 6;
        }
        // Reaches the edge of the card, so that the scroll bar is in the margin.
        let room = ui.available_height() - margin.sum().y;
        egui::ScrollArea::vertical()
            .id_salt(("section", section.title()))
            .auto_shrink(false)
            .show(ui, |ui| {
                egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let width = ui.available_width();
                    let Some(needed) = section.fills() else {
                        ui.set_width(width);
                        return self.section_ui(ui, section);
                    };
                    let size = vec2(width, room.max(needed));
                    let layout = egui::Layout::top_down(Align::Min);
                    ui.allocate_ui_with_layout(size, layout, |ui| self.section_ui(ui, section));
                });
            });
    }

    fn section_ui(&mut self, ui: &mut Ui, section: Section) {
        match section {
            Section::Canvas => {}
            Section::Layers => self.layers_section(ui),
            Section::Palette => self.palette_section(ui),
            Section::Timeline => self.timeline(ui),
            Section::Color => self.color_section(ui),
            Section::Tileset => self.tileset_section(ui),
            Section::Slices => self.slices_section(ui),
            Section::Preview => self.preview_section(ui),
            Section::Files => self.files_section(ui),
            Section::History => self.history_section(ui),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINES: f32 = 2.0 * GUTTER;

    fn area(width: f32, height: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(width, height))
    }

    fn rect(layout: &Layout, section: Section) -> Rect {
        layout.rects[&layout.stack_of(section).unwrap()]
    }

    fn drop(layout: &mut Layout, section: Section, pos: Pos2) {
        let space = area(1000.0, 700.0);
        let place = layout.place_at(section, pos, space, &HashMap::new());
        layout.place(section, place.unwrap());
        layout.arrange(space);
        assert!(layout.is_complete());
    }

    /// Widths of the three columns of the default layout.
    fn widths(layout: &Layout) -> Vec<f32> {
        let root = layout.tree.root().unwrap();
        match layout.tree.tiles.get_container(root).unwrap() {
            Container::Linear(row) => {
                let files = layout.stack_of(Section::Files);
                let columns = row.children.iter().filter(|c| Some(**c) != files);
                columns.map(|c| row.shares[*c]).collect()
            }
            _ => panic!("not a row"),
        }
    }

    #[test]
    fn only_the_canvas_grows_with_the_window() {
        let mut layout = Layout::default();
        assert!(layout.is_complete());
        layout.arrange(area(1000.0, 700.0));
        let middle = 1000.0 - 2.0 * SIDE_WIDTH - LINES;
        assert_eq!(widths(&layout), [SIDE_WIDTH, middle, SIDE_WIDTH]);
        layout.arrange(area(1500.0, 900.0));
        assert_eq!(widths(&layout), [SIDE_WIDTH, middle + 500.0, SIDE_WIDTH]);
        // Too narrow for everything: the canvas keeps some space.
        layout.arrange(area(400.0, 700.0));
        assert!((widths(&layout)[1] - (400.0 - LINES) / 2.0).abs() < 0.01);
    }

    /// Drawing on the left, the sprite's parts on the right, time below.
    #[test]
    fn the_default_layout_follows_its_pattern() {
        let mut layout = Layout::default();
        layout.set_open(Section::Timeline, true);
        layout.arrange(area(1000.0, 700.0));
        let canvas = rect(&layout, Section::Canvas);
        for section in [Section::Color, Section::Tileset, Section::Palette] {
            assert!(rect(&layout, section).right() < canvas.left(), "{section:?}");
        }
        for section in [Section::Layers, Section::Preview, Section::Slices] {
            assert!(rect(&layout, section).left() > canvas.right(), "{section:?}");
        }
        assert!(rect(&layout, Section::Color).top() > rect(&layout, Section::Palette).bottom());
        let timeline = rect(&layout, Section::Timeline);
        assert!(timeline.top() > canvas.bottom());
        assert_eq!(timeline.x_range(), canvas.x_range());
    }

    #[test]
    fn older_layouts_get_the_color_below_the_palette() {
        let space = area(1000.0, 700.0);
        let is_below = |layout: &mut Layout| {
            layout.arrange(space);
            rect(layout, Section::Color).top() > rect(layout, Section::Palette).top()
        };
        let mut old = Layout::default();
        old.arrange(space);
        let tile = old.stack_of(Section::Color).unwrap();
        old.move_to(Section::Palette, Place::Beside { tile, side: Side::Bottom });
        assert!(!is_below(&mut old));
        // Whoever puts it back above now wants it there.
        assert!(!is_below(&mut old.clone().updated()));
        old.version = 0;
        let mut new = old.updated();
        assert!(is_below(&mut new) && new.is_complete());
        // What is somewhere else stays there.
        new.move_to(Section::Palette, Place::Beside { tile: new.stack_of(Section::Layers).unwrap(), side: Side::Top });
        new.arrange(space);
        new.version = 0;
        let before = Section::ALL.map(|s| new.stack_of(s).map(|tile| new.rects.get(&tile).copied()));
        let mut same = new.updated();
        same.arrange(space);
        assert_eq!(Section::ALL.map(|s| same.stack_of(s).map(|tile| same.rects.get(&tile).copied())), before);
    }

    #[test]
    fn older_layouts_get_the_files_and_keep_the_rest() {
        let space = area(1200.0, 700.0);
        let mut old = Layout::default();
        old.arrange(space);
        let tile = old.stack_of(Section::Layers).unwrap();
        old.move_to(Section::Preview, Place::Beside { tile, side: Side::Top });
        let files = old.tree.tiles.find_pane(&Section::Files).unwrap();
        old.tree.remove_recursively(files);
        old.arrange(space);
        assert!(!old.is_complete());
        let before = rect(&old, Section::Preview);
        let mut new = old.updated();
        assert!(new.is_complete() && !new.is_open(Section::Files));
        new.arrange(space);
        assert_eq!(rect(&new, Section::Preview), before);
        new.set_open(Section::Files, true);
        new.arrange(space);
        let files = rect(&new, Section::Files);
        assert_eq!((files.left(), files.height()), (0.0, 700.0));
        assert_eq!(rect(&new, Section::Preview), before);
    }

    #[test]
    fn older_layouts_get_the_undo_steps() {
        let space = area(1200.0, 700.0);
        let mut old = Layout::default();
        let history = old.tree.tiles.find_pane(&Section::History).unwrap();
        old.tree.remove_recursively(history);
        old.arrange(space);
        assert!(!old.is_complete());
        let mut new = old.updated();
        assert!(new.is_complete() && !new.is_open(Section::History) && new.shows(Section::Layers));
        new.set_open(Section::History, true);
        assert!(new.are_stacked(Section::History, Section::Layers) && new.shows(Section::History));
    }

    #[test]
    fn pushed_sections_come_back() {
        let space = area(1000.0, 700.0);
        let mut layout = Layout::default();
        layout.arrange(space);
        let tile = layout.stack_of(Section::Preview).unwrap();
        layout.move_to(Section::Slices, Place::Beside { tile, side: Side::Bottom });
        layout.arrange(space);
        let sections = [Section::Layers, Section::Preview, Section::Slices];
        let rects = |layout: &Layout| sections.map(|s| rect(layout, s));
        let start = rects(&layout);
        let column = layout.tree.tiles.parent_of(layout.stack_of(Section::Layers).unwrap());
        for (before, far) in [(1, 600.0), (2, -600.0)] {
            let gutter = layout.take_gutter(column.unwrap(), before, Pos2::ZERO).unwrap();
            layout.move_gutter(&gutter, pos2(0.0, far));
            layout.arrange(space);
            let pushed = rects(&layout);
            assert_ne!(pushed, start);
            assert!(pushed.iter().all(|r| r.height() >= MIN_SIZE));
            assert_eq!(pushed[2].bottom(), 700.0);
            layout.move_gutter(&gutter, Pos2::ZERO);
            layout.arrange(space);
            assert_eq!(rects(&layout), start);
        }
    }

    #[test]
    fn dropping_near_an_edge_puts_sections_side_by_side() {
        let mut layout = Layout::default();
        layout.arrange(area(1000.0, 700.0));
        let before = rect(&layout, Section::Preview);

        // Above another one: they share its space.
        drop(&mut layout, Section::Tileset, before.center_top() + vec2(0.0, 40.0));
        let (tileset, preview) = (rect(&layout, Section::Tileset), rect(&layout, Section::Preview));
        assert_eq!((tileset.min, preview.max), (before.min, before.max));
        assert_eq!(tileset.height(), preview.height());

        // Next to one that is too narrow to share: a new column.
        let pos = rect(&layout, Section::Palette).right_center() - vec2(3.0, -10.0);
        drop(&mut layout, Section::Slices, pos);
        let slices = rect(&layout, Section::Slices);
        assert_eq!((slices.width(), slices.height()), (SIDE_WIDTH, 700.0));
        assert_eq!(slices.left(), SIDE_WIDTH + GUTTER);

        // At the edge of the window: all along it.
        drop(&mut layout, Section::Preview, pos2(500.0, 698.0));
        let preview = rect(&layout, Section::Preview);
        assert_eq!((preview.width(), preview.bottom()), (1000.0, 700.0));
    }

    #[test]
    fn dropping_in_the_middle_stacks_except_on_the_canvas() {
        let mut layout = Layout::default();
        layout.arrange(area(1000.0, 700.0));
        let middle = rect(&layout, Section::Layers).center();
        drop(&mut layout, Section::Palette, middle);
        assert!(layout.are_stacked(Section::Palette, Section::Layers));
        let middle = rect(&layout, Section::Canvas).center();
        drop(&mut layout, Section::Palette, middle);
        assert_ne!(layout.stack_of(Section::Palette), layout.stack_of(Section::Canvas));
        // On itself nothing happens.
        let own = rect(&layout, Section::Palette).center();
        let space = area(1000.0, 700.0);
        let place = layout.place_at(Section::Palette, own, space, &HashMap::new());
        assert_eq!(place, None);
    }

    #[test]
    fn the_menu_has_every_section_but_the_canvas() {
        let menu = Section::MENU.concat();
        assert_eq!(menu.len(), Section::ALL.len() - 1);
        assert!(Section::ALL[1..].iter().all(|s| menu.contains(s)));
    }

    #[test]
    fn hidden_sections_keep_their_place() {
        let mut layout = Layout::default();
        for section in [Section::Color, Section::Tileset, Section::Palette] {
            layout.set_open(section, false);
        }
        layout.arrange(area(1000.0, 700.0));
        assert_eq!(widths(&layout)[1], 1000.0 - SIDE_WIDTH - GUTTER);
        for section in [Section::Color, Section::Tileset, Section::Palette] {
            layout.set_open(section, true);
        }
        layout.arrange(area(1000.0, 700.0));
        assert_eq!(widths(&layout)[0], SIDE_WIDTH);
    }
}
