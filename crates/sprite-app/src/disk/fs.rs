//! The part of `std::fs` that the app uses, for browsers.

use std::{
    ffi::OsString,
    fs::TryLockError,
    io::{self, ErrorKind, Write},
    path::{Component, Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use sprite_core::t;
use web_time::{SystemTime, UNIX_EPOCH};

use super::{Change, Content, Disk, FileNode, Node, js_lock, js_read, text, with};

/// The path from the start, without detours. Nothing is a link here.
pub(super) fn real(path: &Path) -> PathBuf {
    let mut real = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(part) => real.push(part),
            Component::ParentDir => drop(real.pop()),
            Component::RootDir | Component::CurDir | Component::Prefix(_) => {}
        }
    }
    real
}

fn missing() -> io::Error {
    io::Error::new(ErrorKind::NotFound, t!("disk.fs.there_is_no_such_file_or_folder"))
}

fn there_already() -> io::Error {
    io::Error::new(ErrorKind::AlreadyExists, t!("disk.fs.this_is_there_already"))
}

fn no_folder() -> io::Error {
    io::Error::new(ErrorKind::NotADirectory, t!("disk.fs.this_is_not_a_folder"))
}

fn is_folder() -> io::Error {
    io::Error::new(ErrorKind::IsADirectory, t!("disk.fs.this_is_a_folder"))
}

impl Disk {
    fn get(&self, path: &Path) -> io::Result<&Node> {
        // Everything is in there, but it is nothing that was chosen.
        const TOP: &Node = &Node::Folder;
        if path == Path::new("/") { Ok(TOP) } else { self.nodes.get(path).ok_or_else(missing) }
    }

    /// Whether something can be put there. Single files that were chosen, and what is
    /// written next to them, are in no folder.
    fn check_parent(&self, path: &Path) -> io::Result<()> {
        let parent = path.parent().ok_or_else(is_folder)?;
        match self.get(parent) {
            Ok(Node::Folder) => Ok(()),
            Ok(Node::File(_)) => Err(no_folder()),
            Err(_) if parent.starts_with("/Files") => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn put(&mut self, path: &Path, bytes: Rc<[u8]>) -> u64 {
        self.version += 1;
        let version = self.version;
        let node = FileNode { content: Content::Bytes(bytes), modified: js_sys::Date::now(), version };
        self.nodes.insert(path.to_owned(), Node::File(node));
        version
    }

    fn write(&mut self, path: &Path, bytes: Rc<[u8]>) -> io::Result<()> {
        self.check_parent(path)?;
        if matches!(self.get(path), Ok(Node::Folder)) {
            return Err(is_folder());
        }
        let version = self.put(path, Rc::clone(&bytes));
        self.change(Change::Write { path: path.to_owned(), bytes, version });
        Ok(())
    }
}

pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = real(path.as_ref());
    let content = with(|disk| match disk.get(&path)? {
        Node::Folder => Err(is_folder()),
        Node::File(file) => Ok(file.content.clone()),
    })?;
    match content {
        Content::Bytes(bytes) => Ok(bytes.to_vec()),
        Content::File(file) => {
            let bytes = js_read(&file).map(|bytes| bytes.to_vec());
            if bytes.is_none() {
                // It is out of date, so the next try works.
                super::look(|_| ());
            }
            bytes.ok_or_else(|| io::Error::other(t!("disk.fs.another_program_has_changed_this_file")))
        }
    }
}

pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|_| io::Error::new(ErrorKind::InvalidData, t!("disk.fs.this_is_not_text")))
}

