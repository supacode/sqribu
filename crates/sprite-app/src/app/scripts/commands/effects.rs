//! The commands that are effects.

use sprite_core::{Adjustment, Channels, Curve, Directions, Effect, HueModel, MAX_DESPECKLE, Matrix, TRANSPARENT, Tiled};

use super::{App, Command, EffectKind, Given, Params};

/// Numbers that scripts have for channels.
const RED: i32 = 1;
const GREEN: i32 = 2;
const BLUE: i32 = 4;
const ALPHA: i32 = 8;
const GRAY: i32 = 16;
const INDEX: i32 = 32;

/// Which channels to change: the numbers together, or a text such as `rgba`.
fn channels(params: &Params, usual: Channels) -> Channels {
    let bits = match params.get("channels") {
        Some(Given::Text(text)) => {
            let bit = |letter| match letter {
                'r' => RED,
                'g' => GREEN,
                'b' => BLUE,
                'a' => ALPHA,
                _ => 0,
            };
            text.chars().map(bit).fold(0, |all, bit| all | bit)
        }
        Some(given) => given.number().map_or(0, |bits| bits as i32),
        None => return usual,
    };
    let has = |bit: i32| bits & (bit | if bit == ALPHA { 0 } else { GRAY | INDEX }) != 0;
    match [has(RED), has(GREEN), has(BLUE), has(ALPHA)] {
        [false, false, false, false] => usual,
        found => found,
    }
}

fn tiled(app: &App, params: &Params) -> Tiled {
    match params.choice("tiledMode", &["none", "x", "y", "both"]) {
        Some(mode) => Tiled { x: mode & 1 != 0, y: mode & 2 != 0 },
        None => app.project.doc.tiled(),
    }
}

/// Does it, or opens the dialog for it.
fn run(app: &mut App, params: &Params, kind: EffectKind, effect: Effect, channels: Channels) -> bool {
    let doc = &app.project.doc;
    // With a selection, only that is meant.
    let colors = matches!(
        kind,
        EffectKind::Invert | EffectKind::BrightnessContrast | EffectKind::HueSaturation | EffectKind::Curve
    );
    let palette = colors && doc.selection().is_none() && doc.sprite().is_indexed();
    let cels = app.selected_cels();
    if !palette && !doc.can_adjust(Some(&cels)) {
        return false;
    }
    app.project.playback = None;
    if params.asks() {
        app.open_effect(kind, effect, channels, palette);
        return true;
    }
    let tiled = tiled(app, params);
    app.project.doc.adjust(&Adjustment { effect, channels, cels: Some(cels), palette, tiled });
    true
}

const ALL: Channels = [true; 4];
const NOT_ALPHA: Channels = [true, true, true, false];

fn percent(params: &Params, name: &str) -> i32 {
    params.whole(name).unwrap_or(0).clamp(-100, 100)
}

pub(super) fn brightness_contrast(app: &mut App, params: &Params) -> bool {
    let effect = Effect::BrightnessContrast {
        brightness: percent(params, "brightness"),
        contrast: percent(params, "contrast"),
    };
    let channels = channels(params, NOT_ALPHA);
    run(app, params, EffectKind::BrightnessContrast, effect, channels)
}

pub(super) fn invert(app: &mut App, params: &Params) -> bool {
    let channels = channels(params, NOT_ALPHA);
    run(app, params, EffectKind::Invert, Effect::Invert, channels)
}

pub(super) fn hue_saturation(app: &mut App, params: &Params) -> bool {
    const MODES: [&str; 6] = ["hsv", "hsl", "hsv_mul", "hsl_mul", "hsv_add", "hsl_add"];
    // By number they come in another order.
    let mode = match params.get("mode") {
        Some(Given::Number(number)) => ["hsv_mul", "hsl_mul", "hsv_add", "hsl_add"].get(*number as usize).copied(),
        _ => params.choice("mode", &MODES).map(|mode| MODES[mode]),
    }
    .unwrap_or("hsl");
    let is_hsv = mode.starts_with("hsv");
    let names = if is_hsv { ["value", "lightness"] } else { ["lightness", "value"] };
    let light = names[usize::from(!params.has(names[0]))];
    let effect = Effect::HueSaturation {
        model: if is_hsv { HueModel::Hsv } else { HueModel::Hsl },
        adds: mode.ends_with("add"),
        hue: params.whole("hue").unwrap_or(0).clamp(-360, 360),
        saturation: percent(params, "saturation"),
        lightness: percent(params, light),
        alpha: percent(params, "alpha"),
    };
    let channels = channels(params, ALL);
    run(app, params, EffectKind::HueSaturation, effect, channels)
}

