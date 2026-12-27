//! Downloads, installs and updates.

use super::dialogs::Dialog;
use super::tasks::Lane;
use super::widgets::{plural, size_text};
use super::{App, restart_note};
use crate::gamebanana::{ModCard, ModFile, PageId, Stop};
use crate::library::{Edit, Library, Place, Placed};
use crate::share::Entry;
use crate::service::{Installed, Package, Update, UpdateReport, card_of};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Waiting,
    Downloading,
    /// The user chooses the files.
    Choosing,
    Installing,
}

pub struct Job {
    pub id: u64,
    name: String,
    pub file_id: u64,
    /// The name or the note of the file, to tell add-ons of one page apart.
    label: String,
    /// Where the files go in the list.
    to: Place,
    /// Show the options again, also when the last choice is known.
    ask: bool,
    /// From an imported list: which files to install.
    entry: Option<Entry>,
    done: u64,
    total: u64,
    stage: Stage,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    pub fn replaces(&self, id: &str) -> bool {
        matches!(&self.to, Place::Replace(old) if old == id)
    }

    pub fn active(&self) -> bool {
        self.stage != Stage::Waiting
    }

    pub fn installs(&self) -> bool {
        self.stage == Stage::Installing
    }

    pub fn waits_for_user(&self) -> bool {
        self.stage == Stage::Choosing
    }

    pub fn can_cancel(&self) -> bool {
        matches!(self.stage, Stage::Waiting | Stage::Downloading)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    /// The text for the bottom of the window, and how much is done.
    pub fn describe(&self, others: usize) -> (String, Option<Option<f32>>) {
        let more = if others > 0 { format!(". {} waiting", plural(others, "more download")) } else { String::new() };
        let part = (self.total > 0).then(|| self.done as f32 / self.total as f32);
        match self.stage {
            Stage::Downloading if self.total > 0 => (format!("Downloading {}, {} of {}{more}", self.name, size_text(self.done), size_text(self.total)), Some(part)),
            Stage::Waiting | Stage::Downloading => (format!("Starting the download of {}{more}", self.name), Some(None)),
            Stage::Choosing => (format!("Choose the files of {}", self.name), None),
            Stage::Installing => (format!("Installing {}{more}", self.name), Some(None)),
        }
    }
}

/// One click on "Update mods".
pub struct Batch {
    jobs: Vec<u64>,
    ok: usize,
    report: UpdateReport,
}

/// A list of mods that the app installs now.
pub struct Import {
    list: Vec<Entry>,
    others_off: bool,
    /// Pages that are read, and how many there are. None when the downloads started.
    pub reading: Option<(usize, usize)>,
    stop: Arc<AtomicBool>,
    jobs: Vec<u64>,
    ok: usize,
    failed: Vec<Failed>,
}

#[derive(Clone)]
pub struct Failed {
    pub name: String,
    pub why: String,
    pub page: PageId,
}

impl App {
    pub fn is_downloading(&self, file_id: u64) -> bool {
        file_id > 0 && self.jobs.iter().any(|j| j.file_id == file_id)
    }

