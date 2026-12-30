//! What stands for the disk in browsers. They only let a program wait for files, but
//! the app wants them right away. So there is a list of all files and folders that
//! were chosen, which is read at once, and what is in a file is read when it is
//! needed. Changes are made in the list, and then to the real files in the background,
//! one after the other. If one fails, the list is made again from what is really there.

pub mod fs;

use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    rc::Rc,
};

use eframe::egui::Context;
use sprite_core::t;
use wasm_bindgen::{JsCast as _, prelude::*};
use wasm_bindgen_futures::spawn_local;

use super::{FileDialog, Wanted};

#[wasm_bindgen(raw_module = "../js/files/index.js")]
extern "C" {
    type Entry;
    #[wasm_bindgen(method, getter)]
    fn path(this: &Entry) -> String;
    #[wasm_bindgen(method, getter)]
    fn file(this: &Entry) -> Option<web_sys::File>;

    /// Something that was chosen, with all that is in it.
    type Place;
    #[wasm_bindgen(method, getter, js_name = path)]
    fn place(this: &Place) -> String;
    #[wasm_bindgen(method, getter)]
    fn entries(this: &Place) -> Vec<Entry>;

    type Seen;
    #[wasm_bindgen(method, getter)]
    fn root(this: &Seen) -> String;
    #[wasm_bindgen(method, getter, js_name = entries)]
    fn inside(this: &Seen) -> Vec<Entry>;

    #[wasm_bindgen(js_name = start)]
    async fn js_start() -> JsValue;
    #[wasm_bindgen(js_name = look, catch)]
    async fn js_look() -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = choose, catch)]
    async fn js_choose(kind: &str, name: &str, folder: &str, filters: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = wake, catch)]
    async fn js_wake(paths: Vec<String>, asks: bool) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = isSleeping)]
    fn js_is_sleeping(path: &str) -> bool;
    #[wasm_bindgen(js_name = keepOnly, catch)]
    async fn js_keep_only(paths: Vec<String>) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = write, catch)]
    async fn js_write(path: &str, bytes: js_sys::Uint8Array) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(js_name = makeFolder, catch)]
    async fn js_make_folder(path: &str) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = remove, catch)]
    async fn js_remove(path: &str) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = move, catch)]
    async fn js_move(from: &str, to: &str) -> Result<(), JsValue>;
    #[wasm_bindgen(js_name = readNow)]
    fn js_read(file: &web_sys::File) -> Option<js_sys::Uint8Array>;
    #[wasm_bindgen(js_name = lock)]
    fn js_lock(name: &str) -> bool;
    #[wasm_bindgen(js_name = setUnsaved)]
    fn js_set_unsaved(is: bool);
    #[wasm_bindgen(js_name = onDrop)]
    fn js_on_drop(tell: &Closure<dyn FnMut(JsValue)>);
}

/// The place for the app's own files, as the other side calls it.
const OWN: &str = "/Browser Storage";

#[derive(Clone)]
enum Content {
    Bytes(Rc<[u8]>),
    File(web_sys::File),
}

#[derive(Clone)]
struct FileNode {
    content: Content,
    /// In milliseconds, since what all clocks go by.
    modified: f64,
    /// Another one for each change here.
    version: u64,
}

impl FileNode {
    fn of(file: web_sys::File) -> Self {
        Self { modified: file.last_modified(), content: Content::File(file), version: 0 }
    }

    fn size(&self) -> u64 {
        match &self.content {
            Content::Bytes(bytes) => bytes.len() as u64,
            Content::File(file) => file.size() as u64,
        }
    }
}

#[derive(Clone)]
enum Node {
    Folder,
    File(FileNode),
}

/// A change that the real files wait for.
enum Change {
    Write { path: PathBuf, bytes: Rc<[u8]>, version: u64 },
    MakeFolder(PathBuf),
    Remove(PathBuf),
    Move { from: PathBuf, to: PathBuf },
    /// Looks at what is really there.
    Look,
}

/// What the app does once the browser has answered.
type Answer = Box<dyn FnOnce(&mut crate::App)>;

#[derive(Default)]
struct Disk {
    /// Paths go by their parts, so what is in a folder comes right after it.
    nodes: BTreeMap<PathBuf, Node>,
    changes: VecDeque<Change>,
    /// Whether something is being done to the real files.
    working: bool,
    version: u64,
    answers: Vec<Answer>,
    /// To do once the real files were looked at.
    after_look: Vec<Answer>,
    problems: Vec<(PathBuf, String)>,
    ctx: Option<Context>,
}

thread_local! {
    static DISK: RefCell<Disk> = RefCell::default();
}

