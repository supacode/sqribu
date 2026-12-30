//! The color, text and custom properties of things, and the dialog for them.

use eframe::egui::{
    self, Align, Layout, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, accesskit::Role,
    vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{CelRange, Color, Decimal, LABEL_COLORS, Properties, UserData, Value};

use super::{App, Dialog, dialog_buttons, enter_pressed, menu::Menu, theme};
use crate::widgets::{checker, color32, icon_button, paint_icon};

/// Of dialogs with all of this.
pub(super) const WIDTH: f32 = 440.0;
/// How tall the list of properties gets before it scrolls.
const LIST_HEIGHT: f32 = 212.0;
const ROW: f32 = 28.0;
const NAME_WIDTH: f32 = 124.0;
const KIND_WIDTH: f32 = 136.0;
/// Longer ones might not fit into a file.
const MAX_TEXT: usize = 10_000;

/// The types of values that can be typed in.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Text,
    Whole,
    Decimal,
    Bool,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Text, Self::Whole, Self::Decimal, Self::Bool];

    fn label(self) -> &'static str {
        match self {
            Self::Text => t!("user_data.text"),
            Self::Whole => t!("user_data.whole_number"),
            Self::Decimal => t!("user_data.decimal"),
            Self::Bool => t!("user_data.yes_or_no"),
        }
    }

    /// `None` for values that can only be kept or deleted.
    fn of(value: &Value) -> Option<Self> {
        match value {
            Value::Text(_) => Some(Self::Text),
            Value::Whole(_) => Some(Self::Whole),
            Value::Decimal(_) => Some(Self::Decimal),
            Value::Bool(_) => Some(Self::Bool),
            _ => None,
        }
    }
}

/// A property while it is being edited.
struct Row {
    name: String,
    kind: Option<Kind>,
    text: String,
    on: bool,
    /// What it was, for as long as nobody changes it. Not everything about it can
    /// be typed.
    before: Option<Value>,
}

impl Row {
    fn new(name: &str, value: &Value) -> Self {
        Self {
            name: name.into(),
            kind: Kind::of(value),
            text: if let Value::Bool(_) = value { String::new() } else { value.to_string() },
            on: *value == Value::Bool(true),
            before: Some(value.clone()),
        }
    }

    /// `None` if that is not a value of its kind.
    fn value(&self) -> Option<Value> {
        if let Some(before) = &self.before {
            return Some(before.clone());
        }
        let text = self.text.trim();
        match self.kind? {
            Kind::Text => Some(Value::Text(self.text.clone())),
            Kind::Whole => {
                let range = i128::from(i64::MIN)..=i128::from(u64::MAX);
                text.parse().ok().filter(|value| range.contains(value)).map(Value::Whole)
            }
            Kind::Decimal => {
                let value = text.replace(',', ".").parse().ok();
                value.filter(|value: &f64| value.is_finite()).map(|value| Value::Decimal(Decimal::new(value)))
            }
            Kind::Bool => Some(Value::Bool(self.on)),
        }
    }
}

/// What a dialog is about, which its labels mention.
#[derive(Clone, Copy)]
pub(super) enum Subject {
    Layer,
    Cel,
    Tag,
    Slice,
    Sprite,
    Tileset,
    Tile,
}

impl Subject {
    fn name(self) -> &'static str {
        match self {
            Self::Layer => t!("user_data.layer"),
            Self::Cel => t!("user_data.cel"),
            Self::Tag => t!("user_data.tag"),
            Self::Slice => t!("user_data.slice"),
            Self::Sprite => t!("user_data.sprite"),
            Self::Tileset => t!("user_data.tileset"),
            Self::Tile => t!("user_data.tile"),
        }
    }

    /// The others always have a color.
    fn can_be_plain(self) -> bool {
        !matches!(self, Self::Tag | Self::Slice)
    }
}

/// The color, text and properties of something while they are being edited.
pub(super) struct Notes {
    before: UserData,
    color: Option<Color>,
    text: String,
    rows: Vec<Row>,
    /// Whether the name of the last property gets the focus.
    focus: bool,
}

