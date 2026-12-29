//! Moving files to the trash of the system, where they can be brought back.

use std::{io, path::Path};

#[cfg(target_os = "macos")]
pub(super) fn discard(path: &Path) -> io::Result<()> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    let text = path.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    let manager = NSFileManager::defaultManager();
    manager
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))
}

#[cfg(target_os = "windows")]
pub(super) fn discard(path: &Path) -> io::Result<()> {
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
    finish(command)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
pub(super) fn discard(path: &Path) -> io::Result<()> {
    let mut command = std::process::Command::new("gio");
    command.arg("trash").arg("--").arg(path);
    finish(command)
}

#[cfg(not(target_os = "macos"))]
fn finish(mut command: std::process::Command) -> io::Result<()> {
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    let error = String::from_utf8_lossy(&output.stderr);
    Err(io::Error::other(error.trim().to_owned()))
}
