//! What is in a folder, as far as it is of use here.

use std::{
    cmp::Ordering,
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::atomic::{self, AtomicBool},
};

use sprite_core::PaletteFormat;
use web_time::SystemTime;

use super::name;
use crate::disk::fs;
use crate::app::{has_extension, images};

/// Most items to list, and most to look at for them. Someone may well open the
/// whole disk.
const MOST: usize = 20_000;
const MOST_SEEN: usize = 300_000;
const DEEPEST: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Folder,
    /// A sprite or an image.
    Sprite,
    Palette,
}

/// Tells whether a file has changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Stamp {
    pub(super) length: u64,
    modified: Option<SystemTime>,
}

#[derive(Debug)]
pub(super) struct Item {
    pub(super) path: PathBuf,
    pub(super) name: String,
    /// Where it is in the folder in lower case, to search in.
    search: String,
    /// How many folders it is in, below the open one.
    pub(super) depth: usize,
    pub(super) kind: Kind,
    pub(super) stamp: Stamp,
}

impl Item {
    /// One that is not from a list, if it is there and a sprite or an image.
    pub(super) fn of_file(path: &Path) -> Option<Self> {
        let data = fs::metadata(path).ok().filter(|data| data.is_file() && images::is_sprite(path))?;
        let stamp = Stamp { length: data.len(), modified: data.modified().ok() };
        Some(Self { path: path.to_owned(), name: name(path), search: String::new(), depth: 0, kind: Kind::Sprite, stamp })
    }
}

/// Every folder is followed by what is in it.
#[derive(Debug, Default)]
pub(super) struct Listing {
    pub(super) items: Vec<Item>,
    /// Whether there was too much to list everything.
    pub(super) partial: bool,
}

impl Listing {
    /// Looks through a folder. Leaves out hidden files, and folders that have
    /// only other things in them. `None` if it was cancelled.
    pub(super) fn read(folder: &Path, cancelled: &AtomicBool) -> io::Result<Option<Self>> {
        let mut walk = Walk { folder, cancelled, seen: 0, listing: Self::default() };
        walk.read(folder, 0)?;
        let cancelled = cancelled.load(atomic::Ordering::Relaxed);
        Ok((!cancelled).then_some(walk.listing))
    }

    /// The positions of what to show: what is in the `open` folders, or with a
    /// filter everything that has it in its name or that of a folder.
    pub(super) fn visible(&self, open: &HashSet<PathBuf>, filter: &str) -> Vec<usize> {
        let mut visible = Vec::new();
        let filter = filter.trim().to_lowercase();
        if filter.is_empty() {
            // Everything deeper than this is in a closed folder.
            let mut limit = usize::MAX;
            for (index, item) in self.items.iter().enumerate() {
                if item.depth > limit {
                    continue;
                }
                let closed = item.kind == Kind::Folder && !open.contains(&item.path);
                limit = if closed { item.depth } else { usize::MAX };
                visible.push(index);
            }
            return visible;
        }
        // From the end, so that folders come after what is in them. The last
        // one that was found needs the folder it is in.
        let mut inside = 0;
        for (index, item) in self.items.iter().enumerate().rev() {
            let holds = item.kind == Kind::Folder && inside == item.depth + 1;
            if holds || (item.kind != Kind::Folder && item.search.contains(&filter)) {
                inside = item.depth;
                visible.push(index);
            }
        }
        visible.reverse();
        visible
    }

    /// How the lines next to the `visible` ones go on. For each of them, bit n
    /// tells whether more follows in the same folder at depth n. The one after
    /// its own depth is for what is in it.
    pub(super) fn lines(&self, visible: &[usize]) -> Vec<u64> {
        let mut below = 0;
        let lines = visible.iter().rev().map(|index| {
            let own = 1 << self.items[*index].depth;
            let lines = below;
            // What is deeper belongs to this one, and not to those above.
            below = (below & (own - 1)) | own;
            lines
        });
        let mut lines: Vec<u64> = lines.collect();
        lines.reverse();
        lines
    }
}

struct Walk<'a> {
    folder: &'a Path,
    cancelled: &'a AtomicBool,
    seen: usize,
    listing: Listing,
}

