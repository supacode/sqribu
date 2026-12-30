//! Unpacking extensions into a folder, and taking them away again.

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
};

use sprite_core::{Json, Zip, plain_path};

use super::{INFO, PACKAGE, PREFERENCES, package::Package};
use crate::disk::{self, fs};

/// Those being unpacked, and those that are being replaced. No extension has a name
/// that starts with a dot.
const NEW: &str = ".new-";
const OLD: &str = ".old-";
/// How large the files of extensions can be.
const MOST_BYTES: u64 = 256 << 20;

/// An extension in a file, before it is installed.
pub(in crate::app) struct Offer {
    pub(super) package: Package,
    bytes: Vec<u8>,
    /// Some have everything in another folder. It has a slash at the end.
    within: String,
}

/// Whether macOS has added it for itself.
fn is_junk(path: &str) -> bool {
    path.split('/').next() == Some("__MACOSX")
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl Offer {
    pub(in crate::app) fn read(path: &Path) -> Result<Self, String> {
        if fs::metadata(path).map_err(|e| e.to_string())?.len() > MOST_BYTES {
            return Err(t!("extensions.installing.it_is_larger_than_value_mb", value = MOST_BYTES >> 20));
        }
        Self::new(fs::read(path).map_err(|e| e.to_string())?)
    }

    pub(super) fn new(bytes: Vec<u8>) -> Result<Self, String> {
        let (package, within) = {
            let zip = Zip::open(&bytes)?;
            // Others may be deeper inside, and belong to something else.
            let packages = zip.entries().iter().filter(|entry| !entry.is_folder && !is_junk(&entry.path) && name(&entry.path) == PACKAGE);
            let entry = packages.min_by_key(|entry| entry.path.matches('/').count()).ok_or(t!("extensions.installing.there_is_no_extension_in_it_as"))?;
            let package = Package::parse(&String::from_utf8_lossy(&zip.read(entry)?))?;
            (package, entry.path.strip_suffix(PACKAGE).unwrap_or_default().to_owned())
        };
        Ok(Self { package, bytes, within })
    }

    /// Unpacks it into a new folder, with a list of what it has put there.
    fn unpack(&self, folder: &Path) -> Result<(), String> {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let zip = Zip::open(&self.bytes)?;
        let mut installed = BTreeSet::new();
        for entry in zip.entries() {
            let Some(path) = entry.path.strip_prefix(&self.within).filter(|path| !is_junk(path)) else {
                continue;
            };
            // Some have been packed with the list of another installation.
            if name(path).eq_ignore_ascii_case(INFO) {
                continue;
            }
            let folders = path.match_indices('/').map(|(end, _)| path[..end].to_owned());
            installed.extend(folders);
            installed.insert(path.to_owned());
            let to = folder.join(path);
            let written = if entry.is_folder {
                fs::create_dir_all(&to)
            } else {
                let data = zip.read(entry)?;
                let parent = to.parent().map_or(Ok(()), fs::create_dir_all);
                parent.and_then(|()| fs::File::create_new(&to)).and_then(|mut file| io::Write::write_all(&mut file, &data))
            };
            written.map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => t!("extensions.installing.it_has_path_twice", path = path),
                _ => format!("{path}: {e}"),
            })?;
        }
        let list: Vec<_> = installed.iter().map(|path| Json::quoted(path)).collect();
        fs::write(folder.join(INFO), format!("{{\"installedFiles\": [{}]}}\n", list.join(", "))).map_err(|e| e.to_string())
    }

    /// Installs it as a folder, which may have another version of it. If that goes
    /// wrong, everything stays as it was.
    pub(super) fn install(&self, folder: &Path) -> Result<(), String> {
        let (new, old) = (beside(folder, NEW), beside(folder, OLD));
        if folder.join(PACKAGE).exists() {
            list(folder)?;
        }
        finish(folder).map_err(|e| e.to_string())?;
        let done = self.unpack(&new).and_then(|()| {
            let is_there = fs::symlink_metadata(folder).is_ok();
            if is_there {
                fs::rename(folder, &old).map_err(|e| e.to_string())?;
            }
            fs::rename(&new, folder).map_err(|e| {
                if is_there {
                    // It was there a moment ago.
                    let _ = fs::rename(&old, folder);
                }
                e.to_string()
            })
        });
        if done.is_err() {
            let _ = fs::remove_dir_all(&new);
        }
        done?;
        finish(folder).map_err(|e| t!("extensions.installing.it_is_installed_but_some_files_of", old = old.display(), error = e))
    }
}

fn beside(folder: &Path, what: &str) -> PathBuf {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    folder.with_file_name(format!("{what}{name}"))
}

