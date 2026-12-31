//! The canvas of a dialog, which the script draws on itself. That only happens when it
//! asks for it, and when the size or the colors of the interface change.

use std::{cell::RefCell, rc::Rc};

use eframe::egui::{
    ColorImage, CursorIcon, Event as Input, EventFilter, Id, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, Response, Sense,
    TextureHandle, TextureOptions, Ui, Vec2, WidgetInfo, accesskit::Role, emath::GuiRounding as _, pos2,
};
use mlua::{AnyUserData, Lua, Table};

use super::{Fact, Facts, Kind, host, shared, show::Told};
use crate::{
    app::scripts::{context::Context, surface::Surface},
    theme,
};

pub(super) const EVENTS: [&str; 9] =
    ["onpaint", "onkeydown", "onkeyup", "onmousemove", "onmousedown", "onmouseup", "ondblclick", "onwheel", "ontouchmagnify"];

/// In seconds and points, for two clicks to belong together.
const DOUBLE_CLICK: (f64, f32) = (0.3, 6.0);

/// What was drawn, and which version of it is on the screen.
struct Picture {
    surface: Rc<RefCell<Surface>>,
    colors: &'static theme::Colors,
    texture: Option<(Option<u64>, TextureHandle)>,
}

pub(super) struct Canvas {
    /// In points.
    pub(super) size: Vec2,
    /// Whether it takes the height that is left.
    pub(super) grows: bool,
    /// The number that scripts have for the cursor.
    pub(super) cursor: i32,
    picture: Option<Picture>,
    /// Whether it has to be drawn again, and whether that goes on now.
    is_old: bool,
    is_painting: bool,
    /// The button that was pressed here, so that it follows the pointer.
    held: Option<PointerButton>,
    /// When and where the last click was, and with what.
    clicked: Option<(f64, Pos2, PointerButton)>,
    /// What was turned of the wheel without a whole step yet.
    turned: Vec2,
}

impl Canvas {
    pub(super) fn new(width: i32, height: i32, grows: bool) -> Self {
        let side = |units: i32| units.clamp(0, 4096) as f32;
        Self {
            size: Vec2::new(side(width), side(height)),
            grows,
            cursor: 1,
            picture: None,
            is_old: false,
            is_painting: false,
            held: None,
            clicked: None,
            turned: Vec2::ZERO,
        }
    }

