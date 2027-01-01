//! Tools for scripts, and drawing with them.

use std::sync::Arc;

use mlua::{FromLua, Lua, MetaMethod, UserData, UserDataFields, UserDataMethods, Value};
use sqb_core::{
    Combine, Dab, Document, Figure, FillOptions, Gradient, Ink, IsometricBox, PickSource, Pixel, Selection, Shape, TRANSPARENT, Tile,
    TilesetMode, perfect_path,
};

use super::{
    super::{App, Tool, freehand::Freehand, inks::Kind, isometric::{BoxSettings, draw_box}},
    app_parts::unpacked,
    brushes::Brush,
    color::Color,
    commands,
    geometry::{Point, whole},
    host,
    parts::{LayerRef, SpriteRef, is_same},
    pictures::property,
};

/// By the names that scripts have for them.
const TOOLS: [(&str, Tool); 27] = [
    ("pencil", Tool::Pencil),
    ("spray", Tool::Spray),
    ("eraser", Tool::Eraser),
    ("eyedropper", Tool::Eyedropper),
    ("zoom", Tool::Zoom),
    ("hand", Tool::Hand),
    ("move", Tool::Move),
    ("slice", Tool::Slice),
    ("paint_bucket", Tool::Fill),
    ("gradient", Tool::Gradient),
    ("line", Tool::Line),
    ("curve", Tool::Curve),
    ("rectangle", Tool::Rectangle),
    ("filled_rectangle", Tool::FilledRectangle),
    ("isometric_box", Tool::IsometricBox),
    ("ellipse", Tool::Ellipse),
    ("filled_ellipse", Tool::FilledEllipse),
    ("contour", Tool::Contour),
    ("polygon", Tool::Polygon),
    ("blur", Tool::Blur),
    ("jumble", Tool::Jumble),
    ("rectangular_marquee", Tool::Marquee),
    ("elliptical_marquee", Tool::EllipseMarquee),
    ("lasso", Tool::Lasso),
    ("polygonal_lasso", Tool::PolygonLasso),
    ("magic_wand", Tool::Wand),
    ("text", Tool::Text),
];

/// How far from the corner of the sprite a tool may go. It takes too long to draw
/// even further.
const FARTHEST: i32 = 1 << 18;

