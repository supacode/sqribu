//! Making frames out of the cells of a sprite sheet.

use std::{error::Error, fmt, sync::Arc};

use crate::{Bounds, Document, Frame, Image, LayerKind, MAX_FRAMES, MAX_SIZE, Region, Sprite, TRANSPARENT, cels::Cels, document::new_layer};

/// Most pixels of all frames together.
const MAX_PIXELS: u64 = 1 << 27;

/// In which order the cells of a sheet become frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellOrder {
    #[default]
    Rows,
    Columns,
    /// Only the first row.
    Horizontal,
    /// Only the first column.
    Vertical,
}

impl CellOrder {
    pub const ALL: [Self; 4] = [Self::Rows, Self::Columns, Self::Horizontal, Self::Vertical];

    pub fn name(self) -> &'static str {
        match self {
            Self::Rows => t!("core.importing.rows"),
            Self::Columns => t!("core.importing.columns"),
            Self::Horizontal => t!("core.importing.horizontal_strip"),
            Self::Vertical => t!("core.importing.vertical_strip"),
        }
    }
}

/// Where the frames are on a sprite sheet, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetCells {
    pub order: CellOrder,
    /// The corner of the first cell.
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Between cells.
    pub gap_x: u32,
    pub gap_y: u32,
    /// No more than that. Otherwise as many as there is room for.
    pub columns: Option<u32>,
    pub rows: Option<u32>,
    /// Whether cells may go over the right and the bottom edge.
    pub partial: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
    NoCells,
    TooManyFrames,
    TooLarge,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCells => f.write_str(t!("core.importing.there_is_no_room_for_a_cell")),
            Self::TooManyFrames => write!(f, "{}", t!("core.importing.these_are_too_many_frames_the_limit", max_frames = MAX_FRAMES)),
            Self::TooLarge => f.write_str(t!("core.importing.the_frames_are_too_large_for_one")),
        }
    }
}

impl Error for ImportError {}

/// Whether a sprite can have that many frames of that size.
pub(crate) fn check_frames(count: u64, (width, height): (u32, u32)) -> Result<(), ImportError> {
    if count > MAX_FRAMES as u64 {
        return Err(ImportError::TooManyFrames);
    }
    if width.max(height) > MAX_SIZE || count * u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(ImportError::TooLarge);
    }
    Ok(())
}

/// How many cells there are along one side of the sheet.
fn count(side: u32, start: u32, cell: u32, gap: u32, partial: bool) -> u32 {
    let room = u64::from(side.saturating_sub(start));
    let step = u64::from(cell.max(1)) + u64::from(gap);
    let count = if partial { room.div_ceil(step) } else { (room + u64::from(gap)) / step };
    // Never more than there are pixels.
    count as u32
}

/// How large cells can be for that many of them to fit on one side.
fn cell_size(side: u32, start: u32, gap: u32, count: u32) -> u32 {
    let count = u64::from(count.max(1));
    let gaps = (count - 1).saturating_mul(gap.into());
    let room = u64::from(side.saturating_sub(start)).saturating_sub(gaps);
    (room / count).max(1) as u32
}

impl SheetCells {
    /// Cells of a size, starting in the corner.
    pub fn sized(width: u32, height: u32) -> Self {
        Self {
            order: CellOrder::Rows,
            x: 0,
            y: 0,
            width,
            height,
            gap_x: 0,
            gap_y: 0,
            columns: None,
            rows: None,
            partial: false,
        }
    }

    /// How many columns and rows there are on a sheet of that size.
    pub fn grid(&self, (width, height): (u32, u32)) -> (u32, u32) {
        let columns = count(width, self.x, self.width, self.gap_x, self.partial);
        let rows = count(height, self.y, self.height, self.gap_y, self.partial);
        let columns = if self.order == CellOrder::Vertical { columns.min(1) } else { columns };
        let rows = if self.order == CellOrder::Horizontal { rows.min(1) } else { rows };
        (columns.min(self.columns.unwrap_or(u32::MAX)), rows.min(self.rows.unwrap_or(u32::MAX)))
    }

    /// Makes the cells as wide as they can be for a number of columns.
    pub fn fit_columns(&mut self, columns: u32, width: u32) {
        self.columns = Some(columns);
        self.width = cell_size(width, self.x, self.gap_x, columns);
    }

    pub fn fit_rows(&mut self, rows: u32, height: u32) {
        self.rows = Some(rows);
        self.height = cell_size(height, self.y, self.gap_y, rows);
    }