/// Points as a table of them, or as numbers in a text such as `0,0,255,255`.
fn points(given: &Given) -> Vec<(u8, u8)> {
    let byte = |number: f64| number.clamp(0.0, 255.0) as u8;
    match given {
        Given::Text(text) => {
            let numbers: Vec<f64> = text.split(',').filter_map(|number| number.trim().parse().ok()).collect();
            numbers.as_chunks().0.iter().map(|[x, y]| (byte(*x), byte(*y))).collect()
        }
        Given::Table(parts) => {
            let point = |given: &Given| match given {
                Given::Point(point) => Some((byte(point.x.into()), byte(point.y.into()))),
                other => other.numbers([&["x"], &["y"]]).map(|[x, y]| (byte(x.into()), byte(y.into()))),
            };
            parts.iter().filter_map(|(_, given)| point(given)).collect()
        }
        _ => Vec::new(),
    }
}

pub(super) fn curve(app: &mut App, params: &Params) -> bool {
    let curve = Curve::through(&params.get("curve").map(points).unwrap_or_default());
    let channels = channels(params, NOT_ALPHA);
    run(app, params, EffectKind::Curve, Effect::Curve(curve), channels)
}

pub(super) fn despeckle(app: &mut App, params: &Params) -> bool {
    let side = |name| params.whole(name).unwrap_or(3).clamp(1, i32::from(MAX_DESPECKLE)) as u8;
    let effect = Effect::Despeckle { width: side("width"), height: side("height") };
    let channels = channels(params, NOT_ALPHA);
    run(app, params, EffectKind::Despeckle, effect, channels)
}

pub(super) fn outline(app: &mut App, params: &Params) -> bool {
    const SHAPES: [&str; 5] = ["none", "circle", "square", "horizontal", "vertical"];
    const NUMBERS: [i32; 5] = [0, 0o252, 0o757, 0o050, 0o202];
    let bits = match params.get("matrix") {
        Some(Given::Number(bits)) => *bits as i32,
        _ => NUMBERS[params.choice("matrix", &SHAPES).unwrap_or(1)],
    };
    // The first direction has the highest bit.
    let directions: Directions = std::array::from_fn(|place| place != 4 && bits & (1 << (8 - place)) != 0);
    let is_solid = {
        let doc = &app.project.doc;
        doc.sprite().is_background(doc.active_layer())
    };
    let effect = Effect::Outline {
        color: params.ink("color").unwrap_or(app.primary).color,
        background: match params.ink("bgColor") {
            Some(ink) => ink.color,
            None if is_solid => app.secondary.color,
            None => TRANSPARENT,
        },
        inside: params.choice("place", &["outside", "inside"]) == Some(1),
        directions,
    };
    let channels = channels(params, ALL);
    run(app, params, EffectKind::Outline, effect, channels)
}

pub(super) fn replace_color(app: &mut App, params: &Params) -> bool {
    let effect = Effect::Replace {
        from: params.ink("from").unwrap_or(app.primary).color,
        to: params.ink("to").unwrap_or(app.secondary).color,
        tolerance: params.whole("tolerance").unwrap_or(0).clamp(0, 255) as u8,
    };
    let channels = channels(params, ALL);
    run(app, params, EffectKind::ReplaceColor, effect, channels)
}

pub(super) fn matrix(app: &mut App, params: &Params) -> bool {
    let name = params.text("fromResource").unwrap_or_default();
    let Some((matrix, usual)) = Matrix::by_name(&name) else {
        if !name.is_empty() {
            app.message(format!("There is no matrix called “{name}”."));
        }
        return name.is_empty() && params.asks() && app.try_command(Command::Effect(EffectKind::Matrix));
    };
    let channels = channels(params, usual);
    run(app, params, EffectKind::Matrix, Effect::Matrix(matrix), channels)
}
