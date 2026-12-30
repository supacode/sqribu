//! Backups of sprites with unsaved changes, for when the app or the computer
//! stops working.

use std::{
    collections::HashMap,
    path::PathBuf,
    time::Duration,
};

use eframe::egui::{Context, ScrollArea, Ui, vec2};
use serde::{Deserialize, Serialize};

use super::{App, Command, Dialog, dialog_buttons, enter_pressed, images, menu::Menu, outside::Known, projects::Project, theme};
use crate::disk;
use crate::widgets::{check_box, primary_button_sized};

mod store;
use store::{About, Backup, Found, Writer};
use web_time::SystemTime;

/// The part of the settings that is about this.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct BackupSettings {
    pub(super) on: bool,
    pub(super) minutes: usize,
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self { on: true, minutes: 2 }
    }
}

/// How many seconds more to wait for the end of an edit.
const PATIENCE: f64 = 30.0;

/// How far the backup of a sprite is.
struct Kept {
    /// What was last given to the writer, and whether that was without an edit
    /// that was still going on.
    given: Option<(u64, bool, About)>,
    /// When that was, or when the changes were first noticed.
    since: f64,
}

#[derive(Default)]
pub(super) struct Backups {
    pub(super) settings: BackupSettings,
    /// Only once there is a folder for them.
    writer: Option<Writer>,
    kept: HashMap<u64, Kept>,
    found: Found,
    /// Whether what was found is still to be offered.
    offer: bool,
    /// What was opened, until there is a new backup of it.
    opened: Vec<(u64, Backup)>,
    /// Whether the last one could not be written, which is only said once.
    failed: bool,
    notice: Option<String>,
}

/// What to do with the backups that were found.
pub(super) struct Recovery {
    /// Whether each one is ticked.
    chosen: Vec<bool>,
    /// Whether to make sure about discarding them.
    discards: bool,
}

/// How long ago something was, roughly.
fn ago(time: Option<SystemTime>) -> String {
    let minutes = time.and_then(|time| time.elapsed().ok()).unwrap_or_default().as_secs() / 60;
    let (count, one, many) = match minutes {
        0 => return t!("backups.just_now").into(),
        1..60 => (minutes, key!("backups.minute_ago"), key!("backups.minutes_ago")),
        60..1440 => (minutes / 60, key!("backups.hour_ago"), key!("backups.hours_ago")),
        _ => (minutes / 1440, key!("backups.day_ago"), key!("backups.days_ago")),
    };
    if count == 1 { t!(one).into() } else { t!(many, count = count) }
}

/// What fits into a line.
fn short(name: &str) -> String {
    let count = name.chars().count();
    if count <= 44 {
        return name.to_owned();
    }
    let (start, end) = (name.chars().take(28), name.chars().skip(count - 14));
    start.chain(['…']).chain(end).collect()
}

impl Backup {
    fn name(&self) -> String {
        let name = &self.about.name;
        if name.is_empty() { t!("backups.untitled_aseprite").into() } else { name.clone() }
    }
}

fn about(project: &Project) -> About {
    let known = project.known.as_ref().map(Known::contents);
    About { name: project.file_name(), file: project.path.clone().zip(known) }
}

impl App {
    /// Has backups go to a folder, and offers those that are left there. Without
    /// this there are none.
    pub fn use_backups(&mut self, folder: PathBuf) {
        self.backups.found = Found::look(&folder);
        self.backups.offer = !self.backups.found.backups.is_empty();
        let ctx = self.ctx.clone();
        self.backups.writer = Some(Writer::new(folder, move || ctx.request_repaint()));
    }

    /// Makes the backups that are due and removes those that are not needed.
    pub(super) fn follow_backups(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        if let Some(wait) = self.back_up(now) {
            ctx.request_repaint_after(Duration::from_secs_f64(wait.max(0.1)));
        }
        if self.dialog.is_none()
            && let Some(notice) = self.backups.notice.take()
        {
            self.message(notice);
        }
        if self.dialog.is_none() && std::mem::take(&mut self.backups.offer) {
            self.offer_recovery();
        }
    }

