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
