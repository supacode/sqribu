//! The dialogs for exporting animations, sprite sheets and tilesets, and frames as
//! images.

mod choices;
mod repeat;
mod stills;
mod writing;

use std::{collections::HashSet, path::Path, rc::Rc, time::Duration};

use eframe::egui::{
    self, Align2, Color32, ColorImage, FontId, Rect, Sense, TextureHandle, TextureOptions, Ui,
    Vec2, WidgetInfo, accesskit::Role, pos2, vec2,
};
use sprite_core::{
    AnimationOptions, Color, Direction, GifOptions, Image, ImageFormat, PixelShape, Sheet, SheetData, SheetLayout, SheetNames, SheetOptions,
    SheetTrim, Sprite, WriteOptions, encode_gif, gif_frame,
};

use super::{
    App, DIALOG_GAP, Dialog, PNG, dialog_buttons, enter_pressed, menu::Menu, stem, theme,
};
use crate::disk::{self, FileDialog, Wanted};
use crate::{
    canvas::to_texture,
    shown::{self, sprite_color},
    widgets::{check_box, checker, choices, with_math},
};

pub(super) use repeat::{Export, LastExport, Replacing};
use choices::{Behind, Part};
use repeat::{Failure, NewFile};
pub(super) use stills::{StillPreview, StillSettings};

const JSON: &str = "json";
/// What tags are called unless told otherwise.
const TAG_NAME: &str = "{tag}";
/// What names of frames can have in them.
const MARKS: &str = key!("export.can_have_title_layer_group_tag_frame");
const EXTRUDE: &str = key!("export.repeats_the_outermost_pixels_around_each_frame");
const POWER_OF_TWO: &str = key!("export.rounds_the_width_and_height_up_to");
/// Most times that a GIF can be enlarged.
const MAX_SCALE: u32 = 20;
/// Longest side of the picture of a sheet in the dialog, in pixels.
const MAX_PREVIEW: u32 = 2048;
/// Most pixels around and between frames.
const MAX_SPACE: u32 = 256;
/// Largest sheet that can be asked for.
const MAX_SHEET: u32 = 16_384;

/// How a sprite was exported as an animation last time.
#[derive(Clone, PartialEq)]
pub(super) struct GifSettings {
    format: ImageFormat,
    tag: Option<usize>,
    /// Instead of everything visible.
    layer: Option<usize>,
    part: Part,
    direction: Direction,
    /// Whether tags inside play in their own direction.
    inner_tags: bool,
    /// Whether the right color goes behind the artwork.
    fill: bool,
    /// Whether double-wide and double-high pixels stay that.
    shape: bool,
    options: GifOptions,
    /// For the other formats.
    write: WriteOptions,
    behind: Behind,
}

impl Default for GifSettings {
    fn default() -> Self {
        Self {
            format: ImageFormat::Gif,
            tag: None,
            layer: None,
            part: Part::default(),
            direction: Direction::default(),
            inner_tags: false,
            fill: false,
            shape: false,
            options: GifOptions::default(),
            write: WriteOptions::default(),
            behind: Behind::default(),
        }
    }
}

/// Those that can have several frames.
fn moving_formats() -> impl Iterator<Item = ImageFormat> {
    ImageFormat::ALL.into_iter().filter(|format| *format == ImageFormat::Gif || format.can_export_animation())
}

/// The same for sprite sheets.
#[derive(Clone, Default, PartialEq)]
pub(super) struct SheetSettings {
    /// The one whose tiles are in it, instead of frames.
    tileset: Option<usize>,
    /// Which part of the frames, if those are in it.
    part: Part,
    options: SheetOptions,
    data: Option<SheetData>,
    /// What frames are called in the data. Empty for the usual.
    pattern: String,
    /// The same for tags.
    tag_pattern: String,
}

/// An animation playing in the dialog.
#[derive(Default)]
pub(super) struct GifPreview {
    settings: GifSettings,
    background: Option<Color>,
    /// Only with what is exported.
    sprite: Option<Result<Sprite, String>>,
    /// `None` if it goes on for too long.
    order: Option<Vec<usize>>,
    /// When it started over.
    since: f64,
    /// The last frame that was showing.
    texture: Option<(usize, TextureHandle)>,
}

/// A picture of the sheet, or why there is none.
pub(super) struct SheetPreview {
    /// What it is about: the open sprite, or one with tiles for its frames.
    sprite: Rc<Sprite>,
    part: Part,
    /// Whether there are tiles.
    tiles: bool,
    made_for: Option<SheetOptions>,
    result: Option<Result<(TextureHandle, String), String>>,
}

impl SheetPreview {
    fn new(sprite: Sprite, part: Part, tiles: bool) -> Self {
        Self { sprite: Rc::new(sprite), part, tiles, made_for: None, result: None }
    }
}

impl GifSettings {
    fn background(&self, color: Color) -> Option<Color> {
        Some(color).filter(|color| self.format == ImageFormat::Gif && self.fill && color[3] != 0)
    }