    /// The cell in a column and row. It may go over the edge of the sheet.
    pub fn cell(&self, column: u32, row: u32) -> Region {
        Region {
            x: self.x + column * (self.width + self.gap_x),
            y: self.y + row * (self.height + self.gap_y),
            width: self.width,
            height: self.height,
        }
    }

    /// How many frames they make, if a sprite can have those.
    pub fn check(&self, sheet: (u32, u32)) -> Result<usize, ImportError> {
        let (columns, rows) = self.grid(sheet);
        let count = u64::from(columns) * u64::from(rows);
        if count == 0 || self.width == 0 || self.height == 0 {
            return Err(ImportError::NoCells);
        }
        check_frames(count, (self.width, self.height))?;
        Ok(count as usize)
    }

    /// All cells in the order of the frames.
    fn all(&self, sheet: (u32, u32)) -> Vec<Region> {
        let (columns, rows) = self.grid(sheet);
        match self.order {
            CellOrder::Columns | CellOrder::Vertical => {
                (0..columns).flat_map(|column| (0..rows).map(move |row| self.cell(column, row))).collect()
            }
            _ => (0..rows).flat_map(|row| (0..columns).map(move |column| self.cell(column, row))).collect(),
        }
    }
}

impl Sprite {
    /// A sprite with a frame for each cell of a sheet, which is what is visible
    /// on one frame of this one. Colors and settings stay the same. Tags and
    /// slices are gone, as they were about something else.
    pub fn frames_from_sheet(&self, frame: usize, cells: &SheetCells) -> Result<Self, ImportError> {
        let count = cells.check((self.width, self.height))?;
        let sheet = self.merged_picture(frame);
        let cut = |cell: Region| {
            let pixel = |x, y| sheet.get(x, y).unwrap_or(TRANSPARENT);
            Arc::new(Image::from_fn(Bounds::from(cell), pixel))
        };
        let images = cells.all((self.width, self.height)).into_iter().map(cut).collect();
        let mut only = self.clone();
        only.keep_only_frame(frame);
        let mut sprite = Self {
            width: cells.width,
            height: cells.height,
            layers: Vec::new(),
            frames: vec![Frame::default(); count],
            tilesets: Vec::new(),
            tags: Vec::new(),
            slices: Vec::new(),
            ..only
        };
        let mut layer = new_layer(&sprite, LayerKind::Image, t!("core.importing.layer"), 0);
        layer.cels = Cels::of(images);
        sprite.layers.push(layer);
        Ok(sprite)
    }
}

