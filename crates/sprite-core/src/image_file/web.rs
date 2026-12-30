//! Pictures as text for web pages: SVG, and CSS that draws every pixel as a
//! shadow. Both can only be written.

use std::fmt::Write as _;

use super::{ImageError, Numbers, Result, WriteOptions};
use crate::{Color, Image};

/// Browsers get very slow long before that.
const MAX_SHADOWS: u64 = 1 << 18;
const MAX_RECTANGLES: usize = 1 << 21;
pub(super) const MAX_PIXEL_SIZE: u32 = 1000;

/// Fails if the CSS would get far too long.
pub(super) fn check_css(width: u32, height: u32) -> Result<()> {
    if u64::from(width) * u64::from(height) > MAX_SHADOWS {
        return Err(ImageError::Other(t!("core.image_file.web.css_cant_have_more_than_262_144").into()));
    }
    Ok(())
}

/// Like #FF8000.
fn hex([r, g, b, _]: Color) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// From 0 to 1, exact enough to get the same number from 0 to 255 back.
fn opacity([.., a]: Color) -> f32 {
    (f32::from(a) / 255.0 * 1000.0).round() / 1000.0
}

/// Neighboring pixels of the same color become one rectangle.
pub(super) fn svg(image: &Image, options: &WriteOptions) -> Result<Vec<u8>> {
    let size = options.pixel_size.clamp(1, MAX_PIXEL_SIZE);
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut text = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" version=\"1.1\" \
         width=\"{}\" height=\"{}\" viewBox=\"0 0 {width} {height}\" shape-rendering=\"crispEdges\">\n",
        width as u32 * size,
        height as u32 * size,
    );
    // What is already part of a rectangle becomes transparent.
    let mut left = image.pixels().to_vec();
    let mut count = 0;
    for start in 0..left.len() {
        let color = left[start];
        if color[3] == 0 {
            continue;
        }
        count += 1;
        if count > MAX_RECTANGLES {
            return Err(ImageError::Other(t!("core.image_file.web.the_picture_has_too_many_different_pixels").into()));
        }
        let (x, y) = (start % width, start / width);
        let across = left[start..(y + 1) * width].iter().take_while(|other| **other == color).count();
        let mut down = 0;
        while y + down < height {
            let row = &mut left[start + down * width..][..across];
            if row.iter().any(|other| *other != color) {
                break;
            }
            row.fill([0; 4]);
            down += 1;
        }
        let fill = hex(color);
        write!(text, "<rect x=\"{x}\" y=\"{y}\" width=\"{across}\" height=\"{down}\" fill=\"{fill}\"").unwrap();
        if color[3] != 255 {
            write!(text, " fill-opacity=\"{}\"", opacity(color)).unwrap();
        }
        text.push_str("/>\n");
    }
    text.push_str("</svg>\n");
    Ok(text.into_bytes())
}

fn css_color(color: Color) -> String {
    let [r, g, b, a] = color;
    if a == 255 { hex(color) } else { format!("rgba({r}, {g}, {b}, {})", opacity(color)) }
}

/// A pixel that is not transparent, with its palette entry if that is known.
type Shadow = Option<(Color, Option<u8>)>;

