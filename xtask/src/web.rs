//! `cargo xtask web` builds the version for browsers into `dist/web/`, a folder that any
//! web server can hand out as it is.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use sha2::{Digest as _, Sha256};
use sprite_core::{Image, brand::{APP_NAME, WEB_ADDRESS}, decode_png, encode_png, t};
use wasm_bindgen_cli_support::Bindgen;

use super::{CARGO_BIN, Result, run};

const TARGET: &str = "wasm32-unknown-unknown";
/// Lua is written in C, so it takes a compiler and a library for that.
const SDK_VERSION: &str = "34";
/// The packages of it with the checksums that they have to have.
const SDKS: [(&str, &str, &str, &str); 6] = [
    ("macos", "aarch64", "arm64-macos", "9c59398106b417f8f14913380fdf0097a8cc0ff4af9eb3ce0065a859e88d49e9"),
    ("macos", "x86_64", "x86_64-macos", "87d27fa8adc68dee59bfbf2e22a6d34ef717c34d6bf1d8af2a56fc929d9ce0eb"),
    ("linux", "aarch64", "arm64-linux", "f7e243dff54d60bcc576e94d6166b69f410f2500ae4a9ceef34315be10e77971"),
    ("linux", "x86_64", "x86_64-linux", "b761e3a0721dbae9c09a0059e5fdb2bf917d1b4a8a7b430fb3b5aafb0984b2c4"),
    ("windows", "aarch64", "arm64-windows", "45e1c71f3e965621e7b98ebe1d37b0e4b1f77f3e8072113ffb4534e67b1a4b7c"),
    ("windows", "x86_64", "x86_64-windows", "cccb5c323a9b34f0349a9b09e8804a0a7632c68c3310f4b5f437ed57d7e71d8f"),
];

pub fn web(root: &Path, target: &Path) -> Result {
    let sdk = match env::var_os("WASI_SDK_PATH") {
        Some(path) => PathBuf::from(path),
        None => sdk(target)?,
    };
    let system = sdk.join("share/wasi-sysroot");
    let libraries = system.join("lib/wasm32-wasip1");
    let exe = env::consts::EXE_SUFFIX;
    // One of its own, so that the other builds do not have to wait for it.
    let target = target.join("web");
    let cargo = env::var_os("CARGO").unwrap_or("cargo".into());
    let build = run(Command::new(cargo)
        .current_dir(root)
        .args(["build", "--release", "--package", "sprite-app", "--target", TARGET, "--target-dir"])
        .arg(&target)
        // It would also take away what tells which instructions are used.
        .args(["--config", "profile.release.strip=false"])
        .env("CC_wasm32_unknown_unknown", sdk.join(format!("bin/clang{exe}")))
        .env("AR_wasm32_unknown_unknown", sdk.join(format!("bin/llvm-ar{exe}")))
        .env("CFLAGS_wasm32_unknown_unknown", format!("--target=wasm32-wasip1 --sysroot={}", system.display()))
        .env(
            "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS",
            format!("-L native={0} -C link-arg={0}/libc.a", libraries.display()),
        ));
    if let Err(e) = build {
        return Err(format!("{e}\nIf the target is missing, `rustup target add {TARGET}` adds it.").into());
    }

    let output = root.join("dist/web");
    if output.exists() {
        fs::remove_dir_all(&output)?;
    }
    // Next to the scripts of the page, which it looks for in `../js`.
    Bindgen::new()
        .input_path(target.join(TARGET).join("release").join(format!("{CARGO_BIN}.wasm")))
        .out_name("sqribu")
        .web(true)?
        // Otherwise the script does not know where the program is.
        .omit_default_module_path(false)
        .typescript(false)
        .remove_name_section(true)
        .remove_producers_section(true)
        .generate(output.join("pkg"))?;
    page(&root.join("crates/sprite-app/web"), &output)?;

    fs::write(output.join("manifest.webmanifest"), manifest())?;
    let icon = decode_png(&fs::read(root.join("crates/sprite-app/assets/icon.png"))?)?;
    let sized = |size| encode_png(&shrunk(&icon, size));
    for size in [180, 192, 512] {
        fs::write(output.join(format!("icon-{size}.png")), sized(size)?)?;
    }
    fs::write(output.join("favicon.ico"), ico(&[(16, sized(16)?), (32, sized(32)?), (48, sized(48)?)]))?;
    println!("Built {}", output.display());
    Ok(())
}