impl Document {
    /// Turns the sprite into the frames that are on it as a sheet, as one undo
    /// step. See [`Sprite::frames_from_sheet`].
    pub fn import_sheet(&mut self, cells: &SheetCells) -> Result<(), ImportError> {
        self.commit();
        let sprite = self.sprite().frames_from_sheet(self.active_frame(), cells)?;
        self.named(t!("core.importing.import_sprite_sheet")).edit(None, |state| {
            state.sprite = sprite;
            (state.layer, state.frame, state.selection) = (0, 0, None);
        });
        self.commit();
        (self.solo, self.last_selection) = (None, None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Tag};

    const RED: Color = [255, 0, 0, 255];

    /// 7×5 pixels, each with its position as the color.
    fn sheet() -> Document {
        let pixels = (0..35).map(|i| [i as u8 % 7, i as u8 / 7, 9, 255]).collect();
        Document::from_sprite(Sprite::from_image(Image::from_pixels(7, 5, pixels)))
    }

    /// The corner that each frame was cut from.
    fn corners(sprite: &Sprite) -> Vec<(u8, u8)> {
        let corner = |frame| sprite.flatten(frame).pixels()[0];
        (0..sprite.frames().len()).map(corner).map(|color| (color[0], color[1])).collect()
    }

    #[test]
    fn cells_in_every_order() {
        let doc = sheet();
        let cut = |cells: SheetCells| corners(&doc.sprite().frames_from_sheet(0, &cells).unwrap());
        let cells = SheetCells::sized(3, 2);
        assert_eq!(cut(cells), [(0, 0), (3, 0), (0, 2), (3, 2)]);
        assert_eq!(cut(SheetCells { order: CellOrder::Columns, ..cells }), [(0, 0), (0, 2), (3, 0), (3, 2)]);
        assert_eq!(cut(SheetCells { order: CellOrder::Horizontal, ..cells }), [(0, 0), (3, 0)]);
        assert_eq!(cut(SheetCells { order: CellOrder::Vertical, ..cells }), [(0, 0), (0, 2)]);
        assert_eq!(cut(SheetCells { x: 1, y: 1, gap_y: 1, ..cells }), [(1, 1), (4, 1)]);
        assert_eq!(cut(SheetCells { gap_x: 1, rows: Some(1), ..cells }), [(0, 0), (4, 0)]);
        assert_eq!(cut(SheetCells { columns: Some(1), ..cells }), [(0, 0), (0, 2)]);
    }

    #[test]
    fn partial_cells_are_empty_past_the_edge() {
        let doc = sheet();
        let cells = SheetCells { partial: true, ..SheetCells::sized(3, 4) };
        assert_eq!(cells.grid((7, 5)), (3, 2));
        let sprite = doc.sprite().frames_from_sheet(0, &cells).unwrap();
        let last = sprite.flatten(5);
        assert_eq!((last.width(), last.height()), (3, 4));
        assert_eq!(last.get(0, 0), Some([6, 4, 9, 255]));
        assert_eq!((last.get(1, 0), last.get(0, 1)), (Some(TRANSPARENT), Some(TRANSPARENT)));
        // A gap at the edge does not make another one.
        let cells = SheetCells { gap_x: 1, ..cells };
        assert_eq!(cells.grid((7, 5)).0, 2);
    }

    #[test]
    fn sizes_for_a_number_of_cells() {
        let mut cells = SheetCells { x: 1, gap_x: 1, ..SheetCells::sized(9, 9) };
        cells.fit_columns(3, 21);
        cells.fit_rows(2, 5);
        assert_eq!((cells.width, cells.height), (6, 2));
        // Exactly as many as asked for, even if there is room for more.
        assert_eq!(cells.grid((21, 5)), (3, 2));
        cells.fit_columns(12, 21);
        assert_eq!((cells.width, cells.grid((21, 5)).0), (1, 10));
    }

    #[test]
    fn what_does_not_work() {
        let error = |cells: SheetCells, size| cells.check(size).unwrap_err();
        let cells = SheetCells::sized(8, 8);
        assert_eq!(error(cells, (7, 5)), ImportError::NoCells);
        assert_eq!(error(SheetCells { x: 9, partial: true, ..cells }, (7, 5)), ImportError::NoCells);
        assert_eq!(error(SheetCells { rows: Some(0), ..cells }, (8, 8)), ImportError::NoCells);
        assert_eq!(error(SheetCells::sized(0, 0), (7, 5)), ImportError::NoCells);
        assert_eq!(error(SheetCells::sized(1, 1), (4096, 4096)), ImportError::TooManyFrames);
        let huge = SheetCells { partial: true, ..SheetCells::sized(4096, 4096) };
        assert_eq!(huge.check((4096, 4096)), Ok(1));
        assert_eq!(error(SheetCells { x: 0, width: 4097, ..huge }, (7, 5)), ImportError::TooLarge);
        let most = u32::MAX;
        let cells = SheetCells { x: most, gap_x: most, gap_y: most, ..SheetCells::sized(most, most) };
        assert!(cells.check((7, 5)).is_err());
    }

    #[test]
    fn importing_is_one_step() {
        let mut doc = Document::new(8, 4);
        doc.stamp(1, 1, 1, RED);
        doc.commit();
        doc.add_layer();
        doc.stamp(5, 2, 1, RED);
        doc.commit();
        doc.convert_to_indexed();
        doc.add_tag(Tag {
            name: "All".into(),
            from: 0,
            to: 0,
            direction: Default::default(),
            repeat: 0,
            color: RED,
            text: String::new(),
            properties: Default::default(),
            extensions: Default::default(),
            key: Default::default(),
        });
        doc.set_layer_ids(true);
        let before = doc.sprite().clone();
        doc.import_sheet(&SheetCells::sized(4, 4)).unwrap();
        let sprite = doc.sprite();
        assert_eq!((sprite.width(), sprite.frames().len(), sprite.layers().len()), (4, 2, 1));
        assert!(sprite.is_indexed() && sprite.tags().is_empty() && sprite.layers()[0].id().is_some());
        assert_eq!(sprite.palette(), before.palette());
        assert_eq!(sprite.flatten(0).get(1, 1), Some(RED));
        assert_eq!(sprite.flatten(1).get(1, 2), Some(RED));
        assert!(doc.import_sheet(&SheetCells::sized(9, 9)).is_err());
        doc.undo();
        assert_eq!(doc.sprite(), &before);
    }
}
