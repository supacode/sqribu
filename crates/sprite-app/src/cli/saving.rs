//! Saves open sprites, as one file or as several.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    rc::Rc,
};

use sprite_core::{Bounds, CanvasError, Document, Sprite};

use super::{
    Failure,
    job::{Done, Job, failure, real},
    naming::{self, About},
    options::Flag,
    values::numbers,
    writing::Target,
};

/// A file to be written.
struct Output {
    path: PathBuf,
    target: Target,
    sprite: Rc<Sprite>,
    /// Those that are in there.
    frames: Vec<usize>,
}

/// Which parts of a sprite go into files of their own.
struct Parts<'a> {
    /// Position of the open file.
    open: usize,
    pattern: &'a str,
    /// What the marks for files are about.
    file: &'a Path,
}

/// Reads the value of `--crop`.
pub(super) fn cropped_to(value: &str) -> Done<Bounds> {
    let [x, y, width, height] = numbers::<i32, 4>(Flag::Crop, value)?;
    if width < 1 || height < 1 {
        return Err(Failure::Usage("--crop needs a width and height above 0.".into()));
    }
    Ok(Bounds { x, y, width, height })
}

fn cut(sprite: &Sprite, bounds: Bounds) -> Result<Sprite, CanvasError> {
    let mut doc = Document::from_sprite(sprite.clone());
    doc.set_canvas(bounds)?;
    Ok(doc.sprite().clone())
}