fn wrong(text: impl Into<String>) -> mlua::Error {
    mlua::Error::runtime(text.into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ToolRef(pub(super) Tool);

impl ToolRef {
    pub(super) fn name(self) -> &'static str {
        TOOLS.iter().find(|(_, tool)| *tool == self.0).map_or("", |(name, _)| name)
    }

    /// From a tool or its name.
    pub(super) fn of(value: &Value) -> Option<Self> {
        match value {
            Value::UserData(data) => data.borrow::<Self>().ok().map(|tool| *tool),
            Value::String(name) => {
                let name = name.to_str().ok()?;
                TOOLS.iter().find(|(other, _)| name == *other).map(|(_, tool)| Self(*tool))
            }
            _ => None,
        }
    }
}

impl UserData for ToolRef {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_meta_field("__name", "Tool");
        fields.add_field_method_get("id", |_, this| Ok(this.name()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        super::lenient(methods);
        methods.add_meta_method(MetaMethod::Eq, |_, this, other: Value| Ok(is_same(this, &other)));
    }
}

/// Where to draw. Nothing is what is active.
#[derive(Clone, Copy, Default)]
struct Place {
    layer: Option<LayerRef>,
    /// Counted from 0.
    frame: Option<i32>,
}

/// What `app.useTool` was told.
struct Use {
    place: Place,
    secondary: bool,
    tool: Tool,
    ink: Kind,
    places_tiles: Option<bool>,
    tileset_mode: Option<TilesetMode>,
    /// The color of the left button and of the right one.
    colors: [super::super::Ink; 2],
    /// The same for whole tiles.
    tiles: [Tile; 2],
    brush: Brush,
    opacity: u8,
    tolerance: u8,
    connected: bool,
    freehand: Freehand,
    how: Combine,
    points: Vec<(i32, i32)>,
}

/// The layer that a script means with one, and the layer and frame of a cel.
fn layer_of(value: &Value) -> Option<LayerRef> {
    value.as_userdata().and_then(|data| data.borrow::<LayerRef>().ok().map(|layer| *layer))
}

/// A frame by its number or by itself, counted from 0.
fn frame_of(value: &Value) -> mlua::Result<Option<i32>> {
    let number = match whole(value) {
        None => whole(&property(value, "frameNumber")?),
        number => number,
    };
    Ok(number.map(|number| number.saturating_sub(1)))
}

impl Use {
    fn of(options: &Value, lua: &Lua) -> mlua::Result<Self> {
        let Value::Table(options) = options else {
            return Err(wrong("app.useTool() must be called with a table as its first argument"));
        };
        let get = |name: &str| options.get::<Value>(name);
        let number = |name: &str| Ok::<_, mlua::Error>(whole(&get(name)?));
        let mut place = Place { layer: layer_of(&get("layer")?), frame: frame_of(&get("frame")?)? };
        let cel = get("cel")?;
        if !cel.is_nil() {
            place = Place { layer: layer_of(&property(&cel, "layer")?).or(place.layer), frame: frame_of(&cel)?.or(place.frame) };
        }
        if place.layer.is_none() && host::with(|app| Ok(SpriteRef::active(app).is_none()))? {
            return Err(wrong("there is no active document to draw with the tool"));
        }
        const RIGHT: i32 = 2;
        let secondary = number("button")? == Some(RIGHT);
        let tool = match get("tool")? {
            Value::Nil => host::with(|app| Ok(app.tool))?,
            tool => ToolRef::of(&tool).ok_or_else(|| wrong("invalid tool specified in app.useTool() function"))?.0,
        };
        let ink = match get("ink")? {
            Value::String(name) => match &*name.to_string_lossy() {
                "alpha-compositing" => Kind::Compose,
                "copy-color" => Kind::Copy,
                "lock-alpha" => Kind::LockAlpha,
                "shading" => Kind::Shade,
                _ => Kind::Simple,
            },
            ink => match whole(&ink) {
                Some(1) => Kind::Compose,
                Some(2) => Kind::Copy,
                Some(3) => Kind::LockAlpha,
                Some(4) => Kind::Shade,
                _ => Kind::Simple,
            },
        };
        let mut colors = host::with(|app| Ok([app.primary, app.secondary]))?;
        let mut tiles = host::with(|app| Ok([app.project.tile, app.scripts.other_tile]))?;
        for (place, name) in ["color", "bgColor"].into_iter().enumerate() {
            let color = get(name)?;
            if !color.is_nil() {
                let is_number = matches!(color, Value::Integer(_) | Value::Number(_));
                let number = if is_number { Some(color.clone()) } else { None };
                let color = Color::from_lua(color, lua)?;
                // It can also say which tile to draw with.
                tiles[place] = match (number, color) {
                    (Some(number), _) => unpacked(&number),
                    (None, Color::Tile(number)) => unpacked(&Value::Integer(number.into())),
                    (None, Color::Index(index)) => Tile { index: u16::try_from(index).unwrap_or(0), ..Tile::EMPTY },
                    _ => tiles[place],
                };
                colors[place] = commands::ink(color)?;
            }
        }
        let brush = match get("brush")? {
            Value::Nil => super::brushes::active()?,
            brush => Brush::of(&brush, lua)?,
        };
        let amount = |name: &str, usual: u8| Ok::<_, mlua::Error>(number(name)?.map_or(usual, |number| number.clamp(0, 255) as u8));
        let how = match number("selection")? {
            Some(1) => Combine::Add,
            Some(2) => Combine::Subtract,
            Some(3) => Combine::Intersect,
            Some(_) => Combine::Replace,
            None => host::with(|app| Ok(app.combine))?,
        };
        let connected = match get("contiguous")? {
            Value::Nil => true,
            Value::Boolean(connected) => connected,
            _ => true,
        };
        let mut points = Vec::new();
        if let Value::Table(list) = get("points")? {
            for point in list.pairs::<Value, Point>() {
                let Point { x, y } = point?.1;
                if x.saturating_abs().max(y.saturating_abs()) > FARTHEST {
                    return Err(wrong(format!("{x}, {y} is too far away to draw there.")));
                }
                points.push((x, y));
            }
        }
        if points.is_empty() {
            return Err(wrong("no 'points' specified in app.useTool() function"));
        }
        Ok(Self {
            place,
            secondary,
            tool,
            ink,
            places_tiles: number("tilemapMode")?.map(|mode| mode == 1),
            tileset_mode: number("tilesetMode")?.map(|mode| match mode {
                0 => TilesetMode::Edit,
                2 => TilesetMode::Add,
                _ => TilesetMode::Automatic,
            }),
            colors,
            tiles,
            brush,
            opacity: amount("opacity", 255)?,
            tolerance: amount("tolerance", 0)?,
            connected,
            freehand: match number("freehandAlgorithm")? {
                Some(1) => Freehand::PixelPerfect,
                Some(2) => Freehand::Dots,
                _ => Freehand::Connected,
            },
            how,
            points,
        })
    }
}

/// What drawing goes by that is a setting of the app.
struct Settings {
    fill: FillOptions,
    gradient: Gradient,
    radius: i32,
    boxes: BoxSettings,
    box_slope: (i32, i32),
    shade: Vec<sqb_core::Color>,
    spray: Vec<(i32, i32)>,
}

/// The pixel for a color on the active layer.
fn pixel_of(doc: &Document, ink: super::super::Ink) -> Pixel {
    let sprite = doc.sprite();
    let entry = ink.index.and_then(|index| sprite.palette().get(index).copied());
    let color = match ink.index {
        Some(index) if sprite.is_transparent_index(index) => match entry {
            // The background has no holes.
            Some([r, g, b, _]) if sprite.is_background(doc.active_layer()) => [r, g, b, 255],
            _ => TRANSPARENT,
        },
        _ => entry.unwrap_or(ink.color),
    };
    doc.pixel_for(color, ink.index)
}

impl App {
    /// Draws with a tool as if the pointer had gone from point to point, without any
    /// change to the tools of the user. Picking a color returns it.
    fn use_tool(&mut self, by: &Use) -> mlua::Result<Option<super::super::Ink>> {
        self.settle_for_scripts();
        let id = by.place.layer.map_or(self.project.id(), |layer| layer.sprite.0);
        let mut fill = match by.tool {
            Tool::Gradient => self.gradient.fill,
            _ => self.fill,
        };
        if by.tool == Tool::Wand {
            fill = self.scripts.preferences.wand;
        }
        if !self.scripts.preferences.always_stops(by.tool) {
            fill = self.stopping(&fill);
        }
        fill = FillOptions { tolerance: by.tolerance, connected: by.connected, ..fill };
        let mut spray = Vec::new();
        if by.tool == Tool::Spray {
            self.spray.start();
            let from = std::iter::once(&by.points[0]).chain(&by.points);
            for (from, to) in from.zip(&by.points) {
                spray.extend(self.spray.drops(*from, *to));
            }
        }
        let settings = Settings {
            fill,
            gradient: Gradient { kind: self.gradient.kind, dither: self.gradient.dither, pixels: [TRANSPARENT; 2] },
            radius: self.corner_radius,
            boxes: self.boxes,
            box_slope: self.box_slope(),
            shade: self.ink.shade.clone(),
            spray,
        };
        let tileset_mode = self.tileset_mode;
        let project = self.project_with(id).ok_or_else(|| wrong("This sprite is gone."))?;
        let doc = &mut project.doc;
        doc.commit();
        let layer = by.place.layer.map_or(Ok(doc.active_layer()), |layer| layer.find(doc))?;
        let frame = by.place.frame.map_or(Some(doc.active_frame()), |frame| usize::try_from(frame).ok());
        let is_artwork = doc.sprite().layers()[layer].is_artwork() || by.tool.selects() || by.tool == Tool::Eyedropper;
        let Some(frame) = frame.filter(|frame| is_artwork && *frame < doc.sprite().frames().len()) else {
            return Err(wrong("cannot draw in the active site"));
        };
        doc.select_layer(layer);
        doc.select_frame(frame);
        if by.tool == Tool::Eyedropper {
            let at = (f64::from(by.points[0].0), f64::from(by.points[0].1));
            let found = doc.sprite().find_color(PickSource::AllLayers, doc.active_layer(), doc.active_frame(), at);
            let (color, index) = found.unwrap_or((TRANSPARENT, None));
            let ink = super::super::Ink { color, index };
            *(if by.secondary { &mut self.secondary } else { &mut self.primary }) = ink;
            return Ok(Some(ink));
        }
        let places_tiles = doc.places_tiles();
        if let Some(tiles) = by.places_tiles.filter(|tiles| *tiles != places_tiles && doc.active_tileset().is_some()) {
            doc.set_tile_mode(tiles);
        }
        doc.set_tileset_mode(by.tileset_mode.unwrap_or(tileset_mode));
        doc.set_draws_anywhere(true);
        doc.set_step_name(by.tool.name());
        let before = doc.revision();
        draw(doc, by, &settings);
        doc.commit();
        if doc.revision() != before && !by.tool.selects() {
            doc.trim_cel_box(layer, frame);
        }
        doc.set_step_name("");
        doc.set_draws_anywhere(false);
        doc.set_image_brush(None);
        doc.set_ink(Ink::Copy);
        if doc.places_tiles() != places_tiles {
            doc.set_tile_mode(places_tiles);
        }
        self.settle_for_scripts();
        self.prepare_brush(None);
        Ok(None)
    }
}

/// How drawing goes together with what is there.
fn ink_of(doc: &Document, by: &Use, main: Pixel, shade: &[sqb_core::Color]) -> Ink {
    let opacity = by.opacity;
    match (by.tool, by.ink) {
        (Tool::Blur, _) => Ink::Blur { strength: opacity },
        (Tool::Jumble, _) => Ink::Jumble { strength: opacity },
        (Tool::Eraser, _) if by.secondary && !doc.places_tiles() => Ink::Replace { color: doc.sprite().resolve(main) },
        (Tool::Eraser, _) => Ink::Copy,
        // Without a picture, the opacity only matters to those that are about it.
        (_, Kind::Simple) if by.brush.has_picture() && opacity < 255 => Ink::Compose { opacity },
        (_, Kind::Simple) => Ink::Simple,
        // This keeps the palette entry.
        (_, Kind::Compose) if opacity == 255 && !by.brush.has_picture() && doc.sprite().resolve(main)[3] == 255 => Ink::Simple,
        (_, Kind::Compose) => Ink::Compose { opacity },
        (_, Kind::Copy) => Ink::Copy,
        (_, Kind::LockAlpha) => Ink::LockAlpha { opacity },
        (Tool::Gradient, Kind::Shade) => Ink::Simple,
        (_, Kind::Shade) => {
            let sprite = doc.sprite();
            let palette = || {
                let colors = sprite.palette().iter().enumerate();
                colors.filter(|(i, _)| !sprite.is_transparent_index(*i)).map(|(_, color)| *color).collect::<Vec<_>>()
            };
            let colors = if shade.len() > 1 { shade.to_vec() } else { palette() };
            Ink::Shade { colors: Arc::from(colors), back: !by.secondary }
        }
    }
}

fn draw(doc: &mut Document, by: &Use, settings: &Settings) {
    let tiles = doc.places_tiles();
    let on_background = doc.sprite().is_background(doc.active_layer());
    let tile = |tile: Tile| {
        let count = doc.active_tileset().map_or(0, |tileset| doc.sprite().tilesets()[tileset].tiles().len());
        if (1..count).contains(&usize::from(tile.index)) { tile.to_pixel() } else { TRANSPARENT }
    };
    let pixels = match tiles {
        true => by.tiles.map(tile),
        false => by.colors.map(|color| pixel_of(doc, color)),
    };
    let mut pixel = pixels[usize::from(by.secondary)];
    if by.tool == Tool::Eraser && !by.secondary {
        pixel = if on_background && !tiles { pixels[1] } else { TRANSPARENT };
    }
    doc.set_background_color(doc.sprite().resolve(if tiles { TRANSPARENT } else { pixels[1] }));
    doc.set_ink(ink_of(doc, by, pixels[0], &settings.shade));
    doc.set_brush(by.brush.kind.shape());
    doc.set_brush_angle(by.brush.angle.rem_euclid(360));
    let own_colors = !by.secondary && by.tool != Tool::Eraser && !by.tool.mixes();
    let paints = !by.tool.selects() && by.tool != Tool::Gradient;
    let picture = by.brush.image_brush(doc.sprite(), on_background, own_colors).filter(|_| paints);
    let fills = by.tool.is_filled() || (by.tool == Tool::IsometricBox && settings.boxes.filled) || matches!(by.tool, Tool::Contour | Tool::Polygon | Tool::Fill);
    doc.set_image_brush(picture.or_else(|| by.brush.line_brush().filter(|_| paints && !fills && !tiles)));

    // Points are on pixels, also for whole tiles.
    let (width, height) = doc.cell_size();
    let points: Vec<_> = by.points.iter().map(|at| (at.0.div_euclid(width), at.1.div_euclid(height))).collect();
    let placed: Vec<_> = points.iter().map(|at| if tiles { *at } else { by.brush.place(*at) }).collect();
    let size = if tiles { 1 } else { by.brush.drawn_size() };
    let (first, last) = (points[0], points[points.len() - 1]);
    let ends = (placed[0], placed[placed.len() - 1]);
    if by.tool.selects() {
        let new = match by.tool {
            Tool::EllipseMarquee => doc.ellipse(first, last),
            Tool::Lasso | Tool::PolygonLasso => doc.polygon(&points),
            Tool::Wand => doc.similar_by(first, &settings.fill),
            _ => doc.rectangle(first, last),
        };
        return doc.select(Selection::combine(doc.selection().map(Arc::as_ref), new, by.how));
    }
    match by.tool {
        Tool::Pencil | Tool::Eraser | Tool::Blur | Tool::Jumble => {
            let dab = |at| Dab { at, size: size as f32, angle: by.brush.angle.rem_euclid(360) as f32, mix: 0.0 };
            let mut from = ends.0;
            for at in placed {
                if by.freehand == Freehand::Dots {
                    from = at;
                }
                doc.stroke(dab(from), dab(at), &pixel.into(), by.freehand == Freehand::PixelPerfect);
                from = at;
            }
        }
        Tool::Spray => {
            for (x, y) in &settings.spray {
                let at = (x.div_euclid(width), y.div_euclid(height));
                let at = if tiles { at } else { by.brush.place(at) };
                doc.stamp(at.0, at.1, size, pixel);
            }
        }
        Tool::Line => doc.line(ends.0, ends.1, size, pixel),
        Tool::Curve => doc.draw_curve(&placed, size, pixel),
        Tool::Rectangle | Tool::FilledRectangle | Tool::Ellipse | Tool::FilledEllipse => {
            let filled = by.tool.is_filled();
            let (from, to) = if filled { (first, last) } else { ends };
            let shape = by.tool.shape().unwrap_or(Shape::Rectangle);
            let radius = if shape == Shape::Rectangle { settings.radius } else { 0 };
            doc.draw_figure(&Figure { radius, ..Figure::new(shape, from, to) }, size, filled, pixel);
        }
        Tool::IsometricBox => {
            let BoxSettings { filled, height } = settings.boxes;
            let shape = IsometricBox { from: first, to: last, height, slope: settings.box_slope };
            draw_box(doc, &shape, size, filled, pixel);
        }
        Tool::Contour | Tool::Polygon => {
            let perfect = by.tool == Tool::Contour && by.freehand == Freehand::PixelPerfect;
            let corners = if perfect { perfect_path(&points) } else { points };
            doc.draw_polygon(&corners, size, true, pixel);
        }
        Tool::Fill => doc.fill_similar(first, pixel, &settings.fill),
        Tool::Gradient => {
            if let Some(area) = doc.gradient_area(first, &settings.fill) {
                let pixels = if by.secondary { [pixels[1], pixels[0]] } else { pixels };
                doc.draw_gradient(&area, last, &Gradient { pixels, ..settings.gradient });
            }
        }
        // These are about the view, or need the pointer.
        _ => {}
    }
}

/// Draws what `app.useTool` was told. Returns the color that was picked, if that is
/// what the tool does.
pub(super) fn use_tool(options: &Value, lua: &Lua) -> mlua::Result<Option<Color>> {
    let by = Use::of(options, lua)?;
    let picked = host::with(|app| app.use_tool(&by))?;
    Ok(picked.map(|ink| ink.index.map_or(Color::Rgb(ink.color), Color::Index)))
}

#[cfg(test)]
mod tests {
    use eframe::egui::Context;
    use sqb_core::{Color, Sprite};

    use super::{super::{pictures::stand_in, tests::run}, *};

    const RED: Color = [255, 0, 0, 255];
    const GREEN: Color = [0, 255, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    /// An app with an empty sprite, where scripts have some colors and images.
    fn app(width: u32, height: u32) -> App {
        let mut app = App::new(&Context::default());
        app.scripts.headless = true;
        let lua = app.scripts.lua().unwrap();
        stand_in::install(&lua).unwrap();
        app.add_project(Sprite::new(width, height), None, None);
        run(&mut app, "r, g, b = Color(255, 0, 0), Color(0, 255, 0), Color(0, 0, 255)");
        app
    }

    /// The rows of the active cel, with letters for its colors.
    fn rows(app: &App) -> Vec<String> {
        let doc = app.document();
        let letter = |color| match color {
            TRANSPARENT => '.',
            RED => 'r',
            GREEN => 'g',
            BLUE => 'b',
            _ => '?',
        };
        let cel = doc.active_cel();
        let all: Vec<char> = cel.pixels().iter().map(|pixel| letter(doc.sprite().resolve(*pixel))).collect();
        all.chunks(cel.width() as usize).map(|row| row.iter().collect()).collect()
    }

    /// What is there after a script that has to go well. It is all undone again.
    fn drawn(app: &mut App, source: &str) -> Vec<String> {
        let steps = app.document().current_step();
        let text = run(app, source);
        assert_eq!(text, "", "{source}");
        let rows = rows(app);
        while app.document().current_step() > steps {
            app.project.doc.undo();
        }
        rows
    }

    #[test]
    fn tools_have_names() {
        let mut app = app(2, 2);
        let text = run(&mut app, "local usual = app.tool print(usual.id, app.activeTool == usual, usual.other)
            app.tool = 'line' print(app.tool.id, app.tool == usual) app.tool = 'nothing' app.activeTool = usual print(app.tool.id)
            print(pcall(app.useTool)) print(pcall(app.useTool, {tool='saw', points={Point(0, 0)}})) print(pcall(app.useTool, {}))
            print(pcall(app.useTool, {points={Point(1 << 30, 0)}}))");
        assert_eq!(text, "pencil\ttrue\tnil\nline\tfalse\npencil
false\ttest:3: app.useTool() must be called with a table as its first argument
false\ttest:3: invalid tool specified in app.useTool() function
false\ttest:3: no 'points' specified in app.useTool() function
false\ttest:4: 1073741824, 0 is too far away to draw there.");
        for (name, tool) in TOOLS {
            assert_eq!(run(&mut app, &format!("app.tool = '{name}' print(app.tool.id)")), name);
            assert_eq!(app.tool, tool);
        }
    }

    #[test]
    fn drawing_leaves_the_tools_of_the_user_alone() {
        let mut app = app(4, 4);
        app.tool = Tool::Wand;
        app.brush_size = 7;
        let (primary, ink) = (app.primary.color, app.ink.kind);
        let row = drawn(&mut app, "app.useTool{ tool='pencil', color=r, brush=1, ink=1, opacity=255, points={ Point(0, 0), Point(3, 0) } }");
        assert_eq!(row, ["rrrr", "....", "....", "...."]);
        assert_eq!((app.tool, app.brush_size, app.primary.color), (Tool::Wand, 7, primary));
        assert!(app.ink.kind == ink && app.document().current_step() == 0);
        // One step with the name of the tool.
        run(&mut app, "app.useTool{ tool='rectangle', color=r, brush=1, points={ {0, 0}, {3, 2} } }");
        assert_eq!(rows(&app), ["rrrr", "r..r", "rrrr", "...."]);
        assert_eq!(app.document().steps().last().unwrap(), "Rectangle");
    }

    #[test]
    fn isometric_boxes() {
        let mut app = app(8, 6);
        app.boxes.height = 2;
        let mut draw = || drawn(&mut app, "app.useTool{ tool='isometric_box', brush=1, color=r, points={ Point(0, 4), Point(8, 4) } }");
        assert_eq!(draw(), ["...rr...", ".rr..rr.", ".rr..rr.", ".r.rr.r.", ".rrr.rr.", "...rr..."]);
        // They follow the grid while it shows.
        run(&mut app, "s = app.sprite s.gridBounds = Rectangle(0, 0, 8, 8) s.isometricGrid = true print(s.isometricGrid)");
        assert_eq!((app.box_slope(), app.document().sprite().grid().isometric), ((2, 1), true));
        app.grid_view.grid.on = true;
        assert_eq!(app.box_slope(), (1, 1));
    }

    #[test]
    fn every_tool_draws() {
        let mut app = app(4, 4);
        let mut draw = |tool: &str, points: &str| {
            let points = if points.is_empty() { "{ Point(0, 0), Point(3, 3) }" } else { points };
            drawn(&mut app, &format!("app.useTool{{ tool='{tool}', brush=1, color=r, points={points} }}"))
        };
        assert_eq!(draw("line", ""), ["r...", ".r..", "..r.", "...r"]);
        assert_eq!(draw("curve", "{ Point(0, 0), Point(3, 0) }"), ["rrrr", "....", "....", "...."]);
        assert_eq!(draw("ellipse", ""), [".rr.", "r..r", "r..r", ".rr."]);
        assert_eq!(draw("filled_ellipse", ""), [".rr.", "rrrr", "rrrr", ".rr."]);
        assert_eq!(draw("filled_rectangle", "{ Point(1, 1), Point(9, 2) }"), ["....", ".rrr", ".rrr", "...."]);
        assert_eq!(draw("polygon", "{ Point(0, 0), Point(3, 0), Point(3, 3) }"), ["rrrr", ".rrr", "..rr", "...r"]);
        assert_eq!(draw("contour", "{ Point(0, 0), Point(3, 0), Point(3, 3) }"), ["rrrr", ".rrr", "..rr", "...r"]);
        assert_eq!(draw("paint_bucket", ""), ["rrrr"; 4]);
        assert!(draw("spray", "").concat().contains('r'));
        assert!(draw("gradient", "")[0].starts_with('r'));
        for tool in ["blur", "jumble", "hand", "zoom", "slice", "move", "text"] {
            assert_eq!(draw(tool, ""), ["...."; 4]);
        }
    }

    #[test]
    fn freehand_lines_in_three_ways() {
        let mut app = app(4, 3);
        let mut draw = |how: i32| {
            drawn(&mut app, &format!("app.useTool{{ brush=1, color=r, freehandAlgorithm={how}, points={{ {{0, 0}}, {{2, 0}}, {{2, 2}} }} }}"))
        };
        assert_eq!(draw(0), ["rrr.", "..r.", "..r."]);
        assert_eq!(draw(1), ["rr..", "..r.", "..r."]);
        assert_eq!(draw(2), ["r.r.", "....", "..r."]);
        let corner = drawn(&mut app, "app.useTool{ tool='contour', brush=1, color=r, freehandAlgorithm=1, points={ {1, 1}, {2, 1}, {2, 2} } }");
        assert_eq!(corner, ["....", ".r..", "..r."]);
    }

    #[test]
    fn brushes_have_shapes() {
        let mut app = app(4, 3);
        let mut draw = |brush: &str| drawn(&mut app, &format!("app.useTool{{ color=r, brush={brush}, points={{ Point(1, 1) }} }}"));
        assert_eq!(draw("Brush(3)"), [".r..", "rrr.", ".r.."]);
        assert_eq!(draw("{ size=3, type=1 }"), ["rrr.", "rrr.", "rrr."]);
        assert_eq!(draw("Brush{ size=2, type=1 }"), ["rr..", "rr..", "...."]);
        assert_eq!(draw("Brush{ size=2, type=1, center=Point(0, 0) }"), ["....", ".rr.", ".rr."]);
        assert_eq!(draw("Brush{ size=3, type=2, angle=90 }"), [".r..", ".r..", ".r.."]);
        assert_eq!(draw("Brush{ size=3, type=2, angle=45 }"), ["..r.", ".r..", "r..."]);
        assert_eq!(draw("Brush{ size=3, type=2 }"), ["....", "rrr.", "...."]);
        let text = run(&mut app, "local b = Brush{ size=4, type=1, angle=30, pattern=1, patternOrigin=Point(2, 3) }
            print(b.type, b.size, b.angle, b.center.x, b.center.y, b.pattern, b.patternOrigin.y, b.image, b.other)
            b = Brush() print(b.type, b.size, b.center.x, b.pattern) print(Brush(-3).size, app.brush.type, app.brush.size)");
        assert_eq!(text, "1\t4\t30\t2\t2\t1\t3\tnil\tnil\n0\t1\t0\t2\n1\t0\t1");
        run(&mut app, "app.brush = Brush{ size=5, type=2, angle=200 } print(app.activeBrush.size)");
        assert_eq!((app.brush, app.brush_size, app.line_angle), (sqb_core::Brush::Line, 5, 20));
    }

    #[test]
    fn brushes_with_a_picture() {
        let mut app = app(4, 4);
        run(&mut app, "image = Image(2, 2, 0) image.bytes = '\\xff\\0\\0\\xff\\0\\xff\\0\\xff\\0\\xff\\0\\xff\\xff\\0\\0\\xff'");
        let mut draw = |brush: &str, points: &str| {
            drawn(&mut app, &format!("app.useTool{{ brush={brush}, bgColor=b, points={points} }}"))
        };
        assert_eq!(draw("Brush(image)", "{ Point(1, 1) }"), ["rg..", "gr..", "....", "...."]);
        assert_eq!(draw("Brush{ image=image, center=Point(0, 0) }", "{ Point(1, 1) }"), ["....", ".rg.", ".gr.", "...."]);
        // Repeated from the corner of the sprite, or from where it starts.
        assert_eq!(draw("Brush{ image=image, pattern=0 }", "{ Point(2, 1) }"), [".gr.", ".rg.", "....", "...."]);
        assert_eq!(draw("Brush{ image=image, pattern=1 }", "{ Point(2, 1), Point(3, 1) }"), [".rgr", ".grg", "....", "...."]);
        assert_eq!(draw("Brush(image), button=2", "{ Point(1, 1) }"), ["bb..", "bb..", "....", "...."]);
        assert_eq!(draw("Brush(image), tool='paint_bucket'", "{ Point(1, 1) }"), ["rgrg", "grgr", "rgrg", "grgr"]);
        // Its colors can be others.
        let text = run(&mut app, "local brush = Brush{ image=image } brush:setFgColor(b)
            local other = Brush(brush) other:setBgColor(Color(1, 2, 3)) image.bytes = string.rep('\\0', 16)
            for _, brush in ipairs{ brush, other } do print(brush.type, string.byte(brush.image.bytes, 1, 8)) end");
        assert_eq!(text, "3\t255\t0\t0\t255\t0\t0\t255\t255\n3\t1\t2\t3\t255\t0\t0\t255\t255");
        run(&mut app, "app.brush = Brush(image)");
        assert!(app.picture_brush().is_some());
    }

    #[test]
    fn inks_and_opacity() {
        let mut app = app(3, 1);
        run(&mut app, "app.useTool{ color=r, brush=1, points={ Point(0, 0), Point(1, 0) } }");
        let mut draw = |options: &str| drawn(&mut app, &format!("app.useTool{{ brush=1, points={{ Point(1, 0), Point(2, 0) }}, {options} }}"))[0].clone();
        assert_eq!(draw("color=b, opacity=10"), "rbb");
        assert_eq!(draw("color=b, ink=1, opacity=128"), "r??");
        assert_eq!(draw("color=b, ink=1, opacity=0"), "rr.");
        assert_eq!(draw("color=Color(0, 0, 0, 0), ink=2"), "r..");
        assert_eq!(draw("color=b, ink='lock-alpha'"), "rb.");
        assert_eq!(draw("tool='eraser'"), "r..");
        assert_eq!(draw("tool='eraser', button=2, color=r, bgColor=g"), "rg.");
        assert_eq!(draw("color=r, bgColor=g, button=2"), "rgg");
    }

    #[test]
    fn selecting_and_picking() {
        let mut app = app(4, 2);
        run(&mut app, "app.useTool{ color=r, brush=1, points={ Point(0, 0), Point(1, 0) } }");
        let mut select = |options: &str| {
            assert_eq!(run(&mut app, &format!("app.useTool{{ {options} }}")), "");
            app.document().selection().map_or(0, |selection| selection.pixels().count())
        };
        assert_eq!(select("tool='rectangular_marquee', points={ Point(0, 0), Point(2, 1) }"), 6);
        assert_eq!(select("tool='rectangular_marquee', selection=1, points={ Point(3, 1) }"), 7);
        assert_eq!(select("tool='rectangular_marquee', selection=2, points={ Point(0, 0), Point(0, 1) }"), 5);
        assert_eq!(select("tool='magic_wand', selection=3, points={ Point(0, 0) }"), 1);
        assert_eq!(select("tool='magic_wand', points={ Point(0, 1) }"), 6);
        assert_eq!(select("tool='lasso', points={ Point(0, 0), Point(3, 0), Point(3, 1), Point(0, 1) }"), 8);
        assert_eq!(select("tool='elliptical_marquee', points={ Point(9, 9), Point(12, 12) }"), 0);
        let text = run(&mut app, "local c = app.useTool{ tool='eyedropper', button=2, points={ Point(1, 0) } } print(c.red, c.alpha)");
        assert_eq!((text.as_str(), app.secondary.color), ("255\t255", RED));
    }

    #[test]
    fn drawing_elsewhere_and_where_the_user_could_not() {
        let mut app = app(2, 1);
        app.project.doc.add_layer();
        app.project.doc.duplicate_frames(&[0]);
        app.project.doc.toggle_layer_visible(0);
        app.project.doc.toggle_layer_locked(0);
        let text = run(&mut app, "top = app.layer app.useTool{ layer=top, frame=1, color=g, brush=1, points={ Point(1, 0) } }
            print(pcall(app.useTool, { frame=5, points={ Point(0, 0) } }))");
        assert_eq!(text, "false\ttest:2: cannot draw in the active site");
        assert_eq!((app.document().active_frame(), rows(&app)), (0, vec![".g".to_owned()]));
        app.project.doc.select_layer(0);
        run(&mut app, "app.useTool{ color=r, brush=1, points={ Point(0, 0) } }");
        assert_eq!(rows(&app), ["r."]);
        app.project.doc.stamp(1, 0, 1, RED);
        assert_eq!(rows(&app), ["r."]);
        // A sprite in another tab stays there.
        app.add_project(Sprite::new(1, 1), None, None);
        run(&mut app, "app.useTool{ layer=top, color=b, brush=1, points={ Point(0, 0) } }");
        assert_eq!((app.document().sprite().width(), app.document().can_undo()), (1, false));
    }

    #[test]
    fn whole_tiles() {
        let mut app = app(8, 4);
        app.project.doc.add_tilemap(None, 4, 4);
        run(&mut app, "app.useTool{ color=r, brush=1, tilesetMode=1, points={ Point(0, 0) } }");
        let tiles = |app: &App| [0, 4].map(|x| app.document().sprite().tile_at(1, 0, x, 0).map_or(0, |tile| tile.index));
        assert_eq!(tiles(&app), [1, 0]);
        run(&mut app, "app.useTool{ tilemapMode=1, color=1, points={ Point(5, 3) } }");
        assert_eq!((tiles(&app), app.document().places_tiles()), ([1, 1], false));
        run(&mut app, "app.useTool{ tool='eraser', tilemapMode=1, points={ Point(3, 3) } } app.useTool{ tilemapMode=1, color=9, points={ Point(5, 3) } }");
        assert_eq!(tiles(&app), [0, 0]);
        run(&mut app, "app.useTool{ tilemapMode=1, color=Color{ tile=1 | 0x80000000 }, points={ Point(0, 0) } }
            app.bgTile = 1 app.useTool{ tilemapMode=1, button=2, points={ Point(5, 3) } }");
        assert_eq!(tiles(&app), [1, 1]);
        assert!(app.document().sprite().tile_at(1, 0, 0, 0).unwrap().flip_x);
    }
}