    /// Makes the pixels anew if they do not fit any more, and shows what was drawn last.
    fn show_picture(&mut self, ui: &Ui, rect: Rect, told: &mut Told) {
        let scale = f64::from(ui.ctx().pixels_per_point());
        // More than that can't be shown at once.
        let most = (ui.input(|i| i.max_texture_side) as f64 / scale) as i32;
        let (width, height) = ((rect.width() as i32).min(most), (rect.height() as i32).min(most));
        let fits = |picture: &Picture| std::ptr::eq(picture.colors, theme::colors()) && picture.surface.borrow().fits(width, height, scale);
        if !self.picture.as_ref().is_some_and(fits) {
            // What it shows stays until there is something new.
            let texture = self.picture.take().and_then(|picture| picture.texture).map(|(_, texture)| (None, texture));
            let surface = Rc::new(RefCell::new(Surface::new(width, height, scale)));
            self.picture = Some(Picture { surface, colors: theme::colors(), texture });
            self.is_old = true;
            told.paints = true;
        }
        let Some(picture) = &mut self.picture else {
            return;
        };
        let surface = picture.surface.borrow();
        let is_shown = picture.texture.as_ref().is_some_and(|(version, _)| *version == Some(surface.version));
        if !self.is_old && !self.is_painting && !is_shown {
            let (width, height) = surface.size();
            let image = ColorImage::from_rgba_unmultiplied([width as usize, height as usize], surface.pixels().as_flattened());
            match &mut picture.texture {
                Some((version, texture)) => {
                    *version = Some(surface.version);
                    texture.set(image, TextureOptions::NEAREST);
                }
                None => {
                    let texture = ui.ctx().load_texture("script canvas", image, TextureOptions::NEAREST);
                    picture.texture = Some((Some(surface.version), texture));
                }
            }
        }
        if let Some((_, texture)) = &picture.texture {
            // While it changes its size, the old one stays as large as it was.
            let size = texture.resolution_vec2() / ui.ctx().pixels_per_point();
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            painter.image(texture.id(), Rect::from_min_size(rect.min, size), all, eframe::egui::Color32::WHITE);
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, id: Id, index: usize, name: &str, handles: &[&'static str], told: &mut Told) -> Response {
        let rect = ui.max_rect().round_to_pixels(ui.ctx().pixels_per_point());
        let takes_keys = handles.iter().any(|event| event.starts_with("onkey"));
        let sense = if takes_keys { Sense::click_and_drag() } else { Sense::CLICK | Sense::DRAG };
        let response = ui.interact(rect, id, sense);
        self.show_picture(ui, rect, told);
        response.widget_info(|| WidgetInfo::labeled(Role::Canvas, ui.is_enabled(), name));
        if !ui.is_enabled() {
            return response;
        }
        if response.contains_pointer() || self.held.is_some() {
            ui.set_cursor_icon(cursor_icon(self.cursor));
        }
        if takes_keys && response.has_focus() {
            let filter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
            told.key_canvas = Some((id, index));
        }
        self.follow_pointer(ui, &response, index, handles, told);
        response
    }

    fn follow_pointer(&mut self, ui: &Ui, response: &Response, index: usize, handles: &[&'static str], told: &mut Told) {
        let (events, now, mut modifiers, pointer, pressure) = ui.input(|i| {
            let pressures = i.events.iter().rev().find_map(|event| if let Input::Touch { force, .. } = event { *force } else { None });
            (i.events.clone(), i.time, i.modifiers, i.pointer.latest_pos(), pressures)
        });
        let is_over = response.contains_pointer();
        let has_space = ui.input(|i| i.key_down(eframe::egui::Key::Space));
        let corner = response.rect.min;
        let held_at_first = self.held;
        let mut tell = |name: &'static str, at: Pos2, button: Option<PointerButton>, modifiers: Modifiers, more: Facts| {
            if !handles.contains(&name) {
                return;
            }
            let mut facts = held_keys(modifiers, has_space);
            let place = (at - corner).floor();
            facts.extend([
                ("x", Fact::Whole(place.x as i64)),
                ("y", Fact::Whole(place.y as i64)),
                ("button", Fact::Whole(button_number(button))),
                ("pressure", Fact::Number(pressure.unwrap_or(0.0).into())),
            ]);
            facts.extend(more);
            told.event(index, name, facts);
        };
        let mut moved = None;
        for event in events {
            match event {
                Input::PointerMoved(at) => moved = Some(at),
                Input::PointerButton { pos, button, pressed: true, modifiers: held, .. } if is_over && response.rect.contains(pos) => {
                    modifiers = held;
                    if let Some(at) = moved.take() {
                        tell("onmousemove", at, self.held, modifiers, Vec::new());
                    }
                    self.held = Some(button);
                    if response.sense.is_focusable() {
                        response.request_focus();
                    }
                    let near = |(time, at, with): &(f64, Pos2, PointerButton)| {
                        now - time < DOUBLE_CLICK.0 && at.distance(pos) < DOUBLE_CLICK.1 && *with == button
                    };
                    // The third click starts anew.
                    self.clicked = match self.clicked.filter(near) {
                        Some(_) => {
                            tell("ondblclick", pos, Some(button), modifiers, Vec::new());
                            None
                        }
                        None => Some((now, pos, button)),
                    };
                    tell("onmousedown", pos, Some(button), modifiers, Vec::new());
                }
                Input::PointerButton { pos, button, pressed: false, modifiers: held, .. } if self.held.is_some() => {
                    modifiers = held;
                    if let Some(at) = moved.take() {
                        tell("onmousemove", at, self.held, modifiers, Vec::new());
                    }
                    self.held = None;
                    tell("onmouseup", pos, Some(button), modifiers, Vec::new());
                }
                Input::MouseWheel { unit, delta, modifiers: held, .. } if is_over => {
                    // Points become whole ones, and lines count one by one. Down is positive.
                    self.turned -= delta * if unit == MouseWheelUnit::Page { 10.0 } else { 1.0 };
                    let steps = Vec2::new(self.turned.x.trunc(), self.turned.y.trunc());
                    self.turned -= steps;
                    if steps != Vec2::ZERO {
                        let more = vec![("deltaX", Fact::Whole(steps.x as i64)), ("deltaY", Fact::Whole(steps.y as i64))];
                        tell("onwheel", pointer.unwrap_or(corner), None, held, more);
                    }
                }
                Input::Zoom(factor) if is_over => {
                    let more = vec![("magnification", Fact::Number(f64::from(factor) - 1.0))];
                    tell("ontouchmagnify", pointer.unwrap_or(corner), None, modifiers, more);
                }
                _ => {}
            }
        }
        if let Some(at) = moved.filter(|_| is_over || self.held.or(held_at_first).is_some()) {
            tell("onmousemove", at, self.held, modifiers, Vec::new());
        }
        if is_over && handles.contains(&"onwheel") {
            // Or what it is in would scroll as well.
            ui.input_mut(|i| i.smooth_scroll_delta = Vec2::ZERO);
        }
    }
}

/// What every event with the pointer or keys says about held keys.
pub(super) fn held_keys(modifiers: Modifiers, has_space: bool) -> Facts {
    vec![
        ("altKey", Fact::Yes(modifiers.alt)),
        ("metaKey", Fact::Yes(modifiers.mac_cmd)),
        ("ctrlKey", Fact::Yes(modifiers.ctrl)),
        ("shiftKey", Fact::Yes(modifiers.shift)),
        ("spaceKey", Fact::Yes(has_space)),
    ]
}

/// The numbers that scripts have for buttons.
pub(super) fn button_number(button: Option<PointerButton>) -> i64 {
    match button {
        None => 0,
        Some(PointerButton::Primary) => 1,
        Some(PointerButton::Secondary) => 2,
        Some(PointerButton::Middle) => 3,
        Some(PointerButton::Extra1) => 4,
        Some(PointerButton::Extra2) => 5,
    }
}

fn cursor_icon(number: i32) -> CursorIcon {
    match number {
        0 => CursorIcon::None,
        2 => CursorIcon::Copy,
        3 => CursorIcon::Crosshair,
        4 => CursorIcon::NotAllowed,
        5 => CursorIcon::PointingHand,
        6 => CursorIcon::Grab,
        7 => CursorIcon::Move,
        8 => CursorIcon::ResizeVertical,
        9 => CursorIcon::ResizeHorizontal,
        10 => CursorIcon::ResizeNorth,
        11 => CursorIcon::ResizeNorthEast,
        12 => CursorIcon::ResizeEast,
        13 => CursorIcon::ResizeSouthEast,
        14 => CursorIcon::ResizeSouth,
        15 => CursorIcon::ResizeSouthWest,
        16 => CursorIcon::ResizeWest,
        17 => CursorIcon::ResizeNorthWest,
        _ => CursorIcon::Default,
    }
}

/// Does something with a canvas, if it is one.
fn with<R>(dialog: &AnyUserData, index: usize, use_it: impl FnOnce(&mut Canvas) -> Option<R>) -> mlua::Result<Option<R>> {
    let window = shared(dialog)?;
    let mut window = window.borrow_mut();
    Ok(match window.widgets.get_mut(index).map(|widget| &mut widget.kind) {
        Some(Kind::Canvas(canvas)) => use_it(canvas),
        _ => None,
    })
}

pub(super) fn install(lua: &Lua, host: &Table) -> mlua::Result<()> {
    let canvases = |_: &Lua, (dialog, all): (AnyUserData, bool)| {
        let window = shared(&dialog)?;
        let window = window.borrow();
        let wanted = |kind: &Kind| matches!(kind, Kind::Canvas(canvas) if canvas.picture.is_some() && (all || canvas.is_old));
        Ok(window.widgets.iter().enumerate().filter(|(_, widget)| wanted(&widget.kind)).map(|(index, _)| index).collect::<Vec<_>>())
    };
    host.set("canvases", lua.create_function(canvases)?)?;
    host.set("start_painting", lua.create_function(|_, (dialog, index): (AnyUserData, usize)| {
        with(&dialog, index, |canvas| {
            let picture = canvas.picture.as_ref().filter(|_| !canvas.is_painting)?;
            (canvas.is_painting, canvas.is_old) = (true, false);
            picture.surface.borrow_mut().clear(theme::colors().panel.to_array());
            Some(Context::new(&picture.surface))
        })
    })?)?;
    host.set("end_painting", lua.create_function(|_, (dialog, index): (AnyUserData, usize)| {
        with(&dialog, index, |canvas| {
            canvas.is_painting = false;
            Some(())
        })?;
        host::with(|app| {
            app.ctx.request_repaint();
            Ok(())
        })
    })?)
}
