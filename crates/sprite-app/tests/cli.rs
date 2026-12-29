//! Runs the real program.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn sprite(folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sprite")).current_dir(folder).args(arguments).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// A folder for one test, which is gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("sprite-program-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn saving_from_the_folder_it_is_started_in() {
    let folder = Folder::new("saving");
    let mut doc = sprite_core::Document::new(4, 6);
    doc.add_frame(false);
    std::fs::write(folder.0.join("walk.aseprite"), sprite_core::encode_aseprite(doc.sprite())).unwrap();
    let saved = sprite(&folder.0, &["-b", "walk.aseprite", "--scale", "2", "--save-as", "{title}_{frame01}.png"]);
    assert!(saved.status.success() && saved.stdout.is_empty() && saved.stderr.is_empty(), "{saved:?}");
    let image = std::fs::read(folder.0.join("walk_02.png")).unwrap();
    assert_eq!(sprite_core::decode_png(&image).unwrap().height(), 12);

    let failed = sprite(&folder.0, &["-b", "nothing.png", "--save-as", "a.png"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(text(&failed.stderr).starts_with("sprite: Could not open nothing.png: "));
    assert!(!folder.0.join("a.png").exists());
}

#[test]
fn data_of_a_sheet_is_printed() {
    let folder = Folder::new("sheet");
    let doc = sprite_core::Document::new(4, 6);
    std::fs::write(folder.0.join("a.aseprite"), sprite_core::encode_aseprite(doc.sprite())).unwrap();
    let done = sprite(&folder.0, &["-b", "a.aseprite", "a.aseprite", "--sheet", "out/sheet.png"]);
    assert!(done.status.success() && done.stderr.is_empty(), "{done:?}");
    assert!(text(&done.stdout).contains("\"a.aseprite (2)\""));
    assert!(folder.0.join("out/sheet.png").exists());
}

#[test]
fn help_version_and_mistakes() {
    let here = PathBuf::from(".");
    let help = sprite(&here, &["--help"]);
    assert!(help.status.success() && text(&help.stdout).contains("--version"));
    let version = sprite(&here, &["--version"]);
    assert_eq!(text(&version.stdout), format!("Sprite {}\n", env!("CARGO_PKG_VERSION")));
    let mistake = sprite(&here, &["--nonsense"]);
    assert_eq!((mistake.status.code(), text(&mistake.stdout).as_str()), (Some(2), ""));
    assert!(text(&mistake.stderr).starts_with("sprite: There is no option --nonsense."));
}
