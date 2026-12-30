//! Moving files to the trash of the system, where they can be brought back.
//! Only macOS tells where they are then.

use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(target_os = "macos")]
pub(super) fn discard(path: &Path) -> io::Result<Option<PathBuf>> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    let text = path.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    let manager = NSFileManager::defaultManager();
    let mut trashed = None;
    manager
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut trashed))
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
    Ok(trashed.and_then(|url| url.path()).map(|path| path.to_string().into()))
}

#[cfg(target_os = "windows")]
pub(super) fn discard(path: &Path) -> io::Result<Option<PathBuf>> {
    use std::os::windows::process::CommandExt as _;

    /// Without a console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'; \
        Add-Type -AssemblyName Microsoft.VisualBasic; \
        $files = [Microsoft.VisualBasic.FileIO.FileSystem]; \
        $path = $env:SPRITE_DISCARD; \
        if (Test-Path -LiteralPath $path -PathType Container) \
        { $files::DeleteDirectory($path, 'OnlyErrorDialogs', 'SendToRecycleBin') } \
        else { $files::DeleteFile($path, 'OnlyErrorDialogs', 'SendToRecycleBin') }";
    let mut command = std::process::Command::new("powershell");
    command.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT]);
    // Not in the script, where the name could mean something.
    command.env("SPRITE_DISCARD", path).creation_flags(CREATE_NO_WINDOW);
    finish(command).map(|()| None)
}

/// Browsers have none, so files go to a place of the app until the next visit.
#[cfg(target_arch = "wasm32")]
pub(super) fn discard(path: &Path) -> io::Result<Option<PathBuf>> {
    use crate::disk;

    let own = disk::storage_folder().ok_or_else(|| io::Error::other(t!("files.trash.the_browser_keeps_no_files_for_this")))?;
    let folder = own.join("trash").join(disk::run_number().to_string());
    disk::fs::create_dir_all(&folder)?;
    let place = folder.join(path.file_name().unwrap_or_default());
    disk::fs::rename(path, &place)?;
    Ok(Some(place))
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_arch = "wasm32")))]
pub(super) fn discard(path: &Path) -> io::Result<Option<PathBuf>> {
    let mut command = std::process::Command::new("gio");
    command.arg("trash").arg("--").arg(path);
    finish(command).map(|()| None)
}

#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
fn finish(mut command: std::process::Command) -> io::Result<()> {
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(error.trim().to_owned()))
}
