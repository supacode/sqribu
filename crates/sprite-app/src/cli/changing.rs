//! Options that change the open sprites.

use std::path::Path;

use sprite_core::{ColorMode, Conversion, DitherMatrix, Dithering, MAX_INDEXED, MAX_SIZE, Scaling, ToGray};

use super::{Failure, job::{Done, Job, Opened, failure}, options::Flag, values::{choice, numbers}};
use crate::app::{dither_patterns::read_pattern, palettes::read_palette};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Algorithm {
    Closest,
    Ordered,
    Opposite,
    Diffusion,
}

/// How to convert to a palette.
#[derive(Clone)]
pub(super) struct Colors {
    pub(super) algorithm: Algorithm,
    /// The pattern for all but error diffusion.
    pub(super) matrix: DitherMatrix,
}

impl Default for Colors {
    fn default() -> Self {
        Self { algorithm: Algorithm::Closest, matrix: DitherMatrix::bayer(8) }
    }
}

impl Colors {
    pub(super) fn algorithm(value: &str) -> Done<Algorithm> {
        let names = [
            ("none", Algorithm::Closest),
            ("ordered", Algorithm::Ordered),
            ("old", Algorithm::Opposite),
            ("error-diffusion", Algorithm::Diffusion),
        ];
        choice(Flag::DitheringAlgorithm, value, &names)
    }

    /// One of those that are built in, or an image.
    pub(super) fn matrix(value: &str) -> Done<DitherMatrix> {
        let size = match value {
            "bayer2x2" => 2,
            "bayer4x4" => 4,
            "bayer8x8" => 8,
            _ => return read_pattern(Path::new(value)).map_err(|e| {
                failure(format!("--dithering-matrix can be bayer2x2, bayer4x4, bayer8x8 or an image. {value}: {e}"))
            }),
        };
        Ok(DitherMatrix::bayer(size))
    }

    fn dithering(&self) -> Dithering {
        match self.algorithm {
            Algorithm::Closest => Dithering::None,
            Algorithm::Ordered => Dithering::Ordered(self.matrix.clone()),
            Algorithm::Opposite => Dithering::Opposite(self.matrix.clone()),
            Algorithm::Diffusion => Dithering::Diffusion(100),
        }
    }
}

#[derive(Clone, Copy)]
enum Mode {
    Rgb,
    Grayscale,
    Indexed,
}

impl Job<'_> {
    pub(super) fn scale(&mut self, value: &str) -> Done {
        let factor = value.parse::<f64>().ok().filter(|factor| *factor > 0.0 && factor.is_finite());
        let factor = factor.ok_or_else(|| Failure::Usage(format!("--scale needs a number above 0, not “{value}”.")))?;
        self.all("scale")?.iter_mut().try_for_each(|open| open.resize(factor))
    }

    /// Keeps the proportions. Those that are small enough stay as they are.
    pub(super) fn shrink_to(&mut self, value: &str) -> Done {
        let [width, height] = numbers::<u32, 2>(Flag::ShrinkTo, value)?;
        if width.min(height) < 1 {
            return Err(Failure::Usage("--shrink-to needs a width and height above 0.".into()));
        }
        for open in self.all("shrink-to")? {
            let sprite = open.doc.sprite();
            let factor = |most: u32, side: u32| f64::from(most) / f64::from(side);
            let factor = factor(width, sprite.width()).min(factor(height, sprite.height()));
            if factor < 1.0 {
                open.resize(factor)?;
            }
        }
        Ok(())
    }

    /// Entries keep their places, so pixels of indexed sprites get other colors.
    /// It is for all frames, also if they had different ones.
    pub(super) fn use_palette(&mut self, value: &str) -> Done {
        let open = self.all("palette")?.last_mut().expect("there is an open file");
        let (mut colors, names) = read_palette(Path::new(value)).map_err(|e| failure(format!("Could not open {value}: {e}")))?;
        let count = colors.len();
        colors.truncate(MAX_INDEXED);
        if colors.is_empty() {
            return Err(failure(format!("{value} has no colors.")));
        }
        if let ColorMode::Indexed { transparent } = open.doc.sprite().color_mode()
            && colors.iter().all(|color| color[3] != 0)
            && let Some(color) = colors.get_mut(usize::from(transparent))
        {
            // Entries after it would move up otherwise. No pixel uses this one.
            color[3] = 0;
        }
        let others: Vec<usize> = (1..open.doc.sprite().frames().len()).collect();
        open.doc.join_palette(&others);
        open.doc.set_named_palette(&colors, &names, true);
        open.has_palette = true;
        if count > MAX_INDEXED {
            self.note(&format!("{value} has {count} colors. The first {MAX_INDEXED} were used."));
        }
        Ok(())
    }

    pub(super) fn color_mode(&mut self, value: &str) -> Done {
        let modes = [("rgb", Mode::Rgb), ("indexed", Mode::Indexed), ("grayscale", Mode::Grayscale)];
        let mode = choice(Flag::ColorMode, value, &modes)?;
        let dithering = self.settings.colors.dithering();
        for open in self.all("color-mode")? {
            match mode {
                Mode::Rgb => open.doc.convert_to_rgb(),
                Mode::Grayscale => open.doc.convert_to_gray(ToGray::default()),
                Mode::Indexed if !open.doc.sprite().is_indexed() => {
                    // An image has only the palette that everything starts with.
                    if !open.has_palette {
                        open.doc.palette_from_artwork(MAX_INDEXED);
                    }
                    let how = Conversion { dithering: dithering.clone(), add_colors: false, ..Conversion::default() };
                    open.doc.convert_to_indexed_with(&how);
                    open.has_palette = true;
                }
                Mode::Indexed => {}
            }
        }
        self.used_settings(|flag| matches!(flag, Flag::DitheringAlgorithm | Flag::DitheringMatrix));
        Ok(())
    }
}

