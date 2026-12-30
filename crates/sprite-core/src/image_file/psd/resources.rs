//! What files have besides pictures. Damage in there is no reason not to open
//! one.

use super::{Notes, Reader, Result, be16, be32, be_i32, wide_text};
use crate::{Bounds, Color, ColorProfile, Properties, Slice, slice::{MAX_EXTENT, SliceKey}};

const SLICE_COLOR: Color = [90, 141, 224, 255];

#[derive(Default)]
pub(super) struct Resources {
    /// How many colors of the palette count.
    pub(super) colors: Option<usize>,
    /// The palette entry that is transparent.
    pub(super) clear: Option<usize>,
    pub(super) slices: Vec<Slice>,
    pub(super) profile: ColorProfile,
}

impl Resources {
    pub(super) fn read(mut reader: Reader, notes: &mut Notes) -> Self {
        let mut found = Self::default();
        while let Ok((number, data)) = next(&mut reader) {
            let _ = found.add(number, data, notes);
        }
        found
    }

    fn add(&mut self, number: u16, mut data: Reader, notes: &mut Notes) -> Result<()> {
        let bytes = data.rest();
        match number {
            1046 => self.colors = Some(be16(&mut data)?.into()),
            1047 => self.clear = Some(be16(&mut data)?.into()),
            1032 => {
                data.take(12)?;
                if be32(&mut data)? > 0 {
                    notes.insert("guides");
                }
            }
            1050 => match be32(&mut data)? {
                6 => self.slices = read_slices(data)?,
                // Every file has one around everything.
                _ if bytes.windows(7).filter(|part| part == b"sliceID").count() > 1 => {
                    notes.insert(t!("core.image_file.psd.resources.slices_of_imageready"));
                }
                _ => {}
            },
            1039 => self.profile = ColorProfile::embedded(bytes.to_vec()),
            1064 => {
                data.take(4)?;
                let ratio = data.array().map(f64::from_be_bytes)?;
                if (ratio - 1.0).abs() > 0.001 {
                    notes.insert(t!("core.image_file.psd.resources.pixels_that_are_not_square"));
                }
            }
            2000..=2997 => {
                notes.insert("paths");
            }
            // The list of frames starts with how many there are.
            4000..=4999 => {
                const LIST: &[u8] = b"FrInVlLs";
                if let Some(start) = bytes.windows(LIST.len()).position(|part| part == LIST)
                    && be32(&mut Reader::at(bytes, start + LIST.len())?)? > 1
                {
                    notes.insert(t!("core.image_file.psd.resources.animation_frames"));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

fn next<'a>(reader: &mut Reader<'a>) -> Result<(u16, Reader<'a>)> {
    reader.take(4)?;
    let number = be16(reader)?;
    // The name, together with its length, and the contents have an even length.
    let name = usize::from(reader.u8()?);
    reader.take(name + (name + 1) % 2)?;
    let length = be32(reader)? as usize;
    let data = Reader::new(reader.take(length)?);
    if length % 2 == 1 && !reader.rest().is_empty() {
        reader.take(1)?;
    }
    Ok((number, data))
}

/// Those that somebody has drawn, without the ones that fill the gaps.
fn read_slices(mut data: Reader) -> Result<Vec<Slice>> {
    data.take(16)?;
    wide_text(&mut data)?;
    let mut slices = Vec::new();
    for number in 1..=be32(&mut data)? {
        data.take(8)?;
        let origin = be32(&mut data)?;
        if origin == 1 {
            data.take(4)?;
        }
        let name = wide_text(&mut data)?;
        data.take(4)?;
        let (left, top) = (be_i32(&mut data)?, be_i32(&mut data)?);
        let (right, bottom) = (be_i32(&mut data)?, be_i32(&mut data)?);
        // Links and texts for web pages.
        for _ in 0..4 {
            wide_text(&mut data)?;
        }
        data.take(1)?;
        wide_text(&mut data)?;
        data.take(12)?;
        let known = |place: &i32| (-MAX_EXTENT..=MAX_EXTENT).contains(place);
        if origin == 0 || ![left, top, right, bottom].iter().all(known) || right <= left || bottom <= top {
            continue;
        }
        let bounds = Bounds { x: left, y: top, width: right - left, height: bottom - top };
        slices.push(Slice {
            name: if name.is_empty() { t!("core.image_file.psd.resources.slice_number", number = number) } else { name },
            color: SLICE_COLOR,
            text: String::new(),
            properties: Properties::default(),
            extensions: Default::default(),
            keys: vec![SliceKey { frame: 0, bounds, center: None, pivot: None }],
            key: Default::default(),
        });
    }
    Ok(slices)
}
