//! The files that backups are in. Every run of the app has a folder of its own,
//! with a file in it that stays locked until the run ends, in whatever way. That
//! is how another run knows which backups were left behind.

use std::{
    fs::TryLockError,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
};

use sprite_core::{Sprite, encode_aseprite};
use web_time::SystemTime;

use crate::disk::fs::{self, File};
use crate::disk;
use crate::background::Worker;

const LOCK: &str = "lock";
const SPRITE: &str = "aseprite";
const ABOUT: &str = "txt";
/// What is still being written.
const PART: &str = "part";

/// Where a sprite belongs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct About {
    pub(super) name: String,
    /// Its own file, and what that held when it was last read or written.
    pub(super) file: Option<(PathBuf, u64)>,
}

impl About {
    fn encode(&self) -> String {
        let mut text = format!("name={}\n", self.name.replace(['\n', '\r'], " "));
        let file = self.file.as_ref().and_then(|(path, contents)| Some((path.to_str()?, contents)));
        // Without its path it is offered as a new sprite.
        if let Some((path, contents)) = file.filter(|(path, _)| !path.contains(['\n', '\r'])) {
            text += &format!("contents={contents:016x}\npath={path}\n");
        }
        text
    }

    fn decode(text: &str) -> Self {
        let field = |name: &str| text.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
        let contents = field("contents").and_then(|text| u64::from_str_radix(text, 16).ok());
        let path = field("path").filter(|path| !path.is_empty()).map(PathBuf::from);
        Self { name: field("name").unwrap_or_default().to_owned(), file: path.zip(contents) }
    }
}

/// A backup that was left behind.
#[derive(Clone, Debug)]
pub(super) struct Backup {
    pub(super) path: PathBuf,
    pub(super) about: About,
    pub(super) time: Option<SystemTime>,
}

impl Backup {
    /// Deletes it, and the folder with the last one.
    pub(super) fn remove(&self, found: &mut Found) -> io::Result<()> {
        fs::remove_file(&self.path)?;
        let _ = fs::remove_file(self.path.with_extension(ABOUT));
        found.backups.retain(|backup| backup.path != self.path);
        if let Some(folder) = self.path.parent()
            && sprites_in(folder).is_empty()
            && let Some(place) = found.locks.iter().position(|(locked, _)| locked == folder)
        {
            // Windows cannot delete it while it is open.
            drop(found.locks.remove(place));
            clear(folder);
        }
        Ok(())
    }
}

/// The backups of runs that have ended without a goodbye.
#[derive(Default)]
pub(super) struct Found {
    pub(super) backups: Vec<Backup>,
    /// Held so that no other run offers the same ones.
    locks: Vec<(PathBuf, File)>,
}

/// Opens the lock of a folder, if no running app has it.
fn lock(folder: &Path) -> io::Result<Option<File>> {
    let place = folder.join(LOCK);
    #[cfg(not(target_arch = "wasm32"))]
    let file = File::options().create(true).write(true).truncate(false).open(place)?;
    #[cfg(target_arch = "wasm32")]
    let file = File::for_lock(place)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e),
    }
}

/// Removes the files that belong to a folder without backups, and the folder
/// unless there is something else in it.
fn clear(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if [ABOUT, PART].iter().any(|kind| path.extension().is_some_and(|other| other == *kind)) {
            let _ = fs::remove_file(path);
        }
    }
    let _ = fs::remove_file(folder.join(LOCK));
    let _ = fs::remove_dir(folder);
}

impl Found {
    /// Looks for what other runs have left, the newest first.
    pub(super) fn look(folder: &Path) -> Self {
        let mut found = Self::default();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let run = entry.path();
            let ours = entry.file_name().to_string_lossy().starts_with(RUN);
            if !ours || !disk::is_dir(&run) {
                continue;
            }
            let Ok(Some(lock)) = lock(&run) else {
                continue;
            };
            let sprites = sprites_in(&run);
            if sprites.is_empty() {
                drop(lock);
                clear(&run);
                continue;
            }
            for path in sprites {
                let text = fs::read(path.with_extension(ABOUT)).unwrap_or_default();
                let about = About::decode(&String::from_utf8_lossy(&text));
                let time = fs::metadata(&path).and_then(|about| about.modified()).ok();
                found.backups.push(Backup { path, about, time });
            }
            found.locks.push((run, lock));
        }
        found.backups.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.path.cmp(&b.path)));
        found
    }
}

fn sprites_in(folder: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    files.filter(|path| path.extension().is_some_and(|kind| kind == SPRITE)).collect()
}

/// What the names of the folders start with.
const RUN: &str = "run-";

