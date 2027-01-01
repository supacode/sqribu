//! Sprite sheets: many frames in one image, and data about where each one is.

use std::{collections::HashMap, error::Error, fmt, sync::Arc};

use crate::{Bounds, ColorProfile, Frame, Image, ProfileConversion, Properties, Region, Sprite, TRANSPARENT, UserData, Value, cels::Cels, progress::counted};

/// Largest width or height.
const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 1 << 28;
/// How many widths to try when packing.
const ATTEMPTS: usize = 32;

/// How the frames of a sheet are arranged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetLayout {
    #[default]
    Horizontal,
    Vertical,
    /// With a new row for each layer and tag, if those are split.
    Rows,
    Columns,
    /// In whatever order takes the least space.
    Packed,
}

impl SheetLayout {
    pub const ALL: [Self; 5] = [
        Self::Horizontal,
        Self::Vertical,
        Self::Rows,
        Self::Columns,
        Self::Packed,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Horizontal => t!("sheets.horizontal_strip"),
            Self::Vertical => t!("sheets.vertical_strip"),
            Self::Rows => t!("sheets.rows"),
            Self::Columns => t!("sheets.columns"),
            Self::Packed => t!("sheets.packed"),
        }
    }
}

/// Which empty borders to leave out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetTrim {
    #[default]
    None,
    /// Those that all frames have in common, so they stay equally large.
    Sprite,
    /// All of them.
    Frames,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SheetOptions {
    /// A single layer or group, instead of everything visible.
    pub layer: Option<usize>,
    /// The frames of a single tag.
    pub tag: Option<usize>,
    /// Whether each layer has its own frames.
    pub split_layers: bool,
    /// Whether to go tag by tag, leaving out frames without one.
    pub split_tags: bool,
    pub layout: SheetLayout,
    /// Frames per row for [`SheetLayout::Rows`], or per column.
    pub count: Option<u32>,
    /// The size of the sheet, where the layout leaves a choice: the width of
    /// rows, the height of columns, and either or both when packing.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Between the frames and the edge of the sheet.
    pub border: u32,
    /// Between frames.
    pub spacing: u32,
    /// Between the edge of a frame and its picture.
    pub padding: u32,
    pub trim: SheetTrim,
    /// Leaves out only whole cells of the grid when trimming.
    pub trim_to_grid: bool,
    /// Repeats the outermost pixels once more around each frame, so that
    /// neighbours do not shine through when a game scales the sheet.
    pub extrude: bool,
    /// Lets frames that look the same share their place.
    pub merge_duplicates: bool,
    pub ignore_empty: bool,
    pub power_of_two: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SheetError {
    TooLarge,
    DoesNotFit,
    Empty,
}

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => t!("sheets.too_large"),
            Self::DoesNotFit => t!("sheets.frames_dont_fit"),
            Self::Empty => t!("sheets.nothing_to_export"),
        })
    }
}

impl Error for SheetError {}

/// What a sheet takes from one sprite.
#[derive(Clone, Copy, Debug)]
pub struct SheetPart<'a> {
    pub sprite: &'a Sprite,
    /// The name of its file, for marks such as `{title}`.
    pub file: &'a str,
    /// What frames are called. If empty, that depends on what is split, see
    /// [`Sheet::name_pattern`].
    pub pattern: &'a str,
    /// A single layer, tag, or each of them, as in [`SheetOptions`].
    pub layer: Option<usize>,
    pub tag: Option<usize>,
    pub split_layers: bool,
    pub split_tags: bool,
    /// Whether each cell of the grid is a frame. They are not trimmed.
    pub split_grid: bool,
    /// Whether the frames are tiles, so there is nothing to list about them.
    pub tiles: bool,
}

impl<'a> SheetPart<'a> {
    pub fn new(sprite: &'a Sprite, options: &SheetOptions) -> Self {
        let SheetOptions { layer, tag, split_layers, split_tags, .. } = *options;
        Self { sprite, file: "", pattern: "", layer, tag, split_layers, split_tags, split_grid: false, tiles: false }
    }
}

/// A frame of the sprite, or of one of its layers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SheetFrame {
    /// Position of the part it is from.
    pub part: usize,
    /// If layers or tags are split.
    pub layer: Option<usize>,
    pub tag: Option<usize>,
    /// Its position in the sprite.
    pub frame: usize,
    /// Its position within the exported tag, or among all frames.
    pub number: usize,
    /// Which part of the canvas is in the sheet.
    pub source: Region,
    /// The size of all that it was cut out of.
    pub whole: (u32, u32),
    /// Where that is in the sheet, with the padding.
    pub place: Region,
    /// Position in [`Sheet::pictures`].
    picture: usize,
}

/// An arranged sheet that has not been drawn yet.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub width: u32,
    pub height: u32,
    pub frames: Vec<SheetFrame>,
    pictures: Vec<Image>,
    padding: u32,
    extrude: bool,
    /// What the colors stand for. If the sprites do not agree, they are in sRGB.
    color_profile: ColorProfile,
}

impl Sprite {
    pub fn sheet(&self, options: &SheetOptions) -> Result<Sheet, SheetError> {
        Sheet::of(&[SheetPart::new(self, options)], options)
    }
}

/// A frame with its picture, and whether there is anything in that.
type Drawn = (SheetFrame, Image, bool);

impl SheetPart<'_> {
    /// Takes the frames out and trims them. They have no place yet. `pixels`
    /// counts how large all of them are.
    fn draw(&self, part: usize, options: &SheetOptions, pixels: &mut u64) -> Result<Vec<Drawn>, SheetError> {
        let original = self.sprite;
        let whole = self.layer.map(|layer| original.layer_shown_alone(layer));
        let whole = whole.as_ref().unwrap_or(original);
        let layers: Vec<Option<usize>> = if self.split_layers {
            let drawn = |i: &usize| whole.layers[*i].is_artwork() && whole.is_visible(*i);
            (0..whole.layers.len()).filter(drawn).map(Some).collect()
        } else {
            vec![None]
        };
        let tags: Vec<Option<usize>> = match self.tag {
            None if self.split_tags && !original.tags.is_empty() => {
                (0..original.tags.len()).map(Some).collect()
            }
            tag => vec![tag],
        };
        let trim = if self.split_grid { SheetTrim::None } else { options.trim };
        let full = original.full_region();
        let sources = if self.split_grid { original.whole_cells() } else { vec![full] };

        // What each frame shows is looked at before knowing what to cut off.
        let mut drawn = Vec::new();
        let part_of_work = 1.0 / (layers.len() * tags.len()) as f32;
        for (round, layer) in layers.into_iter().enumerate() {
            let single = layer.map(|layer| whole.only_layer(layer));
            let sprite = single.as_ref().unwrap_or(whole);
            for (index, tag) in tags.iter().enumerate() {
                let (from, to) = original.frame_range(*tag);
                let before = (round * tags.len() + index) as f32 * part_of_work;
                for frame in counted(from..to + 1, before..before + part_of_work) {
                    let image = sprite.flatten(frame);
                    let painted = image.painted_region();
                    if painted.is_none() && options.ignore_empty {
                        continue;
                    }
                    for source in &sources {
                        let mut source = *source;
                        let mut whole = (source.width, source.height);
                        if trim != SheetTrim::None {
                            // Something has to stand for an empty frame.
                            let dot = Region { width: 1, height: 1, ..source };
                            source = painted.unwrap_or(dot);
                            if options.trim_to_grid {
                                source = original.cells_around(source);
                            }
                            whole = (full.width, full.height);
                        }
                        let image = if source == full { image.clone() } else { cut_out(&image, source) };
                        *pixels += image.pixels().len() as u64;
                        if *pixels > MAX_PIXELS {
                            return Err(SheetError::TooLarge);
                        }
                        let (layer, tag, number) = (layer, *tag, frame - from);
                        let frame = SheetFrame { part, layer, tag, frame, number, source, whole, place: source, picture: 0 };
                        drawn.push((frame, image, painted.is_some()));
                    }
                }
            }
        }
        if trim == SheetTrim::Sprite {
            let painted = drawn.iter().filter(|(_, _, painted)| *painted);
            let common = painted.map(|(frame, ..)| frame.source).reduce(Region::union);
            let common = common.unwrap_or(full);
            for (frame, image, painted) in &mut drawn {
                let within = painted.then_some(frame.source);
                *image = placed(image, within, common);
                frame.source = common;
            }
        }
        Ok(drawn)
    }
}

