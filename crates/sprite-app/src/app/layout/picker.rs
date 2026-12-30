//! The menu of a section: a small map of the window to choose its place on.

use eframe::egui::{
    self, Align2, Popup, PopupCloseBehavior, Rect, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
    accesskit::Role, pos2, vec2,
};
use egui_phosphor::regular as icon;
use egui_tiles::{Container, LinearDir, TileId};

use super::{GUTTER, Layout, Place, Section, Side, is_row, visible_children};
use crate::theme;
use crate::widgets::{icon_button, paint_icon};

const WIDTH: f32 = 244.0;
const MAP_HEIGHT: f32 = 156.0;
/// Around the map, and between the slots on it.
const PADDING: f32 = 6.0;
const GAP: f32 = 4.0;
/// How thick the slots are that nothing is in yet.
const EMPTY: f32 = 13.0;
const ROUNDING: f32 = 3.0;
/// The marks on top of a slot, one for each of its tabs.
const TAB: egui::Vec2 = vec2(11.0, 4.0);

/// What a section's menu can do.
pub(super) enum SectionAction {
    Hide,
    /// Goes past the tab before (-1) or after it (1).
    Shift(isize),
    Move(Place),
}

/// A part of the map.
struct Slot {
    rect: Rect,
    kind: SlotKind,
}

enum SlotKind {
    Canvas,
    /// Sections that are there. The one the menu is for has its position in
    /// `own`, else the place is where it would go.
    Stack {
        tabs: usize,
        own: Option<usize>,
        place: Place,
        label: String,
    },
    /// Room for a new stack.
    Empty { place: Place, label: String },
}

impl Layout {
    /// The visible tabs that share a place with a section, itself included.
    fn neighbors(&self, stack: TileId) -> Vec<TileId> {
        let Some(Container::Tabs(tabs)) = self.tree.tiles.get_container(stack) else {
            return Vec::new();
        };
        let visible = |id: &TileId| self.tree.is_visible(*id);
        tabs.children.iter().copied().filter(visible).collect()
    }

    /// The tab that a section would swap places with.
    fn next_tab(&self, section: Section, step: isize) -> Option<TileId> {
        let own = self.tree.tiles.find_pane(&section)?;
        let tabs = self.neighbors(self.stack_of(section)?);
        let index = tabs.iter().position(|tab| *tab == own)?;
        tabs.get(index.checked_add_signed(step)?).copied()
    }

    /// Moves a section among the tabs it is stacked with.
    pub(super) fn shift(&mut self, section: Section, step: isize) {
        let tiles = &self.tree.tiles;
        let (Some(own), Some(other), Some(stack)) = (
            tiles.find_pane(&section),
            self.next_tab(section, step),
            self.stack_of(section),
        ) else {
            return;
        };
        if let Some(egui_tiles::Tile::Container(Container::Tabs(tabs))) =
            self.tree.tiles.get_mut(stack)
        {
            let position = |tile| tabs.children.iter().position(|child| *child == tile);
            if let (Some(a), Some(b)) = (position(own), position(other)) {
                tabs.children.swap(a, b);
            }
        }
    }

    /// The titles of the sections in a stack, without the one being moved.
    fn names(&self, stack: TileId, without: Section) -> String {
        let tabs = self.neighbors(stack).into_iter();
        let sections = tabs.filter_map(|tab| self.tree.tiles.get_pane(&tab));
        let names: Vec<_> = sections.filter(|s| **s != without).map(|s| s.title()).collect();
        match names.as_slice() {
            [] => String::new(),
            [name] => (*name).to_owned(),
            [first @ .., last] => t!("layout.picker.first_and_last", first = first.join(", "), last = last),
        }
    }

    /// Whether there is room for something new below a stack: it is the last
    /// one in its column, but not all along the bottom of the window.
    fn ends_column(&self, stack: TileId, area: Rect) -> bool {
        let tiles = &self.tree.tiles;
        let full = self.rects.get(&stack).is_none_or(|r| r.width() > area.width() - 1.0);
        let last = tiles.parent_of(stack).is_none_or(|parent| {
            !is_row(tiles, parent, LinearDir::Vertical)
                || matches!(tiles.get_container(parent), Some(Container::Linear(linear))
                    if visible_children(tiles, linear).last() == Some(&stack))
        });
        last && !full
    }