    /// What a frame looks like in the file, before it gets enlarged.
    fn look(&self, sprite: &Sprite, frame: usize, background: Option<Color>) -> Image {
        match self.format {
            ImageFormat::Gif => gif_frame(sprite, frame, background),
            format if format.needs_background() => sprite.flatten(frame).on_background(self.write.background),
            _ => sprite.flatten(frame),
        }
    }

    fn order(&self, sprite: &Sprite) -> Option<Vec<usize>> {
        sprite.playing_order(self.tag, self.direction, self.inner_tags, self.options.loops)
    }
}

impl App {
    pub(super) fn ask_about_gif(&mut self) {
        self.project.playback = None;
        let sprite = self.project.doc.sprite();
        let gif = &mut self.project.gif;
        // Those of last time may be gone.
        gif.layer = gif.layer.filter(|layer| *layer < sprite.layers().len());
        if gif.tag.is_some_and(|tag| tag >= sprite.tags().len()) {
            gif.tag = None;
            gif.direction = Direction::Forward;
        }
        self.project.gif.part = self.known_part(self.project.gif.part);
        self.dialog = Some(Dialog::Gif(GifPreview::default()));
    }

    pub(super) fn ask_about_sheet(&mut self) {
        self.project.playback = None;
        let sprite = self.project.doc.sprite();
        let options = &mut self.project.sheet.options;
        options.layer = options.layer.filter(|layer| *layer < sprite.layers().len());
        options.tag = options.tag.filter(|tag| *tag < sprite.tags().len());
        let part = self.known_part(self.project.sheet.part);
        // A slice may be nowhere by now.
        let (sprite, part) = match self.sprite_part(part) {
            Ok(sprite) => (sprite, part),
            Err(_) => (self.project.doc.sprite().clone(), Part::Canvas),
        };
        self.project.sheet.part = part;
        self.dialog = Some(Dialog::Sheet(SheetPreview::new(sprite, part, false)));
    }

    /// Exports the tiles of the active layer, or else those of last time.
    pub(super) fn ask_about_tileset(&mut self) {
        self.project.playback = None;
        let count = self.project.doc.sprite().tilesets().len();
        let old = self.project.tile_sheet.tileset;
        let tileset = self.project.doc.active_tileset().or(old).filter(|tileset| *tileset < count);
        if count > 0 {
            self.choose_tileset(tileset.unwrap_or(0));
        }
    }

    fn choose_tileset(&mut self, tileset: usize) {
        let sprite = self.project.doc.sprite().tiles_as_frames(tileset);
        let sheet = &mut self.project.tile_sheet;
        let options = &mut sheet.options;
        if sheet.tileset.is_none() {
            (options.layout, options.count) = (SheetLayout::Rows, Some(1));
        }
        if sheet.tileset.replace(tileset) != Some(tileset) && options.count.is_some() {
            options.count = Some(squarish_count(&sprite, None));
        }
        self.dialog = Some(Dialog::Sheet(SheetPreview::new(sprite, Part::Canvas, true)));
    }

    fn sheet_settings(&mut self, tiles: bool) -> &mut SheetSettings {
        if tiles { &mut self.project.tile_sheet } else { &mut self.project.sheet }
    }