impl Sheet {
    /// Puts parts of several sprites in one sheet. What the options say about
    /// layers and tags does not count here, as each part has its own.
    pub fn of(parts: &[SheetPart<'_>], options: &SheetOptions) -> Result<Self, SheetError> {
        let mut frames = Vec::new();
        let mut pictures = Pictures::new(options.merge_duplicates);
        let mut pixels = 0;
        let color_profile = common_profile(parts.iter().map(|part| part.sprite));
        for (index, part) in parts.iter().enumerate() {
            let sprite = part.sprite;
            let conversion = ProfileConversion::new(&sprite.color_profile, &color_profile, sprite.is_gray()).ok().flatten();
            for (mut frame, mut image, _) in part.draw(index, options, &mut pixels)? {
                if let Some(conversion) = &conversion {
                    image = conversion.image(&image);
                }
                frame.picture = pictures.add(image);
                frames.push(frame);
            }
        }
        if frames.is_empty() {
            return Err(SheetError::Empty);
        }
        let pictures = pictures.images;
        // Also the rows and columns that the first use of each belongs to.
        let mut bands = vec![None; pictures.len()];
        for frame in &frames {
            bands[frame.picture].get_or_insert((frame.part, frame.layer, frame.tag));
        }

        let extra = 2 * (options.padding + u32::from(options.extrude));
        let sizes: Vec<(u32, u32)> =
            pictures.iter().map(|image| (image.width() + extra, image.height() + extra)).collect();
        let split = |i: usize| bands[i] != bands[i - 1];
        let (corners, size) = arrange(&sizes, split, options)?;
        for frame in &mut frames {
            let (x, y) = corners[frame.picture];
            let (width, height) = sizes[frame.picture];
            let edge = u32::from(options.extrude);
            frame.place = Region {
                x: x + edge,
                y: y + edge,
                width: width - 2 * edge,
                height: height - 2 * edge,
            };
        }
        Ok(Sheet {
            width: size.0,
            height: size.1,
            frames,
            pictures,
            padding: options.padding,
            extrude: options.extrude,
            color_profile,
        })
    }
}

/// The color profile for pictures of several sprites in one: theirs if they all
/// have the same, and otherwise sRGB. The pictures are not grayscale any more.
fn common_profile<'a>(mut sprites: impl Iterator<Item = &'a Sprite>) -> ColorProfile {
    let first = sprites.next().map(|sprite| &sprite.color_profile);
    let first = first.filter(|first| !first.is_for_grays() && sprites.all(|sprite| sprite.color_profile == **first));
    first.cloned().unwrap_or_default()
}

impl Sprite {
    /// A sprite that has the tiles of a tileset for its frames, so that they can
    /// become a sheet. The first one is always blank.
    pub fn tiles_as_frames(&self, tileset: usize) -> Self {
        let set = &self.tilesets[tileset];
        let mut tiles = Self::new(set.tile_width, set.tile_height);
        tiles.frames = vec![Frame::default(); set.tiles.len()];
        tiles.layers[0].name = set.name.clone();
        tiles.layers[0].cels = Cels::of(set.tiles.clone());
        tiles.color_mode = self.color_mode;
        tiles.color_profile = self.color_profile.clone();
        tiles.palette = Arc::clone(&self.palette);
        tiles
    }

    /// All cells of the grid that are entirely on the canvas, row by row.
    fn whole_cells(&self) -> Vec<Region> {
        let grid = self.grid;
        let starts = |offset: i32, size: u32, end: u32| {
            (offset.rem_euclid(size as i32) as u32..end).step_by(size as usize).filter(move |start| start + size <= end)
        };
        let (width, height) = (grid.width as u32, grid.height as u32);
        let rows = starts(grid.y, height, self.height);
        rows.flat_map(|y| starts(grid.x, width, self.width).map(move |x| Region { x, y, width, height })).collect()
    }

    /// The part of the canvas that whole cells of the grid cover.
    fn cells_around(&self, region: Region) -> Region {
        let cells = self.grid.cells_around(region.into());
        let side = |from: i32, length: i32, most: u32| {
            let end = (from + length).clamp(0, most as i32) as u32;
            let start = from.max(0) as u32;
            (start, end - start)
        };
        let ((x, width), (y, height)) =
            (side(cells.x, cells.width, self.width), side(cells.y, cells.height, self.height));
        Region { x, y, width, height }
    }
}

/// The different pictures of a sheet.
struct Pictures {
    images: Vec<Image>,
    known: Option<HashMap<Image, usize>>,
}

impl Pictures {
    fn new(merge: bool) -> Self {
        Self {
            images: Vec::new(),
            known: merge.then(HashMap::new),
        }
    }

    /// Returns the position of the picture.
    fn add(&mut self, image: Image) -> usize {
        let next = self.images.len();
        if let Some(known) = &mut self.known {
            if let Some(index) = known.get(&image) {
                return *index;
            }
            known.insert(image.clone(), next);
        }
        self.images.push(image);
        next
    }
}

fn bounds(region: Region) -> Bounds {
    Bounds {
        x: region.x as i32,
        y: region.y as i32,
        width: region.width as i32,
        height: region.height as i32,
    }
}

fn cut_out(image: &Image, region: Region) -> Image {
    Image::from_fn(bounds(region), |x, y| image.get(x, y).unwrap_or(TRANSPARENT))
}

/// An image that covers `region` with one that is at `from`, if it is anywhere.
fn placed(image: &Image, from: Option<Region>, region: Region) -> Image {
    Image::from_fn(bounds(region), |x, y| {
        let pixel = from.and_then(|from| image.get(x - from.x as i32, y - from.y as i32));
        pixel.unwrap_or(TRANSPARENT)
    })
}

type Corner = (u32, u32);

/// Finds a place for everything. `split` is whether something goes in another
/// row or column than the one before it. Also returns the size of the sheet.
fn arrange(
    sizes: &[(u32, u32)],
    split: impl Fn(usize) -> bool,
    options: &SheetOptions,
) -> Result<(Vec<Corner>, (u32, u32)), SheetError> {
    let swap = |(a, b): (u32, u32)| (b, a);
    let turned: Vec<(u32, u32)> = sizes.iter().copied().map(swap).collect();
    let turn = |corners: Vec<Corner>| corners.into_iter().map(swap).collect();
    let (width, height, count) = (options.width, options.height, options.count);
    let (corners, fixed): (Vec<Corner>, _) = match options.layout {
        SheetLayout::Horizontal => (in_rows(sizes, |_| false, None, None, options)?, (None, None)),
        SheetLayout::Vertical => {
            (turn(in_rows(&turned, |_| false, None, None, options)?), (None, None))
        }
        SheetLayout::Rows => (in_rows(sizes, split, count, width, options)?, (width, None)),
        SheetLayout::Columns => {
            (turn(in_rows(&turned, split, count, height, options)?), (None, height))
        }
        // Packing fills a width; a fixed height is the same on its side.
        SheetLayout::Packed if width.is_none() && height.is_some() => {
            (turn(packed(&turned, height, options)?), (None, height))
        }
        SheetLayout::Packed => (packed(sizes, width, options)?, (width, height)),
    };
    let end = |along: fn((u32, u32)) -> u32| {
        let ends = corners.iter().zip(sizes).map(|(corner, size)| along(*corner) + along(*size));
        ends.max().unwrap_or(0) + options.border
    };
    let side = |needed: u32, fixed: Option<u32>| {
        if fixed.is_some_and(|fixed| fixed < needed) {
            return Err(SheetError::DoesNotFit);
        }
        Ok(rounded(fixed.unwrap_or(needed), options))
    };
    let size = (side(end(|a| a.0), fixed.0)?, side(end(|a| a.1), fixed.1)?);
    if size.0.max(size.1) > MAX_SIDE || u64::from(size.0) * u64::from(size.1) > MAX_PIXELS {
        return Err(SheetError::TooLarge);
    }
    Ok((corners, size))
}