impl Job<'_> {
    pub(super) fn save_as(&mut self, name: &str) -> Done {
        let Some(last) = self.opened.len().checked_sub(1) else {
            return Err(failure("--save-as has to come after a file."));
        };
        let mut outputs = Vec::new();
        if naming::is_pattern(name) {
            for open in 0..=last {
                let file = self.opened[open].path.clone();
                self.parts(&Parts { open, pattern: name, file: &file }, &mut outputs)?;
            }
        } else {
            let pattern = self.settings.pattern.clone().unwrap_or_else(|| name.to_owned());
            self.parts(&Parts { open: last, pattern: &pattern, file: Path::new(name) }, &mut outputs)?;
        }
        self.used_settings(|flag| !matches!(flag, Flag::DitheringAlgorithm | Flag::DitheringMatrix));

        // Everything is checked before anything is written.
        let mut taken = HashSet::new();
        for Output { path, .. } in &outputs {
            // Many systems take these for the same.
            if !taken.insert(path.to_string_lossy().to_lowercase()) {
                let marks = "Put marks such as {frame1} in the name.";
                return Err(failure(format!("Several images would be called {}. {marks}", path.display())));
            }
            self.check_place(path, path == Path::new(name))?;
        }
        outputs.iter().try_for_each(|output| self.write(output))
    }

    /// Opened files are only replaced if that was asked for: by their exact name,
    /// or with an option.
    pub(super) fn check_place(&self, path: &Path, named: bool) -> Done {
        if !named && !self.settings.overwrite && real(path).is_some_and(|path| self.sources.contains(&path)) {
            let hint = "Choose another name, or allow it with --overwrite.";
            return Err(failure(format!("{} is one of the opened files. {hint}", path.display())));
        }
        Ok(())
    }

    fn parts(&mut self, parts: &Parts, outputs: &mut Vec<Output>) -> Done {
        let open = &self.opened[parts.open];
        let mut sprite = open.doc.sprite().clone();
        if let Some(bounds) = self.settings.crop {
            sprite = cut(&sprite, bounds).map_err(|e| open.failed(&e))?;
        }
        sprite = self.trimmed(sprite).map_err(|e| open.failed(&e))?;
        let sprite = Rc::new(sprite);
        let frames: Vec<usize> = (0..sprite.frames().len()).collect();
        self.images(parts, &sprite, &frames, About::default(), outputs)
    }

    /// Without empty borders, if there should be none.
    fn trimmed(&self, sprite: Sprite) -> Result<Sprite, CanvasError> {
        let settings = &self.settings;
        let content = if settings.trim || settings.trim_sprite { sprite.shown_content() } else { None };
        match content {
            Some(bounds) if settings.trim_by_grid => {
                let whole = Bounds { x: 0, y: 0, width: sprite.width() as i32, height: sprite.height() as i32 };
                cut(&sprite, sprite.grid().cells_around(bounds).intersection(whole))
            }
            Some(bounds) => cut(&sprite, bounds),
            None => Ok(sprite),
        }
    }

    /// The file for some frames, or one for each of them.
    fn images(&self, parts: &Parts, sprite: &Rc<Sprite>, frames: &[usize], about: About, outputs: &mut Vec<Output>) -> Done {
        let name = |pattern: &str, frame| {
            PathBuf::from(naming::fill(pattern, parts.file, sprite, About { frame, ..about }))
        };
        // Without a frame, there may be no name left before the extension.
        let first = name(parts.pattern, frames.first().map(|frame| (*frame, 0)));
        let target = Target::of(&first).map_err(|e| failure(format!("Could not save {}: {e}", first.display())))?;
        let is_empty = |frame: &usize| self.settings.ignore_empty && sprite.flatten(*frame).painted_region().is_none();
        if !target.is_still() {
            let frames: Vec<usize> = frames.iter().copied().filter(|frame| !is_empty(frame)).collect();
            if !frames.is_empty() {
                outputs.push(Output { path: name(parts.pattern, None), target, sprite: Rc::clone(sprite), frames });
            }
            return Ok(());
        }
        let pattern = if frames.len() > 1 && !naming::has_frame(parts.pattern) {
            naming::with_frame(parts.pattern)
        } else {
            parts.pattern.to_owned()
        };
        for (number, frame) in frames.iter().enumerate().filter(|(_, frame)| !is_empty(frame)) {
            let path = name(&pattern, Some((*frame, number)));
            outputs.push(Output { path, target, sprite: Rc::clone(sprite), frames: vec![*frame] });
        }
        Ok(())
    }

    fn write(&mut self, output: &Output) -> Done {
        let Output { path, target, sprite, frames } = output;
        let failed = |error: String| failure(format!("Could not save {}: {error}", path.display()));
        let bytes = target.encode(&sprite.with_frames(frames)).map_err(failed)?;
        self.put(path, &bytes)
    }

    /// Writes a file, and the folders it is in.
    pub(super) fn put(&mut self, path: &Path, bytes: &[u8]) -> Done {
        let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty());
        let written = folder.map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, bytes));
        written.map_err(|e| failure(format!("Could not save {}: {e}", path.display())))?;
        self.say(&format!("Saved {}", path.display()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::testing::{BLUE, Folder, RED, walk};
    use sprite_core::Document;

    #[test]
    fn images_are_numbered() {
        let folder = Folder::new("numbers");
        folder.add("walk.aseprite", &walk());
        folder.add("still.aseprite", &Document::new(4, 4));
        folder.batch("@walk.aseprite --save-as @a/image00.png --save-as @b/frame8-test.png --save-as=@c/{title}-{frame1}.png");
        assert_eq!(folder.files("a"), ["image00.png", "image01.png", "image02.png"]);
        assert_eq!(folder.files("b"), ["frame8-test1.png", "frame8-test2.png", "frame8-test3.png"]);
        assert_eq!(folder.files("c"), ["walk-1.png", "walk-2.png", "walk-3.png"]);
        assert_eq!(folder.read("a/image02.png").flatten(0).get(2, 1), Some(RED));

        // Empty ones still count. A single one has no number.
        folder.batch("@walk.aseprite -ignore-empty -save-as @d/{title}{frame01}.bmp -oneframe @walk.aseprite -save-as @d/one.png");
        assert_eq!(folder.files("d"), ["one.png", "walk01.bmp", "walk03.bmp"]);
        // Patterns are for all files, plain names for the last one.
        folder.batch("@walk.aseprite @still.aseprite --save-as @e/{title}-{frame1}.png --save-as @e/x7.png");
        assert_eq!(folder.files("e"), ["still-1.png", "walk-1.png", "walk-2.png", "walk-3.png", "x7.png"]);
        folder.batch("@walk.aseprite --filename-format {path}/{frame}-{title}.{extension} --save-as @f/x.png");
        assert_eq!(folder.files("f"), ["0-x.png", "1-x.png", "2-x.png"]);
    }

    #[test]
    fn whole_animations() {
        let folder = Folder::new("animations");
        folder.add("walk.aseprite", &walk());
        folder.batch("@walk.aseprite --save-as @copy.aseprite --save-as @{title}.gif --scale 2 --save-as @large.ase");
        assert_eq!(&folder.read("copy.aseprite"), walk().sprite());
        let gif = folder.read("walk.gif");
        assert_eq!((gif.frames().len(), gif.flatten(2).get(2, 1)), (3, Some(RED)));
        assert_eq!(folder.size("large.ase"), (16, 16));
        folder.batch("--ignore-empty @walk.aseprite --save-as @full.gif");
        assert_eq!(folder.read("full.gif").frames().len(), 2);
    }

    #[test]
    fn images_become_animations_too() {
        let folder = Folder::new("series");
        for (name, color) in [("a1.png", RED), ("a2.png", BLUE), ("a3.png", RED)] {
            folder.add_image(name, (4, 4), color);
        }
        // Those that are in there already are not opened again.
        folder.batch("@a2.png @a3.png --save-as @two.gif @a1.png --oneframe @a1.png --save-as @one.gif");
        assert_eq!(folder.read("two.gif").flatten(0).get(0, 0), Some(BLUE));
        assert_eq!(["two.gif", "one.gif"].map(|name| folder.read(name).frames().len()), [2, 1]);
        folder.batch("--oneframe @a1.png @a2.png --save-as @out/{title}.tga");
        assert_eq!(folder.files("out"), ["a1.tga", "a2.tga"]);
    }

    #[test]
    fn opened_files_are_safe() {
        let folder = Folder::new("sources");
        folder.add_image("a.png", (4, 4), RED);
        folder.add_image("b1.png", (4, 4), RED);
        folder.add_image("b2.png", (4, 4), RED);
        let error = folder.fails("@a.png --scale 2 --save-as {path}/{name}");
        assert_eq!(error, "sprite: @a.png is one of the opened files. Choose another name, or allow it with --overwrite.\n");
        assert!(folder.fails("@b1.png --scale 2 --save-as @b.png --save-as {fullname}").contains("@b1.png is one"));
        assert_eq!((folder.size("a.png"), folder.size("b1.png")), ((4, 4), (4, 4)));
        // By its exact name, or by the option.
        folder.batch("@a.png --scale 2 --save-as @a.png");
        assert_eq!(folder.size("a.png"), (8, 8));
        folder.batch("@a.png --scale 0.5 --overwrite --save-as {path}/{name}");
        assert_eq!(folder.size("a.png"), (4, 4));
    }

    #[test]
    fn cropping_and_trimming() {
        let folder = Folder::new("cropping");
        let mut doc = walk();
        // What is hidden does not count.
        doc.add_layer();
        doc.stamp(7, 7, 1, BLUE);
        doc.commit();
        doc.set_layers_visible(&[1], false);
        doc.set_grid(sprite_core::Grid { x: 0, y: 0, width: 4, height: 4 });
        folder.add("walk.aseprite", &doc);
        folder.batch("@walk.aseprite --crop 1,1,2,3 --save-as @crop.gif --save-as @crop.aseprite");
        assert_eq!((folder.size("crop.gif"), folder.size("crop.aseprite")), ((2, 3), (2, 3)));
        assert_eq!(folder.read("crop.aseprite").flatten(2).get(1, 0), Some(RED));
        folder.batch("@walk.aseprite --trim --save-as @trim.gif --trim-by-grid --save-as @grid.gif");
        assert_eq!((folder.size("trim.gif"), folder.size("grid.gif")), ((3, 1), (4, 4)));
        let (_, _, err) = folder.run("-b @walk.aseprite --crop 0,0,2,2 --sheet @s.png");
        assert!(err.contains("--crop changed nothing"), "{err}");
        for value in ["1,2,3", "1,2,0,4", "a,b,c,d"] {
            let (next, _, err) = folder.run(&format!("-b @walk.aseprite --crop {value}"));
            assert!(next == crate::cli::Next::Exit(2) && err.contains("--crop needs"), "{err}");
        }
    }

    #[test]
    fn what_goes_wrong() {
        let folder = Folder::new("errors");
        folder.add("walk.aseprite", &walk());
        for (arguments, error) in [
            ("--save-as @a.png", "--save-as has to come after a file."),
            ("--scale 2 @walk.aseprite", "--scale has to come after a file."),
            ("@none.png", "Could not open @none.png: "),
            ("@walk.aseprite --save-as @a.xyz", "Could not save @a.xyz: .xyz files can't be written."),
            ("@walk.aseprite --save-as @a", "The name needs an extension"),
            ("@walk.aseprite --save-as @walk.aseprite/a.png", "Could not save @walk.aseprite/a1.png: "),
            ("@walk.aseprite --filename-format @a.png --scale 9999 --save-as @a.png", "Sprites can't be larger than"),
        ] {
            let found = folder.fails(arguments);
            assert!(found.contains(error), "{found}");
        }
        // The same name twice.
        folder.add("b.aseprite", &walk());
        let error = folder.fails("@walk.aseprite @b.aseprite --save-as @out/{frame}.png");
        assert!(error.contains("Several images would be called @out/0.png"), "{error}");
        assert!(!folder.path("out").exists());

        // What had no effect is mentioned.
        let (_, _, err) = folder.run("-b -v @walk.aseprite --ignore-empty");
        assert_eq!(err, "Opened @walk.aseprite: 8 × 8, frames: 3\nsprite: --ignore-empty changed nothing, as it has to come before what it is for.\n");
    }
}