    /// Everything on the map for a section. Places that would leave it where
    /// it is are not on there.
    fn slots(&self, section: Section, map: Rect) -> Vec<Slot> {
        let Some(root) = self.tree.root() else {
            return Vec::new();
        };
        let Some(area) = self.rects.get(&root).copied() else {
            return Vec::new();
        };
        let own = self.stack_of(section);
        let alone = own.is_some_and(|own| self.neighbors(own).len() == 1);
        let own_rect = own.and_then(|own| self.rects.get(&own)).filter(|_| alone);
        let mut slots = Vec::new();

        // Along the edges of the window.
        let mut inner = map;
        let there = |side| {
            own_rect.is_some_and(|r| match side {
                Side::Left => r.left() < area.left() + 1.0 && r.height() > area.height() - 1.0,
                Side::Right => r.right() > area.right() - 1.0 && r.height() > area.height() - 1.0,
                _ => r.bottom() > area.bottom() - 1.0 && r.width() > area.width() - 1.0,
            })
        };
        for (side, label) in [
            (Side::Bottom, t!("layout.picker.new_row_along_the_bottom")),
            (Side::Left, t!("layout.picker.new_column_on_the_left")),
            (Side::Right, t!("layout.picker.new_column_on_the_right")),
        ] {
            if there(side) {
                continue;
            }
            let mut rect = inner;
            match side {
                Side::Left => {
                    rect.max.x = rect.left() + EMPTY;
                    inner.min.x = rect.right() + GAP;
                }
                Side::Right => {
                    rect.min.x = rect.right() - EMPTY;
                    inner.max.x = rect.left() - GAP;
                }
                _ => {
                    rect.min.y = rect.bottom() - EMPTY;
                    inner.max.y = rect.top() - GAP;
                }
            }
            let place = Place::Beside { tile: root, side };
            let label = label.to_owned();
            slots.push(Slot { rect, kind: SlotKind::Empty { place, label } });
        }

        // The gutters would be too thin at this scale.
        let (from, to) = (area.expand(GUTTER / 2.0), inner.expand(GAP / 2.0));
        let scale = to.size() / from.size();
        let canvas = self.stack_of(Section::Canvas);
        for (stack, tabs, rect) in self.stacks() {
            let rect = rect.expand(GUTTER / 2.0);
            let min = to.min + (rect.min - from.min) * scale;
            let mut rect = Rect::from_min_size(min, rect.size() * scale).shrink(GAP / 2.0);
            let is_canvas = canvas == Some(stack);
            let names = self.names(stack, section);
            if !(own == Some(stack) && alone) && self.ends_column(stack, area) {
                let height = EMPTY.min((rect.height() - GAP) * 0.45);
                let empty = rect.with_min_y(rect.bottom() - height);
                rect.max.y = empty.top() - GAP;
                let place = Place::Beside { tile: stack, side: Side::Bottom };
                let label = if is_canvas {
                    t!("layout.picker.move_below_the_canvas").to_owned()
                } else {
                    t!("layout.picker.move_below_names", names = names)
                };
                slots.push(Slot { rect: empty, kind: SlotKind::Empty { place, label } });
            }
            let kind = if is_canvas {
                SlotKind::Canvas
            } else {
                let shown = self.neighbors(stack);
                let pane = self.tree.tiles.find_pane(&section);
                SlotKind::Stack {
                    tabs: shown.len(),
                    own: shown.iter().position(|tab| Some(*tab) == pane),
                    place: Place::Stack { tabs: stack, index: tabs.children.len() },
                    label: t!("layout.picker.stack_with_names", names = names),
                }
            };
            slots.push(Slot { rect, kind });
        }
        slots
    }

    /// What the menu of a section consists of. Returns what was chosen.
    fn picker(&self, ui: &mut Ui, section: Section) -> Option<SectionAction> {
        let mut chosen = None;
        ui.set_width(WIDTH);
        ui.spacing_mut().item_spacing.y = 8.0;

        let (header, _) = ui.allocate_exact_size(vec2(WIDTH, 30.0), Sense::hover());
        ui.painter().text(
            header.center(),
            Align2::CENTER_CENTER,
            t!("layout.picker.move_title", title = section.title()),
            theme::semibold(13.0),
            theme::colors().text,
        );
        for (step, icon, label, x) in [
            (-1, icon::CARET_LEFT, t!("layout.picker.move_tab_left"), header.left()),
            (1, icon::CARET_RIGHT, t!("layout.picker.move_tab_right"), header.right() - 30.0),
        ] {
            let rect = Rect::from_min_size(pos2(x, header.top()), vec2(30.0, 30.0));
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
            let enabled = self.next_tab(section, step).is_some();
            if icon_button(&mut ui, icon, label, "", enabled).clicked() {
                chosen = Some(SectionAction::Shift(step));
            }
        }

        let (map, _) = ui.allocate_exact_size(vec2(WIDTH, MAP_HEIGHT), Sense::hover());
        ui.painter().rect_filled(map, theme::RADIUS, theme::colors().window);
        for slot in self.slots(section, map.shrink(PADDING)) {
            if let Some(place) = slot.show(ui) {
                chosen = Some(SectionAction::Move(place));
                ui.close();
            }
        }

        if hide_button(ui, &t!("layout.picker.hide_title", title = section.title())) {
            chosen = Some(SectionAction::Hide);
            ui.close();
        }
        chosen
    }