/// The colors of the pixels, or the numbers of palette entries.
pub(super) enum Shadows<'a> {
    Colors(&'a Image),
    Numbers(&'a Numbers),
}

/// A box of one pixel in the top left corner, with a shadow for every pixel.
pub(super) fn css(shadows: &Shadows, options: &WriteOptions) -> Result<Vec<u8>> {
    let size = options.pixel_size.clamp(1, MAX_PIXEL_SIZE);
    // The transparent entry has no opacity.
    let (width, pixels): (u32, Vec<Shadow>) = match shadows {
        Shadows::Colors(image) => {
            let pixel = |color: &Color| (color[3] != 0).then_some((*color, None));
            (image.width(), image.pixels().iter().map(pixel).collect())
        }
        Shadows::Numbers(picture) => {
            let pixel = |number: &u8| {
                let color = picture.palette[usize::from(*number)];
                (color[3] != 0).then_some((color, Some(*number)))
            };
            (picture.width, picture.numbers.iter().map(pixel).collect())
        }
    };
    check_css(width, pixels.len() as u32 / width)?;

    let mut text = String::new();
    let mut side = format!("{size}px");
    if options.variables {
        write!(
            text,
            ":root {{\n\t--blur: 0px;\n\t--spread: 0px;\n\t--pixel-size: {size}px;\n\t--gutter-size: 0px;\n\
             \t--shadow-mult: calc(var(--gutter-size) + var(--pixel-size));\n",
        )
        .unwrap();
        if let Shadows::Numbers(picture) = shadows {
            for (number, color) in picture.palette.iter().enumerate() {
                writeln!(text, "\t--color-{number}: {};", css_color(*color)).unwrap();
            }
        }
        text.push_str("}\n\n");
        side = "var(--pixel-size)".into();
    }
    write!(text, ".pixel-art {{\n\tposition: relative;\n\ttop: 0;\n\tleft: 0;\n\twidth: {side};\n\theight: {side};\n\tbox-shadow:")
        .unwrap();
    let mut between = "\n";
    for (index, pixel) in pixels.iter().enumerate() {
        let Some((color, number)) = pixel else {
            continue;
        };
        let (x, y) = (index as u32 % width, index as u32 / width);
        text.push_str(between);
        between = ",\n";
        if options.variables {
            write!(
                text,
                "\t\tcalc({x} * var(--shadow-mult)) calc({y} * var(--shadow-mult)) var(--blur) var(--spread) ",
            )
            .unwrap();
        } else {
            write!(text, "\t\t{}px {}px ", x * size, y * size).unwrap();
        }
        match number.filter(|_| options.variables) {
            Some(number) => write!(text, "var(--color-{number})").unwrap(),
            None => text.push_str(&css_color(*color)),
        }
    }
    if between == "\n" {
        text.push_str(" none");
    }
    text.push_str(";\n}\n");
    Ok(text.into_bytes())
}

/// A page that shows what is in a CSS file with that name in the same folder.
pub fn css_page(file_name: &str) -> Vec<u8> {
    // Everything that means something in links or HTML is written as bytes.
    let link = file_name.bytes().fold(String::new(), |mut link, byte| {
        if byte.is_ascii_alphanumeric() || b"-_.".contains(&byte) {
            link.push(char::from(byte));
        } else {
            write!(link, "%{byte:02X}").unwrap();
        }
        link
    });
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>Pixel art</title>\n\
         <link rel=\"stylesheet\" href=\"{link}\">\n</head>\n<body>\n<div class=\"pixel-art\"></div>\n</body>\n</html>\n"
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, ImageFormat, decode_image};

    const RED: Color = [255, 0, 0, 255];

    /// Something like an L, and a faint pixel.
    fn artwork() -> Document {
        let mut doc = Document::new(4, 3);
        doc.line((0, 0), (0, 2), 1, RED);
        doc.line((0, 2), (2, 2), 1, RED);
        doc.stamp(3, 0, 1, [1, 2, 3, 51]);
        doc.commit();
        doc
    }

    fn text(format: ImageFormat, doc: &Document, options: WriteOptions) -> String {
        String::from_utf8(format.export(doc.sprite(), &options).unwrap()).unwrap()
    }

    #[test]
    fn svg_has_rectangles() {
        let svg = text(ImageFormat::Svg, &artwork(), WriteOptions { pixel_size: 10, ..WriteOptions::default() });
        assert!(svg.contains("width=\"40\" height=\"30\" viewBox=\"0 0 4 3\""), "{svg}");
        let rectangles: Vec<&str> = svg.lines().filter(|line| line.starts_with("<rect")).collect();
        assert_eq!(rectangles, [
            "<rect x=\"0\" y=\"0\" width=\"1\" height=\"3\" fill=\"#FF0000\"/>",
            "<rect x=\"3\" y=\"0\" width=\"1\" height=\"1\" fill=\"#010203\" fill-opacity=\"0.2\"/>",
            "<rect x=\"1\" y=\"2\" width=\"2\" height=\"1\" fill=\"#FF0000\"/>",
        ]);
        let empty = text(ImageFormat::Svg, &Document::new(2, 2), WriteOptions::default());
        assert!(!empty.contains("rect") && empty.ends_with("</svg>\n"));
    }

    #[test]
    fn css_has_shadows() {
        let options = WriteOptions { pixel_size: 10, ..WriteOptions::default() };
        let css = text(ImageFormat::Css, &artwork(), options);
        assert!(css.starts_with(".pixel-art {") && css.contains("\twidth: 10px;"), "{css}");
        assert_eq!(css.matches("px #FF0000").count(), 5);
        assert!(css.contains("\t\t0px 0px #FF0000,\n\t\t30px 0px rgba(1, 2, 3, 0.2),\n"), "{css}");
        assert!(css.ends_with("\t\t20px 20px #FF0000;\n}\n"), "{css}");
        assert!(text(ImageFormat::Css, &Document::new(2, 2), options).contains("box-shadow: none;"));
    }

    #[test]
    fn css_with_variables_has_the_palette() {
        let options = WriteOptions { variables: true, ..WriteOptions::default() };
        let mut doc = artwork();
        let css = text(ImageFormat::Css, &doc, options);
        assert!(css.contains("--pixel-size: 1px;") && !css.contains("--color"), "{css}");
        assert!(css.contains("calc(3 * var(--shadow-mult)) calc(0 * var(--shadow-mult)) var(--blur) var(--spread) rgba("));
        doc.convert_to_indexed();
        let css = text(ImageFormat::Css, &doc, options);
        let red = doc.sprite().palette().iter().position(|color| *color == RED).unwrap();
        assert!(css.contains(&format!("--color-{red}: #FF0000;")), "{css}");
        assert_eq!(css.matches(&format!("var(--color-{red})")).count(), 5);
    }

    #[test]
    fn pages_link_to_the_css() {
        let page = String::from_utf8(css_page("my \"hero\" & <co>.css")).unwrap();
        assert!(page.contains("href=\"my%20%22hero%22%20%26%20%3Cco%3E.css\""), "{page}");
    }

    #[test]
    fn neither_can_be_opened() {
        for format in [ImageFormat::Svg, ImageFormat::Css] {
            assert!(!format.can_read() && !format.can_hold(artwork().sprite()));
            let bytes = format.export(artwork().sprite(), &WriteOptions::default()).unwrap();
            assert_eq!(decode_image(&bytes, format.extensions()[0]).unwrap_err(), ImageError::Unknown);
        }
        assert!(ImageFormat::Css.export(Document::new(513, 512).sprite(), &WriteOptions::default()).is_err());
    }
}