/// Finishes what an installation has begun. The files that did not come with the old
/// version, such as those with preferences, move to the new one.
fn finish(folder: &Path) -> io::Result<()> {
    let (new, old) = (beside(folder, NEW), beside(folder, OLD));
    if fs::symlink_metadata(&new).is_ok() {
        fs::remove_dir_all(&new)?;
    }
    let Ok(about) = fs::symlink_metadata(&old) else {
        return Ok(());
    };
    if fs::symlink_metadata(folder).is_err() {
        return fs::rename(&old, folder);
    }
    let installed: BTreeSet<String> = list(&old).unwrap_or_default().into_iter().chain([INFO.to_owned()]).collect();
    keep_own(&old, folder, "", &installed)?;
    // Only the link, if it is one.
    if about.is_symlink() { fs::remove_file(&old) } else { fs::remove_dir_all(&old) }
}

/// Moves everything over that is not in the list.
fn keep_own(old: &Path, new: &Path, within: &str, installed: &BTreeSet<String>) -> io::Result<()> {
    for entry in fs::read_dir(old.join(within))? {
        let entry = entry?;
        let path = match entry.file_name().to_str() {
            Some(name) if within.is_empty() => name.to_owned(),
            Some(name) => format!("{within}/{name}"),
            None => return Err(io::Error::other(t!("extensions.installing.a_file_has_a_name_that_is"))),
        };
        let to = new.join(&path);
        let is_folder = entry.file_type()?.is_dir();
        if is_folder && (installed.contains(&path) || disk::is_dir(&to)) {
            keep_own(old, new, &path, installed)?;
        } else if !installed.contains(&path) && fs::symlink_metadata(&to).is_err() {
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::rename(entry.path(), to)?;
        }
    }
    Ok(())
}

/// Does the same for all in a folder, in case the app has ended in the middle of it.
pub(super) fn finish_all(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let begun = name.to_str().and_then(|name| name.strip_prefix(NEW).or_else(|| name.strip_prefix(OLD)));
        if let Some(name) = begun {
            // There is always another time.
            let _ = finish(&folder.join(name));
        }
    }
}

/// What an installation has put into a folder.
pub(super) fn list(folder: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(folder.join(INFO));
    let text = text.map_err(|_| t!("extensions.installing.it_was_put_there_by_hand_and").to_owned())?;
    let json = Json::parse(&text).map_err(|problem| t!("extensions.installing.the_list_of_its_files_is_damaged", problem = problem))?;
    let files = json.get("installedFiles").list().iter();
    // Someone may have changed it.
    Ok(files.filter_map(|file| plain_path(file.text()?)).collect())
}

/// Whether it is known what belongs to it.
pub(super) fn can_remove(folder: &Path) -> bool {
    folder.join(INFO).is_file()
}

/// Whether the way to something in a folder has no links to elsewhere.
fn is_inside(folder: &Path, path: &str) -> bool {
    path.match_indices('/').all(|(end, _)| fs::symlink_metadata(folder.join(&path[..end])).is_ok_and(|about| about.is_dir()))
}