    /// Returns how many seconds it is until there is something to do.
    fn back_up(&mut self, now: f64) -> Option<f64> {
        let writer = self.backups.writer.as_ref()?;
        for (id, result) in writer.results() {
            match result {
                Ok(()) => {
                    self.backups.failed = false;
                    self.backups.forget_opened(|other| other == id);
                }
                Err(e) => {
                    // It is tried again next time.
                    if let Some(kept) = self.backups.kept.get_mut(&id) {
                        kept.given = None;
                    }
                    if !std::mem::replace(&mut self.backups.failed, true) {
                        self.backups.notice = Some(t!("backups.there_is_no_backup_of_your_unsaved", error = e));
                    }
                }
            }
        }

        let busy = self.drag.is_some().then(|| self.project.id());
        let interval = self.backups.settings.minutes.max(1) as f64 * 60.0;
        let on = self.backups.settings.on;
        let backups = &mut self.backups;
        let writer = backups.writer.as_ref()?;
        let projects = std::iter::once(&self.project).chain(&self.others);
        let unsaved: Vec<&Project> = projects.filter(|project| project.doc.is_modified()).collect();
        backups.kept.retain(|id, _| {
            let stays = on && unsaved.iter().any(|project| project.id() == *id);
            if !stays {
                writer.remove(*id);
            }
            stays
        });
        let mut next = None;
        for project in unsaved.iter().filter(|_| on) {
            let id = project.id();
            let kept = backups.kept.entry(id).or_insert(Kept { given: None, since: now });
            // What was just opened is only in the old backup.
            let opened = kept.given.is_none() && backups.opened.iter().any(|(other, _)| *other == id);
            let wait = if opened && !backups.failed { 0.0 } else { kept.since + interval - now };
            // Half of an edit is no good, and ending it is up to the user. If that
            // takes long, there is what was there before.
            let unsettled = busy == Some(id) || project.doc.is_unsettled();
            let current = (project.doc.revision(), unsettled, about(project));
            if kept.given.as_ref() == Some(&current) {
                continue;
            }
            let wait = if unsettled { wait + PATIENCE } else { wait };
            if wait <= 0.0 {
                // There may be nothing unsaved before the edit.
                if let Some(sprite) = project.doc.settled_sprite() {
                    writer.write(id, sprite, current.2.clone());
                }
                *kept = Kept { given: Some(current), since: now };
                continue;
            }
            next = Some(next.map_or(wait, |next: f64| next.min(wait)));
        }
        let open: Vec<u64> = unsaved.iter().map(|project| project.id()).collect();
        backups.forget_opened(|id| !open.contains(&id));
        next
    }

    /// Leaves none behind if the app ends on purpose.
    pub(super) fn end_backups(&mut self) {
        if self.quitting {
            if let Some(writer) = &self.backups.writer {
                writer.end();
            }
            self.backups.forget_opened(|_| true);
        }
        // Waits until everything is written.
        self.backups.writer = None;
    }

    /// An entry for the ones that were found, as long as there are some.
    pub(super) fn recovery_item(&self, menu: &mut Menu) {
        if self.can_recover() {
            self.item(menu, Command::RecoverWork);
        }
    }

    pub(super) fn can_recover(&self) -> bool {
        !self.backups.found.backups.is_empty()
    }

    pub(super) fn offer_recovery(&mut self) {
        let count = self.backups.found.backups.len();
        self.dialog = Some(Dialog::Recovery(Recovery { chosen: vec![true; count], discards: false }));
    }