/// What a dialog changes.
enum Target {
    Layers(Vec<usize>),
    Cels(CelRange),
    Slices(Vec<usize>),
    /// The tileset and the tiles.
    Tiles(usize, Vec<usize>),
}

pub(super) struct UserDataDialog {
    target: Target,
    title: String,
    /// If it is about one layer that has one.
    id: Option<String>,
    /// At first, those of the active layer or cel.
    notes: Notes,
}

impl Notes {
    pub(super) fn new(data: UserData) -> Self {
        Self {
            color: data.color,
            text: data.text.clone(),
            rows: data.properties.iter().map(|(name, value)| Row::new(name, value)).collect(),
            before: data,
            focus: false,
        }
    }

    /// Everything as it is now, unless something is wrong with it.
    pub(super) fn data(&self) -> Option<UserData> {
        let properties = self.properties().ok()?;
        let extensions = self.before.extensions.clone();
        Some(UserData { color: self.color, text: self.text.clone(), properties, extensions })
    }

    /// The properties, or what is wrong with them.
    fn properties(&self) -> Result<Properties, String> {
        let mut properties = Properties::new();
        for row in &self.rows {
            let name = row.name.trim();
            if name.is_empty() {
                return Err(t!("user_data.every_property_needs_a_name").into());
            }
            if properties.iter().any(|(other, _)| other == name) {
                return Err(t!("user_data.there_are_two_properties_called_name", name = name));
            }
            let value = row.value().ok_or_else(|| {
                let whole = row.kind == Some(Kind::Whole);
                if whole { t!("user_data.name_is_not_a_whole_number", name = name) } else { t!("user_data.name_is_not_a_number", name = name) }
            })?;
            properties.push((name.to_owned(), value));
        }
        Ok(properties)
    }
}

impl App {
    /// Opens the dialog for the selected layers. It shows what the active one has.
    pub(super) fn edit_user_data(&mut self) {
        let layers = self.selected_layers();
        let layer = &self.project.doc.sprite().layers()[self.project.doc.active_layer()];
        let title = match layers.len() {
            1 => t!("user_data.properties_of_name", name = layer.name),
            count => t!("user_data.properties_of_count_layers", count = count),
        };
        let id = layer.id().filter(|_| layers.len() == 1).map(|id| id.to_string());
        let notes = Notes::new(layer.user_data.clone());
        self.show_user_data(UserDataDialog { target: Target::Layers(layers), title, id, notes });
    }

    /// The same for the selected cels.
    pub(super) fn edit_cel_user_data(&mut self) {
        let range = self.selected_cels();
        let layers = self.project.doc.sprite().layers();
        let selected: Vec<usize> = range.layers().filter(|layer| !layers[*layer].is_group()).collect();
        let active = self.project.doc.active_layer();
        // Groups have no cels.
        let Some(layer) = selected.iter().find(|layer| **layer == active).or(selected.first()) else {
            return;
        };
        let (layer, frame) = (&layers[*layer], self.project.doc.active_frame());
        let title = match selected.len() * range.frames().count() {
            1 => t!("user_data.properties_of_name_frame_frame_number", name = layer.name, frame_number = self.frame_number(frame)),
            count => t!("user_data.properties_of_count_cels", count = count),
        };
        let notes = Notes::new(layer.cel_user_data(frame).clone());
        self.show_user_data(UserDataDialog { target: Target::Cels(range), title, id: None, notes });
    }

    pub(super) fn edit_slice_user_data(&mut self) {
        let Some(index) = self.selected_slice() else {
            return;
        };
        let slice = &self.project.doc.sprite().slices()[index];
        let which = self.selected_slices();
        let title = match which.len() {
            1 => t!("user_data.properties_of_name", name = slice.name),
            count => t!("user_data.properties_of_count_slices", count = count),
        };
        let notes = Notes::new(slice.user_data());
        self.show_user_data(UserDataDialog { target: Target::Slices(which), title, id: None, notes });
    }

