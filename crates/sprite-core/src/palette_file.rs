//! Palettes in files of their own.

use std::{collections::HashSet, fmt, fmt::Write as _};

use crate::{Color, ColorNames, Image, MAX_INDEXED};

/// What an Animator Pro file has after its size.
const COL_MAGIC: u16 = 0xB123;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteFormat {
    /// GIMP, with an extension by Aseprite for transparency.
    Gpl,
    /// One hex code per line, as on Lospec.
    Hex,
    /// JASC, from Paint Shop Pro.
    Pal,
    /// Adobe Color Table.
    Act,
    /// Autodesk Animator, and Animator Pro.
    Col,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteError {
    /// The file is something else than its name says.
    Unreadable(PaletteFormat),
    Empty,
    TooManyColors,
}

impl fmt::Display for PaletteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(format) => write!(f, "{}", t!("core.palette_file.this_is_not_a_name", name = format.name())),
            Self::Empty => f.write_str(t!("core.palette_file.there_are_no_colors_in_it")),
            Self::TooManyColors => {
                write!(f, "{}", t!("core.palette_file.the_image_has_more_than_max_indexed", max_indexed = MAX_INDEXED))
            }
        }
    }
}

impl std::error::Error for PaletteError {}

impl PaletteFormat {
    pub const ALL: [Self; 5] = [Self::Gpl, Self::Hex, Self::Pal, Self::Act, Self::Col];

    pub fn name(self) -> &'static str {
        match self {
            Self::Gpl => "GIMP palette",
            Self::Hex => t!("core.palette_file.list_of_hex_codes"),
            Self::Pal => "JASC palette",
            Self::Act => t!("core.palette_file.adobe_color_table"),
            Self::Col => t!("core.palette_file.animator_palette"),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Gpl => "gpl",
            Self::Hex => "hex",
            Self::Pal => "pal",
            Self::Act => "act",
            Self::Col => "col",
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter();
        all.find(|format| extension.eq_ignore_ascii_case(format.extension()))
    }

    /// All colours in a file, which may be more than a sprite can have.
    pub fn decode(self, bytes: &[u8]) -> Result<Vec<Color>, PaletteError> {
        Ok(self.decode_named(bytes)?.0)
    }

    /// The same with the names that the file has for them.
    pub fn decode_named(self, bytes: &[u8]) -> Result<(Vec<Color>, ColorNames), PaletteError> {
        let text = String::from_utf8_lossy(bytes);
        let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
        let mut names = ColorNames::default();
        let colors = match self {
            Self::Gpl if lines.next() == Some("GIMP Palette") => {
                let lines: Vec<&str> = lines.collect();
                let alpha = lines.iter().any(|line| {
                    let property = line.split_once(':');
                    property.is_some_and(|(key, value)| key == "Channels" && value.trim() == "RGBA")
                });
                let entries: Vec<_> = lines.iter().filter_map(|line| named(line, alpha)).collect();
                // What other programs write if there is no name.
                let real = entries.iter().enumerate().filter(|(_, (_, name))| *name != "Untitled");
                names = real.map(|(place, (_, name))| (place, (*name).to_owned())).collect();
                entries.into_iter().map(|(color, _)| color).collect()
            }
            Self::Pal if lines.next() == Some("JASC-PAL") => {
                // The version and the number of colours are of no interest.
                lines.skip(2).filter_map(|line| numbers(line, true)).collect()
            }
            Self::Hex => lines.filter_map(hex).collect(),
            Self::Act if bytes.len() >= 768 => {
                let count = match bytes[768..] {
                    // Where it says nothing, all of them count.
                    [0, 0, ..] => 256,
                    [high, low, ..] => u16::from_be_bytes([high, low]).min(256),
                    _ => 256,
                };
                triples(&bytes[..768]).take(count.into()).collect()
            }
            Self::Col if bytes.len() == 768 => triples(bytes)
                .map(|[r, g, b, a]| {
                    let scale = |value: u8| value.min(63) << 2 | value.min(63) >> 4;
                    [scale(r), scale(g), scale(b), a]
                })
                .collect(),
            Self::Col if bytes.len() >= 8 && bytes[4..6] == COL_MAGIC.to_le_bytes() => {
                triples(&bytes[8..]).collect()
            }
            _ => return Err(PaletteError::Unreadable(self)),
        };
        Ok((checked(colors)?, names))
    }

    /// Only some formats can hold transparency. The others leave out entries
    /// that are fully transparent.
    pub fn encode(self, colors: &[Color], name: &str) -> Vec<u8> {
        self.encode_named(colors, &ColorNames::default(), name)
    }