    pub(super) fn gif_dialog(&mut self, ui: &mut Ui, preview: &mut GifPreview) -> bool {
        let enter = enter_pressed(ui.ctx());
        let mut gif = self.project.gif.clone();
        ui.heading(t!("export.export_animation"));
        ui.add_space(4.0);
        self.gif_preview(ui, &gif, preview);
        ui.add_space(4.0);

        let formats: Vec<ImageFormat> = moving_formats().collect();
        let names: Vec<&str> = formats.iter().map(|format| format.name()).collect();
        let chosen = formats.iter().position(|format| *format == gif.format).unwrap_or(0);
        let column = (ui.available_width() - DIALOG_GAP) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            if let Some(chosen) = self.list_field(ui, column, t!("export.format"), &names, chosen) {
                gif.format = formats[chosen];
            }
            let scale = egui::DragValue::new(&mut gif.options.scale)
                .range(1..=MAX_SCALE)
                .speed(0.05)
                .suffix(" ×");
            number_field(ui, column, t!("export.enlarge"), scale);
        });
        ui.add_space(4.0);
        let old_tag = gif.tag;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            self.frames_field(ui, column, &mut gif.tag);
            self.layers_field(ui, column, &mut gif.layer);
        });
        if gif.tag != old_tag {
            let tag = gif.tag.map(|tag| &self.project.doc.sprite().tags()[tag]);
            gif.direction = tag.map_or(Direction::Forward, |tag| tag.direction);
        }
        ui.add_space(4.0);
        let names = Direction::ALL.map(Direction::name);
        let chosen = Direction::ALL.iter().position(|d| *d == gif.direction).unwrap_or(0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            if let Some(chosen) = self.list_field(ui, column, t!("export.direction"), &names, chosen) {
                gif.direction = Direction::ALL[chosen];
            }
            self.part_field(ui, column, &mut gif.part);
        });
        ui.add_space(4.0);

        if matches!(gif.format, ImageFormat::Gif | ImageFormat::WebP) {
            check_box(ui, &mut gif.options.loops, t!("export.loop_forever"));
        }
        if !self.project.doc.sprite().tags().is_empty() {
            check_box(ui, &mut gif.inner_tags, t!("export.play_tags_inside_their_own_way"))
                .on_hover_text(t!("export.in_their_own_direction_and_as_often"));
        }
        shape_box(ui, self.project.doc.sprite(), &mut gif.shape);
        if gif.format == ImageFormat::Gif {
            check_box(ui, &mut gif.options.interlaced, t!("export.interlaced"))
                .on_hover_text(t!("export.shows_a_coarse_picture_first_while_the"));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                check_box(ui, &mut gif.fill, t!("export.right_color_as_background"))
                    .on_hover_text(t!("export.gifs_cannot_have_partly_transparent_colors_without"));
                let (rect, _) = ui.allocate_exact_size(vec2(18.0, 28.0), Sense::hover());
                let square = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
                checker(ui.painter(), square.shrink(1.0), 4.0);
                ui.painter().rect_filled(square, 4.0, sprite_color(self.secondary.color));
            });
        }
        self.format_fields(ui, gif.format, &mut gif.write, &mut gif.behind);
        ui.add_space(12.0);

        self.project.gif = gif;
        let (export, cancel) = dialog_buttons(ui, t!("export.export"), enter);
        if export {
            let suffix = self.tag_suffix(self.project.gif.tag);
            let format = self.project.gif.format;
            self.ask_where(&suffix, &t!("export.name_animation", name = format.name()), format.extensions(), Self::write_gif);
        }
        cancel
    }

    /// Plays what would be exported.
    fn gif_preview(&self, ui: &mut Ui, gif: &GifSettings, preview: &mut GifPreview) {
        let sprite = self.project.doc.sprite();
        let background = gif.background(self.secondary.color);
        if preview.sprite.is_none()
            || preview.settings != *gif
            || preview.background != background
        {
            *preview = GifPreview {
                settings: gif.clone(),
                background,
                sprite: Some(self.gif_sprite(gif)),
                order: gif.order(sprite),
                since: ui.input(|i| i.time),
                texture: None,
            };
        }
        let scale = gif.options.scale;
        let pixel = shape_of(sprite, gif.shape).size();
        let shown = match &preview.sprite {
            Some(Ok(shown)) => shown,
            Some(Err(error)) => {
                let room = picture_box(ui, 156.0, "");
                return explain(ui, room, error);
            }
            None => return,
        };
        let size = format!("{} × {} px", shown.width() * scale * pixel.0, shown.height() * scale * pixel.1);
        let Some(order) = &preview.order else {
            let room = picture_box(ui, 156.0, &size);
            explain(ui, room, t!("export.the_tags_repeat_too_often_for_an"));
            return;
        };

        let seconds = |frame: usize| f64::from(sprite.frames()[frame].duration_ms) / 1000.0;
        let total: f64 = order.iter().map(|frame| seconds(*frame)).sum();
        let mut passed = ui.input(|i| i.time) - preview.since;
        // It is easier to see what it is like if it always starts over.
        passed %= total.max(0.001);
        let mut frame = order[0];
        for next in order {
            frame = *next;
            if passed < seconds(frame) {
                break;
            }
            passed -= seconds(frame);
        }
        if order.len() > 1 {
            let wait = (seconds(frame) - passed).max(0.0);
            ui.ctx().request_repaint_after(Duration::from_secs_f64(wait));
        }
        let count = match order.len() {
            1 => t!("export.1_frame").to_owned(),
            count => t!("export.count_frames", count = count),
        };
        let room = picture_box(ui, 156.0, &format!("{size}, {count}, {total:.1} s"));
        if preview.texture.as_ref().is_none_or(|(showing, _)| *showing != frame) {
            let image = to_texture(&gif.look(shown, frame, background));
            match &mut preview.texture {
                Some((showing, texture)) => {
                    *showing = frame;
                    texture.set(image, TextureOptions::NEAREST);
                }
                texture => {
                    let new = ui.ctx().load_texture("gif", image, TextureOptions::NEAREST);
                    *texture = Some((frame, new));
                }
            }
        }
        if let Some((_, texture)) = &preview.texture {
            paint_shaped(ui, room, texture, vec2(pixel.0 as f32, pixel.1 as f32));
        }
    }

    /// Writes an animation the way the dialog was set last. The extension decides
    /// about the format, if it is that of an animation.
    pub fn write_gif(&mut self, path: &Path) {
        let mut gif = self.project.gif.clone();
        let extension = path.extension().and_then(|extension| extension.to_str()).unwrap_or_default();
        if let Some(format) = moving_formats().find(|format| ImageFormat::from_extension(extension) == Some(*format)) {
            gif.format = format;
        }
        gif.write.background = gif.behind.color(self.secondary.color);
        let background = gif.background(self.secondary.color);
        self.export_to(Export::Gif(gif, background), path, &HashSet::new(), false);
    }

    /// Only what is exported.
    fn gif_sprite(&self, gif: &GifSettings) -> Result<Sprite, String> {
        let sprite = self.sprite_part(gif.part)?;
        Ok(match gif.layer {
            Some(layer) => sprite.layer_shown_alone(layer),
            None => sprite,
        })
    }

    pub(super) fn sheet_dialog(&mut self, ui: &mut Ui, preview: &mut SheetPreview) -> bool {
        let enter = enter_pressed(ui.ctx());
        let mut settings = self.sheet_settings(preview.tiles).clone();
        let (sprite, tiles) = (Rc::clone(&preview.sprite), preview.tiles);
        ui.heading(if tiles { t!("export.export_tileset") } else { t!("export.export_sprite_sheet") });
        ui.add_space(4.0);
        let gap = 20.0;
        let half = (ui.available_width() - gap) / 2.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(half);
                sheet_preview(ui, &settings.options, preview);
                ui.add_space(4.0);
                if tiles {
                    self.tileset_source(ui, &mut settings);
                } else {
                    self.sheet_source(ui, &mut settings);
                }
            });
            ui.vertical(|ui| {
                ui.set_width(half);
                self.sheet_arrangement(ui, &sprite, tiles, &mut settings.options);
                ui.add_space(4.0);
                sheet_data(ui, &sprite, tiles, &mut settings);
            });
        });
        ui.add_space(12.0);

        if tiles && settings.tileset != self.project.tile_sheet.tileset {
            // The dialog goes on with the other one.
            let tileset = settings.tileset.unwrap_or(0);
            settings.tileset = self.project.tile_sheet.tileset;
            self.project.tile_sheet = settings;
            self.choose_tileset(tileset);
            return true;
        }
        if settings.part != preview.part {
            match self.sprite_part(settings.part) {
                Ok(sprite) => *preview = SheetPreview::new(sprite, settings.part, tiles),
                Err(error) => {
                    // Nothing can be exported until there is another choice.
                    preview.part = settings.part;
                    preview.made_for = Some(settings.options.clone());
                    preview.result = Some(Err(error));
                }
            }
        }
        *self.sheet_settings(tiles) = settings;
        let (export, cancel) = dialog_buttons(ui, t!("export.export"), enter);
        let possible = !matches!(preview.result, Some(Err(_)));
        if export && possible {
            let suffix = if tiles {
                match file_safe(&sprite.layers()[0].name) {
                    name if name.is_empty() => "-tiles".to_owned(),
                    name => format!("-{name}"),
                }
            } else {
                format!("{}-sheet", self.tag_suffix(self.project.sheet.options.tag))
            };
            self.ask_where(&suffix, t!("export.png_image"), PNG, if tiles { Self::write_tileset } else { Self::write_sheet });
        }
        cancel
    }

    /// What goes into the sheet.
    fn sheet_source(&mut self, ui: &mut Ui, settings: &mut SheetSettings) {
        let options = &mut settings.options;
        let column = (ui.available_width() - DIALOG_GAP) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            self.frames_field(ui, column, &mut options.tag);
            self.layers_field(ui, column, &mut options.layer);
        });
        ui.add_space(4.0);
        self.part_field(ui, ui.available_width(), &mut settings.part);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if options.tag.is_none() && !self.project.doc.sprite().tags().is_empty() {
                cell(ui, column + DIALOG_GAP, |ui| {
                    check_box(ui, &mut options.split_tags, t!("export.split_tags"))
                        .on_hover_text(t!("export.goes_tag_by_tag_without_frames_that"));
                });
            }
            check_box(ui, &mut options.split_layers, t!("export.split_layers"))
                .on_hover_text(t!("export.every_layer_gets_its_own_frames"));
        });
        for row in [
            [
                (&mut options.merge_duplicates, t!("export.merge_duplicates"), t!("export.equal_frames_share_a_place")),
                (&mut options.ignore_empty, t!("export.skip_empty_frames"), ""),
            ],
            [
                (&mut options.extrude, t!("export.extrude_edges"), t!(EXTRUDE)),
                (&mut options.power_of_two, t!("export.power_of_two"), t!(POWER_OF_TWO)),
            ],
        ] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (on, label, hint) in row {
                    cell(ui, column + DIALOG_GAP, |ui| {
                        let response = check_box(ui, on, label);
                        if !hint.is_empty() {
                            response.on_hover_text(hint);
                        }
                    });
                }
            });
        }
    }

    /// What goes into a sheet of tiles.
    fn tileset_source(&mut self, ui: &mut Ui, settings: &mut SheetSettings) {
        let sets = self.project.doc.sprite().tilesets();
        let names: Vec<String> = sets.iter().enumerate().map(|(index, set)| {
            if set.name.is_empty() { t!("export.tileset_index", index = index + 1) } else { set.name.clone() }
        }).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let chosen = settings.tileset.unwrap_or(0);
        if let Some(chosen) = self.list_field(ui, ui.available_width(), t!("export.tileset"), &names, chosen) {
            settings.tileset = Some(chosen);
        }
        ui.add_space(4.0);
        let options = &mut settings.options;
        check_box(ui, &mut options.merge_duplicates, t!("export.merge_duplicates")).on_hover_text(t!("export.equal_tiles_share_a_place"));
        check_box(ui, &mut options.ignore_empty, t!("export.skip_empty_tiles"))
            .on_hover_text(t!("export.the_first_tile_is_always_empty_without"));
        check_box(ui, &mut options.extrude, t!("export.extrude_edges")).on_hover_text(t!(EXTRUDE));
        check_box(ui, &mut options.power_of_two, t!("export.power_of_two")).on_hover_text(t!(POWER_OF_TWO));
    }

    fn sheet_arrangement(&mut self, ui: &mut Ui, sprite: &Sprite, tiles: bool, options: &mut SheetOptions) {
        let whole = ui.available_width();
        let column = (whole - DIALOG_GAP) / 2.0;
        let names = SheetLayout::ALL.map(SheetLayout::name);
        let chosen = SheetLayout::ALL.iter().position(|l| *l == options.layout).unwrap_or(0);
        if let Some(chosen) = self.list_field(ui, whole, t!("export.arrange_as"), &names, chosen) {
            options.layout = SheetLayout::ALL[chosen];
            (options.count, options.width, options.height) = (None, None, None);
            let split = options.split_layers || options.split_tags;
            if matches!(options.layout, SheetLayout::Rows | SheetLayout::Columns) && !split {
                options.count = Some(squarish_count(sprite, options.tag));
            }
        }
        self.sheet_limits(ui, column, sprite, tiles, options);
        ui.add_space(4.0);

        let third = (whole - 2.0 * DIALOG_GAP) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            for (label, hint, value) in [
                (t!("export.border"), t!("export.around_all_frames"), &mut options.border),
                (t!("export.spacing"), t!("export.between_frames"), &mut options.spacing),
                (t!("export.padding"), t!("export.inside_each_frame_around_its_picture"), &mut options.padding),
            ] {
                let field = egui::DragValue::new(value).range(0..=MAX_SPACE).speed(0.1).suffix(" px");
                number_field(ui, third, label, field).on_hover_text(hint);
            }
        });
        if tiles {
            return;
        }
        ui.add_space(4.0);
        let trims = [SheetTrim::None, SheetTrim::Sprite, SheetTrim::Frames];
        let names = [t!("export.nothing"), t!("export.what_is_empty_in_every_frame"), t!("export.each_frame_on_its_own")];
        let chosen = trims.iter().position(|trim| *trim == options.trim).unwrap_or(0);
        if let Some(chosen) = self.list_field(ui, whole, t!("export.trim"), &names, chosen) {
            options.trim = trims[chosen];
        }
        if options.trim != SheetTrim::None {
            ui.add_space(4.0);
            check_box(ui, &mut options.trim_to_grid, t!("export.only_whole_cells_of_the_grid"))
                .on_hover_text(t!("export.trims_by_the_grid_of_the_sprite"));
        }
    }

    /// Where rows or columns end, or how large the sheet gets.
    fn sheet_limits(&mut self, ui: &mut Ui, column: f32, sprite: &Sprite, tiles: bool, options: &mut SheetOptions) {
        let SheetOptions { count, width, height, .. } = *options;
        // Which of the count, the width and the height each choice sets.
        let limits: &[(&str, [bool; 3])] = match options.layout {
            SheetLayout::Horizontal | SheetLayout::Vertical => return,
            SheetLayout::Rows => &[
                (t!("export.none"), [false; 3]),
                (if tiles { t!("export.tiles_per_row") } else { t!("export.frames_per_row") }, [true, false, false]),
                (t!("export.sheet_width"), [false, true, false]),
            ],
            SheetLayout::Columns => &[
                (t!("export.none"), [false; 3]),
                (if tiles { t!("export.tiles_per_column") } else { t!("export.frames_per_column") }, [true, false, false]),
                (t!("export.sheet_height"), [false, false, true]),
            ],
            SheetLayout::Packed => &[
                (t!("export.none"), [false; 3]),
                (t!("export.sheet_width"), [false, true, false]),
                (t!("export.sheet_height"), [false, false, true]),
                (t!("export.width_and_height"), [false, true, true]),
            ],
        };
        let set = [count.is_some(), width.is_some(), height.is_some()];
        let names: Vec<&str> = limits.iter().map(|(name, _)| *name).collect();
        let chosen = limits.iter().position(|(_, sets)| *sets == set).unwrap_or(0);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            if let Some(chosen) = self.list_field(ui, column, t!("export.limit"), &names, chosen) {
                let [counts, wide, high] = limits[chosen].1;
                // Starts with what there is without a limit.
                let free = SheetOptions { count: None, width: None, height: None, ..options.clone() };
                let size = sprite.sheet(&free);
                let size = size.map_or((256, 256), |sheet| (sheet.width, sheet.height));
                options.count = counts.then(|| count.unwrap_or(squarish_count(sprite, options.tag)));
                options.width = wide.then(|| width.unwrap_or(size.0));
                options.height = high.then(|| height.unwrap_or(size.1));
            }
            let sizes = u32::from(options.width.is_some()) + u32::from(options.height.is_some());
            let width = if sizes == 2 { (column - DIALOG_GAP) / 2.0 } else { column };
            if let Some(count) = &mut options.count {
                let field = egui::DragValue::new(count).range(1..=MAX_SHEET).speed(0.1);
                number_field(ui, width, if tiles { t!("export.tiles") } else { t!("export.frames") }, field);
            }
            for (label, side) in [(t!("export.width"), &mut options.width), (t!("export.height"), &mut options.height)] {
                if let Some(side) = side {
                    let field = egui::DragValue::new(side).range(1..=MAX_SHEET).suffix(" px");
                    number_field(ui, width, label, field);
                }
            }
        });
    }

    /// Writes a sprite sheet the way the dialog was set last, and its data next
    /// to it.
    pub fn write_sheet(&mut self, path: &Path) {
        let settings = self.project.sheet.clone();
        self.export_to(Export::Sheet(settings), path, &HashSet::new(), false);
    }

    /// The same for a tileset.
    pub fn write_tileset(&mut self, path: &Path) {
        let settings = self.project.tile_sheet.clone();
        self.export_to(Export::Sheet(settings), path, &HashSet::new(), false);
    }

    /// For the name of a file with only a tag in it.
    fn tag_suffix(&self, tag: Option<usize>) -> String {
        let tag = tag.map(|tag| self.project.doc.sprite().tags()[tag].name.as_str());
        let name = file_safe(tag.unwrap_or_default());
        if name.is_empty() { name } else { format!("-{name}") }
    }

    /// Asks for the file to export to, from a dialog.
    pub(super) fn ask_where(&mut self, suffix: &str, kind: &str, extensions: &[&str], then: impl FnOnce(&mut Self, &Path) + 'static) {
        let name = stem(Path::new(&self.project.file_name()));
        let dialog = FileDialog::new()
            .set_title(t!("export.export_2"))
            .set_file_name(format!("{name}{suffix}.{}", extensions[0]))
            .add_filter(kind, extensions);
        let id = self.project.id();
        self.ask_from_dialog(dialog, Wanted::Save, move |app, paths| {
            // It is about the sprite that was showing, with the settings from the dialog.
            if let Some(path) = paths.first().filter(|_| app.project.id() == id) {
                app.dialog = None;
                then(app, path);
            }
        });
    }

    fn frames_field(&mut self, ui: &mut Ui, width: f32, tag: &mut Option<usize>) {
        let tags = self.project.doc.sprite().tags();
        let mut names = vec![t!("export.all").to_owned()];
        names.extend(tags.iter().map(|tag| tag.name.clone()));
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let chosen = tag.map_or(0, |tag| tag + 1);
        if let Some(chosen) = self.list_field(ui, width, t!("export.frames"), &names, chosen) {
            *tag = chosen.checked_sub(1);
        }
    }

    fn layers_field(&mut self, ui: &mut Ui, width: f32, layer: &mut Option<usize>) {
        let layers = self.project.doc.sprite().layers();
        // From top to bottom, as in the list of layers.
        let mut names = vec![t!("export.visible_ones").to_owned()];
        names.extend(layers.iter().rev().map(|layer| layer.name.clone()));
        let count = layers.len();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let chosen = layer.map_or(0, |layer| count - layer);
        if let Some(chosen) = self.list_field(ui, width, t!("export.layers"), &names, chosen) {
            *layer = (chosen > 0).then(|| count - chosen);
        }
    }

    /// A drop-down list with a label above. Returns what was chosen just now.
    pub(super) fn list_field(
        &mut self,
        ui: &mut Ui,
        width: f32,
        label: &str,
        names: &[&str],
        chosen: usize,
    ) -> Option<usize> {
        let mut menu = Menu::default();
        for (index, name) in names.iter().enumerate() {
            menu.choice(name, index == chosen, index);
        }
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 4.0;
            let id = ui.colored_label(theme::colors().muted, label).id;
            self.drop_down(ui, label, width, id, menu)
        })
        .inner
    }
}