    pub(super) fn recovery_dialog(&mut self, ui: &mut Ui, recovery: &mut Recovery) -> bool {
        let count = recovery.chosen.iter().filter(|on| **on).count();
        if recovery.discards {
            ui.heading(t!("backups.discard_unsaved_work"));
            ui.add_space(8.0);
            let what = if count == 1 { t!("backups.this_backup") } else { t!("backups.these_backups") };
            ui.label(t!("backups.what_will_be_deleted_for_good", what = what));
            ui.add_space(4.0);
            for (backup, _) in self.backups.found.backups.iter().zip(&recovery.chosen).filter(|(_, on)| **on).take(8) {
                ui.add(eframe::egui::Label::new(backup.name()).truncate());
            }
            if count > 8 {
                ui.label(t!("backups.and_count_more", count = count - 8));
            }
            ui.add_space(12.0);
            let (discard, cancel) = dialog_buttons(ui, t!("backups.discard"), false);
            recovery.discards = !cancel;
            if discard {
                self.discard_backups(&recovery.chosen);
                if self.can_recover() && self.dialog.is_none() {
                    self.offer_recovery();
                }
            }
            return discard;
        }
        let enter = enter_pressed(ui.ctx());
        ui.heading(t!("backups.recover_unsaved_work"));
        ui.add_space(8.0);
        ui.label(t!("backups.the_app_has_ended_before_these_sprites"));
        ui.add_space(8.0);
        let height = (ui.ctx().content_rect().height() - 320.0).clamp(80.0, 320.0);
        ScrollArea::vertical().max_height(height).show(ui, |ui| {
            for (backup, on) in self.backups.found.backups.iter().zip(&mut recovery.chosen) {
                let label = format!("{}, {}", short(&backup.name()), ago(backup.time));
                let response = check_box(ui, on, &label);
                if let Some((path, _)) = &backup.about.file {
                    response.on_hover_text(path.display().to_string());
                }
            }
        });
        ui.add_space(8.0);
        let muted = theme::colors().muted;
        ui.colored_label(muted, t!("backups.your_files_stay_as_they_are_until"));
        ui.add_space(12.0);
        let mut done = false;
        ui.horizontal(|ui| {
            let gap = 8.0;
            ui.spacing_mut().item_spacing.x = gap;
            let size = vec2((ui.available_width() - 2.0 * gap) / 3.0, 34.0);
            let discard = eframe::egui::Button::new(t!("backups.discard_2"));
            if ui.add_enabled_ui(count > 0, |ui| ui.add_sized(size, discard)).inner.clicked() {
                recovery.discards = true;
            }
            // They are offered again next time.
            done = ui.add_sized(size, eframe::egui::Button::new(t!("backups.not_now"))).clicked();
            let open = ui.add_enabled_ui(count > 0, |ui| primary_button_sized(ui, t!("backups.open"), size)).inner.clicked();
            if (open || enter) && !done && count > 0 {
                self.open_backups(&recovery.chosen);
                done = true;
            }
        });
        done
    }

    fn chosen_backups(&self, chosen: &[bool]) -> Vec<Backup> {
        let all = self.backups.found.backups.iter().zip(chosen);
        all.filter(|(_, on)| **on).map(|(backup, _)| backup.clone()).collect()
    }

    fn discard_backups(&mut self, chosen: &[bool]) {
        for backup in self.chosen_backups(chosen) {
            if let Err(e) = backup.remove(&mut self.backups.found) {
                self.fail(key!("could_not.delete"), &backup.path, &e.to_string());
            }
        }
    }

    fn open_backups(&mut self, chosen: &[bool]) {
        // The newest one is showing at the end.
        for backup in self.chosen_backups(chosen).into_iter().rev() {
            let read = disk::fs::read(&backup.path).map_err(|e| e.to_string());
            match read.and_then(|bytes| images::decode(&backup.path, &bytes)) {
                Ok((sprite, _)) => self.open_backup(backup, sprite),
                Err(e) => self.message(t!("backups.the_backup_of_name_is_damaged_it", name = backup.name(), path = backup.path.display(), error = e)),
            }
        }
    }

