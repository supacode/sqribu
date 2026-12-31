//! What the C library below Lua asks its system for in browsers: memory, the time, and
//! files. The files are those of [`crate::disk`].

use std::{
    alloc::{GlobalAlloc, Layout},
    cell::RefCell,
    path::{Path, PathBuf},
};

use crate::disk::{self, fs};

unsafe extern "C" {
    fn aligned_alloc(alignment: usize, size: usize) -> *mut u8;
    fn malloc(size: usize) -> *mut u8;
    fn realloc(place: *mut u8, size: usize) -> *mut u8;
    fn free(place: *mut u8);
}

/// Memory for all, as two that share it can't each think that it is theirs.
struct Memory;

/// What all memory of the library fits to.
const USUAL: usize = 8;

// SAFETY: It passes on what the C library promises, with sizes as that wants them.
unsafe impl GlobalAlloc for Memory {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() <= USUAL {
            unsafe { malloc(layout.size()) }
        } else {
            unsafe { aligned_alloc(layout.align(), layout.size().next_multiple_of(layout.align())) }
        }
    }

    unsafe fn dealloc(&self, place: *mut u8, _: Layout) {
        unsafe { free(place) }
    }

    unsafe fn realloc(&self, place: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        if layout.align() <= USUAL {
            return unsafe { realloc(place, size) };
        }
        unsafe {
            let new = self.alloc(Layout::from_size_align_unchecked(size, layout.align()));
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(place, new, layout.size().min(size));
                free(place);
            }
            new
        }
    }
}

#[global_allocator]
static MEMORY: Memory = Memory;

// Numbers of WASI, which the library is made for.
const FINE: i32 = 0;
const BAD_FILE: i32 = 8;
const EXISTS: i32 = 20;
const INVALID: i32 = 28;
const IO: i32 = 29;
const IS_FOLDER: i32 = 31;
const MISSING: i32 = 44;
const NOT_THERE: i32 = 52;

/// The number of the folder that everything is in, after the three usual streams.
const TOP: i32 = 3;
const MAY_READ: i64 = 1 << 1;
const MAY_WRITE: i64 = 1 << 6;
const CREATE: i32 = 1;
const ONLY_NEW: i32 = 4;
const EMPTY: i32 = 8;
const APPEND: i32 = 1;
/// Has nothing in it, and takes all.
const NOTHING: &str = "/dev/null";

struct Open {
    path: PathBuf,
    bytes: Vec<u8>,
    place: usize,
    changed: bool,
    flags: i32,
    rights: i64,
}

thread_local! {
    /// From the number after [`TOP`].
    static OPEN: RefCell<Vec<Option<Open>>> = const { RefCell::new(Vec::new()) };
}

fn with_open(number: i32, work: impl FnOnce(&mut Open) -> i32) -> i32 {
    OPEN.with(|open| {
        let mut open = open.borrow_mut();
        let file = usize::try_from(number - TOP - 1).ok().and_then(|place| open.get_mut(place)?.as_mut());
        file.map_or(BAD_FILE, work)
    })
}

fn is_stream(number: i32) -> bool {
    (0..TOP).contains(&number)
}

/// A list of places in the memory, each with its size.
#[repr(C)]
struct Part {
    start: *mut u8,
    size: usize,
}

unsafe fn parts<'a>(list: *const Part, count: usize) -> &'a [Part] {
    if count == 0 { &[] } else { unsafe { std::slice::from_raw_parts(list, count) } }
}

unsafe fn path_at(start: *const u8, size: usize) -> PathBuf {
    let bytes = if size == 0 { &[] } else { unsafe { std::slice::from_raw_parts(start, size) } };
    Path::new("/").join(&*String::from_utf8_lossy(bytes))
}

fn number_of(error: &std::io::Error) -> i32 {
    match error.kind() {
        std::io::ErrorKind::NotFound => MISSING,
        std::io::ErrorKind::AlreadyExists => EXISTS,
        std::io::ErrorKind::IsADirectory => IS_FOLDER,
        _ => IO,
    }
}