fn sheet_preview(ui: &mut Ui, options: &SheetOptions, preview: &mut SheetPreview) {
    if preview.made_for.as_ref() != Some(options) {
        preview.made_for = Some(options.clone());
        let sheet = preview.sprite.sheet(options);
        let tiles = preview.tiles;
        preview.result = Some(sheet.map_err(|e| e.to_string()).map(|sheet| {
            let image = reduced(&shown::like_sprite(&sheet.image(), sheet.color_profile(), false));
            let texture = ui.ctx().load_texture("sheet", image, TextureOptions::NEAREST);
            (texture, caption(&sheet, tiles))
        }));
    }
    match &preview.result {
        Some(Ok((texture, caption))) => {
            let room = picture_box(ui, 220.0, caption);
            paint_picture(ui, room, texture);
        }
        Some(Err(error)) => {
            let room = picture_box(ui, 220.0, "");
            explain(ui, room, error);
        }
        None => {}
    }
}

/// So many that rows and columns get about equally long.
fn squarish_count(sprite: &Sprite, tag: Option<usize>) -> u32 {
    let count = tag.map_or(sprite.frames().len(), |tag| {
        let tag = &sprite.tags()[tag];
        tag.to - tag.from + 1
    });
    (count as f64).sqrt().ceil() as u32
}