fn rounded(side: u32, options: &SheetOptions) -> u32 {
    if options.power_of_two { side.next_power_of_two() } else { side }
}

/// Side by side, going on in another row when there are enough or the next one
/// would be too far to the right.
fn in_rows(
    sizes: &[(u32, u32)],
    split: impl Fn(usize) -> bool,
    count: Option<u32>,
    width: Option<u32>,
    options: &SheetOptions,
) -> Result<Vec<Corner>, SheetError> {
    let border = options.border;
    let (mut x, mut y, mut tallest, mut in_row) = (border, border, 0, 0);
    let mut corners = Vec::with_capacity(sizes.len());
    for (index, size) in sizes.iter().enumerate() {
        let too_far = |x: u32| width.is_some_and(|width| x + size.0 + border > width);
        if in_row > 0 && (count == Some(in_row) || too_far(x) || split(index)) {
            x = border;
            y += tallest + options.spacing;
            (tallest, in_row) = (0, 0);
        }
        // More would overflow sooner or later.
        if x.max(y) > MAX_SIDE {
            return Err(SheetError::TooLarge);
        }
        corners.push((x, y));
        x += size.0 + options.spacing;
        tallest = tallest.max(size.1);
        in_row += 1;
    }
    Ok(corners)
}

/// As tightly as possible. Without a width, it tries some.
fn packed(
    sizes: &[(u32, u32)],
    width: Option<u32>,
    options: &SheetOptions,
) -> Result<Vec<Corner>, SheetError> {
    let (border, spacing) = (options.border, options.spacing);
    // The space next to a frame counts as part of it, also at the end.
    let spaced: Vec<(u32, u32)> = sizes.iter().map(|size| (size.0 + spacing, size.1 + spacing)).collect();
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|i| std::cmp::Reverse((spaced[*i].1, spaced[*i].0)));
    let widest = spaced.iter().map(|size| size.0).max().unwrap_or(0);
    let area: u64 = spaced.iter().map(|size| u64::from(size.0) * u64::from(size.1)).sum();
    if area > MAX_PIXELS {
        return Err(SheetError::TooLarge);
    }
    let outside = 2 * border;
    let widths = match width {
        Some(width) => vec![(width + spacing).saturating_sub(outside)],
        None => {
            // Those where a number of frames ends exactly. Wider than about two
            // squares would be a strip.
            let most = (area as f64).sqrt() as u32 * 3 / 2;
            let mut widths = vec![widest];
            let mut sum = 0;
            for index in &order {
                sum += spaced[*index].0;
                if sum > most.max(widest) || sum + outside > MAX_SIDE + spacing {
                    break;
                }
                widths.push(sum.max(widest));
            }
            if options.power_of_two {
                let powers = (0..=14).map(|power| (1 << power) + spacing);
                widths.extend(powers.filter_map(|w| w.checked_sub(outside)).filter(|w| *w >= widest));
            }
            widths.sort_unstable();
            widths.dedup();
            // The ones close to a square are the most promising.
            let square = (area as f64).sqrt() as u32;
            widths.sort_by_key(|width| width.abs_diff(square));
            widths.truncate(ATTEMPTS);
            widths
        }
    };
    let attempts = widths.into_iter().filter(|width| *width >= widest).map(|width| {
        let corners = fill(&spaced, &order, width);
        let end = |along: fn((u32, u32)) -> u32| {
            let ends = corners.iter().zip(sizes).map(|(corner, size)| along(*corner) + along(*size));
            rounded(ends.max().unwrap_or(0) + outside, options)
        };
        let (width, height) = (end(|a| a.0), end(|a| a.1));
        // Of equally large ones, the one closer to a square, and rather wide.
        ((u64::from(width) * u64::from(height), width.max(height), height), corners)
    });
    let best = attempts.min_by_key(|(score, _)| *score);
    let (_, corners) = best.ok_or(SheetError::DoesNotFit)?;
    Ok(corners.into_iter().map(|(x, y)| (x + border, y + border)).collect())
}

/// Puts one after the other where it gets the least far down, without going
/// back to holes that are left behind.
fn fill(sizes: &[(u32, u32)], order: &[usize], width: u32) -> Vec<Corner> {
    // How far down it is taken, from left to right: where each step begins and
    // its height.
    let mut steps = vec![(0, 0)];
    let mut corners = vec![(0, 0); sizes.len()];
    for index in order {
        let (w, h) = sizes[*index];
        let spots = (0..steps.len()).take_while(|i| steps[*i].0 + w <= width).map(|i| {
            let left: u32 = steps[i].0;
            let under = steps[i..].iter().take_while(|step| step.0 < left + w);
            (under.map(|step| step.1).max().unwrap_or(0), left, i)
        });
        let (top, left, first) = spots.min().unwrap_or((0, 0, 0));
        corners[*index] = (left, top);
        let right = left + w;
        let covered = steps[first..].iter().take_while(|step| step.0 < right).count();
        // The last step that it covers may go on behind it.
        let rest = steps[first + covered - 1].1;
        let goes_on = right < steps.get(first + covered).map_or(width, |step| step.0);
        let new = [(left, top + h), (right, rest)];
        steps.splice(first..first + covered, new.into_iter().take(1 + usize::from(goes_on)));
    }
    corners
}

impl Sheet {
    /// Draws the sheet.
    pub fn image(&self) -> Image {
        let width = self.width as usize;
        let mut pixels = vec![TRANSPARENT; width * self.height as usize];
        let mut done = vec![false; self.pictures.len()];
        for frame in &self.frames {
            if std::mem::replace(&mut done[frame.picture], true) {
                continue;
            }
            let image = &self.pictures[frame.picture];
            let (w, h) = (image.width() as usize, image.height() as usize);
            let left = (frame.place.x + self.padding) as usize;
            let top = (frame.place.y + self.padding) as usize;
            for (y, row) in image.pixels().chunks_exact(w).enumerate() {
                let start = (top + y) * width + left;
                pixels[start..start + w].copy_from_slice(row);
                if self.extrude {
                    pixels[start - 1] = row[0];
                    pixels[start + w] = row[w - 1];
                }
            }
            if self.extrude {
                // The rows already have their ends.
                let row = |y: usize| y * width + left - 1..y * width + left + w + 1;
                pixels.copy_within(row(top), row(top - 1).start);
                pixels.copy_within(row(top + h - 1), row(top + h).start);
            }
        }
        Image::from_pixels(self.width, self.height, pixels)
    }

    /// What the colors of the image stand for.
    pub fn color_profile(&self) -> &ColorProfile {
        &self.color_profile
    }

    /// The same as a sprite, which also has the color profile.
    pub fn sprite(&self) -> Sprite {
        Sprite { color_profile: self.color_profile.clone(), ..Sprite::from_image(self.image()) }
    }

    /// How many places are taken, which is less than there are frames if some
    /// share theirs.
    pub fn places(&self) -> usize {
        self.pictures.len()
    }
}

// The data that goes with a sheet.

/// How the frames are listed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SheetData {
    /// By their names.
    #[default]
    Hash,
    Array,
}