/// Copies the page with its scripts, which browsers load as they are, and fills in its
/// texts.
fn page(from: &Path, to: &Path) -> Result {
    let mut modules = Vec::new();
    for folder in ["js", "js/files", "js/page"] {
        fs::create_dir_all(to.join(folder))?;
        for entry in fs::read_dir(from.join(folder))? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                let name = format!("{folder}/{}", entry.file_name().to_string_lossy());
                fs::copy(entry.path(), to.join(&name))?;
                modules.push(name);
            }
        }
    }
    modules.sort();
    // Otherwise the browser only finds out about them one after the other.
    let links: Vec<_> = modules.iter().map(|name| format!("<link rel=\"modulepreload\" href=\"./{name}\">")).collect();
    let mut html = fs::read_to_string(from.join("index.html"))?.replace("{modules}", &links.join("\n")).replace("{address}", WEB_ADDRESS);
    for key in ["web.page.name", "web.page.description", "web.page.loading", "web.page.not_loaded", "web.page.needs_script"] {
        html = html.replace(&format!("{{{key}}}"), t!(key));
    }
    fs::write(to.join("index.html"), html)?;
    fs::copy(from.join("preview.png"), to.join("preview.png"))?;
    Ok(())
}

/// The compiler, which is downloaded the first time.
fn sdk(target: &Path) -> Result<PathBuf> {
    let is_this = |(system, processor, ..): &&(&str, &str, _, _)| *system == env::consts::OS && *processor == env::consts::ARCH;
    let (.., name, checksum) = SDKS.iter().find(is_this).ok_or("Set WASI_SDK_PATH to where the WASI SDK is.")?;
    let name = format!("wasi-sdk-{SDK_VERSION}.0-{name}");
    let (folder, package) = (target.join(&name), target.join(format!("{name}.tar.gz")));
    if folder.exists() {
        return Ok(folder);
    }
    fs::create_dir_all(target)?;
    println!("Downloading {name}");
    let address = format!("https://github.com/WebAssembly/wasi-sdk/releases/download/wasi-sdk-{SDK_VERSION}/{name}.tar.gz");
    run(Command::new("curl").args(["--fail", "--location", "--silent", "--show-error", "--output"]).arg(&package).arg(address))?;
    let found: String = Sha256::digest(fs::read(&package)?).iter().map(|byte| format!("{byte:02x}")).collect();
    if found != *checksum {
        fs::remove_file(&package)?;
        return Err(format!("{name} is not what it should be: its checksum is {found}").into());
    }
    // Only has the right name once it is complete.
    let unpacked = target.join("wasi-sdk-unpacking");
    if unpacked.exists() {
        fs::remove_dir_all(&unpacked)?;
    }
    fs::create_dir(&unpacked)?;
    run(Command::new("tar").arg("-xzf").arg(&package).arg("-C").arg(&unpacked))?;
    fs::rename(unpacked.join(&name), &folder)?;
    fs::remove_dir(&unpacked)?;
    fs::remove_file(&package)?;
    Ok(folder)
}

/// For browsers that can install it as an app.
fn manifest() -> String {
    format!(
        r##"{{
  "name": "{APP_NAME}",
  "short_name": "{APP_NAME}",
  "description": "A modern pixel-art editor.",
  "start_url": ".",
  "scope": ".",
  "display": "standalone",
  "background_color": "#1b1b1f",
  "theme_color": "#1b1b1f",
  "icons": [
    {{ "src": "icon-192.png", "sizes": "192x192", "type": "image/png" }},
    {{ "src": "icon-512.png", "sizes": "512x512", "type": "image/png" }}
  ]
}}
"##
    )
}

/// A square picture, scaled down to the average of what is in each new pixel.
fn shrunk(image: &Image, size: u32) -> Image {
    let mut small = Vec::new();
    let from = image.width();
    for y in 0..size {
        for x in 0..size {
            let (mut sums, mut weight) = ([0.0; 4], 0.0);
            // How much of each old pixel is in the new one.
            let parts = |place: u32| {
                let (start, end) = (f64::from(place * from) / f64::from(size), f64::from((place + 1) * from) / f64::from(size));
                (start as u32..(end.ceil() as u32).min(from)).map(move |at| (at, end.min(f64::from(at) + 1.0) - start.max(f64::from(at))))
            };
            for (from_y, high) in parts(y) {
                for (from_x, wide) in parts(x) {
                    let [r, g, b, a] = image.pixels()[(from_y * from + from_x) as usize].map(f64::from);
                    let part = high * wide;
                    for (sum, value) in sums.iter_mut().zip([r * a, g * a, b * a, a]) {
                        *sum += value * part;
                    }
                    weight += part;
                }
            }
            let [r, g, b, a] = sums;
            let color = if a > 0.0 { [r / a, g / a, b / a, a / weight] } else { [0.0; 4] };
            small.push(color.map(|value| value.round() as u8));
        }
    }
    Image::from_pixels(size, size, small)
}

/// Puts PNG files of several sizes into an icon file.
fn ico(images: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut file = vec![0, 0, 1, 0, images.len() as u8, 0];
    let mut place = 6 + 16 * images.len();
    for (size, png) in images {
        file.extend([*size, *size, 0, 0, 1, 0, 32, 0]);
        file.extend((png.len() as u32).to_le_bytes());
        file.extend((place as u32).to_le_bytes());
        place += png.len();
    }
    images.iter().for_each(|(_, png)| file.extend(png));
    file
}