impl Walk<'_> {
    /// Returns whether the folder has nothing in it at all.
    fn read(&mut self, folder: &Path, depth: usize) -> io::Result<bool> {
        let mut found = Vec::new();
        let mut empty = true;
        for entry in fs::read_dir(folder)? {
            if self.cancelled.load(atomic::Ordering::Relaxed) {
                return Ok(false);
            }
            if self.seen >= MOST_SEEN {
                self.listing.partial = true;
                break;
            }
            self.seen += 1;
            let Ok(entry) = entry else {
                continue;
            };
            let path = entry.path();
            let name = name(&path);
            if name.starts_with('.') {
                continue;
            }
            empty = false;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // Links to folders could go around in circles.
            let kind = if kind.is_dir() {
                Kind::Folder
            } else if images::is_sprite(&path) {
                Kind::Sprite
            } else if has_extension(&path, &PaletteFormat::ALL.map(PaletteFormat::extension)) {
                Kind::Palette
            } else {
                continue;
            };
            let mut stamp = Stamp::default();
            if kind != Kind::Folder {
                match fs::metadata(&path) {
                    Ok(data) if data.is_file() => {
                        stamp = Stamp { length: data.len(), modified: data.modified().ok() };
                    }
                    _ => continue,
                }
            }
            let search = path.strip_prefix(self.folder).unwrap_or(&path);
            let search = search.to_string_lossy().to_lowercase();
            found.push(Item { path, name, search, depth, kind, stamp });
        }
        found.sort_by(|a, b| {
            let files_last = |item: &Item| item.kind != Kind::Folder;
            files_last(a).cmp(&files_last(b)).then_with(|| natural(&a.name, &b.name))
        });
        for item in found {
            if self.listing.items.len() >= MOST {
                self.listing.partial = true;
                break;
            }
            let inner = (item.kind == Kind::Folder).then(|| item.path.clone());
            self.listing.items.push(item);
            let Some(inner) = inner else {
                continue;
            };
            let before = self.listing.items.len();
            // One that cannot be read is of no use.
            let blank = depth < DEEPEST && self.read(&inner, depth + 1).unwrap_or(false);
            if !blank && self.listing.items.len() == before {
                self.listing.items.pop();
            }
        }
        Ok(empty)
    }
}

/// Ignores case, and goes by the value of numbers: 2 comes before 10.
fn natural(a: &str, b: &str) -> Ordering {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    loop {
        let (Some(x), Some(y)) = (left.peek().copied(), right.peek().copied()) else {
            let ends = left.peek().is_some().cmp(&right.peek().is_some());
            return ends.then_with(|| a.cmp(b));
        };
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let number = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>| {
                let mut digits = String::new();
                while let Some(digit) = chars.next_if(char::is_ascii_digit) {
                    digits.push(digit);
                }
                digits.trim_start_matches('0').to_owned()
            };
            let (x, y) = (number(&mut left), number(&mut right));
            x.len().cmp(&y.len()).then_with(|| x.cmp(&y))
        } else {
            left.next();
            right.next();
            x.to_lowercase().cmp(y.to_lowercase())
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_sorted_by_their_value() {
        let mut names = ["walk10.png", "Walk2.png", "walk1.png", "attack.png", "walk02b.png"];
        names.sort_by(|a, b| natural(a, b));
        assert_eq!(names, ["attack.png", "walk1.png", "Walk2.png", "walk02b.png", "walk10.png"]);
    }

    #[test]
    fn lists_only_what_is_of_use() {
        let folder = std::env::temp_dir().join(format!("sprite-listing-{}", std::process::id()));
        for inner in ["enemies/bats", "code/src", "new", ".git"] {
            fs::create_dir_all(folder.join(inner)).unwrap();
        }
        for file in [
            "hero.aseprite", "notes.txt", "Colors.GPL", ".hidden.png", "enemies/bats/bat.png",
            "enemies/slime.ASE", "code/src/main.rs", ".git/icon.png", "walk.GIF", "photo.jpeg",
        ] {
            fs::write(folder.join(file), "x").unwrap();
        }
        let listing = Listing::read(&folder, &AtomicBool::new(false)).unwrap().unwrap();
        let names = |shown: Vec<usize>| -> Vec<&str> {
            shown.into_iter().map(|i| listing.items[i].name.as_str()).collect()
        };
        let mut open = HashSet::new();
        assert_eq!(names(listing.visible(&open, "")), ["enemies", "new", "Colors.GPL", "hero.aseprite", "photo.jpeg", "walk.GIF"]);
        open.insert(folder.join("enemies"));
        let all = ["enemies", "bats", "slime.ASE", "new", "Colors.GPL", "hero.aseprite", "photo.jpeg", "walk.GIF"];
        assert_eq!(names(listing.visible(&open, "")), all);
        // One from the folder to the two in it, and to the end of the list.
        assert_eq!(listing.lines(&listing.visible(&open, "")), [0b11, 0b11, 0b1, 0b1, 0b1, 0b1, 0b1, 0]);
        // The line at depth 1 goes on past what is deeper.
        let deep = listing.lines(&listing.visible(&open, "enem"));
        assert_eq!(deep, [0b10, 0b110, 0b10, 0]);

        // Filters look into closed folders, and at their names.
        assert_eq!(names(listing.visible(&open, " BAT.")), ["enemies", "bats", "bat.png"]);
        assert_eq!(names(listing.visible(&open, "slime")), ["enemies", "slime.ASE"]);
        let inside = ["enemies", "bats", "bat.png", "slime.ASE"];
        assert_eq!(names(listing.visible(&open, "enem")), inside);
        assert!(listing.visible(&open, "dragon").is_empty());

        assert!(Listing::read(&folder, &AtomicBool::new(true)).unwrap().is_none());
        assert!(Listing::read(&folder.join("gone"), &AtomicBool::new(false)).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }
}
