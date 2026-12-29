//! For tests of the command line: a folder with files, and running in it without
//! starting a process.

use std::{ffi::OsString, fs, path::PathBuf};

use sprite_core::{Color, Document, Image, Sprite, decode_aseprite, decode_image, encode_aseprite, encode_png, is_aseprite};

use super::{Next, run};

pub(super) const RED: Color = [255, 0, 0, 255];
pub(super) const BLUE: Color = [0, 0, 255, 255];

/// What happens, what is printed, and the errors.
pub(super) fn told(arguments: &[&str]) -> (Next, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let next = run(arguments.iter().map(OsString::from), &mut out, &mut err);
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (next, text(out), text(err))
}

pub(super) struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    pub(super) fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("sprite-cli-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }

    pub(super) fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub(super) fn add(&self, name: &str, doc: &Document) {
        fs::write(self.path(name), encode_aseprite(doc.sprite())).unwrap();
    }

    /// An image of one color.
    pub(super) fn add_image(&self, name: &str, (width, height): (u32, u32), color: Color) {
        let image = Image::from_pixels(width, height, vec![color; (width * height) as usize]);
        fs::write(self.path(name), encode_png(&image).unwrap()).unwrap();
    }

    /// Runs with all that is separated by spaces. `@` stands for this folder.
    pub(super) fn run(&self, arguments: &str) -> (Next, String, String) {
        let here = format!("{}/", self.0.display());
        let arguments: Vec<String> = arguments.split_whitespace().map(|word| word.replace('@', &here)).collect();
        let (next, out, err) = told(&arguments.iter().map(String::as_str).collect::<Vec<_>>());
        (next, out, err.replace(&here, "@"))
    }

    /// The same without a window, when all has to go well. Returns what is printed.
    #[track_caller]
    pub(super) fn batch(&self, arguments: &str) -> String {
        let (next, out, err) = self.run(&format!("-b {arguments}"));
        assert_eq!((next, err.as_str()), (Next::Exit(0), ""));
        out
    }

    /// The same when it has to fail. Returns the error.
    #[track_caller]
    pub(super) fn fails(&self, arguments: &str) -> String {
        let (next, _, err) = self.run(&format!("-b {arguments}"));
        assert_eq!(next, Next::Exit(1), "{err}");
        err
    }

    /// The names of all files in a folder, sorted.
    #[track_caller]
    pub(super) fn files(&self, folder: &str) -> Vec<String> {
        let entries = fs::read_dir(self.path(folder)).unwrap();
        let mut names: Vec<String> = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[track_caller]
    pub(super) fn read(&self, name: &str) -> Sprite {
        let path = self.path(name);
        let bytes = fs::read(&path).unwrap();
        if is_aseprite(&bytes) {
            return decode_aseprite(&bytes).unwrap().sprite;
        }
        decode_image(&bytes, path.extension().unwrap().to_str().unwrap()).unwrap().1.sprite
    }

    /// Width and height.
    #[track_caller]
    pub(super) fn size(&self, name: &str) -> (u32, u32) {
        let sprite = self.read(name);
        (sprite.width(), sprite.height())
    }
}

/// Three frames of 8 × 8 with a dot at (frame, 1), but the second one is empty.
pub(super) fn walk() -> Document {
    let mut doc = Document::new(8, 8);
    for frame in 0..3 {
        if frame > 0 {
            doc.add_frame(false);
        }
        if frame != 1 {
            doc.stamp(frame, 1, 1, RED);
        }
        doc.commit();
    }
    doc
}
