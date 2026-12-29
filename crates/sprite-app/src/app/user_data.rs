//! The dialog for the color, text and custom properties of layers.

use eframe::egui::{
    self, Align, Layout, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, accesskit::Role,
    vec2,
};
use egui_phosphor::regular as icon;
use sprite_core::{Color, Decimal, LABEL_COLORS, Properties, UserData, Value};

use super::{App, Dialog, dialog_buttons, enter_pressed, menu::Menu, theme};
use crate::widgets::{checker, color32, icon_button, paint_icon};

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
            Self::Text => "Text",
            Self::Whole => "Whole Number",
            Self::Decimal => "Decimal",
            Self::Bool => "Yes or No",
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

pub(super) struct UserDataDialog {
    layers: Vec<usize>,
    title: String,
    /// If it is about one layer that has one.
    id: Option<String>,
    /// What the active layer had.
    before: UserData,
    color: Option<Color>,
    text: String,
    rows: Vec<Row>,
    /// Whether the name of the last property gets the focus.
    focus: bool,
}

impl UserDataDialog {
    fn new(title: String, layers: Vec<usize>, data: UserData) -> Self {
        Self {
            layers,
            title,
            id: None,
            color: data.color,
            text: data.text.clone(),
            rows: data.properties.iter().map(|(name, value)| Row::new(name, value)).collect(),
            before: data,
            focus: false,
        }
    }

    /// The properties, or what is wrong with them.
    fn properties(&self) -> Result<Properties, String> {
        let mut properties = Properties::new();
        for row in &self.rows {
            let name = row.name.trim();
            if name.is_empty() {
                return Err("Every property needs a name.".into());
            }
            if properties.iter().any(|(other, _)| other == name) {
                return Err(format!("There are two properties called “{name}”."));
            }
            let value = row.value().ok_or_else(|| {
                let kind = if row.kind == Some(Kind::Whole) { "a whole number" } else { "a number" };
                format!("“{name}” is not {kind}.")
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
            1 => format!("Properties of {}", layer.name),
            count => format!("Properties of {count} layers"),
        };
        let (data, id) = (layer.user_data.clone(), layer.id().filter(|_| layers.len() == 1));
        let mut dialog = UserDataDialog::new(title, layers, data);
        dialog.id = id.map(|id| id.to_string());
        self.dialog = Some(Dialog::UserData(Box::new(dialog)));
    }

    pub(super) fn user_data_dialog(&mut self, ui: &mut Ui, dialog: &mut UserDataDialog) -> bool {
        let enter = enter_pressed(ui.ctx());
        ui.add(egui::Label::new(egui::RichText::new(&dialog.title).heading()).truncate());
        ui.add_space(8.0);
        let muted = |ui: &mut Ui, text: &str| ui.colored_label(theme::colors().muted, text).id;

        muted(ui, "Color");
        self.label_colors(ui, &mut dialog.color);
        ui.add_space(4.0);

        let label = muted(ui, "Text");
        let field = egui::TextEdit::multiline(&mut dialog.text)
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
            muted(ui, "Custom properties");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, icon::PLUS, "Add property", "", true).clicked() {
                    dialog.rows.push(Row {
                        name: String::new(),
                        kind: Some(Kind::Text),
                        text: String::new(),
                        on: false,
                        before: None,
                    });
                    dialog.focus = true;
                }
            });
        });
        if dialog.rows.is_empty() {
            muted(ui, "Named values for games and scripts that read the file.");
        }
        let mut deleted = None;
        ScrollArea::vertical().id_salt("properties").max_height(LIST_HEIGHT).show(ui, |ui| {
            let count = dialog.rows.len();
            for (index, row) in dialog.rows.iter_mut().enumerate() {
                let focus = index + 1 == count && std::mem::take(&mut dialog.focus);
                if self.property_row(ui, index, row, focus) {
                    deleted = Some(index);
                }
            }
        });
        if let Some(index) = deleted {
            dialog.rows.remove(index);
        }
        let properties = dialog.properties();
        // The message has a place of its own, so that nothing jumps while typing.
        if !dialog.rows.is_empty() {
            muted(ui, properties.as_ref().err().map_or(" ", String::as_str));
        }
        ui.add_space(8.0);

        if let Some(id) = &dialog.id {
            ui.horizontal(|ui| {
                muted(ui, "ID");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, icon::COPY, "Copy ID", "", true).clicked() {
                        ui.ctx().copy_text(id.clone());
                    }
                    ui.add(egui::Label::new(egui::RichText::new(id).monospace()).selectable(true));
                });
            });
            ui.add_space(8.0);
        }

        let command = ui.input(|i| i.modifiers.command);
        // In the text, it starts a new line.
        let enter = enter && (!writing || command);
        let (confirm, cancel) = dialog_buttons(ui, "Apply", enter);
        if confirm
            && let Ok(properties) = properties
        {
            let after = UserData { color: dialog.color, text: dialog.text.clone(), properties };
            self.project.doc.change_user_data(&dialog.layers, &dialog.before, &after);
            return true;
        }
        cancel
    }

    /// The colors that a layer can have, and none.
    fn label_colors(&self, ui: &mut Ui, color: &mut Option<Color>) {
        let mut choices = vec![(None, "No layer color".to_owned())];
        let named = LABEL_COLORS.iter().enumerate();
        choices.extend(named.map(|(index, color)| (Some(*color), format!("Layer color {}", index + 1))));
        // Any other can be chosen by drawing with it.
        let drawing = self.primary();
        for (other, label) in [(*color, "Current layer color"), (Some(drawing), "Drawing color")] {
            let seen = choices.iter().any(|(known, _)| *known == other);
            if !seen && other.is_some_and(|other| other[3] != 0) {
                choices.push((other, label.to_owned()));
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
                let name = egui::TextEdit::singleline(&mut row.name).char_limit(200).hint_text("Name");
                let name = ui.add_sized([NAME_WIDTH, ROW], name);
                let number = index + 1;
                name.widget_info(|| WidgetInfo::text_edit(true, "", &row.name, "Name"));
                named(ui, &name, format!("Name of property {number}"));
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
                    let label = format!("Value of property {number}");
                    if row.kind == Some(Kind::Bool) {
                        let (rect, mut response) = ui.allocate_exact_size(size, Sense::hover());
                        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                        let text = if row.on { "Yes" } else { "No" };
                        response |= inside.checkbox(&mut row.on, text);
                        if response.changed() {
                            row.before = None;
                        }
                        named(ui, &response, label);
                    } else {
                        let field = egui::TextEdit::singleline(&mut row.text).char_limit(MAX_TEXT).hint_text("Value");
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
                    response.on_hover_text("This is kept as it is. It can only be renamed or deleted.");
                }
                ui.add_space((end - ui.cursor().left()).max(0.0));
                icon_button(ui, icon::TRASH, &format!("Delete property {number}"), "", true).clicked()
            })
            .inner
        })
        .inner
    }
}

/// Gives a field a name for screen readers without showing it.
fn named(ui: &Ui, response: &egui::Response, label: String) {
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(label));
}

/// A color to choose for telling things apart. Returns whether it was.
pub(super) fn label_swatch(ui: &mut Ui, color: Option<Color>, selected: bool, label: &str) -> bool {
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
        let mut dialog = UserDataDialog::new(String::new(), vec![0], data);
        assert_eq!(dialog.properties(), Ok(properties));
        dialog.rows[1].name = "list ".into();
        assert!(dialog.properties().is_err());
        dialog.rows[1].name = " ".into();
        assert!(dialog.properties().is_err());
    }
}
