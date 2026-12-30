//! Long work in the background, one after the other, and how far it is.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::mpsc,
    time::Duration,
};

use eframe::egui::{Align, Context, Label, Layout, RichText, Sense, Ui, WidgetInfo, accesskit::Role, vec2};
use egui_phosphor::regular as icon;
use sprite_core::Progress;

use super::{App, Dialog, Pending, status::FONT_SIZE, theme};
use crate::{background, widgets::{icon_button, primary_button}};

/// What takes no longer than going through this many pixels is done right away.
const SMALL: u64 = 1 << 24;
/// Files with more bytes than this are opened in the background.
pub(super) const LARGE_FILE: u64 = 1 << 20;
/// What reading a file is called, to open it or only for a look at it.
pub(super) const OPENING: &str = key!("work.opening");
pub(super) const READING: &str = key!("work.reading");
pub(super) const EXPORTING: &str = key!("work.exporting");
/// The room for it in the line at the bottom.
pub(super) const WIDTH: f32 = 300.0;
const BAR_WIDTH: f32 = 72.0;
const BAR_HEIGHT: f32 = 6.0;

/// What there is to do in the window once the work is done, or was stopped.
pub(super) type Finish = Box<dyn FnOnce(&mut App) + Send>;
type Run = Box<dyn FnOnce(&Progress) -> Finish + Send>;

/// Something that could take long. It only has what it needs itself, so the
/// sprite can change meanwhile.
pub(super) struct Task {
    /// Such as "Exporting".
    pub(super) doing: &'static str,
    /// The file or folder that it is about.
    pub(super) place: PathBuf,
    /// About how many pixels it goes through.
    pub(super) size: u64,
    pub(super) run: Run,
}

struct Running {
    doing: &'static str,
    place: PathBuf,
    progress: Progress,
    finish: mpsc::Receiver<Finish>,
    thread: background::Work,
}

#[derive(Default)]
pub(super) struct Works {
    running: Option<Running>,
    waiting: VecDeque<Task>,
    /// Waits until nothing is in the way in the window.
    finished: Vec<Finish>,
}

fn title(doing: &'static str, place: &std::path::Path) -> String {
    t!(doing, file = place.file_name().unwrap_or(place.as_os_str()).to_string_lossy())
}

impl Works {
    pub(super) fn is_busy(&self) -> bool {
        self.running.is_some() || !self.waiting.is_empty() || !self.finished.is_empty()
    }

    /// Whether the line at the bottom has something to show.
    pub(super) fn is_running(&self) -> bool {
        self.running.is_some()
    }

    fn has(&self, task: &Task) -> bool {
        let same = |doing: &str, place: &PathBuf| doing == task.doing && *place == task.place;
        self.running.as_ref().is_some_and(|running| !running.progress.is_stopped() && same(running.doing, &running.place))
            || self.waiting.iter().any(|other| same(other.doing, &other.place))
    }

    fn stop(&self) {
        if let Some(running) = &self.running {
            running.progress.stop();
        }
    }

    /// Forgets files that were only to be looked at.
    pub(super) fn stop_reading(&mut self) {
        self.waiting.retain(|task| task.doing != READING);
        if self.running.as_ref().is_some_and(|running| running.doing == READING) {
            self.stop();
        }
    }

    fn stop_all(&mut self) {
        self.waiting.clear();
        self.stop();
    }

    /// Stops everything and waits for that, so that no parts of files are left.
    pub(super) fn end(&mut self) {
        self.stop_all();
        if let Some(running) = self.running.take() {
            running.thread.join();
        }
    }
}

impl App {
    /// Does something right away if that is quick, or else in the background.
    pub(super) fn work(&mut self, task: Task) {
        if task.size <= SMALL && !self.works.is_busy() {
            (task.run)(&Progress::default())(self);
            return;
        }
        // Clicking a file again does not read it twice.
        if matches!(task.doing, OPENING | READING) && self.works.has(&task) {
            return;
        }
        self.works.waiting.push_back(task);
        self.start_work();
    }