    /// The same for the selected tiles, or the one to place.
    pub(super) fn edit_tile_user_data(&mut self) {
        let tiles = self.chosen_tiles();
        let (Some(tileset), Some(first)) = (self.project.doc.active_tileset(), tiles.first()) else {
            return;
        };
        let current = usize::from(self.project.tile.index);
        let shown = if tiles.contains(&current) { current } else { *first };
        let set = &self.project.doc.sprite().tilesets()[tileset];
        let title = match tiles.len() {
            1 => t!("user_data.properties_of_tile_number", number = set.number(shown)),
            count => t!("user_data.properties_of_count_tiles", count = count),
        };
        let notes = Notes::new(set.tile_user_data(shown).clone());
        self.show_user_data(UserDataDialog { target: Target::Tiles(tileset, tiles), title, id: None, notes });
    }

    fn show_user_data(&mut self, dialog: UserDataDialog) {
        self.project.playback = None;
        self.dialog = Some(Dialog::UserData(Box::new(dialog)));
    }

    pub(super) fn user_data_dialog(&mut self, ui: &mut Ui, dialog: &mut UserDataDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.add(egui::Label::new(egui::RichText::new(&dialog.title).heading()).truncate());
        ui.add_space(8.0);
        let subject = match dialog.target {
            Target::Layers(_) => Subject::Layer,
            Target::Cels(_) => Subject::Cel,
            Target::Slices(_) => Subject::Slice,
            Target::Tiles(..) => Subject::Tile,
        };
        let enter = self.notes_fields(ui, &mut dialog.notes, subject, LIST_HEIGHT) && enter;

        if let Some(id) = &dialog.id {
            ui.horizontal(|ui| {
                ui.colored_label(theme::colors().muted, "ID");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, icon::COPY, t!("user_data.copy_id"), "", true).clicked() {
                        ui.ctx().copy_text(id.clone());
                    }
                    ui.add(egui::Label::new(egui::RichText::new(id).monospace()).selectable(true));
                });
            });
            ui.add_space(8.0);
        }

        let (confirm, cancel) = dialog_buttons(ui, t!("common.apply"), enter);
        if confirm
            && let Some(after) = dialog.notes.data()
        {
            let before = &dialog.notes.before;
            match &dialog.target {
                Target::Layers(layers) => self.project.doc.change_user_data(layers, before, &after),
                Target::Cels(range) => self.project.doc.change_cel_user_data(range, before, &after),
                Target::Slices(which) => self.project.doc.change_slice_user_data(which, before, &after),
                Target::Tiles(tileset, tiles) => {
                    self.project.doc.change_tile_user_data(*tileset, tiles, before, &after);
                }
            }
            return true;
        }
        cancel
    }

    /// Returns whether Enter may confirm the dialog. While writing the text, it
    /// starts a new line.
    pub(super) fn notes_fields(&mut self, ui: &mut Ui, notes: &mut Notes, subject: Subject, list_height: f32) -> bool {
        let muted = |ui: &mut Ui, text: &str| ui.colored_label(theme::colors().muted, text).id;
        muted(ui, t!("user_data.color"));
        self.label_colors(ui, &mut notes.color, subject);
        ui.add_space(4.0);

        let label = muted(ui, t!("user_data.text"));
        let field = egui::TextEdit::multiline(&mut notes.text)
            .char_limit(MAX_TEXT)
            .desired_rows(3)
            .desired_width(f32::INFINITY);
        let height = 72.0;
        let writing = ScrollArea::vertical()
            .id_salt("text")
            .max_height(height)
            .show(ui, |ui| ui.add(field).labelled_by(label).has_focus())
            .inner;
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            muted(ui, t!("user_data.custom_properties"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, icon::PLUS, t!("user_data.add_property"), "", true).clicked() {
                    notes.rows.push(Row {
                        name: String::new(),
                        kind: Some(Kind::Text),
                        text: String::new(),
                        on: false,
                        before: None,
                    });
                    notes.focus = true;
                }
            });
        });
        if notes.rows.is_empty() {
            muted(ui, t!("user_data.named_values_for_games_and_scripts_that"));
        }
        let mut deleted = None;
        ScrollArea::vertical().id_salt("properties").max_height(list_height).show(ui, |ui| {
            let count = notes.rows.len();
            for (index, row) in notes.rows.iter_mut().enumerate() {
                let focus = index + 1 == count && std::mem::take(&mut notes.focus);
                if self.property_row(ui, index, row, focus) {
                    deleted = Some(index);
                }
            }
        });
        if let Some(index) = deleted {
            notes.rows.remove(index);
        }
        let properties = notes.properties();
        // The message has a place of its own, so that nothing jumps while typing.
        if !notes.rows.is_empty() {
            muted(ui, properties.as_ref().err().map_or(" ", String::as_str));
        }
        ui.add_space(8.0);

        let command = ui.input(|i| i.modifiers.command);
        !writing || command
    }

    /// The colors to choose from, and none where that is possible.
    fn label_colors(&self, ui: &mut Ui, color: &mut Option<Color>, subject: Subject) {
        let name = subject.name();
        let mut choices = Vec::new();
        if subject.can_be_plain() {
            choices.push((None, t!("user_data.no_name_color", name = name)));
        }
        let named = LABEL_COLORS.iter().enumerate();
        choices.extend(named.map(|(index, color)| (Some(*color), t!("user_data.capitalized_color_index", capitalized = capitalized(name), index = index + 1))));
        // Any other can be chosen by drawing with it.
        let drawing = self.primary();
        for (other, label) in [(*color, t!("user_data.current_name_color", name = name)), (Some(drawing), t!("user_data.drawing_color").into())] {
            let seen = choices.iter().any(|(known, _)| *known == other);
            if !seen && other.is_some_and(|other| other[3] != 0) {
                choices.push((other, label));
            }
        }
        ui.horizontal(|ui| {
            for (choice, label) in choices {
                if label_swatch(ui, choice, *color == choice, &label) {
                    *color = choice;
                }
            }
        });
    }

    /// Returns whether to delete it.
    fn property_row(&mut self, ui: &mut Ui, index: usize, row: &mut Row, focus: bool) -> bool {
        ui.push_id(index, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let name = egui::TextEdit::singleline(&mut row.name).char_limit(200).hint_text(t!("user_data.name"));
                let name = ui.add_sized([NAME_WIDTH, ROW], name);
                let number = index + 1;
                name.widget_info(|| WidgetInfo::text_edit(true, "", &row.name, t!("user_data.name")));
                named(ui, &name, t!("user_data.name_of_property_number", number = number));
                if focus {
                    name.request_focus();
                    name.scroll_to_me(None);
                }
                // The trash needs the rest. Fields can turn out a little wider.
                let end = ui.max_rect().right() - 30.0;
                let width = end - ui.cursor().left() - 10.0;
                if let Some(kind) = row.kind {
                    let mut menu = Menu::default();
                    for (index, choice) in Kind::ALL.into_iter().enumerate() {
                        menu.choice(choice.label(), choice == kind, index);
                    }
                    if let Some(chosen) = self.drop_down(ui, "kind", KIND_WIDTH, name.id, menu)
                        && Kind::ALL[chosen] != kind
                    {
                        row.kind = Some(Kind::ALL[chosen]);
                        row.before = None;
                    }
                    let size = vec2(width - KIND_WIDTH - 6.0, ROW);
                    let label = t!("user_data.value_of_property_number", number = number);
                    if row.kind == Some(Kind::Bool) {
                        let (rect, mut response) = ui.allocate_exact_size(size, Sense::hover());
                        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                        let text = if row.on { t!("user_data.yes") } else { t!("user_data.no") };
                        response |= inside.checkbox(&mut row.on, text);
                        if response.changed() {
                            row.before = None;
                        }
                        named(ui, &response, label);
                    } else {
                        let field = egui::TextEdit::singleline(&mut row.text).char_limit(MAX_TEXT).hint_text(t!("user_data.value"));
                        let field = ui.add_sized(size, field);
                        if field.changed() {
                            row.before = None;
                        }
                        named(ui, &field, label);
                    }
                } else {
                    // Lists, maps and so on.
                    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW), Sense::hover());
                    let label = egui::Label::new(egui::RichText::new(&row.text).color(theme::colors().muted));
                    ui.put(rect.shrink2(vec2(6.0, 0.0)), label.truncate());
                    response.on_hover_text(t!("user_data.this_is_kept_as_it_is_it"));
                }
                ui.add_space((end - ui.cursor().left()).max(0.0));
                icon_button(ui, icon::TRASH, &t!("user_data.delete_property_number", number = number), "", true).clicked()
            })
            .inner
        })
        .inner
    }
}