/// What data about a sheet tells besides the frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SheetLists {
    pub tags: bool,
    /// Those that are visible, with the groups they are in.
    pub layers: bool,
    pub slices: bool,
}

/// The names that data about a sheet mentions.
#[derive(Clone, Copy, Debug)]
pub struct SheetNames<'a> {
    /// The file name of the sheet.
    pub image: &'a str,
    /// The file name of the sprite.
    pub sprite: &'a str,
    /// What frames are called, with marks such as `{frame}`. See
    /// [`Sheet::name_pattern`].
    pub pattern: &'a str,
    /// The same for tags. Usually just `{tag}`.
    pub tags: &'a str,
}

impl Sheet {
    /// What frames are called unless told otherwise.
    pub fn name_pattern(sprite: &Sprite, options: &SheetOptions) -> String {
        let tags = options.split_tags && options.tag.is_none() && !sprite.tags.is_empty();
        usual_pattern(options.split_layers, tags, sprite.frames.len() > 1)
    }

    /// Describes the sheet in the JSON format of Aseprite, which many engines
    /// and tools read. If only a tag was exported, frame numbers count from its
    /// start.
    pub fn data(
        &self,
        sprite: &Sprite,
        options: &SheetOptions,
        format: SheetData,
        names: SheetNames<'_>,
    ) -> String {
        let part = SheetPart { file: names.sprite, pattern: names.pattern, ..SheetPart::new(sprite, options) };
        let lists = SheetLists { tags: true, layers: true, slices: true };
        self.data_of(&[part], format, Some(names.image), names.tags, lists)
    }

    /// The same for several sprites, which have to be those of the sheet. Without
    /// the name of an image, it says nothing about that.
    pub fn data_of(
        &self,
        parts: &[SheetPart<'_>],
        format: SheetData,
        image: Option<&str>,
        tag_names: &str,
        lists: SheetLists,
    ) -> String {
        let mut taken = HashMap::new();
        let frames = self.frames.iter().map(|frame| {
            let part = &parts[frame.part];
            let name = unique(frame_name(part, frame), &mut taken);
            let name = text(&name);
            let (width, height) = frame.whole;
            let fields = format!(
                "    \"frame\": {},\n    \"rotated\": false,\n    \"trimmed\": {},\n    \
                 \"spriteSourceSize\": {},\n    \"sourceSize\": {},\n    \"duration\": {}\n   }}",
                rectangle(bounds(frame.place)),
                frame.source != Region { x: 0, y: 0, width, height },
                rectangle(bounds(frame.source)),
                dimensions(width, height),
                part.sprite.frames[frame.frame].duration_ms,
            );
            match format {
                SheetData::Hash => format!("   {name}: {{\n{fields}"),
                SheetData::Array => format!("   {{\n    \"filename\": {name},\n{fields}"),
            }
        });
        let frames = frames.collect::<Vec<_>>().join(",\n");
        let (open, close) = match format {
            SheetData::Hash => ('{', '}'),
            SheetData::Array => ('[', ']'),
        };
        let list = |name: &str, wanted: bool, entries: &dyn Fn(&SheetPart<'_>) -> Vec<String>| {
            wanted.then(|| {
                let entries = parts.iter().filter(|part| !part.tiles).flat_map(entries);
                let entries: Vec<_> = entries.map(|entry| format!("\n   {entry}")).collect();
                format!("  \"{name}\": [{}\n  ]", entries.join(","))
            })
        };
        let meta = [
            Some(format!("  \"app\": {}", text(crate::brand::APP_NAME))),
            Some(format!("  \"version\": {}", text(env!("CARGO_PKG_VERSION")))),
            image.map(|image| format!("  \"image\": {}", text(image))),
            Some("  \"format\": \"RGBA8888\"".to_owned()),
            Some(format!("  \"size\": {}", dimensions(self.width, self.height))),
            Some("  \"scale\": \"1\"".to_owned()),
            list("frameTags", lists.tags, &|part| tags(part, tag_names)),
            list("layers", lists.layers, &layers),
            list("slices", lists.slices, &|part| slices(part.sprite, part.tag)),
        ];
        let meta: Vec<String> = meta.into_iter().flatten().collect();
        format!(
            "{{ \"frames\": {open}\n{frames}\n {close},\n \"meta\": {{\n{}\n }}\n}}\n",
            meta.join(",\n")
        )
    }
}

/// Entries with the same name would replace each other.
fn unique(name: String, taken: &mut HashMap<String, usize>) -> String {
    let mut result = name.clone();
    while taken.contains_key(&result) {
        let count = taken.entry(name.clone()).or_insert(1);
        *count += 1;
        result = format!("{name} ({count})");
    }
    taken.insert(result.clone(), 1);
    result
}

/// The file name of the sprite, for marks that stand for parts of it.
fn file_mark(file: &str, mark: &str) -> Option<String> {
    let (folder, name) = file.rsplit_once(['/', std::path::MAIN_SEPARATOR]).unwrap_or((".", file));
    let (title, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    match mark {
        "fullname" => Some(file.to_owned()),
        "path" => Some(folder.to_owned()),
        "title" => Some(title.to_owned()),
        "name" => Some(name.to_owned()),
        "extension" => Some(extension.to_owned()),
        _ => None,
    }
}

/// Tags with the same name keep that, as they do in the sprite.
fn tag_name(pattern: &str, file: &str, tag: &crate::Tag) -> String {
    fill_in(pattern, |mark| match mark {
        "tag" | "innertag" => Some(tag.name.clone()),
        _ => file_mark(file, mark),
    })
}

fn frame_name(part: &SheetPart<'_>, frame: &SheetFrame) -> String {
    let SheetFrame { layer, tag, frame, number, .. } = *frame;
    let (first, last) = part.sprite.frame_range(tag);
    let usual;
    let pattern = if part.pattern.is_empty() {
        usual = usual_pattern(layer.is_some(), tag.is_some(), last > first);
        &usual
    } else {
        part.pattern
    };
    named(part.sprite, pattern, part.file, Named { layer, tag, frame, number })
}

fn usual_pattern(layer: bool, tag: bool, frame: bool) -> String {
    let marks = [(layer, " ({layer})"), (tag, " #{tag}"), (frame, " {frame}")];
    let marks: String = marks.iter().filter(|(on, _)| *on).map(|(_, mark)| *mark).collect();
    format!("{{title}}{marks}.{{extension}}")
}

/// What a name is for. The number is what `{frame}` starts at 0 with.
pub(crate) struct Named {
    pub(crate) layer: Option<usize>,
    pub(crate) tag: Option<usize>,
    pub(crate) frame: usize,
    pub(crate) number: usize,
}

/// Fills in a pattern for a frame. `file` is the name that `{title}` is from.
pub(crate) fn named(sprite: &Sprite, pattern: &str, file: &str, frame: Named) -> String {
    let layer = frame.layer.map(|layer| sprite.layers[layer].name.as_str());
    let group = frame.layer.and_then(|layer| sprite.parents(layer).next());
    let around = || sprite.tags.iter().filter(|tag| tag.contains(frame.frame));
    let inner = around().min_by_key(|tag| tag.to - tag.from);
    let outer = around().max_by_key(|tag| tag.to - tag.from);
    let tag = frame.tag.map(|tag| &sprite.tags[tag]).or(inner);
    fill_in(pattern, |mark| {
        Some(match mark {
            "title" | "name" | "extension" | "path" | "fullname" => file_mark(file, mark)?,
            "layer" => layer.unwrap_or_default().to_owned(),
            "group" => group.map(|group| sprite.layers[group].name.clone()).unwrap_or_default(),
            "tag" | "innertag" => tag.map(|tag| tag.name.clone()).unwrap_or_default(),
            "outertag" => outer.map(|tag| tag.name.clone()).unwrap_or_default(),
            "duration" => sprite.frames[frame.frame].duration_ms.to_string(),
            _ => {
                let (digits, number) = if let Some(digits) = mark.strip_prefix("frame") {
                    (digits, frame.number)
                } else {
                    let start = tag.map_or(frame.frame - frame.number, |tag| tag.from);
                    (mark.strip_prefix("tagframe")?, frame.frame - start)
                };
                // `{frame001}` counts from 1, with three digits.
                let first: usize = if digits.is_empty() { 0 } else { digits.parse().ok()? };
                let number = first.checked_add(number)?;
                // Nobody needs more digits than that.
                let length = digits.len().min(20);
                format!("{number:0length$}")
            }
        })
    })
}

/// Replaces marks such as `{title}` in a pattern. Those without a value stay as
/// they are.
pub fn fill_in(pattern: &str, mark: impl Fn(&str) -> Option<String>) -> String {
    let mut result = String::new();
    let mut rest = pattern;
    while let Some(open) = rest.find('{') {
        result += &rest[..open];
        rest = &rest[open..];
        let found = rest.find('}').and_then(|close| Some((mark(&rest[1..close])?, close + 1)));
        let (value, length) = found.unwrap_or(("{".to_owned(), 1));
        result += &value;
        rest = &rest[length..];
    }
    result + rest
}

fn text(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out += &format!("\\u{:04x}", u32::from(c)),
            c => out.push(c),
        }
    }
    out + "\""
}