    fn open_backup(&mut self, backup: Backup, sprite: sprite_core::Sprite) {
        let name = backup.name();
        let file = backup.about.file.clone().filter(|(path, _)| disk::is_file(path));
        let tab = file.as_ref().and_then(|(path, _)| self.tab_of(path));
        let untouched = |tab: &usize| {
            let project = self.project_at(*tab);
            !project.doc.is_modified() && project.path.is_some()
        };
        match (file, tab.filter(untouched), tab) {
            // The tabs of last time may be there again.
            (Some((_, contents)), Some(tab), _) => {
                self.select_project(tab);
                self.leave_project();
                self.project.forget_places();
                self.project.doc.replace_sprite(sprite);
                self.project.known = Some(Known::with_contents(contents));
                self.keep_open();
            }
            (Some((path, contents)), _, None) => {
                self.recent.add_file(&path);
                self.add_project(sprite, Some(path), None);
                self.project.known = Some(Known::with_contents(contents));
            }
            // There is no file, or it is not free.
            _ => {
                let free = !self.is_name_taken(&name);
                self.add_project(sprite, None, Some(if free { name } else { super::copy_name(&PathBuf::from(name)) }));
            }
        }
        self.project.doc.mark_unsaved();
        // The file may have changed since.
        self.looked_outside = None;
        let found = &mut self.backups.found.backups;
        found.retain(|other| other.path != backup.path);
        self.backups.opened.push((self.project.id(), backup));
    }
}

