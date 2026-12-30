//! Writing files so that there is never half of one: something stopped, a full
//! disk or a crash leave the file that was there as it was.

use std::{
    io::{self, ErrorKind, Write as _},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use crate::disk::fs::{self, File};
use crate::disk;

/// What a file will hold, written next to it already. If it is not used, it goes
/// away again.
pub(super) struct Part {
    path: PathBuf,
    /// Where the content is.
    part: Option<PathBuf>,
    /// The content itself, if nothing can be put next to the file.
    bytes: Vec<u8>,
}

impl Part {
    pub(super) fn new(path: &Path, bytes: Vec<u8>) -> io::Result<Self> {
        Self::made(path, bytes, false)
    }

    /// `safe` is whether to wait until it is really on the disk.
    fn made(path: &Path, bytes: Vec<u8>, safe: bool) -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        // A link stays one, and what it leads to is replaced.
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let there = fs::metadata(&path).ok();
        #[cfg(not(target_arch = "wasm32"))]
        if there.as_ref().is_some_and(|about| about.permissions().readonly()) {
            return Err(io::Error::new(ErrorKind::PermissionDenied, t!("writing.the_file_is_write_protected")));
        }
        if cfg!(target_arch = "wasm32") {
            // Browsers put new contents next to the file themselves until all is written.
            return Ok(Self { path, part: None, bytes });
        }
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = path.with_file_name(format!(".sprite-{}-{count}.part", disk::run_number()));
        let mut file = match File::create_new(&name) {
            Ok(file) => file,
            // Some folders take nothing new, while their files can be changed.
            Err(e) if e.kind() == ErrorKind::PermissionDenied && there.is_some() => {
                return Ok(Self { path, part: None, bytes });
            }
            Err(e) => return Err(e),
        };
        // From here on, it is removed if anything goes wrong.
        let part = Self { path, part: Some(name), bytes: Vec::new() };
        #[cfg(target_os = "macos")]
        if there.is_some() {
            file = with_notes(&part, file);
        }
        file.write_all(&bytes)?;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(there) = there {
            // Not all disks know about these.
            let _ = file.set_permissions(there.permissions());
        }
        if safe {
            file.sync_all()?;
        }
        Ok(part)
    }

    /// Puts it in place. A file that is there is only replaced if that is wanted.
    pub(super) fn finish(mut self, replace: bool) -> io::Result<()> {
        if !replace {
            #[cfg(not(target_arch = "wasm32"))]
            File::create_new(&self.path)?;
            #[cfg(target_arch = "wasm32")]
            if fs::metadata(&self.path).is_ok() {
                return Err(ErrorKind::AlreadyExists.into());
            }
        }
        let Some(part) = &self.part else {
            return fs::write(&self.path, &self.bytes);
        };
        let moved = fs::rename(part, &self.path);
        if moved.is_ok() {
            self.part = None;
        } else if !replace {
            let _ = fs::remove_file(&self.path);
        }
        moved
    }
}

/// Tags, comments and such that the Finder keeps with a file. A copy has them
/// too, so the new content goes into one.
#[cfg(target_os = "macos")]
fn with_notes(part: &Part, file: File) -> File {
    let copy = || {
        let name = part.part.as_ref()?;
        fs::copy(&part.path, name).ok()?;
        File::options().write(true).truncate(true).open(name).ok()
    };
    // Without them, it is still the file that matters.
    let copied = copy();
    let _ = file.set_len(0);
    copied.unwrap_or(file)
}

impl Drop for Part {
    fn drop(&mut self) {
        if let Some(part) = &self.part {
            let _ = fs::remove_file(part);
        }
    }
}

/// Writes a file, or leaves the one that is there if that does not work.
pub(super) fn replace(path: &Path, bytes: Vec<u8>) -> io::Result<()> {
    Part::made(path, bytes, true)?.finish(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("sprite-writing-{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).unwrap();
            Self(fs::canonicalize(folder).unwrap())
        }

        fn names(&self) -> Vec<String> {
            let names = fs::read_dir(&self.0).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap());
            let mut names: Vec<_> = names.collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn files_are_whole_or_as_before() {
        let folder = Folder::new("whole");
        let file = folder.0.join("a.png");
        replace(&file, b"one".to_vec()).unwrap();
        // One that is not used leaves nothing behind.
        let part = Part::new(&file, b"two".to_vec()).unwrap();
        assert_eq!((fs::read(&file).unwrap(), folder.names().len()), (b"one".to_vec(), 2));
        drop(part);
        assert_eq!((fs::read(&file).unwrap(), folder.names()), (b"one".to_vec(), vec!["a.png".to_owned()]));
        // Nobody has agreed to replace it.
        assert!(Part::new(&file, b"two".to_vec()).unwrap().finish(false).is_err());
        assert_eq!((fs::read(&file).unwrap(), folder.names().len()), (b"one".to_vec(), 1));
        Part::new(&file, b"two".to_vec()).unwrap().finish(true).unwrap();
        Part::new(&folder.0.join("b.png"), b"new".to_vec()).unwrap().finish(false).unwrap();
        assert_eq!((fs::read(&file).unwrap(), folder.names()), (b"two".to_vec(), vec!["a.png".into(), "b.png".into()]));
        assert!(replace(&folder.0.join("none/a.png"), Vec::new()).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn tags_stay() {
        let folder = Folder::new("tags");
        let file = folder.0.join("a.png");
        fs::write(&file, "a longer one").unwrap();
        let notes = |options: &[&str]| {
            let output = std::process::Command::new("/usr/bin/xattr").args(options).arg(&file).output().unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        };
        notes(&["-w", "com.example.tag", "red"]);
        replace(&file, b"two".to_vec()).unwrap();
        assert_eq!((fs::read(&file).unwrap(), folder.names().len()), (b"two".to_vec(), 1));
        assert_eq!(notes(&["-p", "com.example.tag"]).trim(), "red");
    }

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_stay() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        let folder = Folder::new("links");
        let (file, link) = (folder.0.join("real.png"), folder.0.join("link.png"));
        let mode = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
        fs::write(&file, "one").unwrap();
        symlink(&file, &link).unwrap();
        mode(0o600);
        replace(&link, b"two".to_vec()).unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(&file).unwrap(), b"two");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        mode(0o400);
        assert!(replace(&file, b"three".to_vec()).is_err());
        assert_eq!((fs::read(&file).unwrap(), folder.names().len()), (b"two".to_vec(), 2));
        // Nothing new can be made in this folder.
        mode(0o600);
        fs::set_permissions(&folder.0, fs::Permissions::from_mode(0o500)).unwrap();
        let written = replace(&file, b"four".to_vec());
        fs::set_permissions(&folder.0, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(written.is_ok());
        assert_eq!(fs::read(&file).unwrap(), b"four");
    }
}