fn dimensions(width: u32, height: u32) -> String {
    format!("{{ \"w\": {width}, \"h\": {height} }}")
}

fn rectangle(bounds: Bounds) -> String {
    let Bounds { x, y, width, height } = bounds;
    format!("{{ \"x\": {x}, \"y\": {y}, \"w\": {width}, \"h\": {height} }}")
}

/// The color, text and properties of something, as far as it has them.
fn user_data(data: &UserData) -> Vec<String> {
    let mut fields = Vec::new();
    if let Some([r, g, b, a]) = data.color {
        fields.push(format!("\"color\": \"#{r:02x}{g:02x}{b:02x}{a:02x}\""));
    }
    if !data.text.is_empty() {
        fields.push(format!("\"data\": {}", text(&data.text)));
    }
    let mut all = data.properties.clone();
    for (name, properties) in data.extensions.iter() {
        // Under the name of the extension, unless a property is already called that.
        if data.properties.iter().all(|(other, _)| other != name) {
            all.push((name.to_owned(), Value::Map(properties.clone())));
        }
    }
    if !all.is_empty() {
        fields.push(format!("\"properties\": {}", properties(&all)));
    }
    fields
}

fn properties(properties: &Properties) -> String {
    let entries: Vec<String> =
        properties.iter().map(|(name, value)| format!("{}: {}", text(name), property(value))).collect();
    format!("{{ {} }}", entries.join(", "))
}

fn property(value: &Value) -> String {
    match value {
        Value::Bool(on) => on.to_string(),
        Value::Whole(value) => value.to_string(),
        // There is no way to write the others.
        Value::Decimal(value) if value.get().is_finite() => format!("{value:?}"),
        Value::Decimal(_) => "null".into(),
        Value::Text(value) => text(value),
        Value::Uuid(id) => text(&id.to_string()),
        Value::Point([x, y]) => format!("{{ \"x\": {x}, \"y\": {y} }}"),
        Value::Size([width, height]) => format!("{{ \"w\": {width}, \"h\": {height} }}"),
        Value::Rect([x, y, width, height]) => {
            rectangle(Bounds { x: *x, y: *y, width: *width, height: *height })
        }
        Value::List(values) => {
            let values: Vec<String> = values.iter().map(property).collect();
            format!("[{}]", values.join(", "))
        }
        Value::Map(map) => properties(map),
    }
}

fn tags(part: &SheetPart<'_>, pattern: &str) -> Vec<String> {
    let SheetPart { sprite, tag: only, file, .. } = *part;
    let (first, last) = sprite.frame_range(only);
    let tags = sprite.tags.iter().filter(|tag| first <= tag.from && tag.to <= last);
    let describe = |tag: &crate::Tag| {
        let direction = match tag.direction {
            crate::Direction::Forward => "forward",
            crate::Direction::Reverse => "reverse",
            crate::Direction::PingPong => "pingpong",
            crate::Direction::PingPongReverse => "pingpong_reverse",
        };
        let repeat = match tag.repeat {
            0 => String::new(),
            repeat => format!("\"repeat\": \"{repeat}\", "),
        };
        format!(
            "{{ \"name\": {}, \"from\": {}, \"to\": {}, \"direction\": \"{direction}\", {repeat}{} }}",
            text(&tag_name(pattern, file, tag)),
            tag.from - first,
            tag.to - first,
            user_data(&tag.user_data()).join(", "),
        )
    };
    tags.map(describe).collect()
}

/// The visible layers from bottom to top, each group before what is in it.
fn layers(part: &SheetPart<'_>) -> Vec<String> {
    let sprite = part.sprite;
    let (first, last) = sprite.frame_range(part.tag);
    let single = part.layer.map(|layer| sprite.layer_shown_alone(layer));
    let sprite = single.as_ref().unwrap_or(sprite);
    let mut listed: Vec<usize> = Vec::new();
    // Bases that are only there for their shape are not in the picture.
    let is_shape = |layer: usize| std::iter::once(layer).chain(sprite.parents(layer)).any(|layer| sprite.layers[layer].only_shape);
    for layer in (0..sprite.layers.len())
        .filter(|layer| sprite.is_visible(*layer) && !sprite.layers[*layer].is_reference() && !is_shape(*layer)) {
        let mut chain: Vec<usize> = sprite.parents(layer).collect();
        chain.reverse();
        chain.push(layer);
        for layer in chain {
            if !listed.contains(&layer) {
                listed.push(layer);
            }
        }
    }
    let describe = |index: usize| {
        let layer = &sprite.layers[index];
        let mut fields = vec![format!("\"name\": {}", text(&layer.name))];
        if let Some(group) = sprite.parents(index).next() {
            fields.push(format!("\"group\": {}", text(&sprite.layers[group].name)));
        }
        if !layer.is_group() {
            fields.push(format!("\"opacity\": {}", layer.opacity));
            fields.push(format!("\"blendMode\": \"{}\"", blend_name(layer.blend)));
        }
        // To the closest one before it in the same group that is not.
        if sprite.base_of(index).is_some_and(|base| !is_shape(base)) {
            fields.push("\"clipped\": true".to_owned());
        }
        fields.extend(user_data(&layer.user_data));
        if !layer.is_group() {
            // Only what the images alone do not tell.
            let cels: Vec<String> = (first..=last)
                .filter(|frame| layer.z_index(*frame) != 0 || !layer.cel_user_data(*frame).is_empty())
                .map(|frame| {
                    let mut fields = vec![format!("\"frame\": {}", frame - first)];
                    if layer.cel_opacity(frame) != 255 {
                        fields.push(format!("\"opacity\": {}", layer.cel_opacity(frame)));
                    }
                    if layer.z_index(frame) != 0 {
                        fields.push(format!("\"zIndex\": {}", layer.z_index(frame)));
                    }
                    fields.extend(user_data(layer.cel_user_data(frame)));
                    format!("{{ {} }}", fields.join(", "))
                })
                .collect();
            if !cels.is_empty() {
                fields.push(format!("\"cels\": [{}]", cels.join(", ")));
            }
        }
        format!("{{ {} }}", fields.join(", "))
    };
    listed.into_iter().map(describe).collect()
}

fn blend_name(blend: crate::BlendMode) -> String {
    use crate::BlendMode;
    let name = blend.id();
    match blend {
        BlendMode::Hue | BlendMode::Saturation | BlendMode::Color | BlendMode::Luminosity => {
            format!("hsl_{name}")
        }
        _ => name.to_owned(),
    }
}