    /// The same with names for the colours, which only GIMP palettes have.
    pub fn encode_named(self, colors: &[Color], names: &ColorNames, name: &str) -> Vec<u8> {
        let has_alpha = colors.iter().any(|color| color[3] != 255);
        let visible = || colors.iter().filter(|color| color[3] != 0);
        let mut text = String::new();
        // Writing to a string cannot fail.
        match self {
            Self::Gpl => {
                // A line break would end the name.
                let name = name.replace(char::is_control, " ");
                let _ = writeln!(text, "GIMP Palette\nName: {name}");
                if has_alpha {
                    text.push_str("Channels: RGBA\n");
                }
                text.push_str("#\n");
                for (place, [r, g, b, a]) in colors.iter().enumerate() {
                    let _ = write!(text, "{r:3} {g:3} {b:3}");
                    if has_alpha {
                        let _ = write!(text, " {a:3}");
                    }
                    let name = names.get(place).unwrap_or("Untitled").replace(char::is_control, " ");
                    let _ = writeln!(text, "\t{name}");
                }
            }
            Self::Pal => {
                let _ = write!(text, "JASC-PAL\r\n0100\r\n{}\r\n", colors.len());
                for [r, g, b, a] in colors {
                    let _ = write!(text, "{r} {g} {b}");
                    if has_alpha {
                        let _ = write!(text, " {a}");
                    }
                    text.push_str("\r\n");
                }
            }
            Self::Hex => {
                for [r, g, b, _] in visible() {
                    let _ = writeln!(text, "{r:02x}{g:02x}{b:02x}");
                }
            }
            Self::Act => {
                let mut bytes: Vec<u8> = visible().take(256).flat_map(|c| [c[0], c[1], c[2]]).collect();
                let count = (bytes.len() / 3) as u16;
                bytes.resize(768, 0);
                bytes.extend(count.to_be_bytes());
                // None of them is transparent.
                bytes.extend([255, 255]);
                return bytes;
            }
            Self::Col => {
                let body: Vec<u8> = visible().take(256).flat_map(|c| [c[0], c[1], c[2]]).collect();
                let mut bytes = (body.len() as u32 + 8).to_le_bytes().to_vec();
                bytes.extend(COL_MAGIC.to_le_bytes());
                bytes.extend([0, 0]);
                bytes.extend(body);
                return bytes;
            }
        }
        text.into_bytes()
    }
}

/// Hex codes to use in other programs, one per line. Colours that are not opaque
/// have their opacity at the end.
pub fn colors_to_text(colors: &[Color]) -> String {
    let codes = colors.iter().map(|[r, g, b, a]| match a {
        255 => format!("#{r:02X}{g:02X}{b:02X}"),
        _ => format!("#{r:02X}{g:02X}{b:02X}{a:02X}"),
    });
    codes.collect::<Vec<_>>().join("\n")
}

/// The colours in a text: every hex code with a number sign, or codes without
/// one if there is nothing else.
pub fn colors_from_text(text: &str) -> Vec<Color> {
    let color = |digits: &str| -> Option<Color> {
        if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let value = u32::from_str_radix(digits, 16).ok()?;
        Some(if digits.len() == 6 { value << 8 | 255 } else { value }.to_be_bytes())
    };
    let marked: Vec<Color> = text
        .split('#')
        .skip(1)
        .filter_map(|part| {
            let end = part.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(part.len());
            color(&part[..end])
        })
        .collect();
    if !marked.is_empty() {
        return marked;
    }
    let words = text.split(|c: char| c.is_whitespace() || c == ',').filter(|word| !word.is_empty());
    words.map(color).collect::<Option<_>>().unwrap_or_default()
}

/// Every colour of an image, in the order they appear in.
pub fn palette_from_image(image: &Image) -> Result<Vec<Color>, PaletteError> {
    let mut seen = HashSet::new();
    let mut colors = Vec::new();
    for color in image.pixels().iter().filter(|color| color[3] != 0) {
        if seen.insert(*color) {
            colors.push(*color);
            if colors.len() > MAX_INDEXED {
                return Err(PaletteError::TooManyColors);
            }
        }
    }
    checked(colors)
}

/// Something has to be there to draw with.
fn checked(colors: Vec<Color>) -> Result<Vec<Color>, PaletteError> {
    if colors.iter().any(|color| color[3] != 0) {
        Ok(colors)
    } else {
        Err(PaletteError::Empty)
    }
}

fn triples(bytes: &[u8]) -> impl Iterator<Item = Color> {
    bytes.as_chunks().0.iter().map(|&[r, g, b]| [r, g, b, 255])
}

/// A line starting with the values of a colour.
fn numbers(line: &str, alpha: bool) -> Option<Color> {
    let mut values = line.split_whitespace().map_while(|part| part.parse::<u32>().ok());
    let mut next = || values.next().map(|value| value.min(255) as u8);
    let (r, g, b) = (next()?, next()?, next()?);
    let a = if alpha { next() } else { None };
    Some([r, g, b, a.unwrap_or(255)])
}

/// The same with what comes after them.
fn named(line: &str, alpha: bool) -> Option<(Color, &str)> {
    let color = numbers(line, alpha)?;
    let mut rest = line.trim_start();
    for _ in 0..if alpha { 4 } else { 3 } {
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if word.parse::<u32>().is_err() {
            break;
        }
        rest = after.trim_start();
    }
    Some((color, rest.trim_end()))
}

