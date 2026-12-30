//! Saves open sprites, as one file or as several.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    rc::Rc,
};

use sprite_core::{Bounds, CanvasError, Document, Sprite};

use super::{
    Failure,
    choosing::Chosen,
    job::{Done, Job, Settings, failure, real},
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
    /// The name as it was given, which can ask for splitting.
    name: &'a str,
    /// What the marks for files are about.
    file: &'a Path,
}

/// What usual names have for images of an animation, if there are several.
const FRAME: &str = " {frame}";

/// Each one, or everything together, also if there is none.
fn each(split: bool, all: Range<usize>) -> Vec<Option<usize>> {
    if split && !all.is_empty() { all.map(Some).collect() } else { vec![None] }
}

/// Reads the value of `--crop`.
pub(super) fn cropped_to(value: &str) -> Done<Bounds> {
    let [x, y, width, height] = numbers::<i32, 4>(Flag::Crop, value)?;
    if width < 1 || height < 1 {
        return Err(Failure::Usage(t!("cli.saving.crop_needs_a_width_and_height_above").into()));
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
            return Err(failure(t!("cli.saving.save_as_has_to_come_after_a")));
        };
        let mut outputs = Vec::new();
        if naming::is_pattern(name) {
            for open in 0..=last {
                let file = self.opened[open].path.clone();
                self.parts(&Parts { open, pattern: name, name, file: &file }, &mut outputs)?;
            }
        } else {
            let pattern = self.settings.pattern.clone().unwrap_or_else(|| self.usual_name(name));
            self.parts(&Parts { open: last, pattern: &pattern, name, file: Path::new(name) }, &mut outputs)?;
        }
        self.used_settings(Flag::is_for_saving);

        // Everything is checked before anything is written.
        let mut taken = HashSet::new();
        for Output { path, .. } in &outputs {
            // Many systems take these for the same.
            if !taken.insert(path.to_string_lossy().to_lowercase()) {
                let marks = t!("cli.saving.put_marks_such_as_frame1_in_the");
                return Err(failure(t!("cli.saving.several_images_would_be_called_path_marks", path = path.display(), marks = marks)));
            }
            self.check_place(path, path == Path::new(name))?;
        }
        outputs.iter().try_for_each(|output| self.write(output))
    }

    /// Opened files are only replaced if that was asked for: by their exact name,
    /// or with an option.
    pub(super) fn check_place(&self, path: &Path, named: bool) -> Done {
        if !named && !self.settings.overwrite && real(path).is_some_and(|path| self.sources.contains(&path)) {
            let hint = t!("cli.saving.choose_another_name_or_allow_it_with");
            return Err(failure(t!("cli.saving.path_is_one_of_the_opened_files", path = path.display(), hint = hint)));
        }
        Ok(())
    }

    /// The name with marks for what is split.
    fn usual_name(&self, name: &str) -> String {
        let Settings { split_layers, split_tags, split_slices, .. } = self.settings;
        let has_tags = self.opened.last().is_some_and(|open| !open.doc.sprite().tags().is_empty());
        let has_slices = self.opened.last().is_some_and(|open| !open.doc.sprite().slices().is_empty());
        let marks = [
            (split_layers, " ({layer})"),
            (split_tags && has_tags, " #{tag}"),
            (split_slices && has_slices, " [{slice}]"),
        ];
        let marks: String = marks.iter().filter(|(on, _)| *on).map(|(_, mark)| *mark).collect();
        // Numbers at the end only go on if the name stays as it is.
        let frame = if marks.is_empty() { "" } else { FRAME };
        naming::with_suffix(name, &(marks + frame))
    }

    fn parts(&mut self, parts: &Parts, outputs: &mut Vec<Output>) -> Done {
        let open = &self.opened[parts.open];
        let asks = |mark: &str| parts.name.contains(mark);
        let settings = &self.settings;
        let Chosen { mut sprite, one_layer: _, tag } = settings.choose(open.doc.sprite()).map_err(|e| open.failed(&e))?;
        if let Some(bounds) = settings.crop {
            sprite = cut(&sprite, bounds).map_err(|e| open.failed(&e))?;
        }

        // Of each kind there is at least one, which can be everything.
        let slices = match &settings.slice {
            Some(name) => {
                let slice = sprite.slices().iter().position(|slice| slice.name == *name);
                vec![Some(slice.ok_or_else(|| open.failed(&t!("cli.saving.there_is_no_slice_name", name = name)))?)]
            }
            None => each(settings.split_slices || asks("{slice}"), 0..sprite.slices().len()),
        };
        let tags = match tag {
            Some(tag) => vec![Some(tag)],
            None => each(settings.split_tags || asks("{tag}"), 0..sprite.tags().len()),
        };
        let layers = if settings.split_layers || asks("{layer}") || asks("{group}") {
            let wanted = |layer: &usize| {
                let is_group = sprite.layers()[*layer].is_group();
                let by_name = if asks("{layer}") { !is_group } else { !asks("{group}") || is_group };
                sprite.is_visible(*layer) && !sprite.layers()[*layer].is_reference() && by_name
            };
            (0..sprite.layers().len()).filter(wanted).map(Some).collect()
        } else {
            vec![None]
        };
        for layer in layers {
            let single = layer.map_or_else(|| sprite.clone(), |layer| sprite.only_layer(layer));
            let single = Rc::new(self.trimmed(single).map_err(|e| open.failed(&e))?);
            for slice in &slices {
                for tag in &tags {
                    let only_tag = self.settings.tag.is_some();
                    let frames = self.settings.frames(&single, *tag, only_tag).map_err(|e| open.failed(&e))?;
                    let about = About { layer, tag: *tag, slice: *slice, frame: None };
                    self.images(parts, &single, &frames, about, outputs)?;
                }
            }
        }
        Ok(())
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

    /// The file for some frames, or one for each of them. There may be none, such
    /// as when a tag is outside of the range.
    fn images(&self, parts: &Parts, sprite: &Rc<Sprite>, frames: &[usize], about: About, outputs: &mut Vec<Output>) -> Done {
        let open = &self.opened[parts.open];
        // Slices can begin later than the sprite.
        let place = |frame: usize| about.slice.and_then(|slice| sprite.slices()[slice].visible_key(frame)).map(|key| key.bounds);
        let frames: Vec<usize> =
            frames.iter().copied().filter(|frame| about.slice.is_none() || place(*frame).is_some()).collect();
        if frames.is_empty() {
            return Ok(());
        }
        let name = |pattern: &str, frame| {
            PathBuf::from(naming::fill(pattern, parts.file, sprite, About { frame, ..about }))
        };
        // Without a frame, there may be no name left before the extension.
        let first = name(&parts.pattern.replace(FRAME, ""), Some((frames[0], 0)));
        let target = Target::of(&first).map_err(|e| failure(t!("cli.saving.could_not_save_first_error", first = first.display(), error = e)))?;
        let is_empty = |sprite: &Sprite, frame: usize| {
            self.settings.ignore_empty && sprite.flatten(frame).painted_region().is_none()
        };
        if !target.is_still() {
            let (sprite, mut frames) = match about.slice {
                Some(slice) => {
                    let along = sprite.along_slice(slice, &frames).map_err(|e| open.failed(&e))?;
                    (Rc::new(along), (0..frames.len()).collect())
                }
                None => (Rc::clone(sprite), frames),
            };
            frames.retain(|frame| !is_empty(&sprite, *frame));
            if !frames.is_empty() {
                let path = name(&parts.pattern.replace(FRAME, ""), None);
                outputs.push(Output { path, target, sprite, frames });
            }
            return Ok(());
        }
        let pattern = if frames.len() == 1 {
            parts.pattern.replace(FRAME, "")
        } else if naming::has_frame(parts.pattern) {
            parts.pattern.to_owned()
        } else {
            naming::with_frame(parts.pattern)
        };
        for (number, frame) in frames.into_iter().enumerate() {
            let path = name(&pattern, Some((frame, number)));
            let (sprite, frame) = match place(frame) {
                Some(bounds) => {
                    let part = cut(&sprite.with_frames(&[frame]), bounds).map_err(|e| open.failed(&e))?;
                    (Rc::new(part), 0)
                }
                None => (Rc::clone(sprite), frame),
            };
            if !is_empty(&sprite, frame) {
                outputs.push(Output { path, target, sprite, frames: vec![frame] });
            }
        }
        Ok(())
    }

    fn write(&mut self, output: &Output) -> Done {
        let Output { path, target, sprite, frames } = output;
        let failed = |error: String| failure(t!("cli.saving.could_not_save_path_error", path = path.display(), error = error));
        let bytes = target.encode(&sprite.with_frames(frames)).map_err(failed)?;
        let frames = if frames.len() > 1 { t!("cli.saving.frames_frames", frames = frames.len()) } else { String::new() };
        self.put(path, &bytes, &format!("{} × {}{frames}", sprite.width(), sprite.height()))
    }

    /// Writes a file, and the folders it is in, unless it is a preview.
    pub(super) fn put(&mut self, path: &Path, bytes: &[u8], what: &str) -> Done {
        self.written.push(path.to_owned());
        let replaced = if path.exists() { t!("cli.saving.instead_of_what_is_there") } else { "" };
        if self.preview {
            self.say(&t!("cli.saving.would_save_path_what_replaced", path = path.display(), what = what, replaced = replaced));
            return Ok(());
        }
        let folder = path.parent().filter(|folder| !folder.as_os_str().is_empty());
        let written = folder.map_or(Ok(()), crate::disk::fs::create_dir_all).and_then(|()| crate::disk::fs::write(path, bytes));
        written.map_err(|e| failure(t!("cli.saving.could_not_save_path_error", path = path.display(), error = e)))?;
        self.say(&t!("cli.saving.saved_path_what_replaced", path = path.display(), what = what, replaced = replaced));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::testing::{BLUE, Folder, RED, walk};
    use sprite_core::{Bounds, Direction, Document, SliceKey, Tag};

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

    /// [`walk`] with two tags, two layers in a group, and a slice that moves.
    fn parts() -> Document {
        let mut doc = walk();
        doc.rename_layer(0, "legs");
        doc.add_layer();
        doc.rename_layer(1, "hat");
        doc.stamp(4, 4, 1, BLUE);
        doc.commit();
        doc.group_layers(&[0, 1]);
        doc.rename_layer(2, "hero");
        for (name, from, to) in [("a", 0, 1), ("b", 2, 2)] {
            doc.add_tag(Tag { name: name.into(), from, to, ..doc.suggest_tag() });
        }
        doc.select_frame(0);
        let slice = doc.add_slice(Bounds { x: 0, y: 1, width: 1, height: 1 });
        doc.rename_slice(slice, "foot");
        doc.select_frame(2);
        doc.add_slice_key(slice);
        let key = *doc.sprite().slices()[slice].key(2).unwrap();
        doc.set_slice_key(slice, SliceKey { bounds: Bounds { x: 2, y: 1, width: 2, height: 2 }, ..key });
        doc
    }

    #[test]
    fn splitting() {
        let folder = Folder::new("splitting");
        folder.add("x.aseprite", &parts());
        for (options, files) in [
            ("--save-as @out/{tag}.png", "a1.png a2.png b.png"),
            ("--split-tags --filename-format @out/{tag}.png --save-as @test.png", "a1.png a2.png b.png"),
            ("--split-tags --save-as @out/t.gif", "t #a.gif|t #b.gif"),
            ("--split-tags --save-as @out/t.png", "t #a 0.png|t #a 1.png|t #b.png"),
            ("--save-as @out/{layer}.gif", "hat.gif legs.gif"),
            ("--save-as @out/{group}.gif", "hero.gif"),
            ("--save-as @out/{group}-{layer}.gif", "hero-hat.gif hero-legs.gif"),
            ("--split-layers --ignore-layer hat --frame-range 0,0 --save-as @out/l.png", "l (hero).png|l (legs).png"),
            ("--split-slices --save-as @out/s.gif", "s [foot].gif"),
            ("--save-as @out/{slice}.png", "foot1.png foot2.png foot3.png"),
        ] {
            folder.batch(&format!("@x.aseprite {options}"));
            let expected: Vec<&str> = files.split(if files.contains('|') || files.contains(" [") { '|' } else { ' ' }).collect();
            assert_eq!(folder.files("out"), expected, "{options}");
            std::fs::remove_dir_all(folder.path("out")).unwrap();
        }
    }

    #[test]
    fn choosing() {
        let folder = Folder::new("choosing");
        folder.add("x.aseprite", &parts());
        folder.batch("@x.aseprite --layer legs --frame-tag b --save-as @a.aseprite");
        let saved = folder.read("a.aseprite");
        assert_eq!((saved.frames().len(), saved.tags().len(), saved.flatten(0).get(4, 4).unwrap()[3]), (1, 1, 0));
        folder.batch("@x.aseprite --tag a --frame-range 1,1 --save-as @b.png --slice foot --save-as @c.png");
        assert_eq!((folder.size("b.png"), folder.size("c.png")), ((8, 8), (1, 1)));
        // An animation is as large as the slice ever gets, and goes along.
        folder.batch("@x.aseprite --slice foot --save-as @d.aseprite --save-as @e1.png");
        let moving = folder.read("d.aseprite");
        assert_eq!((moving.width(), moving.height()), (2, 2));
        assert_eq!([0, 2].map(|frame| moving.flatten(frame).get(0, 0)), [Some(RED); 2]);
        assert_eq!((folder.size("e1.png"), folder.size("e3.png")), ((1, 1), (2, 2)));

        let mut doc = parts();
        doc.remove_tag(1);
        doc.remove_tag(0);
        let tag = Tag { name: "back".into(), from: 0, to: 2, direction: Direction::PingPong, ..doc.suggest_tag() };
        doc.add_tag(tag);
        doc.set_layers_visible(&[1], false);
        folder.add("y.aseprite", &doc);
        folder.batch("--all-layers @y.aseprite --play-subtags --save-as @f.aseprite");
        let played = folder.read("f.aseprite");
        assert_eq!((played.frames().len(), played.flatten(2).get(4, 4)), (5, Some(BLUE)));

        for (options, error) in [
            ("--layer nose", "@x.aseprite: There is no layer “nose”."),
            ("--tag c", "@x.aseprite: There is no tag “c”."),
            ("--slice c", "@x.aseprite: There is no slice “c”."),
            ("--frame-range 7,9", "@x.aseprite: It has none of the frames"),
        ] {
            let found = folder.fails(&format!("@x.aseprite {options} --save-as @no.png"));
            assert!(found.contains(error), "{found}");
        }
    }

    #[test]
    fn every_format() {
        let folder = Folder::new("formats");
        folder.add("walk.aseprite", &walk());
        for (extension, files) in [("jpg", 3), ("pcx", 3), ("tga", 3), ("webp", 1), ("ico", 1), ("flc", 1), ("svg", 3), ("css", 3)] {
            folder.batch(&format!("@walk.aseprite --save-as @{extension}/a.{extension}"));
            let names = folder.files(extension);
            assert_eq!(names.len(), files, "{extension}");
            if !["svg", "css"].contains(&extension) {
                let saved = folder.read(&format!("{extension}/{}", names[0]));
                assert_eq!((saved.width(), saved.height(), saved.frames().len() * files), (8, 8, 3), "{extension}");
            }
            folder.batch(&format!("--oneframe @walk.aseprite --save-as @one.{extension} --sheet @sheet.{extension} --data @sheet.json"));
            assert!(folder.path(&format!("one.{extension}")).exists() && folder.path(&format!("sheet.{extension}")).exists());
        }
        // It can only be read.
        assert!(folder.fails("@walk.aseprite --save-as @a.psd").contains(".psd files can't be written."));
    }

    #[test]
    fn previews_write_nothing() {
        let folder = Folder::new("preview");
        folder.add("walk.aseprite", &walk());
        folder.add_image("there.png", (1, 1), RED);
        let arguments = "@walk.aseprite --scale 2 --save-as @a.gif --oneframe @walk.aseprite --save-as @there.png";
        let (next, out, err) = folder.run(&format!("--preview {arguments} --trim --sheet @new/s.png"));
        assert_eq!((next, err.as_str()), (crate::cli::Next::Exit(0), ""));
        let expected = "Opened @walk.aseprite: 8 × 8, frames: 3
Followed --scale 2
Would save @a.gif: 16 × 16, frames: 3
Opened @walk.aseprite: 8 × 8, frames: 1
Would save @there.png: 8 × 8, instead of what is there
Would save @new/s.png: 5 × 3, frames: 4
Would print the data of the sheet
";
        assert_eq!(out.replace(&format!("{}/", folder.path("").display().to_string().trim_end_matches('/')), "@"), expected);
        assert_eq!((folder.files(""), folder.size("there.png")), (vec!["there.png".into(), "walk.aseprite".into()], (1, 1)));
        // Mistakes are found all the same.
        assert!(folder.fails("-p @walk.aseprite --scale 2 --save-as @a.xyz").contains(".xyz files can't be written."));
        let (_, _, err) = folder.run("-b -v @walk.aseprite --save-as @a.gif --save-as @a.gif");
        assert!(err.ends_with("Saved @a.gif: 8 × 8, frames: 3\nSaved @a.gif: 8 × 8, frames: 3, instead of what is there\n"), "{err}");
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