pub fn write(path: impl AsRef<Path>, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    with(|disk| disk.write(&real(path.as_ref()), bytes.as_ref().into()))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileType {
    is_dir: bool,
}

impl FileType {
    pub fn is_dir(&self) -> bool {
        self.is_dir
    }
}

#[derive(Clone, Debug)]
pub struct Metadata {
    kind: FileType,
    size: u64,
    modified: Option<SystemTime>,
}

#[allow(clippy::len_without_is_empty)]
impl Metadata {
    fn of(node: &Node) -> Self {
        match node {
            Node::Folder => Self { kind: FileType { is_dir: true }, size: 0, modified: None },
            Node::File(file) => Self {
                kind: FileType { is_dir: false },
                size: file.size(),
                modified: Some(UNIX_EPOCH + Duration::from_secs_f64(file.modified.max(0.0) / 1000.0)),
            },
        }
    }

    pub fn is_dir(&self) -> bool {
        self.kind.is_dir
    }

    pub fn is_file(&self) -> bool {
        !self.kind.is_dir
    }

    pub fn is_symlink(&self) -> bool {
        false
    }

    pub fn file_type(&self) -> FileType {
        self.kind
    }

    pub fn len(&self) -> u64 {
        self.size
    }

    pub fn modified(&self) -> io::Result<SystemTime> {
        self.modified.ok_or_else(|| ErrorKind::Unsupported.into())
    }
}

pub fn metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    with(|disk| disk.get(&real(path.as_ref())).map(Metadata::of))
}

pub fn symlink_metadata(path: impl AsRef<Path>) -> io::Result<Metadata> {
    metadata(path)
}

pub fn canonicalize(path: impl AsRef<Path>) -> io::Result<PathBuf> {
    let path = real(path.as_ref());
    metadata(&path)?;
    Ok(path)
}

pub fn read_link(_: impl AsRef<Path>) -> io::Result<PathBuf> {
    Err(ErrorKind::InvalidInput.into())
}

#[derive(Debug)]
pub struct DirEntry {
    path: PathBuf,
    kind: FileType,
}

impl DirEntry {
    pub fn path(&self) -> PathBuf {
        self.path.clone()
    }

    pub fn file_name(&self) -> OsString {
        self.path.file_name().unwrap_or_default().to_owned()
    }

    pub fn file_type(&self) -> io::Result<FileType> {
        Ok(self.kind)
    }
}

pub fn read_dir(path: impl AsRef<Path>) -> io::Result<std::vec::IntoIter<io::Result<DirEntry>>> {
    let path = real(path.as_ref());
    with(|disk| {
        if matches!(disk.get(&path)?, Node::File(_)) {
            return Err(no_folder());
        }
        let inside = disk.nodes.range(path.clone()..).take_while(|(inner, _)| inner.starts_with(&path));
        let own = inside.filter(|(inner, _)| inner.parent() == Some(&path));
        let entries = own.map(|(inner, node)| Ok(DirEntry { path: inner.clone(), kind: Metadata::of(node).kind }));
        Ok(entries.collect::<Vec<_>>().into_iter())
    })
}

pub fn create_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let path = real(path.as_ref());
    with(|disk| {
        if disk.get(&path).is_ok() {
            return Err(there_already());
        }
        disk.check_parent(&path)?;
        disk.version += 1;
        disk.nodes.insert(path.clone(), Node::Folder);
        disk.change(Change::MakeFolder(path));
        Ok(())
    })
}

pub fn create_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    let path = real(path.as_ref());
    match metadata(&path) {
        Ok(about) if about.is_dir() => return Ok(()),
        Ok(_) => return Err(there_already()),
        Err(_) => {}
    }
    if let Some(parent) = path.parent() {
        create_dir_all(parent)?;
    }
    create_dir(path)
}

fn remove(path: &Path, fits: impl FnOnce(&Disk, &Node) -> io::Result<()>) -> io::Result<()> {
    let path = real(path);
    with(|disk| {
        fits(disk, disk.get(&path)?)?;
        disk.version += 1;
        for inner in disk.inside(&path) {
            disk.nodes.remove(&inner);
        }
        disk.change(Change::Remove(path));
        Ok(())
    })
}