/// The first six hex digits next to each other.
fn hex(line: &str) -> Option<Color> {
    let digits = |part: &&[u8]| part.iter().all(u8::is_ascii_hexdigit);
    let digits = line.as_bytes().windows(6).find(digits)?;
    let value = u32::from_str_radix(str::from_utf8(digits).ok()?, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some([r, g, b, 255])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_round_trips() {
        let opaque = vec![[0, 0, 0, 255], [1, 20, 255, 255], [7, 7, 7, 255], [1, 20, 255, 255]];
        let mut full = opaque.clone();
        full.resize(256, [9, 8, 7, 255]);
        for format in PaletteFormat::ALL {
            for colors in [&opaque, &full] {
                let bytes = format.encode(colors, "Two\nlines 1 2 3");
                assert_eq!(format.decode(&bytes).as_ref(), Ok(colors), "{format:?}");
            }
            let mut clear = opaque.clone();
            clear.insert(1, [0; 4]);
            clear[0][3] = 100;
            let read = format.decode(&format.encode(&clear, "")).unwrap();
            if matches!(format, PaletteFormat::Gpl | PaletteFormat::Pal) {
                assert_eq!(read, clear);
            } else {
                assert_eq!(read, opaque);
            }
        }
    }

    #[test]
    fn files_from_elsewhere() {
        let gpl = "GIMP Palette\r\nName: 3 Things\r\nColumns: 4\r\n#\r\n 1  2   3 255 Red\n\n4 5 6\n";
        let decoded = PaletteFormat::Gpl.decode(gpl.as_bytes());
        assert_eq!(decoded.unwrap(), [[1, 2, 3, 255], [4, 5, 6, 255]]);
        let hex = "\u{feff}; nothing\n#FF8000\n  0a0b0c \nabc\n";
        let decoded = PaletteFormat::Hex.decode(hex.as_bytes());
        assert_eq!(decoded.unwrap(), [[255, 128, 0, 255], [10, 11, 12, 255]]);
        // Six bits per channel, in the older kind.
        let mut col = vec![0; 768];
        col[..3].copy_from_slice(&[63, 32, 0]);
        assert_eq!(PaletteFormat::Col.decode(&col).unwrap()[0], [255, 130, 0, 255]);
        assert_eq!(PaletteFormat::Act.decode(&[5; 768]).unwrap().len(), 256);
    }

    #[test]
    fn names_of_colors() {
        let gpl = "GIMP Palette\n#\n1 2 3 255 Red\n4 5 6\n7 8 9\tDeep  sea \n1 1 1 Untitled\n";
        let (colors, names) = PaletteFormat::Gpl.decode_named(gpl.as_bytes()).unwrap();
        assert_eq!(colors.len(), 4);
        assert_eq!(names.iter().collect::<Vec<_>>(), [(0, "255 Red"), (2, "Deep  sea")]);
        for clear in [255, 90] {
            let mut colors = colors.clone();
            colors[1][3] = clear;
            let bytes = PaletteFormat::Gpl.encode_named(&colors, &names, "Mine");
            assert_eq!(PaletteFormat::Gpl.decode_named(&bytes), Ok((colors, names.clone())));
        }
        let bytes = PaletteFormat::Pal.encode_named(&colors, &names, "Mine");
        assert_eq!(PaletteFormat::Pal.decode_named(&bytes), Ok((colors, ColorNames::default())));
    }

    #[test]
    fn colors_as_text() {
        let colors = [[255, 128, 0, 255], [1, 2, 3, 4], [0; 4]];
        let text = colors_to_text(&colors);
        assert_eq!(text, "#FF8000\n#01020304\n#00000000");
        assert_eq!(colors_from_text(&text), colors);
        assert_eq!(colors_from_text("ff8000, 0A0b0C\r\n"), [[255, 128, 0, 255], [10, 11, 12, 255]]);
        let css = "a { color: #ff8000; border: 1px solid #010203;} /* see #12 */";
        assert_eq!(colors_from_text(css), [[255, 128, 0, 255], [1, 2, 3, 255]]);
        for text in ["", "a facade", "#123", "#ff80001", "faced é", "12345é"] {
            assert_eq!(colors_from_text(text), [] as [Color; 0], "{text}");
        }
    }

    #[test]
    fn garbage_is_an_error() {
        for format in PaletteFormat::ALL {
            for bytes in [&b""[..], b"nope", &[0; 9], &[0xff; 700]] {
                assert!(format.decode(bytes).is_err(), "{format:?}");
            }
        }
    }

    #[test]
    fn colors_of_an_image() {
        let pixels = (0..300).map(|i| [(i % 200) as u8, 0, 0, if i < 5 { 0 } else { 255 }]);
        let image = Image::from_pixels(30, 10, pixels.clone().collect());
        let colors = palette_from_image(&image).unwrap();
        assert_eq!((colors.len(), colors[0]), (200, [5, 0, 0, 255]));
        let pixels = pixels.enumerate().map(|(i, c)| [c[0], (i / 200) as u8, 0, 255]);
        let image = Image::from_pixels(30, 10, pixels.collect());
        assert_eq!(palette_from_image(&image), Err(PaletteError::TooManyColors));
    }
}