fn with<R>(work: impl FnOnce(&mut Disk) -> R) -> R {
    DISK.with(|disk| work(&mut disk.borrow_mut()))
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// What went wrong, for the user.
fn words(error: &JsValue) -> String {
    let Some(error) = error.dyn_ref::<js_sys::Error>() else {
        return t!("disk.web.the_browser_did_not_say_why").to_owned();
    };
    match String::from(error.name()).as_str() {
        "NotAllowedError" | "SecurityError" => t!("disk.web.the_browser_did_not_allow_it").to_owned(),
        "NotFoundError" => t!("disk.web.it_is_no_longer_there").to_owned(),
        "NoModificationAllowedError" => t!("disk.web.something_else_is_using_this_file").to_owned(),
        "QuotaExceededError" => t!("disk.web.there_is_no_room_left").to_owned(),
        _ => String::from(error.message()),
    }
}

impl Disk {
    fn add(&mut self, entries: Vec<Entry>) {
        for entry in entries {
            let node = entry.file().map_or(Node::Folder, |file| Node::File(FileNode::of(file)));
            self.nodes.insert(entry.path().into(), node);
        }
    }

    /// The paths of something and of all that is in it.
    fn inside(&self, path: &Path) -> Vec<PathBuf> {
        self.nodes.range(path.to_owned()..).map(|(inner, _)| inner).take_while(|inner| inner.starts_with(path)).cloned().collect()
    }

    fn change(&mut self, change: Change) {
        self.changes.push_back(change);
        if !std::mem::replace(&mut self.working, true) {
            spawn_local(follow());
        }
    }

    fn wake_up(&self) {
        if let Some(ctx) = &self.ctx {
            ctx.request_repaint();
        }
    }
}

/// Does to the real files what was done to the list.
async fn follow() {
    while let Some(change) = with(|disk| {
        let next = disk.changes.pop_front();
        disk.working = next.is_some();
        next
    }) {
        let (path, done) = match change {
            Change::Look => {
                look_now().await;
                continue;
            }
            Change::Write { path, bytes, version } => {
                let written = js_write(&text(&path), js_sys::Uint8Array::from(&*bytes)).await;
                let written = written.map(|file| {
                    // From now on it need not be in the memory.
                    with(|disk| {
                        if let (Some(Node::File(node)), Ok(file)) = (disk.nodes.get_mut(&path), file.dyn_into::<web_sys::File>())
                            && node.version == version
                        {
                            *node = FileNode { version, ..FileNode::of(file) };
                        }
                    });
                });
                (path, written)
            }
            Change::MakeFolder(path) => {
                let done = js_make_folder(&text(&path)).await;
                (path, done)
            }
            Change::Remove(path) => {
                let done = js_remove(&text(&path)).await;
                (path, done)
            }
            Change::Move { from, to } => {
                let done = js_move(&text(&from), &text(&to)).await;
                // The entries are about the files that were there before.
                with(|disk| disk.changes.push_back(Change::Look));
                (from, done)
            }
        };
        with(|disk| {
            if let Err(error) = done {
                if path.starts_with(OWN) {
                    web_sys::console::warn_2(&format!("Could not change {}:", path.display()).into(), &error);
                } else {
                    disk.problems.push((path, words(&error)));
                }
                disk.changes.push_back(Change::Look);
            }
            disk.wake_up();
        });
    }
    with(|disk| disk.wake_up());
}

/// Makes the list again from what is there.
async fn look_now() {
    let version = with(|disk| disk.version);
    let seen: Vec<Seen> = js_look().await.map(list).unwrap_or_default();
    with(|disk| {
        if disk.version != version {
            // Something has changed here meanwhile, so that has to go first.
            disk.changes.push_back(Change::Look);
            return;
        }
        for place in seen {
            let (root, entries) = (PathBuf::from(place.root()), place.inside());
            for path in disk.inside(&root) {
                disk.nodes.remove(&path);
            }
            disk.add(entries);
        }
        let answers = std::mem::take(&mut disk.after_look);
        disk.answers.extend(answers);
        disk.wake_up();
    });
}

fn list<T: JsCast>(value: JsValue) -> Vec<T> {
    value.dyn_into::<js_sys::Array>().map(|list| list.iter().map(JsCast::unchecked_into).collect()).unwrap_or_default()
}

/// Takes in what was chosen.
fn take_places(places: JsValue) -> Vec<PathBuf> {
    let places: Vec<Place> = list(places);
    with(|disk| {
        places
            .into_iter()
            .map(|place| {
                disk.add(place.entries());
                place.place().into()
            })
            .collect()
    })
}

/// Makes everything ready. Has to be done before anything else is used.
pub async fn start() {
    let entries: Vec<Entry> = list(js_start().await);
    with(|disk| {
        disk.add(entries);
        // What was thrown away last time can't be brought back any more.
        let trash = trash_folder();
        if disk.nodes.contains_key(&trash) {
            for path in disk.inside(&trash) {
                disk.nodes.remove(&path);
            }
            disk.change(Change::Remove(trash));
        }
    });
}

/// Has files opened that are dropped on the page, and the window follow what happens.
pub fn use_window(ctx: &Context) {
    with(|disk| disk.ctx = Some(ctx.clone()));
    let tell = Closure::new(|places: JsValue| {
        let paths = take_places(places);
        answer(move |app| app.take_dropped(paths));
    });
    js_on_drop(&tell);
    // The page has only one window.
    tell.forget();
}

fn answer(then: impl FnOnce(&mut crate::App) + 'static) {
    with(|disk| {
        disk.answers.push(Box::new(then));
        disk.wake_up();
    });
}

/// What there is to do since the last time.
pub fn answers() -> Vec<Answer> {
    with(|disk| std::mem::take(&mut disk.answers))
}

/// The files that could not be changed since the last time, and why.
pub fn problems() -> Vec<(PathBuf, String)> {
    with(|disk| std::mem::take(&mut disk.problems))
}

/// Whether files are still being changed.
pub fn is_busy() -> bool {
    with(|disk| disk.working)
}

/// Has the browser ask before the page is closed.
pub fn set_unsaved(is: bool) {
    js_set_unsaved(is);
}

/// Has the user choose, and goes on with that unless it was cancelled.
pub fn choose(dialog: FileDialog, wanted: Wanted, then: impl FnOnce(&mut crate::App, Vec<PathBuf>) + 'static) {
    spawn_local(async move {
        let kind = match wanted {
            Wanted::File => "file",
            Wanted::Files => "files",
            Wanted::Folder => "folder",
            Wanted::Save => "save",
        };
        let filters = js_sys::Array::new();
        for (name, extensions) in &dialog.filters {
            let filter = js_sys::Object::new();
            let extensions: js_sys::Array = extensions.iter().map(|extension| JsValue::from(extension.as_str())).collect();
            let _ = js_sys::Reflect::set(&filter, &"name".into(), &name.as_str().into());
            let _ = js_sys::Reflect::set(&filter, &"extensions".into(), &extensions);
            filters.push(&filter);
        }
        let filters = js_sys::JSON::stringify(&filters).map(String::from).unwrap_or_default();
        let folder = dialog.folder.as_deref().map(text).unwrap_or_default();
        match js_choose(kind, &dialog.name, &folder, &filters).await {
            Ok(places) => {
                let paths = take_places(places);
                if !paths.is_empty() {
                    answer(move |app| then(app, paths));
                }
            }
            Err(error) => {
                let error = words(&error);
                answer(move |app| app.tell(t!("disk.web.the_browser_cant_show_its_window_for_files", error = error)));
            }
        }
    });
}

/// Makes files and folders from earlier visits usable again. The browser may ask the
/// user about that if it follows a click.
pub fn wake(paths: &[PathBuf], asks: bool, then: impl FnOnce(&mut crate::App) + 'static) {
    let paths: Vec<String> = paths.iter().map(|path| text(path)).collect();
    spawn_local(async move {
        if let Ok(places) = js_wake(paths, asks).await {
            take_places(places);
        }
        answer(then);
    });
}

/// Whether it is from an earlier visit and [`wake`] could make it usable.
pub fn is_sleeping(path: &Path) -> bool {
    js_is_sleeping(&text(path))
}

/// Forgets all from earlier visits but these.
pub fn keep_only(paths: &[PathBuf]) {
    let paths = paths.iter().map(|path| text(path)).collect();
    spawn_local(async move {
        let _ = js_keep_only(paths).await;
    });
}

/// Finds out what other programs have changed.
pub fn look(then: impl FnOnce(&mut crate::App) + 'static) {
    with(|disk| {
        disk.after_look.push(Box::new(then));
        if !disk.changes.iter().any(|change| matches!(change, Change::Look)) {
            disk.change(Change::Look);
        }
    });
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    fs::metadata(path).is_ok()
}

pub fn is_file(path: impl AsRef<Path>) -> bool {
    fs::metadata(path).is_ok_and(|about| about.is_file())
}

pub fn is_dir(path: impl AsRef<Path>) -> bool {
    fs::metadata(path).is_ok_and(|about| about.is_dir())
}

pub fn absolute(path: impl AsRef<Path>) -> PathBuf {
    fs::real(path.as_ref())
}

/// Pages have no number, but the time and some luck will do.
pub fn run_number() -> u32 {
    (js_sys::Math::random() * f64::from(u32::MAX)) as u32
}

/// `None` if the browser keeps nothing, as in some private windows.
pub fn storage_folder() -> Option<PathBuf> {
    is_dir(Path::new(OWN)).then(|| OWN.into())
}

pub fn temp_folder() -> PathBuf {
    Path::new(OWN).join("temporary")
}

/// Where files are after they were discarded, until the next visit.
pub fn trash_folder() -> PathBuf {
    Path::new(OWN).join("trash")
}