impl Opened {
    /// What went wrong with this file.
    pub(super) fn failed(&self, error: &dyn ToString) -> Failure {
        failure(format!("{}: {}", self.path.display(), error.to_string()))
    }

    fn resize(&mut self, factor: f64) -> Done {
        let sprite = self.doc.sprite();
        // Not less than what it is meant to be because of the last digits.
        let side = |side: u32| (f64::from(side) * factor + 1e-6).max(1.0);
        let (width, height) = (side(sprite.width()), side(sprite.height()));
        if width.max(height) >= f64::from(MAX_SIZE + 1) {
            return Err(self.failed(&format!("Sprites can't be larger than {MAX_SIZE} × {MAX_SIZE} pixels.")));
        }
        self.doc.resize_sprite(width as u32, height as u32, Scaling::Nearest).map_err(|e| self.failed(&e))
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::{Next, testing::{BLUE, Folder, RED, walk}};
    use sprite_core::{Color, Document};

    const BLACK: Color = [0, 0, 0, 255];
    const WHITE: Color = [255, 255, 255, 255];

    #[test]
    fn shrinking() {
        let folder = Folder::new("shrinking");
        folder.add_image("wide.png", (30, 10), RED);
        folder.add_image("small.png", (5, 5), RED);
        folder.batch("@wide.png @small.png --shrink-to 10,8 --save-as @out/{title}.png");
        assert_eq!((folder.size("out/wide.png"), folder.size("out/small.png")), ((10, 3), (5, 5)));
        // Rounding does not make it miss the size.
        folder.add_image("odd.png", (49, 49), RED);
        folder.batch("@odd.png --shrink-to 21,21 --save-as @out/odd.png");
        assert_eq!(folder.size("out/odd.png"), (21, 21));
    }

    #[test]
    fn palettes_and_color_modes() {
        let folder = Folder::new("colors");
        std::fs::write(folder.path("two.hex"), "000000\nffffff\n").unwrap();
        folder.add_image("gray.png", (8, 8), [128, 128, 128, 255]);
        let colors = |name: &str| {
            let sprite = folder.read(name);
            assert!(sprite.is_indexed());
            let mut colors: Vec<Color> = sprite.flatten(0).pixels().to_vec();
            colors.sort_unstable();
            colors.dedup();
            colors
        };
        // Without a palette, an image has the colors it needs.
        folder.batch("@gray.png --color-mode indexed --save-as @a.aseprite");
        assert_eq!(colors("a.aseprite"), [[128, 128, 128, 255]]);
        folder.batch("@gray.png --palette @two.hex --color-mode=indexed --save-as @b.aseprite");
        assert_eq!(colors("b.aseprite").len(), 1);
        for dithering in ["ordered --dithering-matrix bayer4x4", "ordered", "error-diffusion"] {
            folder.batch(&format!("@gray.png --palette @two.hex --dithering-algorithm {dithering} --color-mode indexed --save-as @c.aseprite"));
            assert_eq!(colors("c.aseprite"), [BLACK, WHITE], "{dithering}");
        }
        folder.batch("@c.aseprite --color-mode rgb --save-as @d.aseprite");
        assert!(!folder.read("d.aseprite").is_indexed());
        for pattern in ["ordered --dithering-matrix @pattern.png", "old"] {
            folder.add("pattern.png", &pattern_of_two());
            folder.batch(&format!("@gray.png --palette @two.hex --dithering-algorithm {pattern} --color-mode indexed --save-as @e.aseprite"));
            assert_eq!(colors("e.aseprite"), [BLACK, WHITE], "{pattern}");
        }
        assert!(!folder.batch("@c.aseprite --color-mode indexed --sheet @s.png").is_empty());
    }

    fn pattern_of_two() -> Document {
        let mut doc = Document::new(2, 1);
        doc.stamp(0, 0, 1, BLACK);
        doc.stamp(1, 0, 1, WHITE);
        doc.commit();
        doc
    }

    #[test]
    fn grayscale() {
        let folder = Folder::new("grayscale");
        folder.add_image("red.png", (4, 4), RED);
        folder.batch("@red.png --color-mode grayscale --save-as @gray.aseprite --save-as @gray.png");
        for name in ["gray.aseprite", "gray.png"] {
            let sprite = folder.read(name);
            let [r, g, b, a] = sprite.flatten(0).get(0, 0).unwrap();
            assert!(sprite.is_gray() && r == g && g == b && r < 255 && a == 255, "{name}");
        }
        folder.batch("@gray.aseprite --color-mode indexed --save-as @indexed.aseprite");
        let sprite = folder.read("indexed.aseprite");
        assert!(sprite.is_indexed() && sprite.flatten(0) == folder.read("gray.aseprite").flatten(0));
    }

    #[test]
    fn frames_with_palettes_of_their_own() {
        let folder = Folder::new("frame-palettes");
        let mut doc = Document::new(1, 1);
        doc.set_palette(&[RED], false);
        doc.convert_to_indexed();
        doc.stamp(0, 0, 1, doc.sprite().pixel_for(RED, None));
        doc.commit();
        let index = doc.sprite().index_at(0, 0, 0, 0).unwrap();
        doc.add_frame(true);
        doc.separate_palette(&[1]);
        doc.set_palette_color(index, BLUE);
        doc.commit();
        folder.add("a.aseprite", &doc);
        let seen = |name: &str| [0, 1].map(|frame| folder.read(name).flatten(frame).get(0, 0).unwrap());
        assert_eq!(seen("a.aseprite"), [RED, BLUE]);
        // Every kind of file has what each frame looks like.
        for name in ["b.gif", "b.webp", "b.flc"] {
            folder.batch(&format!("@a.aseprite --save-as @{name}"));
            assert_eq!(seen(name), [RED, BLUE], "{name}");
        }
        folder.batch("@a.aseprite --save-as @c1.png");
        assert_eq!(folder.read("c2.png").flatten(0).get(0, 0), Some(BLUE));
        // Another palette is for all of them.
        std::fs::write(folder.path("white.hex"), "ffffff\n".repeat(index + 1)).unwrap();
        folder.batch("@a.aseprite --palette @white.hex --save-as @d.aseprite");
        assert_eq!(seen("d.aseprite"), [WHITE, WHITE]);
    }

    #[test]
    fn another_palette_for_an_indexed_sprite() {
        let folder = Folder::new("palette");
        let mut doc = Document::new(2, 1);
        doc.stamp(0, 0, 1, RED);
        doc.commit();
        doc.set_palette(&[RED], false);
        doc.convert_to_indexed();
        folder.add("a.aseprite", &doc);
        let index = doc.sprite().palette().iter().position(|color| *color == RED).unwrap();
        let lines: String = (0..=index).map(|i| if i == index { "0000ff\n" } else { "00ff00\n" }).collect();
        std::fs::write(folder.path("other.hex"), lines).unwrap();
        folder.batch("@a.aseprite --palette @other.hex --save-as @b.png");
        assert_eq!(folder.read("b.png").flatten(0).get(0, 0), Some(BLUE));
    }

    #[test]
    fn mistakes() {
        let folder = Folder::new("color-mistakes");
        folder.add("walk.aseprite", &walk());
        for (options, code, error) in [
            ("--color-mode cmyk", 2, "--color-mode can be rgb, indexed, grayscale, but not"),
            ("--dithering-algorithm new", 2, "--dithering-algorithm can be none, ordered, old, error-diffusion, but not “new”."),
            ("--dithering-matrix @a.png", 1, "--dithering-matrix can be bayer2x2, bayer4x4, bayer8x8 or an image. @a.png: "),
            ("--shrink-to 5", 2, "--shrink-to needs 2 numbers"),
            ("--shrink-to 0,5", 2, "--shrink-to needs a width and height above 0."),
            ("--palette @none.gpl", 1, "Could not open @none.gpl: "),
        ] {
            let (next, _, err) = folder.run(&format!("-b @walk.aseprite {options}"));
            assert!(next == Next::Exit(code) && err.contains(error), "{err}");
        }
        let (_, _, err) = folder.run("-b @walk.aseprite --color-mode indexed --dithering-algorithm ordered --save-as @a.gif");
        assert!(err.contains("--dithering-algorithm changed nothing"), "{err}");
    }
}