    /// Shows the menu while its popup is open.
    pub(super) fn show_picker(&self, popup: Popup<'_>, section: Section) -> Option<SectionAction> {
        popup
            .frame(theme::floating(12, 10))
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.picker(ui, section))?
            .inner
    }
}

impl Slot {
    /// Returns the place if it was chosen.
    fn show(self, ui: &mut Ui) -> Option<Place> {
        let colors = theme::colors();
        let (place, label, tabs, own, fill) = match self.kind {
            SlotKind::Canvas => {
                ui.painter().rect_filled(self.rect, ROUNDING, colors.canvas);
                paint_icon(ui.painter(), self.rect, icon::IMAGE, 18.0, colors.muted);
                return None;
            }
            SlotKind::Stack { tabs, own, place, label } => (place, label, tabs, own, colors.grip),
            SlotKind::Empty { place, label } => (place, label, 0, None, colors.panel),
        };
        let mut body = self.rect;
        if tabs > 0 {
            body.min.y += TAB.y + 1.0;
        }
        let response = own.is_none().then(|| {
            // Reaches into the gaps, as some slots are thin.
            let id = ui.scope_id().with(("slot", &label));
            let response = ui.interact(self.rect.expand(GAP / 2.0), id, Sense::click());
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
            response
        });
        let hot = response.as_ref().is_some_and(|r| r.hovered() || r.has_focus());
        let painter = ui.painter();
        painter.rect_filled(body, ROUNDING, if own.is_some() { theme::colors().accent } else { fill });
        if hot {
            let line = Stroke::new(1.5, theme::colors().accent);
            let fill = theme::colors().accent.gamma_multiply(0.35);
            painter.rect(body, ROUNDING, fill, line, StrokeKind::Inside);
        }
        let step = (TAB.x + 2.0).min((body.width() + 2.0) / tabs.max(1) as f32);
        for index in 0..tabs {
            let min = self.rect.min + vec2(step * index as f32, 0.0);
            let mark = Rect::from_min_size(min, vec2(step - 2.0, TAB.y));
            let color = if own == Some(index) { theme::colors().accent } else { colors.grip };
            painter.rect_filled(mark, 1.0, color);
        }
        let clicked = response?.on_hover_text(label).clicked();
        clicked.then_some(place)
    }
}