fn sheet_data(ui: &mut Ui, sprite: &Sprite, tiles: bool, settings: &mut SheetSettings) {
    ui.colored_label(theme::colors().muted, if tiles { t!("export.json_data") } else { t!("export.json_data_with_tags_layers_and_slices") });
    let kinds = [None, Some(SheetData::Hash), Some(SheetData::Array)];
    let selected = kinds.iter().position(|kind| *kind == settings.data);
    if let Some(chosen) = choices(ui, &[t!("export.no_data"), t!("export.hash"), t!("export.array")], selected, 6.0) {
        settings.data = kinds[chosen];
    }
    if settings.data.is_some() {
        ui.add_space(4.0);
        let usual = Sheet::name_pattern(sprite, &settings.options);
        let whole = ui.available_width();
        let tagged = !sprite.tags().is_empty();
        let column = if tagged { (whole - DIALOG_GAP) / 2.0 } else { whole };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = DIALOG_GAP;
            pattern_field(ui, column, if tiles { t!("export.names_of_tiles") } else { t!("export.names_of_frames") }, &mut settings.pattern, &usual).on_hover_text(t!(MARKS));
            if tagged {
                pattern_field(ui, column, t!("export.names_of_tags"), &mut settings.tag_pattern, TAG_NAME)
                    .on_hover_text(t!("export.can_have_tag_title_and_extension"));
            }
        });
    }
}