    fn start_work(&mut self) {
        if self.works.running.is_some() {
            return;
        }
        let Some(Task { doing, place, run, .. }) = self.works.waiting.pop_front() else {
            return;
        };
        let (sender, finish) = mpsc::channel();
        let (progress, ctx) = (Progress::default(), self.ctx.clone());
        let watched = progress.clone();
        let (matching, rough) = self.conversion.matching();
        let thread = background::start(move || {
            // Only set for the thread of the window.
            sprite_core::match_colors_by(matching, rough);
            let finish = watched.watch(|| run(&watched));
            // Nobody waits for it if the app has ended.
            let _ = sender.send(finish);
            ctx.request_repaint();
        });
        self.works.running = Some(Running { doing, place, progress, finish, thread });
    }

    /// Takes in what is done, unless something is just being dragged or a dialog
    /// is open.
    pub(super) fn follow_work(&mut self, ctx: &Context) {
        if let Some(running) = &self.works.running {
            let finish = match running.finish.try_recv() {
                Ok(finish) => Some(finish),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let title = title(running.doing, &running.place);
                    Some(Box::new(move |app: &mut Self| app.message(t!("work.title_did_not_work", title = title))) as Finish)
                }
            };
            if let Some(finish) = finish {
                self.works.finished.push(finish);
                self.works.running = None;
                self.start_work();
            }
        }
        if self.works.running.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let is_free = self.dialog.is_none() || matches!(self.dialog, Some(Dialog::Working));
        if is_free && self.drag.is_none() && !ctx.input(|i| i.pointer.any_down()) {
            for finish in std::mem::take(&mut self.works.finished) {
                finish(self);
            }
        }
    }

    /// How far it is, and a button to stop it. For a line that goes from right to
    /// left.
    pub(super) fn work_status(&mut self, ui: &mut Ui) {
        let Some(running) = &self.works.running else {
            return;
        };
        let stopping = running.progress.is_stopped();
        let done = running.progress.done();
        let title = title(running.doing, &running.place);
        let mut text = if stopping { t!("work.stopping").to_owned() } else { title.clone() };
        if let Some(done) = done.filter(|_| !stopping) {
            text += &format!(", {:.0} %", (done * 100.0).floor());
        }
        let more = match self.works.waiting.len() {
            0 => String::new(),
            count => t!("work.count_more_after_that", count = count),
        };
        ui.allocate_ui_with_layout(vec2(WIDTH, ui.available_height()), Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(8.0);
            if icon_button(ui, icon::X, t!("work.stop"), t!("work.stop_this_work"), !stopping).clicked() {
                self.works.stop();
            }
            ui.add_space(4.0);
            progress_bar(ui, BAR_WIDTH, done);
            ui.add_space(4.0);
            let text = RichText::new(text).size(FONT_SIZE).color(theme::colors().muted);
            ui.add(Label::new(text).truncate()).on_hover_text(title + &more);
        });
    }

    /// Asks whether to wait before quitting. Nothing else is left to do then.
    pub(super) fn working_dialog(&mut self, ui: &mut Ui) -> bool {
        if !self.works.is_busy() {
            self.proceed(Pending::Quit { from: self.project_count() }, ui.ctx());
            return true;
        }
        ui.heading(t!("work.quit_when_this_is_done"));
        ui.add_space(8.0);
        if let Some(running) = &self.works.running {
            ui.label(title(running.doing, &running.place));
            ui.add_space(4.0);
            progress_bar(ui, ui.available_width(), running.progress.done());
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if primary_button(ui, t!("work.stop_and_quit")).clicked() {
                self.works.end();
                self.works.finished.clear();
                self.proceed(Pending::Quit { from: self.project_count() }, ui.ctx());
                return true;
            }
            ui.button(t!("common.cancel")).clicked()
        })
        .inner
    }
}