fn capitalized(name: &str) -> String {
    name[..1].to_uppercase() + &name[1..]
}

/// Gives a field a name for screen readers without showing it.
pub(super) fn named(ui: &Ui, response: &egui::Response, label: String) {
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// A color to choose for telling things apart. Returns whether it was.
fn label_swatch(ui: &mut Ui, color: Option<Color>, selected: bool, label: &str) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    let painter = ui.painter();
    match color {
        Some(color) => {
            if color[3] != 255 {
                checker(painter, rect.shrink(1.0), 6.0);
            }
            painter.rect_filled(rect, 6.0, color32(color));
        }
        None => {
            painter.rect_filled(rect, 6.0, theme::colors().raised);
            paint_icon(painter, rect, icon::PROHIBIT, 14.0, theme::colors().muted);
        }
    }
    if selected {
        let ring = Stroke::new(2.0, theme::colors().text);
        painter.rect_stroke(rect, 6.0, ring, StrokeKind::Outside);
    }
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    response.on_hover_text(label).clicked()
}

/// Marks a row with the color of its layer, fainter if that comes from a group.
pub(super) fn paint_label(ui: &Ui, row: Rect, own: Option<Color>, any: Option<Color>) {
    if let Some(color) = any {
        let strength = if own.is_some() { 1.0 } else { 0.45 };
        let bar = Rect::from_min_size(row.min, vec2(3.0, row.height())).shrink2(vec2(0.0, 4.0));
        ui.painter().rect_filled(bar, 1.5, color32(color).gamma_multiply(strength));
    }
}

