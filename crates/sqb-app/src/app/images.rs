//! Which files can be opened and saved, and what is in them.

use std::path::Path;

use sqb_core::{
    Clip, ColorProfile, Image, ImageFormat, Loaded, PaletteFormat, PixelShape, Sprite, decode_aseprite, decode_image, decode_still, encode_aseprite, is_aseprite,
};

use super::{ASEPRITE, has_extension};
use crate::disk;

fn extension(path: &Path) -> &str {
    path.extension().and_then(|extension| extension.to_str()).unwrap_or_default()
}

pub(crate) fn format(path: &Path) -> Option<ImageFormat> {
    ImageFormat::from_extension(extension(path))
}

/// The extensions of everything that opens as a sprite.
pub(super) fn extensions() -> Vec<&'static str> {
    let images = ImageFormat::ALL.iter().filter(|format| format.can_read()).flat_map(|format| format.extensions());
    // Both kinds of PNG have the same one.
    let images = images.enumerate().filter(|(index, extension)| *index == 0 || **extension != "png");
    ASEPRITE.iter().chain(images.map(|(_, extension)| extension)).copied().collect()
}

/// Whether a file has a sprite or an image in it, going by its name.
pub(super) fn is_sprite(path: &Path) -> bool {
    has_extension(path, ASEPRITE) || format(path).is_some_and(ImageFormat::can_read)
}

/// Whether it is any file that this app can do something with, going by its name.
pub(super) fn is_sprite_or_palette(path: &Path) -> bool {
    is_sprite(path) || has_extension(path, &PaletteFormat::ALL.map(PaletteFormat::extension))
}

/// Reads a sprite, and names what in it would not be kept when saving. If it has no
/// color profile, it is taken for sRGB.
pub(crate) fn decode(path: &Path, bytes: &[u8]) -> Result<(Sprite, Vec<&'static str>), String> {
    let Loaded { mut sprite, unsupported, has_profile } = read(path, bytes)?;
    if !has_profile {
        sprite.set_color_profile(ColorProfile::Srgb);
    }
    Ok((sprite, unsupported))
}

/// The same with the color profile just as it is.
pub(super) fn read(path: &Path, bytes: &[u8]) -> Result<Loaded, String> {
    if is_aseprite(bytes) {
        return decode_aseprite(bytes).map_err(|e| e.to_string());
    }
    let (found, mut loaded) = decode_other(path, bytes)?;
    // An image is there also if all of it is transparent.
    loaded.sprite = loaded.sprite.with_whole_cels();
    // The name would allow to save over it in another format.
    if !found.can_write() && format(path).is_none_or(ImageFormat::can_write) {
        loaded.unsupported.push(t!("images.wrong_extension"));
    }
    Ok(loaded)
}

/// Reads an image that is no sprite file, and names what of it is missing.
pub(super) fn decode_other(path: &Path, bytes: &[u8]) -> Result<(ImageFormat, Loaded), String> {
    decode_image(bytes, extension(path)).map_err(|e| e.to_string())
}

/// Reads what is needed for a picture of the first frame.
pub(super) fn read_still(path: &Path) -> Result<Sprite, String> {
    let bytes = disk::fs::read(path).map_err(|e| e.to_string())?;
    if is_aseprite(&bytes) {
        return Ok(decode_aseprite(&bytes).map_err(|e| e.to_string())?.sprite);
    }
    decode_still(&bytes, extension(path)).map_err(|e| e.to_string())
}

/// That picture in sRGB, and the shape of its pixels.
pub(super) fn read_picture(path: &Path) -> Result<(Image, PixelShape), String> {
    let sprite = read_still(path)?;
    Ok((Clip::from_frame(&sprite, 0).image_in_srgb().into_owned(), sprite.pixel_shape()))
}

/// Whether a file with that name can hold everything in a sprite.
pub(super) fn fits(sprite: &Sprite, path: &Path) -> bool {
    format(path).is_none_or(|format| format.can_hold(sprite))
}

/// The images that a sprite can be saved as, with a name for each.
pub(super) fn formats_for(sprite: &Sprite) -> impl Iterator<Item = (String, &'static [&'static str])> {
    let formats = ImageFormat::ALL.into_iter().filter(|format| format.can_hold(sprite));
    formats.map(|format| (t!("images.file_type", name = format.name()), format.extensions()))
}

pub(super) fn encode(sprite: &Sprite, path: &Path) -> Result<Vec<u8>, String> {
    match format(path) {
        Some(format) => format.encode(sprite).map_err(|e| e.to_string()),
        None => Ok(encode_aseprite(sprite)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqb_core::Document;

    #[test]
    fn only_some_files_can_be_saved_over() {
        let mut doc = Document::new(4, 4);
        let fit = |doc: &Document| {
            let names = ["a.png", "a.TGA", "a.gif", "a.jpg", "a.webp", "a.ico", "a.pcx", "a.svg", "a.aseprite", "a"];
            names.into_iter().filter(|name| fits(doc.sprite(), Path::new(name))).collect::<Vec<_>>()
        };
        assert_eq!(fit(&doc), ["a.png", "a.TGA", "a.aseprite", "a"]);
        assert_eq!(formats_for(doc.sprite()).count(), 4);
        doc.add_layer();
        assert_eq!(fit(&doc), ["a.aseprite", "a"]);
        assert_eq!(formats_for(doc.sprite()).count(), 0);
        assert!(encode(doc.sprite(), Path::new("a.jpg")).is_err());
        assert!(is_sprite(Path::new("x/photo.JPEG")) && is_sprite(Path::new("large.psb")) && !is_sprite(Path::new("notes.txt")));
        assert!(!is_sprite(Path::new("logo.svg")) && !extensions().contains(&"css"));
    }
}