/// Names may have characters that files cannot.
pub(super) fn file_safe(name: &str) -> String {
    name.replace(['/', '\\', ':'], "-")
}

/// Only as much of the sprite as is exported.
fn gif_bytes(sprite: &Sprite, gif: &GifSettings, background: Option<Color>) -> Result<Vec<u8>, String> {
    let shape = shape_of(sprite, gif.shape);
    match gif.order(sprite) {
        Some(order) if gif.format == ImageFormat::Gif => {
            let options = GifOptions { background, shape, ..gif.options };
            encode_gif(sprite, &order, &options).map_err(|e| e.to_string())
        }
        Some(order) => {
            let GifOptions { loops, scale, .. } = gif.options;
            let options = AnimationOptions { loops, scale, shape, write: gif.write };
            gif.format.export_animation(sprite, &order, &options).map_err(|e| e.to_string())
        }
        None => Err(t!("export.the_tags_repeat_too_often_for_an").into()),
    }
}

/// The image of a sheet, and its data. `asked` is whether that can be replaced.
fn sheet_files(sprite: &Sprite, file: &str, path: &Path, settings: &SheetSettings, asked: bool) -> Result<Vec<NewFile>, Failure> {
    let SheetSettings { options, data, pattern, tag_pattern, .. } = settings;
    let failed = |path: &Path, error: &dyn ToString| (path.to_owned(), error.to_string());
    let sheet = sprite.sheet(options).map_err(|e| failed(path, &e))?;
    let bytes = ImageFormat::Png.export(&sheet.sprite(), &WriteOptions::default()).map_err(|e| failed(path, &e))?;
    let Some(format) = data else {
        return Ok(vec![(path.to_owned(), bytes)]);
    };

    let data_path = path.with_extension(JSON);
    // The system has only asked about replacing the image.
    if !asked && disk::exists(&data_path) && !is_sheet_data(&data_path) {
        let error = t!("export.this_file_is_there_already_and_is");
        return Err(failed(&data_path, &error));
    }
    let usual = Sheet::name_pattern(sprite, options);
    let names = SheetNames {
        image: &path.file_name().unwrap_or_default().to_string_lossy(),
        sprite: file,
        pattern: if pattern.trim().is_empty() { &usual } else { pattern },
        tags: if tag_pattern.trim().is_empty() { TAG_NAME } else { tag_pattern },
    };
    let text = sheet.data(sprite, options, *format, names);
    Ok(vec![(path.to_owned(), bytes), (data_path, text.into_bytes())])
}