/// Deletes what an installation has put there, and the preferences. Other files stay.
pub(super) fn remove(folder: &Path) -> Result<(), String> {
    let mut paths = list(folder)?;
    paths.push(PREFERENCES.to_owned());
    paths.retain(|path| is_inside(folder, path) && path != PACKAGE && !path.eq_ignore_ascii_case(INFO));
    // What is inside of a folder comes before it.
    paths.sort_by(|a, b| b.cmp(a));
    // As long as these two are there, it can be tried again.
    paths.extend([PACKAGE, INFO].map(str::to_owned));
    for path in paths {
        let file = folder.join(&path);
        let done = match fs::symlink_metadata(&file) {
            // It stays if there is something else in it.
            Ok(about) if about.is_dir() => {
                let _ = fs::remove_dir(&file);
                Ok(())
            }
            Ok(_) => fs::remove_file(&file),
            Err(_) => Ok(()),
        };
        done.map_err(|e| format!("{path}: {e}"))?;
    }
    if fs::symlink_metadata(folder).is_ok_and(|about| about.is_dir()) {
        let _ = fs::remove_dir(folder);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sprite_core::write_zip;

    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("sprite-installing-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// All files and folders, except for the list.
    fn inside(folder: &Path) -> Vec<String> {
        fn add(folder: &Path, within: &str, all: &mut Vec<String>) {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                let path = format!("{within}{}", entry.file_name().to_str().unwrap());
                if entry.path().is_dir() {
                    add(&entry.path(), &format!("{path}/"), all);
                }
                all.push(path);
            }
        }
        let mut all = Vec::new();
        add(folder, "", &mut all);
        all.retain(|path| !path.ends_with(INFO));
        all.sort();
        all
    }

    const JSON: &[u8] = br#"{ "name": "x" }"#;

    #[test]
    fn a_new_version_keeps_the_files_of_the_user() {
        let folder = folder("versions");
        let one = write_zip(&[("x-1/", b""), ("x-1/package.json", JSON), ("x-1/a/b.lua", b"1"), ("x-1/old.lua", b"1"), ("x-1/__info.json", b"no"), ("readme", b""), ("__MACOSX/x-1/._a", b"")]);
        let to = folder.join("x");
        Offer::new(one).unwrap().install(&to).unwrap();
        assert_eq!(inside(&folder), ["x", "x/a", "x/a/b.lua", "x/old.lua", "x/package.json"]);

        for (name, text) in [("__pref.lua", "return {}"), ("a/mine.txt", "mine"), ("new.lua", "mine"), ("own/deep.txt", "mine")] {
            fs::create_dir_all(to.join(name).parent().unwrap()).unwrap();
            fs::write(to.join(name), text).unwrap();
        }
        let two = write_zip(&[("package.json", JSON), ("node/package.json", b"{}"), ("a/b.lua", b"2"), ("new.lua", b"2")]);
        Offer::new(two).unwrap().install(&to).unwrap();
        let expected = ["x", "x/__pref.lua", "x/a", "x/a/b.lua", "x/a/mine.txt", "x/new.lua", "x/node", "x/node/package.json", "x/own", "x/own/deep.txt", "x/package.json"];
        assert_eq!(inside(&folder), expected);
        assert_eq!(fs::read(to.join("a/b.lua")).unwrap(), b"2");

        // Only what is the user's own is left.
        assert!(can_remove(&to));
        remove(&to).unwrap();
        assert_eq!(inside(&folder), ["x", "x/a", "x/a/mine.txt", "x/own", "x/own/deep.txt"]);
        assert!(!to.join(INFO).exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_fails_leaves_nothing_behind() {
        let folder = folder("failures");
        let to = folder.join("x");
        for (files, problem) in [
            (&[("a.lua", &b""[..])][..], "no package.json"),
            (&[("package.json", b"{ name }")], "damaged"),
            (&[("package.json", JSON), ("../../out.lua", b"")], "not allowed"),
            (&[("package.json", JSON), ("a", b""), ("a", b"")], "a twice"),
            (&[("package.json", JSON), ("a", b""), ("a/b", b"")], "a/b"),
        ] {
            let result = Offer::new(write_zip(files)).and_then(|offer| offer.install(&to));
            assert!(result.as_ref().is_err_and(|e| e.contains(problem)), "{problem}: {result:?}");
            assert!(inside(&folder).is_empty(), "{problem}");
        }
        assert!(Offer::new(b"not a zip".to_vec()).is_err());

        // The version that is there stays.
        Offer::new(write_zip(&[("package.json", JSON), ("one", b"1")])).unwrap().install(&to).unwrap();
        fs::write(to.join(PREFERENCES), "return {}").unwrap();
        let mut broken = write_zip(&[("package.json", JSON), ("two", b"hello hello hello hello")]);
        let data = broken.windows(5).position(|window| window == b"hello").unwrap_or(broken.windows(3).position(|window| window == b"two").unwrap() + 4);
        broken[data] ^= 0x55;
        assert!(Offer::new(broken).unwrap().install(&to).unwrap_err().contains("two is damaged"));
        assert_eq!(inside(&folder), ["x", "x/__pref.lua", "x/one", "x/package.json"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_installation_that_was_stopped_is_finished() {
        let folder = folder("stopped");
        let to = folder.join("x");
        let offer = |file: &str| Offer::new(write_zip(&[("package.json", JSON), (file, b"")])).unwrap();
        // The new one is not all there yet.
        offer("one").install(&to).unwrap();
        offer("two").unpack(&beside(&to, NEW)).unwrap();
        finish_all(&folder);
        assert_eq!(inside(&folder), ["x", "x/one", "x/package.json"]);
        // Between moving one away and the other one in.
        fs::rename(&to, beside(&to, OLD)).unwrap();
        finish_all(&folder);
        assert_eq!(inside(&folder), ["x", "x/one", "x/package.json"]);
        // Before the files of the user have moved.
        fs::write(to.join("mine"), "").unwrap();
        fs::rename(&to, beside(&to, OLD)).unwrap();
        offer("two").unpack(&to).unwrap();
        finish_all(&folder);
        assert_eq!(inside(&folder), ["x", "x/mine", "x/package.json", "x/two"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn folders_made_by_hand_are_left_alone() {
        let folder = folder("by-hand");
        let to = folder.join("x");
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join(PACKAGE), JSON).unwrap();
        assert!(!can_remove(&to) && remove(&to).is_err());
        let offer = Offer::new(write_zip(&[("package.json", JSON), ("one", b"")])).unwrap();
        assert!(offer.install(&to).unwrap_err().contains("by hand"));
        assert_eq!(inside(&folder), ["x", "x/package.json"]);

        // A list can't make it delete anything elsewhere.
        fs::write(folder.join("keep"), "").unwrap();
        fs::create_dir_all(folder.join("other")).unwrap();
        fs::write(folder.join("other/keep"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join("other"), to.join("link")).unwrap();
        fs::write(to.join(INFO), r#"{"installedFiles": ["../keep", "link/keep", "package.json", 3]}"#).unwrap();
        remove(&to).unwrap();
        assert!(folder.join("keep").exists() && folder.join("other/keep").exists() && !to.join(PACKAGE).exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
