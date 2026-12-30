//! Project tasks. `cargo xtask dist` builds the app into `dist/`, and `cargo xtask web`
//! the version for browsers into `dist/web/`.

mod web;

use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use sprite_core::brand::{APP_NAME, APP_SLUG, BUNDLE_ID};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

/// The binary cargo builds; renamed to `APP_SLUG` in `dist/`.
const CARGO_BIN: &str = "sprite";
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> Result {
    match env::args().nth(1).as_deref() {
        Some("dist") => dist(),
        Some("web") => web::web(root()?, &target()?),
        _ => Err("usage: cargo xtask dist|web".into()),
    }
}

fn root() -> Result<&'static Path> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR")).parent().ok_or("xtask has no parent folder")?)
}

fn target() -> Result<PathBuf> {
    Ok(root()?.join(env::var_os("CARGO_TARGET_DIR").map_or("target".into(), PathBuf::from)))
}

fn dist() -> Result {
    let (root, target) = (root()?, target()?);
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    run(Command::new(cargo).current_dir(root).args([
        "build",
        "--release",
        "--package",
        "sprite-app",
    ]))?;

    let exe = env::consts::EXE_SUFFIX;
    let binary = target
        .join("release")
        .join(format!("{CARGO_BIN}{exe}"));
    let dist = root.join("dist");
    fs::create_dir_all(&dist)?;

    let output = if cfg!(target_os = "macos") {
        bundle_macos(root, &binary, &dist)?
    } else {
        let output = dist.join(format!("{APP_SLUG}{exe}"));
        fs::copy(&binary, &output)?;
        output
    };
    println!("Built {}", output.display());
    Ok(())
}

fn bundle_macos(root: &Path, binary: &Path, dist: &Path) -> Result<PathBuf> {
    let app = dist.join(format!("{APP_NAME}.app"));
    if app.exists() {
        fs::remove_dir_all(&app)?;
    }
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("MacOS"))?;
    fs::create_dir_all(contents.join("Resources"))?;
    fs::copy(binary, contents.join("MacOS").join(APP_SLUG))?;
    fs::write(contents.join("Info.plist"), info_plist())?;
    make_icns(
        &root.join("crates/sprite-app/assets/icon.png"),
        &binary.with_file_name("icon.iconset"),
        &contents.join("Resources/icon.icns"),
    )?;
    // Ad-hoc signature: enough to run locally, not to distribute.
    run(Command::new("codesign")
        .args(["--force", "--sign", "-"])
        .arg(&app))?;
    Ok(app)
}

/// Scales `png` to every size macOS wants and packs them into `icns`.
fn make_icns(png: &Path, iconset: &Path, icns: &Path) -> Result {
    fs::create_dir_all(iconset)?;
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let pixels = (size * scale).to_string();
            let output = iconset.join(format!("icon_{size}x{size}{suffix}.png"));
            run(Command::new("sips")
                .args(["--resampleHeightWidth", &pixels, &pixels])
                .arg(png)
                .arg("--out")
                .arg(output)
                .stdout(Stdio::null()))?;
        }
    }
    run(Command::new("iconutil")
        .args(["--convert", "icns", "--output"])
        .arg(icns)
        .arg(iconset))
}

fn info_plist() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>{APP_NAME}</string>
    <key>CFBundleIdentifier</key><string>{BUNDLE_ID}</string>
    <key>CFBundleExecutable</key><string>{APP_SLUG}</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>{VERSION}</string>
    <key>CFBundleVersion</key><string>{VERSION}</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
"#
    )
}

fn run(command: &mut Command) -> Result {
    let status = command.status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command:?} failed: {status}").into())
    }
}