pub fn remove_file(path: impl AsRef<Path>) -> io::Result<()> {
    remove(path.as_ref(), |_, node| if matches!(node, Node::File(_)) { Ok(()) } else { Err(is_folder()) })
}

pub fn remove_dir(path: impl AsRef<Path>) -> io::Result<()> {
    let path = path.as_ref();
    remove(path, |disk, node| match node {
        Node::File(_) => Err(no_folder()),
        Node::Folder if disk.inside(&real(path)).len() > 1 => {
            Err(io::Error::new(ErrorKind::DirectoryNotEmpty, t!("disk.fs.there_is_something_in_this_folder")))
        }
        Node::Folder => Ok(()),
    })
}

pub fn remove_dir_all(path: impl AsRef<Path>) -> io::Result<()> {
    remove(path.as_ref(), |_, _| Ok(()))
}

pub fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<()> {
    let (from, to) = (real(from.as_ref()), real(to.as_ref()));
    with(|disk| {
        disk.get(&from)?;
        disk.check_parent(&to)?;
        if from == to {
            return Ok(());
        }
        if to.starts_with(&from) {
            return Err(io::Error::new(ErrorKind::InvalidInput, t!("disk.fs.a_folder_cant_be_moved_into_itself")));
        }
        match (disk.get(&from)?, disk.get(&to)) {
            (_, Err(_)) | (Node::File(_), Ok(Node::File(_))) => {}
            (Node::Folder, Ok(Node::Folder)) if disk.inside(&to).len() == 1 => {}
            _ => return Err(there_already()),
        }
        disk.version += 1;
        for path in disk.inside(&from) {
            let Some(node) = disk.nodes.remove(&path) else {
                continue;
            };
            let rest = path.strip_prefix(&from).unwrap_or(Path::new(""));
            // Joining nothing would add a separator.
            let place = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
            // What the old one stands for is gone in a moment, so a copy stays.
            let node = match node {
                Node::File(FileNode { content: Content::File(file), modified, version }) => {
                    let content = js_read(&file).map_or(Content::File(file), |bytes| Content::Bytes(bytes.to_vec().into()));
                    Node::File(FileNode { content, modified, version })
                }
                node => node,
            };
            disk.nodes.insert(place, node);
        }
        disk.change(Change::Move { from, to });
        Ok(())
    })
}

pub fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> io::Result<u64> {
    let bytes = read(from)?;
    write(to, &bytes)?;
    Ok(bytes.len() as u64)
}

/// A file that is written. It gets its content once it is closed.
#[derive(Debug)]
pub struct File {
    path: PathBuf,
    bytes: Vec<u8>,
    changed: bool,
}

impl File {
    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = real(path.as_ref());
        with(|disk| {
            disk.check_parent(&path)?;
            if matches!(disk.get(&path), Ok(Node::Folder)) {
                return Err(is_folder());
            }
            disk.put(&path, Rc::default());
            Ok(())
        })?;
        Ok(Self { path, bytes: Vec::new(), changed: true })
    }

    pub fn create_new(path: impl AsRef<Path>) -> io::Result<Self> {
        if metadata(path.as_ref()).is_ok() { Err(there_already()) } else { Self::create(path) }
    }

    /// Opens a file that only stands for a lock.
    pub fn for_lock(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = real(path.as_ref());
        if metadata(&path).is_err() {
            write(&path, [])?;
        }
        Ok(Self { path, bytes: Vec::new(), changed: false })
    }

    /// Goes with the page, and not with the file.
    pub fn try_lock(&self) -> Result<(), TryLockError> {
        if js_lock(&text(&self.path)) { Ok(()) } else { Err(TryLockError::WouldBlock) }
    }

    pub fn sync_all(&mut self) -> io::Result<()> {
        if std::mem::take(&mut self.changed) { write(&self.path, &self.bytes) } else { Ok(()) }
    }
}

impl Write for File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        self.changed = true;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = self.sync_all();
    }
}