/// The pixels that an export has, if it can keep those of the sprite.
fn shape_of(sprite: &Sprite, keep: bool) -> PixelShape {
    if keep { sprite.pixel_shape() } else { PixelShape::Square }
}

/// Only for sprites whose pixels are not square, as all images have square ones.
fn shape_box(ui: &mut Ui, sprite: &Sprite, keep: &mut bool) {
    let (label, hint) = match sprite.pixel_shape() {
        PixelShape::Square => return,
        PixelShape::Wide => (t!("export.keep_pixels_double_wide").to_owned(), t!("export.makes_the_image_twice_as_wide").to_owned()),
        PixelShape::High => (t!("export.keep_pixels_double_high").into(), t!("export.makes_the_image_twice_as_high").into()),
        PixelShape::Other(width, height) => (
            t!("export.keep_pixels_width_height", width = width, height = height),
            t!("export.every_pixel_of_the_sprite_takes_width", width = width, height = height),
        ),
    };
    ui.add_space(4.0);
    check_box(ui, keep, &label).on_hover_text(hint);
}

pub(super) fn number_field(ui: &mut Ui, width: f32, label: &str, field: egui::DragValue<'_>) -> egui::Response {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 4.0;
        let label = ui.colored_label(theme::colors().muted, label).id;
        ui.add_sized(vec2(width, 28.0), with_math(field)).labelled_by(label)
    })
    .inner
}