/// The folder of this run.
struct Run {
    folder: PathBuf,
    lock: File,
}

impl Run {
    fn start(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
        for attempt in 0..20 {
            let name = format!("{RUN}{}-{}-{attempt}", since.as_millis(), disk::run_number());
            let folder = folder.join(name);
            if let Err(e) = fs::create_dir(&folder) {
                last = e;
                continue;
            }
            // Another one that is starting may take it for an empty one that was
            // left behind.
            match lock(&folder) {
                Ok(Some(lock)) if folder.join(LOCK).is_file() => return Ok(Self { folder, lock }),
                Ok(_) => {}
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn path(&self, id: u64) -> PathBuf {
        self.folder.join(format!("{id}.{SPRITE}"))
    }

    fn write(&self, id: u64, sprite: &Sprite, about: &About) -> io::Result<()> {
        let path = self.path(id);
        replace(&path.with_extension(ABOUT), about.encode().as_bytes())?;
        replace(&path, &encode_aseprite(sprite))
    }

    fn remove(&self, id: u64) {
        let _ = fs::remove_file(self.path(id));
        let _ = fs::remove_file(self.path(id).with_extension(ABOUT));
    }
}

/// Writes a file in a way that leaves the old one if anything goes wrong.
fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if cfg!(target_arch = "wasm32") {
        // Browsers do that by themselves.
        return fs::write(path, bytes);
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(PART);
    let part = path.with_file_name(name);
    let written = File::create(&part).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    let written = written.and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

enum Job {
    Write { id: u64, sprite: Box<Sprite>, about: About },
    Remove(u64),
    /// Removes everything, as the app ends on purpose.
    End,
}

/// Writes backups on a thread of its own.
pub(super) struct Writer {
    worker: Option<Worker<Job>>,
    results: Receiver<(u64, Result<(), String>)>,
}

impl Writer {
    pub(super) fn new(folder: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let (done, results) = channel();
        let mut run: Option<Run> = None;
        let work = move |job| {
            match job {
                Job::Write { id, sprite, about } => {
                    // The folder may have been deleted, or was never made.
                    if run.as_ref().is_some_and(|run| !disk::is_dir(&run.folder)) {
                        run = None;
                    }
                    let started = match run.take() {
                        Some(run) => Ok(run),
                        None => Run::start(&folder),
                    };
                    let written = started.and_then(|new| {
                        let run = run.insert(new);
                        run.write(id, &sprite, &about)
                    });
                    let _ = done.send((id, written.map_err(|e| e.to_string())));
                    wake();
                }
                Job::Remove(id) => {
                    if let Some(run) = &run {
                        run.remove(id);
                    }
                }
                Job::End => {
                    if let Some(Run { folder, lock }) = run.take() {
                        for path in sprites_in(&folder) {
                            let _ = fs::remove_file(path);
                        }
                        drop(lock);
                        clear(&folder);
                    }
                }
            }
            true
        };
        Self { worker: Some(Worker::new(work)), results }
    }

    fn send(&self, job: Job) {
        if let Some(worker) = &self.worker {
            worker.send(job);
        }
    }

    pub(super) fn write(&self, id: u64, sprite: Sprite, about: About) {
        self.send(Job::Write { id, sprite: Box::new(sprite), about });
    }

    pub(super) fn remove(&self, id: u64) {
        self.send(Job::Remove(id));
    }

    pub(super) fn end(&self) {
        self.send(Job::End);
    }

    /// The sprites that were written since the last time, or why they were not.
    pub(super) fn results(&self) -> Vec<(u64, Result<(), String>)> {
        self.results.try_iter().collect()
    }

    #[cfg(test)]
    pub(super) fn wait(&self) -> (u64, Result<(), String>) {
        self.results.recv_timeout(std::time::Duration::from_secs(20)).unwrap()
    }
}

impl Drop for Writer {
    /// Finishes what is left to do.
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            worker.finish();
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A folder that is there for one test.
    pub(in crate::app) struct Place(pub(in crate::app) PathBuf);

    impl Place {
        pub(in crate::app) fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("sprite-backups-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        /// The names of all files in it, without the numbers of the runs.
        pub(in crate::app) fn files(&self) -> Vec<String> {
            let runs = fs::read_dir(&self.0).unwrap().flatten().map(|entry| entry.path());
            let files = runs.flat_map(|run| fs::read_dir(run).unwrap().flatten());
            let mut names: Vec<_> = files.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn about(name: &str) -> About {
        About { name: name.into(), file: Some((PathBuf::from(format!("/some where/{name}")), 77)) }
    }

    #[test]
    fn what_a_backup_is_of() {
        let full = about("Tür = 1.aseprite");
        assert_eq!(About::decode(&full.encode()), full);
        let new = About { name: "Untitled".into(), file: None };
        assert_eq!(About::decode(&new.encode()), new);
        let odd = About { name: "a\nb".into(), file: Some((PathBuf::from("/a\nb"), 1)) };
        assert_eq!(About::decode(&odd.encode()), About { name: "a b".into(), file: None });
        assert_eq!(About::decode("nonsense\npath=\ncontents=x"), About::default());
    }

    #[test]
    fn only_what_was_left_behind_is_found() {
        let place = Place::new("found");
        let writer = Writer::new(place.0.clone(), || ());
        assert!(place.files().is_empty());
        for (id, size) in [(1, 4), (2, 5), (1, 6)] {
            writer.write(id, Sprite::new(size, size), about("a.aseprite"));
            assert_eq!(writer.wait(), (id, Ok(())));
        }
        assert_eq!(place.files(), ["1.aseprite", "1.txt", "2.aseprite", "2.txt", "lock"]);
        // It is still running, and another one that ends takes away its own.
        assert!(Found::look(&place.0).backups.is_empty());
        let other = Writer::new(place.0.clone(), || ());
        other.write(1, Sprite::new(9, 9), about("b.aseprite"));
        other.end();
        drop(other);
        assert_eq!(place.files().len(), 5);
        writer.remove(2);
        drop(writer);

        let mut found = Found::look(&place.0);
        assert_eq!(found.backups.len(), 1);
        let backup = found.backups[0].clone();
        assert!(backup.about == about("a.aseprite") && backup.time.is_some());
        let sprite = sprite_core::decode_aseprite(&fs::read(&backup.path).unwrap()).unwrap().sprite;
        assert_eq!(sprite.width(), 6);
        // Only one run offers them.
        assert!(Found::look(&place.0).backups.is_empty());
        drop(found);
        found = Found::look(&place.0);
        backup.remove(&mut found).unwrap();
        assert!(found.backups.is_empty() && fs::read_dir(&place.0).unwrap().next().is_none());
    }

    #[test]
    fn folders_without_backups_go_and_other_files_stay() {
        let place = Place::new("empty");
        let run = |name: &str| place.0.join(name);
        fs::create_dir(run("run-1-1-0")).unwrap();
        fs::write(run("run-1-1-0").join("1.aseprite.part"), "half").unwrap();
        fs::create_dir(run("run-2-1-0")).unwrap();
        fs::write(run("run-2-1-0").join("notes.md"), "mine").unwrap();
        fs::create_dir(run("else")).unwrap();
        assert!(Found::look(&place.0).backups.is_empty());
        assert!(!run("run-1-1-0").exists() && run("run-2-1-0").join("notes.md").is_file() && run("else").is_dir());
        assert!(Found::look(&place.0.join("missing")).backups.is_empty());
    }

    #[test]
    fn what_cannot_be_written_leaves_the_backup_before() {
        let place = Place::new("full");
        // A file is where the folder should be.
        let blocked = place.0.join("file");
        fs::write(&blocked, "").unwrap();
        let writer = Writer::new(blocked.clone(), || ());
        writer.write(1, Sprite::new(4, 4), about("a"));
        assert!(writer.wait().1.is_err());
        // It works once there is room again.
        fs::remove_file(&blocked).unwrap();
        writer.write(1, Sprite::new(4, 4), about("a"));
        assert_eq!(writer.wait(), (1, Ok(())));
        // And after someone has tidied up.
        fs::remove_dir_all(&blocked).unwrap();
        writer.write(1, Sprite::new(4, 4), about("a"));
        assert_eq!(writer.wait(), (1, Ok(())));
        drop(writer);

        let run = place.0.join("run");
        fs::create_dir(&run).unwrap();
        let file = run.join("1.aseprite");
        replace(&file, b"old").unwrap();
        // As if the disk were full.
        fs::create_dir(run.join("1.aseprite.part")).unwrap();
        assert!(replace(&file, b"new").is_err());
        assert_eq!(fs::read(&file).unwrap(), b"old");
    }

    #[cfg(unix)]
    #[test]
    fn folders_that_may_not_be_written() {
        use std::os::unix::fs::PermissionsExt as _;
        let place = Place::new("unwritable");
        let folder = place.0.join("backups");
        fs::create_dir(&folder).unwrap();
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
        let writer = Writer::new(folder.clone(), || ());
        writer.write(1, Sprite::new(4, 4), about("a"));
        let result = writer.wait().1;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        // The administrator may write anywhere.
        assert!(result.is_err() || folder.read_dir().unwrap().next().is_some());
    }
}