fn save(file: &mut Open) -> i32 {
    if !std::mem::take(&mut file.changed) || file.path == Path::new(NOTHING) {
        return FINE;
    }
    fs::write(&file.path, &file.bytes).map_or_else(|error| number_of(&error), |()| FINE)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_path_open(_: i32, _: i32, path: *const u8, size: usize, how: i32, rights: i64, _: i64, flags: i32, number: *mut i32) -> i32 {
    let path = unsafe { path_at(path, size) };
    let is_nothing = path == Path::new(NOTHING);
    if disk::is_dir(&path) {
        return IS_FOLDER;
    }
    let is_there = is_nothing || disk::is_file(&path);
    if is_there && how & ONLY_NEW != 0 {
        return EXISTS;
    }
    if !is_there && how & CREATE == 0 {
        return MISSING;
    }
    let is_new = !is_there || how & EMPTY != 0;
    let bytes = if is_new || is_nothing { Ok(Vec::new()) } else { fs::read(&path) };
    let bytes = match bytes {
        Ok(bytes) => bytes,
        Err(error) => return number_of(&error),
    };
    let mut file = Open { path, bytes, place: 0, changed: is_new, flags, rights };
    // Says at once if it can't be made.
    let problem = save(&mut file);
    if problem != FINE {
        return problem;
    }
    OPEN.with(|open| {
        let mut open = open.borrow_mut();
        let place = open.iter().position(Option::is_none).unwrap_or(open.len());
        if place == open.len() { open.push(Some(file)) } else { open[place] = Some(file) }
        unsafe { *number = place as i32 + TOP + 1 };
    });
    FINE
}

#[unsafe(no_mangle)]
extern "C" fn __imported_wasi_snapshot_preview1_fd_close(number: i32) -> i32 {
    let done = with_open(number, save);
    if done != BAD_FILE {
        OPEN.with(|open| open.borrow_mut()[(number - TOP - 1) as usize] = None);
    }
    done
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_fd_read(number: i32, list: *const Part, count: usize, done: *mut usize) -> i32 {
    unsafe { *done = 0 };
    if is_stream(number) {
        // Nobody can type there.
        return FINE;
    }
    with_open(number, |file| {
        for part in unsafe { parts(list, count) } {
            let rest = file.bytes.get(file.place..).unwrap_or_default();
            let size = rest.len().min(part.size);
            unsafe {
                std::ptr::copy_nonoverlapping(rest.as_ptr(), part.start, size);
                *done += size;
            }
            file.place += size;
        }
        FINE
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_fd_write(number: i32, list: *const Part, count: usize, done: *mut usize) -> i32 {
    let mut bytes = Vec::new();
    for part in unsafe { parts(list, count) }.iter().filter(|part| part.size > 0) {
        bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(part.start, part.size) });
    }
    unsafe { *done = bytes.len() };
    if is_stream(number) {
        web_sys::console::log_1(&String::from_utf8_lossy(&bytes).trim_end().into());
        return FINE;
    }
    with_open(number, |file| {
        if file.flags & APPEND != 0 {
            file.place = file.bytes.len();
        }
        let end = file.place + bytes.len();
        if file.bytes.len() < end {
            file.bytes.resize(end, 0);
        }
        file.bytes[file.place..end].copy_from_slice(&bytes);
        file.place = end;
        file.changed = true;
        FINE
    })
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_fd_seek(number: i32, by: i64, from: i32, now: *mut u64) -> i32 {
    with_open(number, |file| {
        let start = match from {
            0 => 0,
            1 => file.place as i64,
            _ => file.bytes.len() as i64,
        };
        let Some(place) = start.checked_add(by).and_then(|place| usize::try_from(place).ok()) else {
            return INVALID;
        };
        file.place = place;
        unsafe { *now = place as u64 };
        FINE
    })
}

/// The kind of a file, its flags, and what may be done with it.
#[repr(C)]
struct Kind {
    kind: u8,
    flags: u16,
    rights: i64,
    inner_rights: i64,
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_fd_fdstat_get(number: i32, kind: *mut Kind) -> i32 {
    const DEVICE: u8 = 2;
    const FOLDER: u8 = 3;
    const FILE: u8 = 4;
    let found = if is_stream(number) {
        Kind { kind: DEVICE, flags: 0, rights: MAY_READ | MAY_WRITE, inner_rights: 0 }
    } else if number == TOP {
        Kind { kind: FOLDER, flags: 0, rights: -1, inner_rights: -1 }
    } else {
        let mut about = (0, 0);
        let known = with_open(number, |file| {
            about = (file.flags as u16, file.rights);
            FINE
        });
        if known != FINE {
            return known;
        }
        Kind { kind: FILE, flags: about.0, rights: about.1, inner_rights: 0 }
    };
    unsafe { kind.write(found) };
    FINE
}

#[unsafe(no_mangle)]
extern "C" fn __imported_wasi_snapshot_preview1_fd_fdstat_set_flags(number: i32, flags: i32) -> i32 {
    with_open(number, |file| {
        file.flags = flags;
        FINE
    })
}

/// There is one folder that all others are in.
#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_fd_prestat_get(number: i32, about: *mut [u32; 2]) -> i32 {
    if number != TOP {
        return BAD_FILE;
    }
    unsafe { *about = [0, 1] };
    FINE
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_fd_prestat_dir_name(number: i32, name: *mut u8, size: usize) -> i32 {
    if number != TOP || size < 1 {
        return BAD_FILE;
    }
    unsafe { *name = b'/' };
    FINE
}

#[unsafe(no_mangle)]
extern "C" fn __imported_wasi_snapshot_preview1_fd_renumber(_: i32, _: i32) -> i32 {
    NOT_THERE
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_path_unlink_file(_: i32, path: *const u8, size: usize) -> i32 {
    fs::remove_file(unsafe { path_at(path, size) }).map_or_else(|error| number_of(&error), |()| FINE)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_path_remove_directory(_: i32, path: *const u8, size: usize) -> i32 {
    fs::remove_dir(unsafe { path_at(path, size) }).map_or_else(|error| number_of(&error), |()| FINE)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_path_rename(_: i32, from: *const u8, from_size: usize, _: i32, to: *const u8, to_size: usize) -> i32 {
    let (from, to) = unsafe { (path_at(from, from_size), path_at(to, to_size)) };
    fs::rename(from, to).map_or_else(|error| number_of(&error), |()| FINE)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_environ_sizes_get(count: *mut usize, size: *mut usize) -> i32 {
    unsafe { (*count, *size) = (0, 0) };
    FINE
}

#[unsafe(no_mangle)]
extern "C" fn __imported_wasi_snapshot_preview1_environ_get(_: i32, _: i32) -> i32 {
    FINE
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_clock_time_get(_: i32, _: i64, time: *mut u64) -> i32 {
    unsafe { *time = (js_sys::Date::now() * 1e6) as u64 };
    FINE
}

#[unsafe(no_mangle)]
unsafe extern "C" fn __imported_wasi_snapshot_preview1_random_get(start: *mut u8, size: usize) -> i32 {
    for place in 0..size {
        unsafe { *start.add(place) = (js_sys::Math::random() * 256.0) as u8 };
    }
    FINE
}

#[unsafe(no_mangle)]
extern "C" fn __imported_wasi_snapshot_preview1_proc_exit(_: i32) -> ! {
    wasm_bindgen::throw_str("The C library has given up.")
}