/// For a name with marks in it. While it is empty, it shows the usual one.
fn pattern_field(ui: &mut Ui, width: f32, label: &str, pattern: &mut String, usual: &str) -> egui::Response {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 4.0;
        let label = ui.colored_label(theme::colors().muted, label).id;
        let field = egui::TextEdit::singleline(pattern).hint_text(usual).char_limit(200);
        ui.add(field.desired_width(f32::INFINITY)).labelled_by(label)
    })
    .inner
}

/// Something at the left of a space that is as wide as others above or below.
fn cell(ui: &mut Ui, width: f32, content: impl FnOnce(&mut Ui)) {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(vec2(width, 28.0), layout, |ui| {
        ui.set_width(width);
        content(ui);
    });
}

/// Room for a picture with a text below. Returns where the picture goes.
pub(super) fn picture_box(ui: &mut Ui, height: f32, caption: &str) -> Rect {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 10.0, theme::colors().canvas);
    let below = 28.0;
    let pos = pos2(rect.center().x, rect.bottom() - below / 2.0);
    let (font, muted) = (FontId::proportional(12.0), theme::colors().muted);
    ui.painter().text(pos, Align2::CENTER_CENTER, caption, font, muted);
    response.widget_info(|| {
        WidgetInfo::labeled(Role::Label, true, t!("export.preview_caption", caption = caption))
    });
    let mut room = rect.shrink(14.0);
    room.max.y = rect.bottom() - below;
    room
}

fn explain(ui: &Ui, room: Rect, text: &str) {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout(text.to_owned(), font, theme::colors().text, room.width());
    let pos = room.center() - galley.size() / 2.0;
    ui.painter().galley(pos, galley, theme::colors().text);
    let response = ui.interact(room, ui.scope_id().with("explanation"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
}

/// As large as there is room for. Returns where it is.
pub(super) fn paint_picture(ui: &Ui, room: Rect, texture: &TextureHandle) -> Rect {
    paint_shaped(ui, room, texture, Vec2::splat(1.0))
}

/// The same with pixels that may not be square.
pub(super) fn paint_shaped(ui: &Ui, room: Rect, texture: &TextureHandle, pixel: Vec2) -> Rect {
    let size = texture.resolution_vec2() * pixel;
    let scale = (room.width() / size.x).min(room.height() / size.y);
    // Only whole steps keep all pixels equally large.
    let scale = if scale > 1.0 { scale.floor() } else { scale };
    let size = (size * scale).max(Vec2::splat(1.0));
    let target = Rect::from_min_size((room.center() - size / 2.0).round(), size);
    checker(ui.painter(), target, 6.0);
    let unit = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    ui.painter().image(texture.id(), target, unit, Color32::WHITE);
    target
}

fn caption(sheet: &Sheet, tiles: bool) -> String {
    let (frames, places) = (sheet.frames.len(), sheet.places());
    let text = match (tiles, frames) {
        (true, 1) => t!("export.sheet_with_1_tile", width = sheet.width, height = sheet.height),
        (true, _) => t!("export.sheet_with_tiles", width = sheet.width, height = sheet.height, count = frames),
        (false, 1) => t!("export.sheet_with_1_frame", width = sheet.width, height = sheet.height),
        (false, _) => t!("export.sheet_with_frames", width = sheet.width, height = sheet.height, count = frames),
    };
    match places {
        1 if places < frames => t!("export.in_1_place", sheet = text),
        _ if places < frames => t!("export.in_places", sheet = text, places = places),
        _ => text,
    }
}

/// Leaves out pixels of large images, which would not be seen anyway.
pub(super) fn reduced(image: &Image) -> ColorImage {
    let longest = image.width().max(image.height());
    if longest <= MAX_PREVIEW {
        return to_texture(image);
    }
    let spread = |side: u32| {
        let count = (u64::from(side) * u64::from(MAX_PREVIEW) / u64::from(longest)).max(1) as usize;
        let side = side as usize;
        (count, (0..count).map(move |i| (2 * i + 1) * side / (2 * count)))
    };
    let ((width, columns), (height, rows)) = (spread(image.width()), spread(image.height()));
    let columns: Vec<usize> = columns.collect();
    let start = |row: usize| row * image.width() as usize;
    let pixels = rows.flat_map(|row| columns.iter().map(move |column| start(row) + column));
    let pixels = pixels.map(|i| image.pixels()[i]).collect();
    to_texture(&Image::from_pixels(width as u32, height as u32, pixels))
}

/// Whether a file is what an earlier export has left, which may be replaced.
fn is_sheet_data(path: &Path) -> bool {
    disk::fs::read_to_string(path).is_ok_and(|text| {
        text.trim_start().starts_with('{')
            && ["\"frames\"", "\"meta\"", "\"spriteSourceSize\""].iter().all(|key| text.contains(key))
    })
}