/// Empty as long as nothing is known.
fn progress_bar(ui: &mut Ui, width: f32, done: Option<f32>) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, BAR_HEIGHT), Sense::hover());
    let done = done.unwrap_or(0.0).clamp(0.0, 1.0);
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ProgressIndicator, true, t!("work.progress"));
        info.value = Some(f64::from(done));
        info
    });
    ui.painter().rect_filled(rect, BAR_HEIGHT / 2.0, theme::colors().edge);
    let filled = rect.with_max_x(rect.left() + rect.width() * done);
    ui.painter().rect_filled(filled, BAR_HEIGHT / 2.0, theme::colors().accent);
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc::Sender, thread};

    use super::*;

    /// Something that waits until it is told to end, and then names the sprite.
    fn waiting(place: &str) -> (Sender<()>, Task) {
        let (go, wait) = mpsc::channel();
        let (place, name) = (PathBuf::from(place), place.to_owned());
        let run = move |progress: &Progress| -> Finish {
            let _ = wait.recv();
            let stopped = progress.is_stopped();
            Box::new(move |app| app.project.name += if stopped { "stopped " } else { &name })
        };
        (go, Task { doing: OPENING, place, size: u64::MAX, run: Box::new(run) })
    }

    fn follow_until(app: &mut App, done: impl Fn(&App) -> bool) {
        for _ in 0..2000 {
            app.follow_work(&app.ctx.clone());
            if done(app) {
                return;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the work does not end");
    }

    #[test]
    fn long_work_waits_its_turn() {
        let mut app = App::new(&Context::default());
        app.project.name.clear();
        let small = |app: &mut App| {
            let run: Run = Box::new(|_| Box::new(|app: &mut App| app.project.name += "small "));
            app.work(Task { doing: EXPORTING, place: PathBuf::from("s"), size: 1, run });
        };
        // Done at once, unless it would come before something else.
        small(&mut app);
        assert_eq!((app.project.name.as_str(), app.works.is_busy()), ("small ", false));
        let (first, task) = waiting("a ");
        app.work(task);
        small(&mut app);
        // Already on its way.
        app.work(waiting("a ").1);
        let (last, task) = waiting("b ");
        app.work(task);
        assert_eq!(app.works.waiting.len(), 2);
        // Nothing changes under a dialog.
        app.dialog = Some(Dialog::Message("wait".into()));
        first.send(()).unwrap();
        follow_until(&mut app, |app| app.works.finished.len() == 2);
        assert_eq!(app.project.name, "small ");
        app.dialog = None;
        app.works.stop();
        last.send(()).unwrap();
        follow_until(&mut app, |app| !app.works.is_busy());
        assert_eq!(app.project.name, "small a small stopped ");
    }

    #[test]
    fn work_that_breaks_and_quitting() {
        let mut app = App::new(&Context::default());
        let run: Run = Box::new(|_| panic!("on purpose"));
        app.work(Task { doing: EXPORTING, place: PathBuf::from("x/a.gif"), size: u64::MAX, run });
        follow_until(&mut app, |app| !app.works.is_busy());
        assert!(matches!(&app.dialog, Some(Dialog::Message(text)) if text == "Exporting a.gif did not work."));

        // It asks before quitting, and leaves nothing running.
        app.dialog = None;
        let (go, task) = waiting("a");
        app.work(task);
        app.work(waiting("b").1);
        app.proceed(Pending::Quit { from: 0 }, &app.ctx.clone());
        assert!(matches!(app.dialog, Some(Dialog::Working)) && !app.quitting);
        go.send(()).unwrap();
        app.works.end();
        assert!(!app.works.is_busy());
        app.proceed(Pending::Quit { from: 0 }, &app.ctx.clone());
        assert!(app.quitting);
    }

    #[test]
    fn large_files_open_in_the_background() {
        let folder = std::env::temp_dir().join(format!("sprite-large-files-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("large.aseprite");
        // What comes after the frames does not matter.
        let mut bytes = sprite_core::encode_aseprite(&sprite_core::Sprite::new(9, 9));
        bytes.resize(LARGE_FILE as usize + 1, 0);
        std::fs::write(&file, &bytes).unwrap();
        let mut app = App::new(&Context::default());
        app.open_later(file.clone(), false);
        assert!(app.works.is_busy() && app.project.path.is_none());
        follow_until(&mut app, |app| !app.works.is_busy());
        assert_eq!((app.project.path.as_ref(), app.project.doc.sprite().width()), (Some(&file), 9));
        // It is there now.
        app.open_later(file, false);
        assert!(!app.works.is_busy() && app.project_count() == 1);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