    fn job(&mut self, id: u64) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| j.id == id)
    }

    /// Stop all downloads.
    pub fn cancel_jobs(&mut self) {
        if let Some(i) = &mut self.import {
            i.others_off = false; // a part of a list must not turn off the other mods
            i.stop.store(true, Ordering::Relaxed);
        }
        for job in &self.jobs {
            job.cancel();
        }
        // A job that waits for its turn or for the user can leave the list at once.
        let waiting: Vec<u64> = self.jobs.iter().filter(|j| matches!(j.stage, Stage::Waiting | Stage::Choosing)).map(|j| j.id).collect();
        for id in waiting {
            self.end_job(id);
        }
    }

    /// The user clicked "Install" on a file.
    pub fn install(&mut self, card: ModCard, file: ModFile) {
        if self.snap.game_dir.is_none() {
            return self.say_problem("Choose the Deadlock folder first.");
        }
        if self.is_downloading(file.id) {
            return;
        }
        let have: Vec<_> = self.snap.by_page(card.page).collect();
        let same = have.iter().find(|m| m.file_id == file.id).map(|m| m.id.clone());
        if let Some(same) = same {
            self.start_job(card, file, Place::Replace(same), true);
        } else if have.is_empty() {
            self.start_job(card, file, Place::End, true);
        } else {
            let dialog = Dialog::already_have(&self.snap, card, file);
            // A link from the browser can arrive while another question is open.
            self.ask_later(dialog);
        }
    }

    pub fn start_job(&mut self, card: ModCard, file: ModFile, to: Place, ask: bool) -> u64 {
        self.next_job += 1;
        let id = self.next_job;
        let cancelled = Arc::new(AtomicBool::new(false));
        self.jobs.push(Job { id, name: card.name.clone(), label: file.label().to_owned(), file_id: file.id, to, ask, entry: None, done: 0, total: 0, stage: Stage::Waiting, cancelled: cancelled.clone() });
        self.message = None;
        let (core, post) = (self.core.clone(), self.tasks.post());
        self.tasks.run(
            Lane::Download,
            move || {
                if cancelled.load(Ordering::Relaxed) {
                    return Err(Stop::Cancelled);
                }
                let last = std::cell::Cell::new(None::<Instant>);
                let progress = |done: u64, total: u64| {
                    if done >= total || last.get().is_none_or(|t| t.elapsed() > Duration::from_millis(80)) {
                        last.set(Some(Instant::now()));
                        post.send(move |app| {
                            if let Some(job) = app.job(id) {
                                (job.done, job.total, job.stage) = (done, total, Stage::Downloading);
                            }
                        });
                    }
                };
                core.fetch(card, file, &progress, &cancelled)
            },
            move |app, result| match result {
                Ok(package) => app.fetched(id, package),
                Err(Stop::Cancelled) => app.end_job(id),
                Err(Stop::Failed(e)) => app.job_failed(id, &e.0),
            },
        );
        id
    }

    fn fetched(&mut self, id: u64, package: Package) {
        let snap = self.snap.clone();
        let Some(job) = self.job(id) else { return };
        if job.cancelled.load(Ordering::Relaxed) {
            return self.end_job(id);
        }
        let listed = job.entry.as_ref().and_then(|e| e.choose(&package.sets));
        let old = if let Place::Replace(id) = &job.to { snap.find(id) } else { None };
        let last = listed.or_else(|| package.known_choice(old));
        match last {
            Some(chosen) if package.sets.len() == 1 || !job.ask => self.finish_install(id, package, chosen),
            last => {
                job.stage = Stage::Choosing;
                let on = last.unwrap_or_else(|| package.suggestion());
                let dialog = Dialog::choose_vpks(id, package, &on);
                self.ask_later(dialog);
            }
        }
    }

    pub fn finish_install(&mut self, id: u64, package: Package, chosen: Vec<usize>) {
        let core = self.core.clone();
        let Some(job) = self.job(id) else { return };
        job.stage = Stage::Installing;
        let to = job.to.clone();
        self.tasks.run(
            Lane::Download,
            move || core.install(&package, &chosen, &to),
            move |app, result| match result {
                Ok(done) => app.installed_job(id, done),
                Err(e) => app.job_failed(id, &e.0),
            },
        );
    }

    fn installed_job(&mut self, id: u64, done: Installed) {
        let Some(job) = self.job(id) else { return };
        let (to, label) = (job.to.clone(), job.label.clone());
        if let Place::Replace(old) = &to {
            self.updates.remove(old);
            if let Some(path) = self.snap.find(old).and_then(crate::library::thumb_path) {
                self.images.forget(&super::images::Source::File(path));
            }
        }
        let mut in_batch = self.batch.as_mut().filter(|b| b.jobs.contains(&id)).map(|b| b.ok += 1).is_some();
        in_batch |= self.import.as_mut().filter(|i| i.jobs.contains(&id)).map(|i| i.ok += 1).is_some();
        self.end_job(id);
        if !in_batch {
            let main = if let Place::Under(id) = &to { self.snap.find(id) } else { None };
            let text = match (main, &to) {
                (Some(main), _) => format!("{} is an add-on of {} now.", if done.name == main.name { &label } else { &done.name }, main.name),
                (_, Place::Replace(_)) => format!("{} is updated.", done.name),
                _ => format!("{} is installed and on.", done.name),
            };
            let off = if done.turned_off.is_empty() { String::new() } else { format!(" The app turned off {}.", done.turned_off.join(", ")) };
            self.files_work(|_| Ok(restart_note()), move |app, note| app.say(&format!("{text}{off}{}", note.unwrap_or_default())));
        }
    }

    fn job_failed(&mut self, id: u64, why: &str) {
        let Some(job) = self.job(id) else { return };
        let (name, page) = (job.name.clone(), job.entry.as_ref().map(|e| e.page));
        match (page, self.import.as_mut().filter(|i| i.jobs.contains(&id))) {
            (Some(page), Some(i)) => i.failed.push(Failed { name, why: why.into(), page }),
            _ => self.say_problem(&format!("{name}: {why}")),
        }
        self.end_job(id);
    }

    pub fn end_job(&mut self, id: u64) {
        self.jobs.retain(|j| j.id != id);
        if let Some(b) = &mut self.batch {
            b.jobs.retain(|j| *j != id);
        }
        if let Some(i) = &mut self.import {
            i.jobs.retain(|j| *j != id);
        }
        // Read the new state, then finish the batch or the list if this was its last job.
        self.files_work(|_| Ok(()), |app, _| {
            app.finish_batch();
            app.finish_import();
        });
    }

    pub fn add_path(&mut self, path: PathBuf) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
            return self.open_list(path);
        }
        if self.snap.game_dir.is_none() {
            return self.say_problem("Choose the Deadlock folder first.");
        }
        self.next_job += 1;
        let id = self.next_job;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.jobs.push(Job { id, label: name.clone(), name, file_id: 0, to: Place::End, ask: true, entry: None, done: 0, total: 0, stage: Stage::Installing, cancelled: Arc::default() });
        let core = self.core.clone();
        self.tasks.run(Lane::Download, move || core.open_local(&path), move |app, result| match result {
            Ok(package) => app.fetched(id, package),
            Err(e) => app.job_failed(id, &e.0),
        });
    }

    /// Download the files of a mod again.
    pub fn reinstall(&mut self, id: &str) {
        let Some(m) = self.snap.find(id) else { return };
        let Some(page) = m.page() else { return };
        let (file_id, id) = (m.file_id, m.id.clone());
        let core = self.core.clone();
        self.tasks.run(Lane::Net, move || core.gb.page(page), move |app, result| match result {
            Err(e) => app.say_problem(&e.0),
            Ok(p) => match p.files.iter().find(|f| f.id == file_id).cloned() {
                Some(file) => drop(app.start_job(p.card, file, Place::Replace(id), false)),
                None => {
                    app.open_mod(page, None, false);
                    app.say("The installed file is not on the page any more. Choose one of the current files.");
                }
            },
        });
    }

    /// A pasted link opens the page. A 1-Click link also installs its file.
    pub fn open_link(&mut self, (page, file): (PageId, Option<u64>)) {
        self.open_mod(page, None, false);
        let Some(file) = file else { return };
        let core = self.core.clone();
        self.tasks.run(Lane::Net, move || core.gb.page(page), move |app, result| match result {
            Err(e) => app.say_problem(&e.0),
            Ok(p) => match p.files.iter().find(|f| f.id == file).cloned() {
                Some(file) => app.install(p.card, file),
                None => app.say_problem("This file is not on the page any more. Choose one of the current files."),
            },
        });
    }

    // Update

    /// The "Update mods" button: gameinfo.gi first, then new versions.
    pub fn update_mods(&mut self) {
        if self.checking.is_some() || self.batch.is_some() || self.import.is_some() {
            return;
        }
        self.message = None;
        self.checking = Some((0, 0));
        self.files_work(
            |core| {
                core.set_mods_on(true)?;
                core.with_library(|l| l.scan().and_then(|_| l.apply()))
            },
            |app, result| match result {
                Err(e) => {
                    app.checking = None;
                    app.say_problem(&e.0);
                }
                Ok(()) => app.check_updates(),
            },
        );
    }

    fn check_updates(&mut self) {
        let (core, post) = (self.core.clone(), std::sync::Mutex::new(self.tasks.post()));
        self.tasks.run(
            Lane::Net,
            move || {
                core.find_updates(&|done, total| {
                    crate::service::lock(&post).send(move |app| {
                        if app.checking.is_some() {
                            app.checking = Some((done, total));
                        }
                    });
                })
            },
            |app, report| {
                app.checking = None;
                app.updates = report.updates.iter().map(|u| (u.mod_id.clone(), u.clone())).collect();
                app.batch = Some(Batch { jobs: Vec::new(), ok: 0, report: report.clone() });
                for u in report.updates {
                    if let Some(id) = app.start_update(&u, u.pick.clone())
                        && let Some(b) = &mut app.batch {
                            b.jobs.push(id);
                        }
                }
                app.finish_batch();
            },
        );
    }

    fn start_update(&mut self, u: &Update, file: Option<ModFile>) -> Option<u64> {
        let (file, m) = (file?, self.snap.find(&u.mod_id)?);
        let mut card = card_of(m);
        if !file.version.is_empty() {
            card.version.clone_from(&file.version);
        }
        let to = Place::Replace(m.id.clone());
        Some(self.start_job(card, file, to, false))
    }

    fn finish_batch(&mut self) {
        let Some(b) = self.batch.take_if(|b| b.jobs.is_empty()) else { return };
        let mut parts = Vec::new();
        if b.ok > 0 {
            parts.push(format!("{} updated.", plural(b.ok, "mod")));
        }
        let ask = b.report.updates.iter().filter(|u| u.pick.is_none()).count();
        if ask > 0 {
            parts.push(format!("{} {} you to choose a file.", plural(ask, "mod"), if ask == 1 { "needs" } else { "need" }));
        }
        if let Some((_, why)) = b.report.failed.first() {
            parts.push(format!("{} could not be checked: {why}", plural(b.report.failed.len(), "mod")));
        }
        if parts.is_empty() {
            parts.push(if b.report.checked > 0 { "All mods are up to date." } else { "There are no GameBanana mods to update." }.into());
        }
        parts.push("gameinfo.gi has the right lines.".into());
        // A problem of one download is more important than the summary.
        if !self.message.as_ref().is_some_and(|m| m.problem) {
            let text = parts.join(" ") + if b.ok > 0 { restart_note() } else { "" };
            if b.ok == 0 && !b.report.failed.is_empty() { self.say_problem(&text) } else { self.say(&text) }
        }
    }

    /// The "Update" or "Choose update" button of one mod.
    pub fn update_one(&mut self, id: &str) {
        let Some(u) = self.updates.get(id).cloned() else { return };
        if self.jobs.iter().any(|j| j.replaces(id)) {
            return;
        }
        match u.pick.clone() {
            Some(file) => {
                self.files_work(|core| core.set_mods_on(true), |_, _| {});
                self.start_update(&u, Some(file));
            }
            None => {
                let had = self.snap.find(id).map(|m| m.option().to_owned()).unwrap_or_default();
                self.dialog = Some(Dialog::ChooseFile { update: u, had, chosen: None });
            }
        }
    }

    pub fn update_with(&mut self, u: &Update, file: ModFile) {
        self.files_work(|core| core.set_mods_on(true), |_, _| {});
        self.start_update(u, Some(file));
    }

    // Import

    /// Show the list from a text file in the import dialog.
    pub fn open_list(&mut self, path: PathBuf) {
        use std::io::Read;
        self.tasks.run(
            Lane::Net,
            move || {
                let mut raw = Vec::new();
                std::fs::File::open(&path).and_then(|f| f.take(1 << 20).read_to_end(&mut raw)).map_err(|e| crate::err!("The file could not be read: {}.", crate::io_reason(&e)))?;
                Ok(String::from_utf8_lossy(&raw).trim_start_matches('\u{FEFF}').to_owned())
            },
            |app, result: crate::Result<String>| match result {
                Ok(text) => app.ask_later(Dialog::import(text)),
                Err(e) => app.say_problem(&e.0),
            },
        );
    }

    pub fn start_import(&mut self, list: Vec<Entry>, others_off: bool) {
        if self.snap.game_dir.is_none() {
            return self.say_problem("Choose the Deadlock folder first.");
        }
        if self.import.is_some() || self.batch.is_some() || self.checking.is_some() {
            return self.say_problem("Wait until the app has finished the other downloads.");
        }
        self.message = None;
        self.page = super::Page::Installed;
        self.view = None;
        let new: Vec<Entry> = list.iter().filter(|e| !self.snap.mods.iter().any(|m| e.is(m) && !m.missing())).cloned().collect();
        let stop = Arc::new(AtomicBool::new(false));
        self.import = Some(Import { list, others_off, reading: Some((0, new.len())), stop: stop.clone(), jobs: Vec::new(), ok: 0, failed: Vec::new() });
        let (core, post) = (self.core.clone(), self.tasks.post());
        self.tasks.run(
            Lane::Net,
            move || {
                let all = new.len();
                for (i, e) in new.into_iter().enumerate() {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let found = core.gb.page(e.page).map(|p| (e.find(&p.files), p.card));
                    post.send(move |app| app.listed(e, found, (i + 1, all)));
                }
            },
            |app, ()| {
                if let Some(i) = &mut app.import {
                    i.reading = None;
                }
                app.finish_import();
            },
        );
    }

    /// One page of the list is read. Its download starts now.
    fn listed(&mut self, e: Entry, found: crate::Result<(crate::Result<ModFile>, ModCard)>, reading: (usize, usize)) {
        let Some(import) = self.import.as_mut().filter(|i| !i.stop.load(Ordering::Relaxed)) else { return };
        import.reading = Some(reading);
        let (name, why) = match found {
            Ok((Ok(file), card)) => {
                // The page can have a newer file than the list.
                if let Some(listed) = import.list.iter_mut().find(|l| **l == e) {
                    listed.file = file.id;
                }
                let again = self.snap.mods.iter().find(|m| e.is(m) && m.missing()).map_or(Place::End, |m| Place::Replace(m.id.clone()));
                let id = self.start_job(card, file, again, false);
                if let Some(job) = self.job(id) {
                    job.entry = Some(e);
                }
                if let Some(i) = &mut self.import {
                    i.jobs.push(id);
                }
                return;
            }
            Ok((Err(why), card)) => (card.name, why.0),
            Err(why) => (if e.name.is_empty() { e.page.url() } else { e.name }, why.0),
        };
        import.failed.push(Failed { name, why, page: e.page });
    }

    /// After the last download: the order, and which mods are on.
    fn finish_import(&mut self) {
        let Some(import) = self.import.take_if(|i| i.reading.is_none() && i.jobs.is_empty()) else { return };
        let mods = &self.snap.mods;
        let found: Vec<Option<&crate::library::Mod>> = import.list.iter().map(|e| mods.iter().find(|m| e.is(m))).collect();
        // A list without groups must not take the groups of the user apart.
        let groups = import.list.iter().any(|e| e.main.is_some());
        let main_of = |e: &Entry| e.main.and_then(|i| *found.get(i)?).map(|m| m.id.clone()).unwrap_or_default();
        let place = |(e, m): (&Entry, &Option<&crate::library::Mod>)| {
            let m = (*m)?;
            Some(Placed { id: m.id.clone(), on: e.on, parent: groups.then(|| main_of(e)), off: e.switched_off(m) })
        };
        let order: Vec<Placed> = import.list.iter().zip(&found).filter_map(place).collect();
        let had = order.len().saturating_sub(import.ok);
        self.files_work(
            move |core| {
                if !order.is_empty() {
                    core.with_library(|l| l.arrange(&order, import.others_off))?;
                }
                core.repair_gameinfo()?;
                Ok(restart_note())
            },
            move |app, result| {
                let mut text = format!("{} installed from the list.", plural(import.ok, "mod"));
                if had > 0 {
                    text += &format!(" You already had {had}.");
                }
                match result {
                    Err(e) => app.say_problem(&format!("{text} {}", e.0)),
                    Ok(note) => app.say(&(text + note)),
                }
                if !import.failed.is_empty() {
                    app.ask_later(Dialog::ImportProblems { failed: import.failed });
                }
            },
        );
    }

    // Changes to mods

    /// Turn mods on or off.
    pub fn turn(&mut self, ids: Vec<String>, on: bool) {
        // Move the bolts at once.
        for m in Arc::make_mut(&mut self.snap).mods.iter_mut().filter(|m| ids.contains(&m.id)) {
            m.enabled = on;
        }
        let what = match &ids[..] {
            [] => return,
            [id] => match self.snap.find(id) {
                Some(m) => (self.snap.label(m).to_owned(), "is", self.snap.find(&m.parent).filter(|main| on && !main.enabled).map(|main| main.name.clone())),
                None => return,
            },
            _ => (plural(ids.len(), "mod"), "are", None),
        };
        self.library_work(
            move |l| l.set_enabled(&ids, on).map(|off| (off, restart_note())),
            move |app, (off, note)| {
                let (name, verb, main) = what;
                let mut text = format!("{name} {verb} {}.", if on { "on" } else { "off" });
                if let Some(main) = main {
                    text += &format!(" It loads when {main} is on.");
                }
                if !off.is_empty() {
                    text += &format!(" The app turned off {}.", off.join(", "));
                }
                app.say(&(text + note));
            },
        );
    }

    /// Turn one VPK file of a mod on or off.
    pub fn turn_file(&mut self, id: String, file: usize, on: bool) {
        let Some(pak) = Arc::make_mut(&mut self.snap).mods.iter_mut().find(|m| m.id == id).and_then(|m| m.paks.get_mut(file)) else { return };
        pak.off = !on;
        let name = pak.name.clone();
        self.library_work(
            move |l| l.set_file_on(&id, file, on).map(|()| restart_note()),
            move |app, note| app.say(&format!("{name} is {}.{note}", if on { "on" } else { "off" })),
        );
    }

    /// Move mods to a place in the list. With a parent they become its add-ons.
    pub fn move_mods(&mut self, ids: Vec<String>, parent: String, before: Option<String>) {
        let old: Vec<(String, String)> = self.snap.mods.iter().map(|m| (m.id.clone(), m.parent.clone())).collect();
        let names: HashMap<String, String> = ids.iter().filter_map(|id| self.snap.find(id)).map(|m| (m.id.clone(), self.snap.label(m).to_owned())).collect();
        crate::library::place(&mut Arc::make_mut(&mut self.snap).mods, &ids, &parent, before.as_deref());
        let changed: Vec<String> = ids.iter().filter(|id| old.iter().any(|o| o.0 == **id && self.snap.find(id).is_some_and(|m| m.parent != o.1))).cloned().collect();
        if changed.is_empty() && old.iter().map(|o| &o.0).eq(self.snap.mods.iter().map(|m| &m.id)) {
            return;
        }
        let what = if changed.len() == 1 { names.get(&changed[0]).cloned().unwrap_or_default() } else { plural(changed.len(), "mod") };
        let verb = if changed.len() == 1 { "is" } else { "are" };
        let text = match self.snap.find(&parent) {
            _ if changed.is_empty() => "The new order is saved.".to_owned(),
            Some(main) => format!("{what} {verb} {} of {} now.", if changed.len() == 1 { "an add-on" } else { "add-ons" }, main.name),
            None => format!("{what} {verb} not an add-on any more."),
        };
        self.library_work(move |l| l.move_to(&ids, &parent, before.as_deref()).map(|()| restart_note()), move |app, note| app.say(&(text + note)));
    }

    /// Move one mod between its neighbours: -1 is up, 1 is down. None is the top.
    pub fn move_step(&mut self, id: &str, by: Option<i32>) {
        let Some(m) = self.snap.find(id) else { return };
        let near: Vec<&str> = self.snap.mods.iter().filter(|x| x.parent == m.parent).map(|x| x.id.as_str()).collect();
        let at = near.iter().position(|x| *x == id).unwrap_or(0);
        let before = match by {
            None => near.first(),
            Some(-1) => near.get(at.saturating_sub(1)),
            Some(_) => near.get(at + 2),
        };
        let (before, parent) = (before.map(|b| (*b).to_owned()), m.parent.clone());
        if before.as_deref() != Some(id) {
            self.move_mods(vec![id.to_owned()], parent, before);
        }
    }

    pub fn fold(&mut self, id: String, folded: bool) {
        if let Some(m) = Arc::make_mut(&mut self.snap).mods.iter_mut().find(|m| m.id == id) {
            m.folded = folded;
        }
        self.library_work(move |l| l.set_folded(&id, folded), |_, ()| {});
    }

    pub fn remove(&mut self, ids: Vec<String>, add_ons: bool, what: String) {
        self.updates.retain(|id, _| !ids.contains(id));
        self.installed.selected.retain(|id| !ids.contains(id));
        let verb = if ids.len() == 1 { "is" } else { "are" };
        self.library_work(move |l: &mut Library| l.remove(&ids, add_ons), move |app, ()| app.say(&format!("{what} {verb} removed.")));
    }

    /// Read a page for the dialog with the details of a mod.
    pub fn read_page(&mut self, id: String, page: PageId) {
        let core = self.core.clone();
        self.tasks.run(
            Lane::Net,
            move || {
                let p = core.gb.page(page)?;
                let thumb = Some(&p.card.thumb).filter(|t| !t.is_empty()).and_then(|t| core.gb.image(t).ok());
                Ok((p.card, p.files, thumb))
            },
            move |app, result: crate::Result<_>| {
                let snap = app.snap.clone();
                if let (Some(Dialog::Edit(form)), Some(m)) = (&mut app.dialog, snap.find(&id)) {
                    form.page_read(m, page, result);
                }
            },
        );
    }

    pub fn save_details(&mut self, id: String, edit: Edit) {
        if let Some(path) = self.snap.find(&id).and_then(crate::library::thumb_path) {
            self.images.forget(&super::images::Source::File(path));
        }
        self.updates.remove(&id);
        let say = format!("The details of {} are saved.", edit.name.trim());
        self.library_work(move |l| l.edit(&id, &edit), move |app, ()| app.say(&say));
    }

    /// Close the question of a job, and stop the job.
    pub fn drop_job(&mut self, id: u64) {
        self.end_job(id);
    }
}