impl Backups {
    /// Deletes what sprites were opened from, now that it is not needed.
    fn forget_opened(&mut self, which: impl Fn(u64) -> bool) {
        for (_, backup) in self.opened.extract_if(.., |(id, _)| which(*id)) {
            // It is offered once more if it cannot be deleted.
            let _ = backup.remove(&mut self.found);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::tests::Place;

    const RED: sprite_core::Color = [255, 0, 0, 255];

    fn started(place: &Place) -> App {
        let mut app = App::new(&Context::default());
        app.use_backups(place.0.join("backups"));
        app
    }

    /// The names of the backups that a start would find. That takes them, so it
    /// is only for the end of a run.
    fn left(place: &Place) -> Vec<String> {
        Found::look(&place.0.join("backups")).backups.iter().map(Backup::name).collect()
    }

    fn wait(app: &App) {
        let result = app.backups.writer.as_ref().unwrap().wait();
        assert!(result.1.is_ok(), "{result:?}");
    }

    fn draw(app: &mut App, x: i32) {
        app.project.doc.stamp(x, 0, 1, RED);
        app.project.doc.commit();
    }

    fn drawn(app: &App) -> usize {
        app.project.doc.sprite().flatten(0).pixels().iter().filter(|pixel| **pixel == RED).count()
    }

    /// Opens everything that is offered.
    fn recover(app: &mut App) {
        app.dialog = None;
        app.open_backups(&vec![true; app.backups.found.backups.len()]);
    }

    #[test]
    fn work_comes_back_after_a_crash() {
        let place = Place::new("crash");
        let file = place.0.join("own.aseprite");
        std::fs::write(&file, sprite_core::encode_aseprite(&sprite_core::Sprite::new(8, 8))).unwrap();
        let mut app = started(&place);
        assert_eq!(app.back_up(0.0), None);
        app.open(file.clone());
        draw(&mut app, 0);
        // Not before the time has come, and once for each state.
        assert_eq!(app.back_up(10.0), Some(120.0));
        assert_eq!(app.back_up(100.0), Some(30.0));
        app.back_up(131.0);
        wait(&app);
        assert_eq!(app.back_up(500.0), None);
        draw(&mut app, 1);
        app.back_up(501.0);
        wait(&app);
        app.add_project(sprite_core::Sprite::new(4, 4), None, None);
        app.project.doc.add_layer();
        app.back_up(502.0);
        app.back_up(700.0);
        wait(&app);
        // As it is while the app is still there.
        assert!(left(&place).is_empty());
        drop(app);

        let mut app = started(&place);
        assert!(app.backups.offer && app.can_recover());
        // Another copy that starts now does not get them.
        assert!(!started(&place).can_recover());
        recover(&mut app);
        assert_eq!(app.project_count(), 2);
        let own = app.tab_of(&file).unwrap();
        app.select_project(own);
        assert!(drawn(&app) == 2 && app.project.doc.is_modified() && app.project.known.is_some());
        app.looked_outside = None;
        app.look_outside(false);
        assert!(app.dialog.is_none());
        app.select_project(1 - own);
        assert!(app.project.path.is_none() && app.project.doc.sprite().layers().len() == 2);

        // They are backed up right away, and only then the old ones go.
        assert_eq!(app.backups.opened.len(), 2);
        app.back_up(0.0);
        let results = [0, 1].map(|_| app.backups.writer.as_ref().unwrap().wait().0);
        for id in results {
            app.backups.forget_opened(|other| other == id);
        }
        assert_eq!(std::fs::read_dir(place.0.join("backups")).unwrap().count(), 1);
        drop(app);
        assert_eq!(left(&place).len(), 2);
    }

    #[test]
    fn half_an_edit_is_not_backed_up() {
        let place = Place::new("half");
        let mut app = started(&place);
        draw(&mut app, 0);
        app.back_up(0.0);
        // It is time, but the stroke goes on. When it ends there is a backup.
        app.project.doc.stamp(1, 0, 1, RED);
        assert_eq!(app.back_up(121.0), Some(29.0));
        assert!(app.project.doc.is_unsettled() && app.backups.kept.values().all(|kept| kept.given.is_none()));
        app.project.doc.commit();
        app.back_up(122.0);
        wait(&app);
        // This one takes long, so there is what was before it. It is not cut in two.
        app.project.doc.stamp(2, 0, 1, RED);
        app.back_up(400.0);
        wait(&app);
        app.project.doc.stamp(3, 0, 1, RED);
        assert_eq!(app.project.doc.step_count(), 2);
        drop(app);
        let mut app = started(&place);
        recover(&mut app);
        assert_eq!(drawn(&app), 2);
        drop(app);

        // After the end there is all of it.
        let mut app = started(&place);
        draw(&mut app, 0);
        app.back_up(0.0);
        app.project.doc.stamp(1, 0, 1, RED);
        app.back_up(400.0);
        wait(&app);
        app.project.doc.commit();
        assert_eq!(app.back_up(401.0), Some(119.0));
        app.back_up(520.0);
        wait(&app);
        drop(app);
        let mut app = started(&place);
        app.open_backups(&vec![true; app.backups.found.backups.len()]);
        assert_eq!(drawn(&app), 2);
    }

    #[test]
    fn nothing_is_left_of_what_was_saved_or_closed() {
        let place = Place::new("closed");
        let mut app = started(&place);
        let file = place.0.join("a.aseprite");
        std::fs::write(&file, sprite_core::encode_aseprite(&sprite_core::Sprite::new(8, 8))).unwrap();
        app.open(file.clone());
        let mut time = 0.0;
        let mut backed_up = |app: &mut App| {
            app.back_up(time);
            app.back_up(time + 130.0);
            wait(app);
            time += 200.0;
        };
        draw(&mut app, 0);
        backed_up(&mut app);
        assert!(app.save(Some(file)));
        app.back_up(1000.0);
        draw(&mut app, 1);
        backed_up(&mut app);
        // Undoing gets to what the file has.
        app.project.doc.undo();
        app.back_up(1000.0);
        draw(&mut app, 2);
        backed_up(&mut app);
        app.close_project();
        app.back_up(1000.0);
        assert!(app.backups.kept.is_empty());
        drop(app);
        assert!(left(&place).is_empty());

        // Quitting without saving is on purpose as well.
        let mut app = started(&place);
        draw(&mut app, 0);
        backed_up(&mut app);
        app.quitting = true;
        app.end_backups();
        assert!(left(&place).is_empty());

        // And so is not wanting any.
        let mut app = started(&place);
        draw(&mut app, 0);
        backed_up(&mut app);
        app.backups.settings.on = false;
        assert_eq!(app.back_up(5000.0), None);
        drop(app);
        assert!(left(&place).is_empty());
    }

    #[test]
    fn files_that_have_changed_or_gone() {
        let place = Place::new("gone");
        let bytes = |size| sprite_core::encode_aseprite(&sprite_core::Sprite::new(size, size));
        let files = ["gone", "changed", "tab"].map(|name| place.0.join(format!("{name}.aseprite")));
        let mut app = started(&place);
        for file in &files {
            std::fs::write(file, bytes(8)).unwrap();
            app.open(file.clone());
            draw(&mut app, 0);
        }
        app.back_up(0.0);
        app.back_up(200.0);
        (0..3).for_each(|_| wait(&app));
        drop(app);
        std::fs::remove_file(&files[0]).unwrap();
        std::fs::write(&files[1], bytes(9)).unwrap();

        let mut app = started(&place);
        app.open(files[2].clone());
        recover(&mut app);
        assert_eq!(app.project_count(), 3);
        // It takes the tab that is there, where undoing leads to the file.
        app.select_project(app.tab_of(&files[2]).unwrap());
        assert!(drawn(&app) == 1 && app.project.doc.is_modified());
        app.project.doc.undo();
        assert_eq!(drawn(&app), 0);
        // Saving over what others have written is asked about.
        app.select_project(app.tab_of(&files[1]).unwrap());
        assert!(!app.save_own(None));
        assert!(matches!(app.dialog.take(), Some(Dialog::Outside(_))));
        assert_eq!(app.tab_of(&files[0]), None);
        let mut names = (0..3).map(|tab| app.project_at(tab).file_name());
        assert!(names.any(|name| name == "gone.aseprite"));
    }

    #[test]
    fn damaged_backups_are_kept_until_they_are_discarded() {
        let place = Place::new("damaged");
        let mut app = started(&place);
        draw(&mut app, 0);
        app.back_up(0.0);
        app.back_up(200.0);
        wait(&app);
        drop(app);
        let run = std::fs::read_dir(place.0.join("backups")).unwrap().next().unwrap().unwrap().path();
        let good = std::fs::read(run.join("0.aseprite")).unwrap();
        std::fs::write(run.join("7.aseprite"), &good[..good.len() / 2]).unwrap();
        std::fs::write(run.join("7.txt"), [0xff, 0xfe, b'\n']).unwrap();
        std::fs::write(run.join("8.aseprite"), "").unwrap();

        let mut app = started(&place);
        assert_eq!(app.backups.found.backups.len(), 3);
        recover(&mut app);
        assert!(matches!(&app.dialog, Some(Dialog::Message(text)) if text.contains("damaged")));
        assert!(drawn(&app) == 1 && app.backups.found.backups.len() == 2);
        // The good one goes when it is closed, and leaves the others.
        app.close_project();
        app.back_up(0.0);
        assert!(!run.join("0.aseprite").exists() && run.join("7.txt").exists());
        drop(app);

        let mut app = started(&place);
        app.discard_backups(&[true, true]);
        assert!(!app.can_recover() && !run.exists());
    }

    #[test]
    fn trouble_is_mentioned_once() {
        let place = Place::new("trouble");
        std::fs::write(place.0.join("backups"), "").unwrap();
        let mut app = started(&place);
        draw(&mut app, 0);
        app.back_up(0.0);
        let mut notices = 0;
        for minutes in 1..400 {
            app.back_up(f64::from(minutes) * 60.0);
            std::thread::sleep(Duration::from_millis(1));
            notices += usize::from(app.backups.notice.take().is_some());
        }
        assert_eq!(notices, 1);
        // Drawing goes on, and so do backups once they can.
        std::fs::remove_file(place.0.join("backups")).unwrap();
        for minutes in 400..800 {
            app.back_up(f64::from(minutes) * 60.0);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!app.backups.failed);
        drop(app);
        assert_eq!(left(&place).len(), 1);
    }

    #[test]
    fn times_and_names() {
        let before = |seconds| Some(SystemTime::now() - Duration::from_secs(seconds));
        let all = [None, before(59), before(61), before(7300), before(200_000)].map(ago);
        assert_eq!(all, ["just now", "just now", "1 minute ago", "2 hours ago", "2 days ago"]);
        assert_eq!(short("walk.aseprite"), "walk.aseprite");
        assert_eq!(short(&"é".repeat(99)).chars().count(), 43);
    }
}
