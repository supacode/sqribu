//! Runs the real program.

use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

fn sprite(folder: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sqribu")).current_dir(folder).args(arguments).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// A folder for one test, which is gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("sqb-program-{name}-{}", std::process::id()));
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
    let mut doc = sqb_core::Document::new(4, 6);
    doc.add_frame(false);
    std::fs::write(folder.0.join("walk.aseprite"), sqb_core::encode_aseprite(doc.sprite())).unwrap();
    let saved = sprite(&folder.0, &["-b", "walk.aseprite", "--scale", "2", "--save-as", "{title}_{frame01}.png"]);
    assert!(saved.status.success() && saved.stdout.is_empty() && saved.stderr.is_empty(), "{saved:?}");
    let image = std::fs::read(folder.0.join("walk_02.png")).unwrap();
    assert_eq!(sqb_core::decode_png(&image).unwrap().height(), 12);

    let failed = sprite(&folder.0, &["-b", "nothing.png", "--save-as", "a.png"]);
    assert_eq!(failed.status.code(), Some(1));
    assert!(text(&failed.stderr).starts_with("sqribu: Could not open nothing.png: "));
    assert!(!folder.0.join("a.png").exists());
}

#[test]
fn data_of_a_sheet_is_printed() {
    let folder = Folder::new("sheet");
    let doc = sqb_core::Document::new(4, 6);
    std::fs::write(folder.0.join("a.aseprite"), sqb_core::encode_aseprite(doc.sprite())).unwrap();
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
    assert_eq!(text(&version.stdout), format!("Sqribu {}\n", env!("CARGO_PKG_VERSION")));
    let mistake = sprite(&here, &["--nonsense"]);
    assert_eq!((mistake.status.code(), text(&mistake.stdout).as_str()), (Some(2), ""));
    assert!(text(&mistake.stderr).starts_with("sqribu: There is no option --nonsense."));
}

#[test]
fn scripts_have_streams_and_exit_codes() {
    use std::{io::Write as _, process::Stdio};
    let folder = Folder::new("scripts");
    let write = |name: &str, text: &str| std::fs::write(folder.0.join(name), text).unwrap();
    write("good.lua", "print(app.params.size)");
    write("bad.lua", "print(1)\nprint(nothing.at.all)");
    let done = sprite(&folder.0, &["-b", "--script-param", "size=3", "--script", "good.lua"]);
    assert!(done.status.success() && done.stderr.is_empty() && text(&done.stdout) == "3\n", "{done:?}");
    let failed = sprite(&folder.0, &["-b", "--script", "bad.lua"]);
    assert_eq!((failed.status.code(), text(&failed.stdout).as_str()), (Some(1), "1\n"));
    assert_eq!(text(&failed.stderr), "bad.lua:2: attempt to index a nil value (global 'nothing')\n");

    let mut shell = Command::new(env!("CARGO_BIN_EXE_sqribu"))
        .args(["-b", "--shell"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    shell.stdin.take().unwrap().write_all(b"6 * 7\n").unwrap();
    let done = shell.wait_with_output().unwrap();
    assert!(done.status.success() && text(&done.stdout).ends_with("\n42\n"), "{done:?}");
}

#[test]
fn clipped_layers_are_cut_on_their_own() {
    let folder = Folder::new("clipped");
    let mut doc = sqb_core::Document::new(4, 1);
    let (red, blue, clear) = ([200, 40, 30, 255], [30, 40, 200, 255], sqb_core::TRANSPARENT);
    doc.line((0, 0), (1, 0), 1, red);
    doc.commit();
    doc.add_layer();
    doc.rename_layer(1, "shade");
    doc.line((1, 0), (3, 0), 1, blue);
    doc.commit();
    doc.set_layers_clipped(&[1], true);
    std::fs::write(folder.0.join("a.aseprite"), sqb_core::encode_aseprite(doc.sprite())).unwrap();
    for (choice, expected) in [
        (&[][..], [red, blue, clear, clear]),
        (&["--layer", "shade"], [clear, blue, clear, clear]),
        (&["--ignore-layer", "shade"], [red, red, clear, clear]),
    ] {
        let arguments = [&["-b"], choice, &["a.aseprite", "--save-as", "out.png"]].concat();
        let done = sprite(&folder.0, &arguments);
        assert!(done.status.success(), "{done:?}");
        let image = sqb_core::decode_png(&std::fs::read(folder.0.join("out.png")).unwrap()).unwrap();
        assert_eq!(image.pixels(), expected, "{choice:?}");
    }
    // Files with layers keep it, unless they should be for other programs.
    for (option, clipped, second) in [(&[][..], true, [clear, blue, blue, blue]), (&["--apply-clipping"], false, [clear, blue, clear, clear])] {
        let arguments = [&["-b", "a.aseprite"], option, &["--save-as", "out.aseprite"]].concat();
        let done = sprite(&folder.0, &arguments);
        assert!(done.status.success() && done.stderr.is_empty(), "{done:?}");
        let saved = sqb_core::decode_aseprite(&std::fs::read(folder.0.join("out.aseprite")).unwrap()).unwrap().sprite;
        assert_eq!((saved.has_clipping(), saved.layers()[1].cel(0).pixels()), (clipped, &second[..]));
        assert_eq!(saved.flatten(0).pixels(), [red, blue, clear, clear]);
    }
}
