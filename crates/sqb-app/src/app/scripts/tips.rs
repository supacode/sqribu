//! Short texts that scripts show for a moment, without anybody having to answer.

use std::time::Duration;

use eframe::egui::{Align2, Area, Context, Id, Label, Order, vec2};
use mlua::{MultiValue, Value};

use super::{App, host};
use crate::theme::{self, GAP};

/// How long they stay, in seconds.
const USUAL: f64 = 2.0;
const SHORTEST: f64 = 0.5;
const LONGEST: f64 = 30.0;
const MOST_LETTERS: usize = 500;

pub(super) struct Tip {
    text: String,
    until: f64,
}

/// `app.tip(text, duration)`, or both in a table.
pub(super) fn tip(values: &MultiValue) -> mlua::Result<()> {
    if host::with(|app| Ok(app.scripts.headless))? {
        return Ok(());
    }
    let (text, seconds) = match values.front() {
        Some(Value::Table(options)) => (options.get("text")?, options.get("duration")?),
        Some(text) => (text.clone(), values.get(1).cloned().unwrap_or(Value::Nil)),
        None => (Value::Nil, Value::Nil),
    };
    let text = match text {
        Value::String(text) => text.to_string_lossy(),
        Value::Integer(_) | Value::Number(_) => text.to_string()?,
        _ if matches!(values.front(), Some(Value::Table(_))) => String::new(),
        _ => return Err(mlua::Error::runtime("app.tip text parameter must be a string")),
    };
    if text.is_empty() {
        return Err(mlua::Error::runtime("app.tip text cannot be empty"));
    }
    let seconds = match seconds {
        Value::Integer(seconds) => seconds as f64,
        Value::Number(seconds) if !seconds.is_nan() => seconds,
        _ => USUAL,
    };
    host::with(|app| {
        let until = app.ctx.input(|i| i.time) + seconds.clamp(SHORTEST, LONGEST);
        app.scripts.tip = Some(Tip { text: text.chars().take(MOST_LETTERS).collect(), until });
        app.ctx.request_repaint();
        Ok(())
    })
}

impl App {
    /// Shows the last one above the status line.
    pub(in crate::app) fn show_script_tip(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let Some(tip) = self.scripts.tip.take_if(|tip| tip.until > now) else {
            self.scripts.tip = None;
            return;
        };
        ctx.request_repaint_after(Duration::from_secs_f64(tip.until - now));
        let area = Area::new(Id::unique("script tip")).order(Order::Tooltip).interactable(false).pivot(Align2::CENTER_BOTTOM);
        let screen = ctx.content_rect();
        let bottom = screen.center_bottom() - vec2(0.0, theme::STATUS_HEIGHT + GAP);
        area.fixed_pos(bottom).show(ctx, |ui| {
            ui.set_max_width((screen.width() - 80.0).min(480.0));
            theme::floating(theme::CARD_RADIUS, 10).show(ui, |ui| ui.add(Label::new(tip.text.as_str()).wrap()));
        });
        self.scripts.tip = Some(tip);
    }
}