#[cfg(test)]
mod tests {
    use sprite_core::ExtensionData;

    use super::*;

    #[test]
    fn typed_values_become_what_they_look_like() {
        let row = |kind, text: &str| Row { name: "a".into(), kind: Some(kind), text: text.into(), on: true, before: None };
        assert_eq!(row(Kind::Text, " 5 ").value(), Some(Value::Text(" 5 ".into())));
        assert_eq!(row(Kind::Whole, " -5 ").value(), Some(Value::Whole(-5)));
        assert_eq!(row(Kind::Whole, "18446744073709551615").value(), Some(Value::Whole(u64::MAX.into())));
        assert_eq!(row(Kind::Whole, "18446744073709551616").value(), None);
        assert_eq!(row(Kind::Whole, "5.5").value(), None);
        assert_eq!(row(Kind::Decimal, "5,5").value(), Some(Value::Decimal(Decimal::new(5.5))));
        assert_eq!(row(Kind::Decimal, "inf").value(), None);
        assert_eq!(row(Kind::Bool, "").value(), Some(Value::Bool(true)));
    }

    #[test]
    fn untouched_properties_stay_exactly_the_same() {
        let list = Value::List(vec![Value::Whole(1)]);
        let properties = vec![("list".to_owned(), list), ("lines".to_owned(), Value::Text("a\nb".into()))];
        let data = UserData { properties: properties.clone(), ..UserData::default() };
        let mut notes = Notes::new(data.clone());
        assert_eq!(notes.properties(), Ok(properties));
        // Those of extensions do not even show.
        let extensions = ExtensionData::new([("maker/one".to_owned(), data.properties.clone())].into());
        let more = UserData { extensions, ..data };
        assert_eq!(Notes::new(more.clone()).data(), Some(more));
        notes.rows[1].name = "list ".into();
        assert!(notes.properties().is_err());
        notes.rows[1].name = " ".into();
        assert!(notes.properties().is_err());
    }
}