fn slices(sprite: &Sprite, only: Option<usize>) -> Vec<String> {
    let (first, last) = sprite.frame_range(only);
    let describe = |slice: &crate::Slice| {
        // The one that is in effect when it starts comes first.
        let start = slice.key(first).map(|key| (0, key));
        let later = slice.keys().iter().filter(|key| first < key.frame && key.frame <= last);
        let keys = start.into_iter().chain(later.map(|key| (key.frame - first, key)));
        let keys: Vec<String> = keys
            .map(|(frame, key)| {
                let mut fields = vec![
                    format!("\"frame\": {frame}"),
                    format!("\"bounds\": {}", rectangle(key.bounds)),
                ];
                if let Some(center) = key.center {
                    fields.push(format!("\"center\": {}", rectangle(center)));
                }
                if let Some((x, y)) = key.pivot {
                    fields.push(format!("\"pivot\": {{ \"x\": {x}, \"y\": {y} }}"));
                }
                format!("{{ {} }}", fields.join(", "))
            })
            .collect();
        format!(
            "{{ \"name\": {}, {}, \"keys\": [{}] }}",
            text(&slice.name),
            user_data(&slice.user_data()).join(", "),
            keys.join(", ")
        )
    };
    sprite.slices.iter().map(describe).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Direction, Document, Tag};

    const RED: Color = [255, 0, 0, 255];
    const BLUE: Color = [0, 0, 255, 255];

    fn tag(name: &str, from: usize, to: usize) -> Tag {
        Tag {
            name: name.into(),
            from,
            to,
            direction: Direction::PingPong,
            repeat: 0,
            color: [1, 2, 3, 255],
            text: String::new(),
            properties: Properties::new(),
            extensions: Default::default(),
            key: Default::default(),
        }
    }

    /// Five frames of 4×4 with a dot at (frame, 1); the third one is empty and
    /// the last looks like the one before.
    fn document() -> Document {
        let mut doc = Document::new(4, 4);
        for frame in 0..5 {
            if frame > 0 {
                doc.add_frame(false);
            }
            if frame != 2 {
                doc.stamp(frame.min(3), 1, 1, RED);
            }
            doc.commit();
        }
        doc
    }

    fn places(sheet: &Sheet) -> Vec<(u32, u32)> {
        sheet.frames.iter().map(|frame| (frame.place.x, frame.place.y)).collect()
    }

    /// Every frame has to be found again at its place.
    fn check(sprite: &Sprite, options: &SheetOptions) -> Sheet {
        let sheet = sprite.sheet(options).unwrap();
        let image = sheet.image();
        assert_eq!((image.width(), image.height()), (sheet.width, sheet.height));
        for frame in &sheet.frames {
            let shown = frame.layer.map_or(sprite.clone(), |layer| sprite.only_layer(layer));
            let picture = shown.flatten(frame.frame);
            let (padding, source) = (options.padding as i32, frame.source);
            assert_eq!(frame.place.width, source.width + 2 * options.padding);
            assert_eq!(frame.place.height, source.height + 2 * options.padding);
            let edge = i32::from(options.extrude);
            let (width, height) = (source.width as i32, source.height as i32);
            for y in -edge..height + edge {
                for x in -edge..width + edge {
                    let from = (x.clamp(0, width - 1), y.clamp(0, height - 1));
                    let expected =
                        picture.get(source.x as i32 + from.0, source.y as i32 + from.1);
                    let left = frame.place.x as i32 + padding;
                    let top = frame.place.y as i32 + padding;
                    assert_eq!(image.get(left + x, top + y), expected);
                }
            }
        }
        sheet
    }

    #[test]
    fn strips_rows_and_columns() {
        let doc = document();
        let sheet = |options: SheetOptions| check(doc.sprite(), &options);
        let strip = sheet(SheetOptions::default());
        assert_eq!((strip.width, strip.height), (20, 4));
        let layout = SheetLayout::Vertical;
        let strip = sheet(SheetOptions { layout, ..Default::default() });
        assert_eq!((strip.width, strip.height), (4, 20));

        let layout = SheetLayout::Rows;
        let rows = sheet(SheetOptions { layout, count: Some(2), border: 1, spacing: 3, ..Default::default() });
        assert_eq!(places(&rows), [(1, 1), (8, 1), (1, 8), (8, 8), (1, 15)]);
        assert_eq!((rows.width, rows.height), (13, 20));
        let rows = sheet(SheetOptions { layout, width: Some(15), ..Default::default() });
        assert_eq!(places(&rows), [(0, 0), (4, 0), (8, 0), (0, 4), (4, 4)]);
        assert_eq!((rows.width, rows.height), (15, 8));

        let layout = SheetLayout::Columns;
        let columns = sheet(SheetOptions { layout, count: Some(3), power_of_two: true, ..Default::default() });
        assert_eq!(places(&columns), [(0, 0), (0, 4), (0, 8), (4, 0), (4, 4)]);
        assert_eq!((columns.width, columns.height), (8, 16));
    }

    #[test]
    fn tiles_of_a_tileset() {
        let mut doc = Document::new(4, 2);
        for (x, color) in [(0, RED), (2, BLUE)] {
            doc.stamp(x, 0, 1, color);
        }
        doc.commit();
        doc.convert_to_indexed();
        doc.convert_to_tilemap(0, None, 2, 2).unwrap();
        let name = doc.sprite().tilesets()[0].name.clone();
        let tiles = doc.sprite().tiles_as_frames(0);
        let options = SheetOptions { layout: SheetLayout::Rows, count: Some(2), ..Default::default() };
        let sheet = check(&tiles, &options);
        assert_eq!(places(&sheet), [(0, 0), (2, 0), (0, 2)]);
        let image = sheet.image();
        assert_eq!([image.get(0, 0), image.get(2, 0), image.get(0, 2)], [Some(TRANSPARENT), Some(RED), Some(BLUE)]);
        let names = SheetNames { image: "a.png", sprite: "map.aseprite", pattern: "{title} {frame}", tags: "" };
        let data = sheet.data(&tiles, &options, SheetData::Hash, names);
        assert!(data.contains("\"map 2\": {") && data.contains(&format!("{{ \"name\": {}", text(&name))));
        let options = SheetOptions { ignore_empty: true, ..options };
        assert_eq!(tiles.sheet(&options).unwrap().frames.len(), 2);
    }

    #[test]
    fn padding_and_extruding() {
        let doc = document();
        let options = SheetOptions { padding: 2, extrude: true, border: 1, spacing: 1, ..Default::default() };
        let sheet = check(doc.sprite(), &options);
        // A pixel of border and one of the edge.
        assert_eq!(places(&sheet)[..2], [(2, 2), (13, 2)]);
        assert_eq!((sheet.width, sheet.height), (2 + 5 * 10 + 4, 12));
    }

    #[test]
    fn trimming_merging_and_skipping() {
        let doc = document();
        let sheet = |options: SheetOptions| check(doc.sprite(), &options);
        let trimmed = sheet(SheetOptions { trim: SheetTrim::Sprite, ..Default::default() });
        assert_eq!((trimmed.width, trimmed.height), (20, 1));
        assert_eq!(trimmed.frames[2].source, Region { x: 0, y: 1, width: 4, height: 1 });

        let trim = SheetTrim::Frames;
        let trimmed = sheet(SheetOptions { trim, ..Default::default() });
        assert_eq!((trimmed.width, trimmed.places()), (5, 5));
        assert_eq!(trimmed.frames[3].source, Region { x: 3, y: 1, width: 1, height: 1 });
        // One for the dots and one for the empty frame.
        let merged = sheet(SheetOptions { trim, merge_duplicates: true, ..Default::default() });
        assert_eq!((merged.frames.len(), merged.places()), (5, 2));
        let merged = sheet(SheetOptions { merge_duplicates: true, ..Default::default() });
        assert_eq!(places(&merged)[3], places(&merged)[4]);
        let skipped = sheet(SheetOptions { ignore_empty: true, ..Default::default() });
        assert_eq!(skipped.frames.iter().map(|f| f.frame).collect::<Vec<_>>(), [0, 1, 3, 4]);
    }

    #[test]
    fn trimming_by_whole_cells() {
        let mut doc = document();
        doc.set_grid(crate::Grid { x: 1, y: 1, width: 2, height: 2, ..crate::Grid::default() });
        let sheet = |trim| check(doc.sprite(), &SheetOptions { trim, trim_to_grid: true, ..Default::default() });
        // The dots are in the cells from 1 to 2, or 3 on, which the canvas cuts off.
        let sources: Vec<_> = sheet(SheetTrim::Frames).frames.iter().map(|frame| frame.source).collect();
        assert_eq!(sources[0], Region { x: 0, y: 1, width: 1, height: 2 });
        assert_eq!(sources[1], Region { x: 1, y: 1, width: 2, height: 2 });
        assert_eq!(sources[2], Region { x: 0, y: 0, width: 1, height: 1 });
        assert_eq!(sources[3], Region { x: 3, y: 1, width: 1, height: 2 });
        let common = sheet(SheetTrim::Sprite);
        assert!(common.frames.iter().all(|frame| frame.source == Region { x: 0, y: 1, width: 4, height: 2 }));
        // Without trimming, it means nothing.
        assert_eq!(sheet(SheetTrim::None).width, 20);
    }

    #[test]
    fn names_of_tags() {
        let name = |pattern| tag_name(pattern, NAMES.sprite, &tag("Walk {title}", 1, 3));
        assert_eq!(name("{tag}"), "Walk {title}");
        assert_eq!(name("{title}/{tag}.{extension} {what}"), "hero/Walk {title}.aseprite {what}");
        let mut doc = document();
        doc.add_tag(tag("Walk", 1, 3));
        let options = SheetOptions::default();
        let names = SheetNames { tags: "{title}_{tag}", ..NAMES };
        let data = doc.sprite().sheet(&options).unwrap().data(doc.sprite(), &options, SheetData::Hash, names);
        assert!(data.contains(r#""name": "hero_Walk", "from": 1"#), "{data}");
    }

    #[test]
    fn splitting_by_layer_and_tag() {
        let mut doc = document();
        doc.add_layer();
        doc.stamp(0, 0, 1, BLUE);
        doc.commit();
        doc.add_tag(tag("Walk", 0, 1));
        doc.add_tag(tag("Run", 3, 4));
        let layout = SheetLayout::Rows;
        let options = SheetOptions { layout, split_layers: true, split_tags: true, ..Default::default() };
        let sheet = check(doc.sprite(), &options);
        let expected: Vec<_> = (0..4).flat_map(|row| [(0, row * 4), (4, row * 4)]).collect();
        assert_eq!(places(&sheet), expected);
        let found: Vec<_> = sheet.frames.iter().map(|f| (f.layer, f.tag, f.frame)).collect();
        assert_eq!(found[..3], [(Some(0), Some(0), 0), (Some(0), Some(0), 1), (Some(0), Some(1), 3)]);

        let one = SheetOptions { layer: Some(1), tag: Some(1), ignore_empty: true, ..Default::default() };
        let sheet = doc.sprite().sheet(&one).unwrap();
        assert_eq!(sheet.frames.len(), 1);
        let nothing = SheetOptions { layer: Some(1), tag: Some(0), ignore_empty: true, ..Default::default() };
        assert_eq!(doc.sprite().sheet(&nothing).unwrap_err(), SheetError::Empty);
    }

    #[test]
    fn packing_leaves_no_overlaps_and_little_space() {
        // Pictures of all kinds of sizes.
        let mut doc = Document::new(24, 24);
        for i in 0..40 {
            if i > 0 {
                doc.add_frame(false);
            }
            let end = (i * 7 % 23, i * 11 % 19);
            doc.line((0, 0), end, 1, [i as u8, 0, 0, 255]);
            doc.commit();
        }
        let layout = SheetLayout::Packed;
        for (border, spacing) in [(0, 0), (3, 2)] {
            let options = SheetOptions {
                layout,
                trim: SheetTrim::Frames,
                border,
                spacing,
                ..Default::default()
            };
            let sheet = check(doc.sprite(), &options);
            for (i, a) in sheet.frames.iter().enumerate() {
                let a = a.place;
                assert!(a.x >= border && a.x + a.width + border <= sheet.width);
                assert!(a.y >= border && a.y + a.height + border <= sheet.height);
                for b in sheet.frames[..i].iter().map(|frame| frame.place) {
                    let apart = |a: u32, length: u32, b: u32| a + length + spacing <= b;
                    assert!(
                        apart(a.x, a.width, b.x)
                            || apart(b.x, b.width, a.x)
                            || apart(a.y, a.height, b.y)
                            || apart(b.y, b.height, a.y)
                    );
                }
            }
            if spacing == 0 {
                let used: u32 = sheet.frames.iter().map(|f| f.place.width * f.place.height).sum();
                assert!(used * 100 > sheet.width * sheet.height * 75, "{} × {}", sheet.width, sheet.height);
            }
            let powers = SheetOptions { power_of_two: true, ..options };
            let sheet = check(doc.sprite(), &powers);
            assert!(sheet.width.is_power_of_two() && sheet.height.is_power_of_two());
        }
    }

    #[test]
    fn packing_into_a_given_size() {
        let mut doc = Document::new(8, 8);
        for _ in 1..6 {
            doc.add_frame(false);
        }
        let sheet = |width, height| {
            let layout = SheetLayout::Packed;
            let options = SheetOptions { layout, width, height, ..Default::default() };
            let sheet = doc.sprite().sheet(&options)?;
            Ok((sheet.width, sheet.height))
        };
        assert_eq!(sheet(None, None), Ok((24, 16)));
        assert_eq!(sheet(Some(20), None), Ok((20, 24)));
        assert_eq!(sheet(None, Some(20)), Ok((24, 20)));
        assert_eq!(sheet(Some(64), Some(32)), Ok((64, 32)));
        assert_eq!(sheet(Some(16), Some(16)), Err(SheetError::DoesNotFit));
        assert_eq!(sheet(Some(4), None), Err(SheetError::DoesNotFit));
    }

    #[test]
    fn too_large_or_too_narrow() {
        let mut doc = Document::new(4096, 1);
        for _ in 0..4 {
            doc.add_frame(false);
        }
        let error = |options| doc.sprite().sheet(&options).unwrap_err();
        assert_eq!(error(SheetOptions::default()), SheetError::TooLarge);
        let layout = SheetLayout::Rows;
        let narrow = SheetOptions { layout, width: Some(100), ..Default::default() };
        assert_eq!(error(narrow), SheetError::DoesNotFit);
    }

    #[test]
    fn several_sprites() {
        let (first, mut second) = (document(), Document::new(3, 3));
        second.stamp(1, 1, 1, BLUE);
        second.commit();
        second.add_tag(tag("Only", 0, 0));
        let options = SheetOptions { layout: SheetLayout::Rows, trim: SheetTrim::Sprite, ..Default::default() };
        let part = |sprite, file| SheetPart { file, split_tags: true, ..SheetPart::new(sprite, &options) };
        let parts = [part(first.sprite(), "a/one.png"), part(second.sprite(), "two.png")];
        let sheet = Sheet::of(&parts, &options).unwrap();
        // Each one is trimmed on its own, and has its own row.
        assert_eq!((sheet.width, sheet.height, sheet.frames.len()), (20, 2, 6));
        assert_eq!(sheet.image().get(0, 1), Some(BLUE));
        let lists = SheetLists { tags: true, ..Default::default() };
        let data = sheet.data_of(&parts, SheetData::Hash, None, "{path}-{title}-{tag}", lists);
        for part in ["\"one 0.png\"", "\"two #Only.png\"", "\"sourceSize\": { \"w\": 3, \"h\": 3 }", "\".-two-Only\""] {
            assert!(data.contains(part), "{part}\n{data}");
        }
        assert!(!data.contains("\"image\"") && !data.contains("\"layers\""));
    }

    #[test]
    fn cells_of_the_grid() {
        let mut doc = document();
        doc.set_grid(crate::Grid { x: 1, y: 0, width: 2, height: 2, ..crate::Grid::default() });
        let options = SheetOptions { trim: SheetTrim::Frames, ..Default::default() };
        let parts = [SheetPart { split_grid: true, ..SheetPart::new(doc.sprite(), &options) }];
        let sheet = Sheet::of(&parts, &options).unwrap();
        let sources: Vec<_> = sheet.frames[..2].iter().map(|frame| frame.source).collect();
        assert_eq!(sources, [0, 2].map(|y| Region { x: 1, y, width: 2, height: 2 }));
        assert_eq!((sheet.frames.len(), sheet.frames[0].whole), (10, (2, 2)));
    }

    const NAMES: SheetNames<'static> = SheetNames {
        image: "hero-sheet.png",
        sprite: "hero.aseprite",
        pattern: "{title} {frame}.{extension}",
        tags: "{tag}",
    };

    #[test]
    fn data_in_the_format_of_aseprite() {
        let mut doc = document();
        doc.add_tag(tag("Say \"hi\"", 1, 3));
        doc.rename_layer(0, "Body");
        let slice = doc.add_slice(Bounds { x: 1, y: 0, width: 2, height: 3 });
        doc.rename_slice(slice, "Head");
        let options = SheetOptions { tag: Some(0), trim: SheetTrim::Frames, ..Default::default() };
        let sheet = doc.sprite().sheet(&options).unwrap();
        let data = sheet.data(doc.sprite(), &options, SheetData::Hash, NAMES);
        let start = r#"{ "frames": {
   "hero 0.aseprite": {
    "frame": { "x": 0, "y": 0, "w": 1, "h": 1 },
    "rotated": false,
    "trimmed": true,
    "spriteSourceSize": { "x": 1, "y": 1, "w": 1, "h": 1 },
    "sourceSize": { "w": 4, "h": 4 },
    "duration": 100
   },
   "hero 1.aseprite": {"#;
        assert!(data.starts_with(start), "{data}");
        for part in [
            r#""image": "hero-sheet.png""#,
            r#""size": { "w": 3, "h": 1 }"#,
            // Counted from the start of the tag.
            r##"{ "name": "Say \"hi\"", "from": 0, "to": 2, "direction": "pingpong", "color": "#010203ff" }"##,
            r#"{ "name": "Body", "opacity": 255, "blendMode": "normal" }"#,
            r#""keys": [{ "frame": 0, "bounds": { "x": 1, "y": 0, "w": 2, "h": 3 } }] }"#,
        ] {
            assert!(data.contains(part), "{part}\n{data}");
        }
        let data = sheet.data(doc.sprite(), &options, SheetData::Array, NAMES);
        assert!(data.starts_with("{ \"frames\": [\n   {\n    \"filename\": \"hero 0.aseprite\",\n"));
    }

    #[test]
    fn data_says_which_layers_are_clipped() {
        let mut doc = Document::new(2, 1);
        doc.line((0, 0), (1, 0), 1, RED);
        for name in ["Shade", "Top"] {
            doc.add_layer();
            doc.rename_layer(doc.active_layer(), name);
            doc.line((0, 0), (1, 0), 1, RED);
        }
        doc.commit();
        doc.rename_layer(0, "Body");
        let data = |doc: &Document, layer| {
            let options = SheetOptions { layer, ..Default::default() };
            doc.sprite().sheet(&options).unwrap().data(doc.sprite(), &options, SheetData::Hash, NAMES)
        };
        assert!(!data(&doc, None).contains("clipped"));
        doc.set_layers_clipped(&[1], true);
        let all = data(&doc, None);
        assert!(all.contains(r#"{ "name": "Shade", "opacity": 255, "blendMode": "normal", "clipped": true }"#), "{all}");
        assert_eq!(all.matches("clipped").count(), 1);
        // On its own it is just cut, and the base is not in the picture.
        let alone = data(&doc, Some(1));
        assert!(alone.contains("Shade") && !alone.contains("Body") && !alone.contains("clipped"), "{alone}");
    }

    #[test]
    fn data_has_texts_and_properties() {
        use crate::{CelRange, Decimal};
        let mut doc = document();
        let values = [
            ("on", Value::Bool(true)),
            ("half", Value::Decimal(Decimal::new(0.5))),
            ("never", Value::Decimal(Decimal::new(f64::INFINITY))),
            ("at", Value::List(vec![Value::Point([1, 2]), Value::Text("a\"b".into())])),
        ];
        let properties = values.map(|(name, value)| (name.to_owned(), value)).to_vec();
        let expected = r#""properties": { "on": true, "half": 0.5, "never": null, "at": [{ "x": 1, "y": 2 }, "a\"b"], "maker/one": { "a": 5 } }"#;
        // What an extension has goes by its name.
        let extension = |name: &str, value| (name.to_owned(), vec![("a".to_owned(), Value::Whole(value))]);
        let extensions = crate::ExtensionData::new([extension("maker/one", 5), extension("on", 6)].into());
        let note = UserData { color: Some(RED), text: "hi".into(), properties, extensions };
        doc.change_user_data(&[0], &UserData::default(), &note);
        doc.change_cel_user_data(&CelRange::between((0, 2), (0, 2)), &UserData::default(), &note);
        let mut tag = tag("Walk", 1, 3);
        tag.set_user_data(note.clone());
        doc.add_tag(tag);
        let slice = doc.add_slice(Bounds { x: 0, y: 0, width: 1, height: 1 });
        doc.set_slice_user_data(slice, note);
        let options = SheetOptions { tag: Some(0), ..Default::default() };
        let data = doc.sprite().sheet(&options).unwrap().data(doc.sprite(), &options, SheetData::Hash, NAMES);
        let note = format!(r##""color": "#ff0000ff", "data": "hi", {expected}"##);
        for part in [
            format!(r#""direction": "pingpong", {note} }}"#),
            format!(r#""blendMode": "normal", {note}, "cels": [{{ "frame": 1, {note} }}] }}"#),
            format!(r#"{{ "name": "Slice 1", {note}, "keys": ["#),
        ] {
            assert!(data.contains(&part), "{part}\n{data}");
        }
    }

    #[test]
    fn names_of_frames() {
        let mut doc = document();
        doc.rename_layer(0, "{frame}");
        doc.add_tag(tag("Walk", 1, 3));
        let options = SheetOptions { split_layers: true, split_tags: true, ..Default::default() };
        let sheet = doc.sprite().sheet(&options).unwrap();
        let part = SheetPart { file: NAMES.sprite, ..SheetPart::new(doc.sprite(), &options) };
        let name = |pattern| frame_name(&SheetPart { pattern, ..part }, &sheet.frames[1]);
        let pattern = Sheet::name_pattern(doc.sprite(), &options);
        // Marks in a name are not replaced.
        assert_eq!(name(&pattern), "hero ({frame}) #Walk 1.aseprite");
        assert_eq!(name(""), name(&pattern));
        assert_eq!(name("{tagframe001}_{frame10} {duration} {what} {"), "002_11 100 {what} {");

        let mut taken = HashMap::new();
        let names = ["a", "a", "b", "a", "a (2)"].map(|name| unique(name.into(), &mut taken));
        assert_eq!(names, ["a", "a (2)", "b", "a (3)", "a (2) (2)"]);
    }
}