/// As wide as the map, with its icon next to the text.
fn hide_button(ui: &mut Ui, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, 30.0), Sense::click());
    let colors = theme::colors();
    let fill = if response.hovered() || response.has_focus() {
        colors.hover
    } else {
        colors.raised
    };
    let painter = ui.painter();
    painter.rect_filled(rect, theme::RADIUS, fill);
    let font = egui::TextStyle::Button.resolve(ui.style());
    let text = painter.layout_no_wrap(label.to_owned(), font, colors.text);
    let (icon, gap) = (14.0, 6.0);
    let left = rect.center().x - (icon + gap + text.size().x) / 2.0;
    let square = Rect::from_center_size(pos2(left + icon / 2.0, rect.center().y), vec2(icon, icon));
    paint_icon(painter, square, icon::X, icon, colors.text);
    let pos = pos2(left + icon + gap, rect.center().y - text.size().y / 2.0);
    painter.galley(pos, text, colors.text);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Pos2;

    const AREA: Rect = Rect { min: Pos2::ZERO, max: pos2(1200.0, 800.0) };
    const MAP: Rect = Rect { min: Pos2::ZERO, max: pos2(232.0, 144.0) };

    fn layout() -> Layout {
        let mut layout = Layout::default();
        layout.arrange(AREA);
        layout
    }

    fn rect(layout: &Layout, section: Section) -> Rect {
        layout.rects[&layout.stack_of(section).unwrap()]
    }

    /// The places a section can go to, by what they are called.
    fn places(layout: &Layout, section: Section) -> Vec<(String, Place)> {
        let slots = layout.slots(section, MAP).into_iter();
        slots
            .filter_map(|slot| match slot.kind {
                SlotKind::Empty { place, label } => Some((label, place)),
                SlotKind::Stack { own: None, place, label, .. } => Some((label, place)),
                _ => None,
            })
            .collect()
    }

    fn go(layout: &mut Layout, section: Section, label: &str) {
        let places = places(layout, section);
        let place = places.iter().find(|(name, _)| name == label);
        let (_, place) = place.unwrap_or_else(|| panic!("no {label:?} in {places:?}"));
        layout.move_to(section, *place);
        layout.arrange(AREA);
        assert!(layout.is_complete());
    }

    #[test]
    fn slots_fill_the_map_without_overlapping() {
        let mut layout = layout();
        layout.set_open(Section::Timeline, true);
        layout.arrange(AREA);
        for section in Section::ALL.into_iter().skip(1) {
            let slots = layout.slots(section, MAP);
            for (index, slot) in slots.iter().enumerate() {
                assert!(MAP.expand(0.1).contains_rect(slot.rect), "{:?}", slot.rect);
                assert!(slot.rect.width() > 8.0 && slot.rect.height() > 8.0, "{:?}", slot.rect);
                for other in &slots[..index] {
                    assert!(!slot.rect.intersects(other.rect));
                }
            }
        }
    }

    #[test]
    fn every_section_can_go_to_every_side() {
        for section in Section::ALL.into_iter().skip(1) {
            let mut layout = layout();
            layout.set_open(section, true);
            layout.arrange(AREA);
            if section == Section::Files {
                // It is there already, so that is not on the map.
                go(&mut layout, section, "New column on the right");
            }
            go(&mut layout, section, "New column on the left");
            assert_eq!(rect(&layout, section).left(), 0.0);
            assert_eq!(rect(&layout, section).height(), 800.0);
            go(&mut layout, section, "Move below the canvas");
            let canvas = rect(&layout, Section::Canvas);
            assert!(rect(&layout, section).top() > canvas.bottom());
            assert_eq!(rect(&layout, section).x_range(), canvas.x_range());
            go(&mut layout, section, "New row along the bottom");
            assert_eq!(rect(&layout, section).width(), 1200.0);
            assert_eq!(rect(&layout, section).bottom(), 800.0);
            go(&mut layout, section, "New column on the right");
            assert!((rect(&layout, section).right() - 1200.0).abs() < 0.1);
        }
    }

    #[test]
    fn sections_are_stacked_and_split_from_the_map() {
        let mut layout = layout();
        go(&mut layout, Section::Palette, "Stack with Layers and Slices");
        assert!(layout.are_stacked(Section::Palette, Section::Layers));
        assert_eq!(layout.showing_at(Section::Layers), Some(Section::Palette));
        go(&mut layout, Section::Palette, "Move below Color and Tileset");
        let (palette, color) = (rect(&layout, Section::Palette), rect(&layout, Section::Color));
        assert_eq!(palette.x_range(), color.x_range());
        assert!(palette.top() > color.bottom());
        // One can also leave the others it is stacked with.
        go(&mut layout, Section::Preview, "New column on the right");
        go(&mut layout, Section::Slices, "Move below Layers");
        assert!(rect(&layout, Section::Slices).top() > rect(&layout, Section::Layers).bottom());
    }

    #[test]
    fn places_that_change_nothing_are_left_out() {
        let mut layout = layout();
        let has = |layout: &Layout, section, label: &str| {
            places(layout, section).iter().any(|(name, _)| name == label)
        };
        assert!(has(&layout, Section::Preview, "New column on the right"));
        go(&mut layout, Section::Preview, "New column on the right");
        assert!(!has(&layout, Section::Preview, "New column on the right"));
        assert!(has(&layout, Section::Layers, "New column on the right"));
        assert!(places(&layout, Section::Preview).iter().all(|(name, _)| !name.ends_with(' ')));
        go(&mut layout, Section::Preview, "New row along the bottom");
        assert!(!has(&layout, Section::Preview, "New row along the bottom"));
    }

    #[test]
    fn tabs_shift_past_the_visible_ones() {
        let mut layout = layout();
        go(&mut layout, Section::Palette, "Stack with Color and Tileset");
        layout.set_open(Section::Tileset, false);
        let color = layout.tree.tiles.find_pane(&Section::Color);
        assert_eq!(layout.next_tab(Section::Palette, -1), color);
        assert_eq!(layout.next_tab(Section::Palette, 1), None);
        layout.shift(Section::Palette, -1);
        assert_eq!(layout.next_tab(Section::Palette, -1), None);
        assert_eq!(layout.next_tab(Section::Palette, 1), color);
        layout.shift(Section::Palette, -1);
        assert!(layout.is_complete());
    }
}
