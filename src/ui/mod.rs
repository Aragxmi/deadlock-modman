//! The window. It connects the pages to the service.

mod browse;
mod dialogs;
mod images;
mod installed;
mod jobs;
mod modpage;
mod settings;
mod tasks;
mod theme;
mod widgets;

use crate::config::Settings;
use crate::gamebanana::{PageId, parse_link};
use crate::gameinfo::Outcome;
use crate::library::Library;
use crate::service::{Core, Snapshot, Update};
use crate::single::{self, Start};
use crate::{APP_ID, APP_NAME, Result, desktop, err, logger, steam};
use dialogs::Dialog;
use eframe::egui::{self, Align, CentralPanel, Context, Frame, Key, Layout, Margin, Modifiers, Panel, PointerButton, Sense, Stroke, Ui, ViewportCommand, vec2};
use jobs::{Batch, Job};
use notify::{RecursiveMode, Watcher};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tasks::{Lane, Tasks};
use theme::{AMETHYST, CORAL, INK, LILAC, NIGHT, PAPER};
use widgets::{Icon, Tone};

/// In points, so it grows with the zoom.
const MIN_SIZE: egui::Vec2 = vec2(420.0, 360.0);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Installed,
    Browse,
    Settings,
}

/// The state of gameinfo.gi, as the last check found it.
#[derive(Clone, Default)]
struct FileState {
    /// None if the file has a problem or is not there.
    ok: Option<bool>,
    detail: String,
    /// The lines in SearchPaths now.
    lines: String,
}

struct Message {
    text: String,
    problem: bool,
    until: Instant,
}

pub struct App {
    ctx: Context,
    core: Arc<Core>,
    tasks: Tasks,
    images: images::Images,
    settings: Settings,
    snap: Arc<Snapshot>,
    file: FileState,
    /// For each mod: the mods above it that change the same files.
    overlaps: HashMap<String, Vec<(String, usize)>>,
    loaded: bool,
    page: Page,
    installed: installed::State,
    browse: browse::State,
    view: Option<modpage::View>,
    settings_page: settings::State,
    dialog: Option<Dialog>,
    /// Questions that wait for the open one.
    dialogs_waiting: Vec<Dialog>,
    message: Option<Message>,
    jobs: Vec<Job>,
    next_job: u64,
    updates: HashMap<String, Update>,
    batch: Option<Batch>,
    import: Option<jobs::Import>,
    /// Mods checked for updates, and how many there are.
    checking: Option<(usize, usize)>,
    watcher: Option<notify::RecommendedWatcher>,
    watched: Vec<PathBuf>,
    changed_at: Option<Instant>,
    /// The smallest window size is set for the zoom of now.
    sized: bool,
}

impl App {
    pub fn new(ctx: &Context, core: Core) -> Self {
        theme::apply(ctx);
        let tasks = Tasks::new(ctx);
        let post = tasks.post();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            // Reading a file is also an event. Only changes matter.
            if event.is_ok_and(|e| !e.kind.is_access()) {
                post.send(|app| app.changed_at = Some(Instant::now()));
            }
        });
        let settings = core.settings();
        ctx.set_zoom_factor(settings.zoom);
        let mut app = Self {
            ctx: ctx.clone(),
            core: Arc::new(core),
            tasks,
            images: images::Images::default(),
            settings,
            snap: Arc::default(),
            file: FileState::default(),
            overlaps: HashMap::new(),
            loaded: false,
            page: Page::Installed,
            installed: installed::State::default(),
            browse: browse::State::default(),
            view: None,
            settings_page: settings::State::default(),
            dialog: None,
            dialogs_waiting: Vec::new(),
            message: None,
            jobs: Vec::new(),
            next_job: 0,
            updates: HashMap::new(),
            batch: None,
            import: None,
            checking: None,
            watcher: watcher.map_err(|e| log::warn!("Files are not watched: {e}")).ok(),
            watched: Vec::new(),
            changed_at: None,
            sized: false,
        };
        app.begin();
        app
    }

    fn begin(&mut self) {
        let core = self.core.clone();
        self.tasks.run(Lane::Files, move || core.clear_leftovers(), |_, ()| {});
        self.load_game(None);
        let core = self.core.clone();
        self.tasks.run(
            Lane::Net,
            move || {
                let s = core.settings();
                desktop::refresh_paths(s.one_click, s.background_fix, core.gameinfo_path().ok().as_deref());
                images::trim_disk();
                core.fill_thumbnails()
            },
            |app, found| {
                if found {
                    app.files_work(|_| Ok(()), |_, _| {});
                }
            },
        );
    }

    /// Read the folder, repair gameinfo.gi, then show the result.
    fn load_game(&mut self, say: Option<String>) {
        self.files_work(
            |core| {
                core.with_library(|l| l.scan().map(|_| ()))?;
                Ok(core.repair_gameinfo()? == Outcome::Updated)
            },
            move |app, result| match (result, say) {
                (Err(e), _) if app.snap.game_dir.is_some() => app.say_problem(&e.0),
                (Ok(_), Some(text)) => app.say(&text),
                (Ok(true), None) => app.say("gameinfo.gi is updated. The mod lines are in the right place."),
                _ => {}
            },
        );
    }

    // Messages

    pub fn say(&mut self, text: &str) {
        self.message = Some(Message { text: text.into(), problem: false, until: Instant::now() + Duration::from_secs(7) });
    }

    pub fn say_problem(&mut self, text: &str) {
        log::info!("Shown to the user: {text}");
        self.message = Some(Message { text: text.into(), problem: true, until: Instant::now() + Duration::from_secs(25) });
    }

    /// A thread stopped because of an error in the app. Nothing may wait for its result.
    pub fn work_failed(&mut self) {
        for job in self.jobs.drain(..) {
            job.cancel();
        }
        (self.batch, self.import, self.checking) = (None, None, None);
        self.browse.stop_waiting();
        if let Some(v) = &mut self.view {
            v.stop_waiting();
        }
        self.say_problem(&format!("Something in the app failed. The details are in {}.", logger::path().display()));
        self.files_work(|_| Ok(()), |_, _| {});
    }

    // Work with the files

    /// Do work on the file thread. Then read the new state, and call `done`.
    fn files_work<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&Core) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, Result<T>) + Send + 'static,
    ) {
        let core = self.core.clone();
        self.tasks.run(
            Lane::Files,
            move || {
                let result = work(&core);
                (result, core.snapshot(), file_state(&core))
            },
            |app, (result, snap, file)| {
                app.take_state(snap, file);
                done(app, result);
            },
        );
    }

    fn take_state(&mut self, snap: Snapshot, file: FileState) {
        let changed = !self.loaded || snap.mods != self.snap.mods;
        // Window size and zoom belong to the interface until the app closes.
        self.settings = Settings { size: self.settings.size, maximized: self.settings.maximized, zoom: self.settings.zoom, ..self.core.settings() };
        self.updates.retain(|id, _| snap.find(id).is_some());
        self.snap = Arc::new(snap);
        self.file = file;
        self.loaded = true;
        self.watch();
        if changed {
            let core = self.core.clone();
            self.tasks.run(
                Lane::Files,
                move || core.with_library(|l| Ok(l.overlaps())).unwrap_or_default(),
                |app, found| app.overlaps = found,
            );
        }
    }

    fn library_work<T: Send + 'static>(
        &mut self,
        work: impl FnOnce(&mut Library) -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T) + Send + 'static,
    ) {
        self.files_work(
            |core| core.with_library(work),
            |app, result| match result {
                Ok(value) => done(app, value),
                Err(e) => app.say_problem(&e.0),
            },
        );
    }

    /// Watch the game folder and the addons folder.
    fn watch(&mut self) {
        let Some(watcher) = &mut self.watcher else { return };
        let want: Vec<PathBuf> = self.snap.game_dir.iter().flat_map(|g| [g.clone(), crate::library::addons_dir(g)]).filter(|p| p.is_dir()).collect();
        if want != self.watched {
            for old in self.watched.drain(..) {
                let _ = watcher.unwatch(&old);
            }
            for path in want {
                match watcher.watch(&path, RecursiveMode::NonRecursive) {
                    Ok(()) => self.watched.push(path),
                    Err(e) => log::warn!("{}: {e}", path.display()),
                }
            }
        }
    }

    /// Another program, such as Steam, changed something in the folders.
    fn disk_changed(&mut self) {
        // A folder that was replaced needs a new watch.
        if self.watched.iter().any(|p| !p.is_dir()) {
            self.watched.clear();
        }
        self.files_work(
            |core| {
                let repaired = !core.gameinfo_ok()? && core.repair_gameinfo()? == Outcome::Updated;
                core.with_library(Library::scan)?;
                Ok(repaired)
            },
            |app, result| {
                if matches!(result, Ok(true)) {
                    app.say("Another program changed gameinfo.gi. The app put the mod lines back.");
                }
            },
        );
    }

    /// The "Update gameinfo.gi" button. The seven lines always go in.
    fn update_gameinfo(&mut self) {
        self.files_work(
            |core| core.set_mods_on(true),
            |app, result| match result {
                Ok(Outcome::Updated) => app.say("gameinfo.gi is updated. The mod lines are in the right place."),
                Ok(Outcome::AlreadyRight) => app.say("gameinfo.gi already has the right lines in the right place."),
                Err(e) => app.say_problem(&e.0),
            },
        );
    }

    fn set_mods_on(&mut self, on: bool) {
        self.settings.mods_on = on;
        self.file.ok = Some(true); // show the new state at once
        self.files_work(
            move |core| core.set_mods_on(on).map(|_| restart_note()),
            move |app, result| match result {
                Ok(note) => app.say(&format!("Mods are {}.{note}", if on { "on" } else { "off" })),
                Err(e) => app.say_problem(&e.0),
            },
        );
    }

    fn play(&mut self) {
        self.files_work(
            |core| {
                core.repair_gameinfo()?;
                if desktop::play() { Ok(()) } else { Err(err!("Steam could not be started from here. Start Deadlock in Steam.")) }
            },
            |app, result| match result {
                Ok(()) => app.say("Steam is starting Deadlock."),
                Err(e) => app.say_problem(&e.0),
            },
        );
    }

    fn set_game(&mut self, path: PathBuf) {
        let say = format!("The app now uses {}.", path.display());
        let core = self.core.clone();
        self.updates.clear();
        self.tasks.run(Lane::Files, move || core.set_game(&path), |app, ()| app.load_game(Some(say)));
    }

    fn choose_game(&mut self) {
        let start = self.snap.game_dir.clone().unwrap_or_else(crate::config::home);
        self.tasks.run(
            Lane::Net,
            move || rfd::FileDialog::new().set_title("Choose the Deadlock folder").set_directory(start).pick_folder(),
            |app, picked| {
                let Some(picked) = picked else { return };
                match steam::normalize(&picked) {
                    Some(game) => app.set_game(game),
                    None => app.say_problem("This folder has no game/citadel/gameinfo.gi. Choose the folder named Deadlock."),
                }
            },
        );
    }

    fn find_game(&mut self) {
        self.tasks.run(Lane::Net, steam::find_game, |app, found| match found {
            Some(game) => app.set_game(game),
            None => app.say_problem("The app did not find Deadlock in your Steam libraries. Choose the folder yourself."),
        });
    }

    fn add_file(&mut self) {
        self.tasks.run(
            Lane::Net,
            || rfd::FileDialog::new().set_title("Choose a mod file").add_filter("Mods", &["vpk", "zip", "rar", "7z"]).add_filter("All files", &["*"]).pick_file(),
            |app, picked| {
                if let Some(path) = picked {
                    app.add_path(path);
                }
            },
        );
    }

    fn choose_list(&mut self) {
        self.tasks.run(
            Lane::Net,
            || rfd::FileDialog::new().set_title("Choose a list of mods").add_filter("Text", &["txt"]).add_filter("All files", &["*"]).pick_file(),
            |app, picked| match picked {
                Some(path) => app.open_list(path),
                None => app.ask_later(Dialog::import(String::new())),
            },
        );
    }

    fn save_list(&mut self, text: String) {
        self.tasks.run(
            Lane::Net,
            move || {
                let path = rfd::FileDialog::new().set_title("Save the list").set_file_name("deadlock-mods.txt").add_filter("Text", &["txt"]).save_file()?;
                let result = crate::config::write_atomic(&path, text.as_bytes(), None).map_err(|e| err!("The list could not be saved: {}.", crate::io_reason(&e)));
                Some(result.map(|()| path))
            },
            |app, saved| match saved {
                Some(Ok(path)) => app.say(&format!("The list is saved in {}.", path.display())),
                Some(Err(e)) => app.say_problem(&e.0),
                None => {}
            },
        );
    }

    fn open_addons(&mut self) {
        if let Some(game) = &self.snap.game_dir {
            let addons = crate::library::addons_dir(game);
            let _ = std::fs::create_dir_all(&addons);
            self.open(&addons.to_string_lossy());
        }
    }

    /// Open a link or a folder outside the app.
    fn open(&mut self, target: &str) {
        if !desktop::open_external(target) {
            self.say_problem("The link could not be opened.");
        }
    }

    /// A link in a description. Links to mods stay in the app.
    fn follow(&mut self, link: &str) {
        match parse_link(link) {
            Some((page, _)) => self.open_mod(page, None, false),
            None => self.open(link),
        }
    }

    fn receive_link(&mut self, link: &str) {
        self.ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        self.ctx.send_viewport_cmd(ViewportCommand::Focus);
        if let Some(found) = parse_link(link) {
            self.open_link(found);
        }
    }

    /// Change a setting that has no files behind it.
    fn change_settings(&mut self, change: impl Fn(&mut Settings)) {
        change(&mut self.settings);
        self.core.change_settings(change);
    }

    fn is_installed(&self, page: PageId) -> bool {
        self.snap.by_page(page).next().is_some()
    }

    // Draw

    fn shortcuts(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_key(m, k));
        for (key, page) in [(Key::Num1, Page::Installed), (Key::Num2, Page::Browse), (Key::Num3, Page::Settings)] {
            if pressed(Modifiers::COMMAND, key) {
                self.go(page);
            }
        }
        if pressed(Modifiers::NONE, Key::F11) {
            let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
        }
        if pressed(Modifiers::COMMAND, Key::Q) {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.dialog.is_some() {
            return;
        }
        if pressed(Modifiers::COMMAND, Key::F) {
            if self.page != Page::Installed || self.snap.mods.len() < installed::FILTER_FROM {
                self.go(Page::Browse);
                self.view = None;
                self.browse.focus = true;
            } else {
                self.installed.focus_filter = true;
            }
        }
        let back = ctx.input(|i| i.pointer.button_clicked(PointerButton::Extra1));
        if self.view.is_some() && (back || (ctx.memory(|m| m.focused().is_none()) && pressed(Modifiers::NONE, Key::Escape))) {
            self.close_view();
        }
        if self.page == Page::Browse && self.view.is_none() && pressed(Modifiers::NONE, Key::F5) {
            self.refresh_now();
            self.reload_browse();
        }
    }

    fn go(&mut self, page: Page) {
        // A second click on "Browse" goes back to the list.
        if page != Page::Browse || self.page == Page::Browse {
            self.view = None;
        }
        self.page = page;
        if page == Page::Settings {
            self.settings_page.refresh();
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let narrow = ui.available_width() < 640.0;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = if narrow { 2.0 } else { 8.0 };
            for (page, name) in [(Page::Installed, "Installed"), (Page::Browse, "Browse"), (Page::Settings, "Settings")] {
                let on = self.page == page;
                let font = theme::title(if narrow { 22.0 } else { 25.0 });
                let size = ui.painter().layout_no_wrap(name.into(), font.clone(), PAPER).size();
                let (rect, r) = ui.allocate_exact_size(vec2(size.x + 22.0, ui.available_height()), Sense::click());
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
                let color = if on || r.hovered() || r.has_focus() { PAPER } else { LILAC };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, name, font, color);
                let show = ui.ctx().animate_bool_with_time(r.id, on, 0.14);
                if show > 0.0 {
                    let half = size.x / 2.0 * show;
                    ui.painter().rect_filled(egui::Rect::from_x_y_ranges(rect.center().x - half..=rect.center().x + half, rect.bottom() - 3.0..=rect.bottom()), 1.5, AMETHYST);
                }
                if r.has_focus() {
                    ui.painter().rect_stroke(rect.shrink2(vec2(3.0, 9.0)), 6.0, Stroke::new(2.0, theme::AMETHYST_LIGHT), egui::StrokeKind::Inside);
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.go(page);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(self.snap.game_dir.is_some(), |ui| {
                    let r = if narrow { widgets::icon_button(ui, Icon::Play, Tone::Plain, "Play Deadlock") } else { widgets::button(ui, "Play Deadlock", Tone::Plain) };
                    if r.on_hover_text("Check gameinfo.gi, then start the game in Steam").clicked() {
                        self.play();
                    }
                });
            });
        });
    }

    /// Everything that the window shows. The tests call this too.
    pub fn show(&mut self, ui: &mut Ui) {
        self.shortcuts(ui);
        Panel::top("header").exact_size(58.0).show_separator_line(true).frame(Frame::new().fill(NIGHT).inner_margin(Margin::symmetric(12, 0))).show(ui, |ui| self.header(ui));
        if self.dock_visible() {
            Panel::bottom("dock").exact_size(58.0).frame(Frame::new().fill(INK).inner_margin(Margin::symmetric(20, 0))).show(ui, |ui| self.dock(ui));
        }
        CentralPanel::no_frame().frame(Frame::new().fill(NIGHT)).show(ui, |ui| match self.page {
            Page::Installed => self.installed_page(ui),
            Page::Browse if self.view.is_some() => self.mod_page(ui),
            Page::Browse => self.browse_page(ui),
            Page::Settings => self.settings_page(ui),
        });
        self.dialogs(ui);
        self.drop_zone(ui);
        self.load_pictures();
    }

    /// Files that the user drags into the window.
    fn drop_zone(&mut self, ui: &mut Ui) {
        let (over, dropped) = ui.ctx().input(|i| (!i.raw.hovered_files.is_empty(), i.raw.dropped_files.clone()));
        if over {
            let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop")));
            let r = ui.ctx().content_rect();
            p.rect_filled(r, 0.0, INK.gamma_multiply(0.85));
            p.text(r.center(), egui::Align2::CENTER_CENTER, "Drop the file to install it", theme::title(32.0), PAPER);
        }
        for path in dropped.iter().map(|f| f.path().to_path_buf()) {
            self.add_path(path);
        }
    }

    fn dock_visible(&self) -> bool {
        self.message.is_some() || !self.jobs.is_empty() || self.checking.is_some() || self.import.is_some()
    }

    fn dock(&mut self, ui: &mut Ui) {
        let (mut text, mut color, mut bar, mut action) = (String::new(), PAPER, None, None);
        let job = self.jobs.iter().find(|j| j.active()).or(self.jobs.first()).filter(|_| !self.message.as_ref().is_some_and(|m| m.problem));
        if let Some(job) = job {
            (text, bar) = job.describe(self.jobs.len() - 1);
            let can = self.jobs.iter().any(Job::can_cancel) || self.import.as_ref().is_some_and(|i| i.reading.is_some());
            action = can.then_some(if self.jobs.len() > 1 { "Cancel all" } else { "Cancel" });
        } else if let Some(m) = &self.message {
            text = m.text.clone();
            color = if m.problem { CORAL } else { PAPER };
            action = Some("Close");
        } else if let Some((done, total)) = self.checking {
            text = "Looking for new versions on GameBanana".into();
            bar = Some((total > 0).then(|| done as f32 / total as f32));
        } else if let Some((done, total)) = self.import.as_ref().and_then(|i| i.reading) {
            text = "Reading the pages from the list".into();
            action = Some("Cancel");
            bar = Some((total > 0).then(|| done as f32 / total as f32));
        }
        let mut clicked = false;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(name) = action {
                clicked = widgets::button(ui, name, Tone::Plain).clicked();
                ui.add_space(8.0);
            }
            if let Some(part) = bar {
                let width = (ui.available_width() * 0.3).clamp(60.0, 280.0);
                let (r, _) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
                ui.painter().rect_filled(r, 3.0, theme::VELVET);
                let (from, to) = match part {
                    Some(p) => (0.0, p.clamp(0.02, 1.0)),
                    None => {
                        // Unknown length: a short bar moves to the right.
                        ui.ctx().request_repaint_after(Duration::from_millis(33));
                        let t = (ui.input(|i| i.time) * 0.6).fract() as f32 * 1.3 - 0.3;
                        (t.max(0.0), (t + 0.3).min(1.0))
                    }
                };
                ui.painter().rect_filled(egui::Rect::from_x_y_ranges(r.left() + r.width() * from..=r.left() + r.width() * to, r.y_range()), 3.0, AMETHYST);
                ui.add_space(12.0);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| drop(widgets::line(ui, &text, theme::body(15.5), color)));
        });
        if clicked {
            if action == Some("Close") { self.message = None } else { self.cancel_jobs() }
        }
    }

    /// Results from other threads, and things that happen after some time.
    pub fn tick(&mut self) {
        while let Some(done) = self.tasks.next_done() {
            done(self);
        }
        let wait = |ctx: &Context, d: Duration| ctx.request_repaint_after(d + Duration::from_millis(5));
        if let Some(m) = &self.message {
            match m.until.checked_duration_since(Instant::now()) {
                Some(left) => wait(&self.ctx, left),
                None => self.message = None,
            }
        }
        const QUIET: Duration = Duration::from_millis(700);
        if let Some(at) = self.changed_at {
            match QUIET.checked_sub(at.elapsed()) {
                Some(left) => wait(&self.ctx, left),
                None => {
                    self.changed_at = None;
                    self.disk_changed();
                }
            }
        }
    }

    pub fn dock_text(&self) -> Option<&str> {
        self.message.as_ref().map(|m| m.text.as_str())
    }

    /// What still runs. For the tests.
    pub fn working(&self) -> Option<&'static str> {
        let view = self.view.as_ref();
        [
            (!self.loaded, "start"),
            (self.jobs.iter().any(|j| !j.waits_for_user()), "download"),
            (self.checking.is_some() || self.batch.is_some(), "update"),
            (self.import.is_some(), "import"),
            (self.changed_at.is_some(), "files changed"),
            (self.tasks.files_busy(), "files"),
            (self.browse.is_busy(), "list"),
            (view.is_some_and(modpage::View::is_busy), "mod page"),
        ]
        .into_iter()
        .find_map(|(on, name)| on.then_some(name))
    }

    pub fn busy(&self) -> bool {
        self.working().is_some()
    }

    pub fn open_text(&mut self, link: &str) {
        self.receive_link(link);
    }

    fn remember_window(&mut self) {
        let maximized = self.ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false));
        let (size, zoom) = (self.ctx.content_rect().size(), self.ctx.zoom_factor());
        self.settings.maximized = maximized;
        if !maximized {
            self.settings.size = [size.x, size.y].map(|v| v * zoom);
        }
        if self.settings.zoom != zoom || !self.sized {
            // With larger text the window needs more space.
            self.sized = true;
            self.settings.zoom = zoom;
            self.ctx.send_viewport_cmd(ViewportCommand::MinInnerSize(MIN_SIZE));
            if !maximized && (size.x < MIN_SIZE.x || size.y < MIN_SIZE.y) {
                self.ctx.send_viewport_cmd(ViewportCommand::InnerSize(size.max(MIN_SIZE)));
            }
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &Context, _frame: &mut eframe::Frame) {
        self.tick();
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.remember_window();
        self.show(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        for job in &self.jobs {
            job.cancel();
        }
        let s = self.settings.clone();
        self.core.change_settings(|c| (c.size, c.maximized, c.zoom) = (s.size, s.maximized, s.zoom));
        self.tasks.finish_files(self.jobs.iter().any(Job::installs));
    }
}

/// Read gameinfo.gi, and describe it for the top of the page.
fn file_state(core: &Core) -> FileState {
    let on = core.settings().mods_on;
    let lines = core
        .gameinfo_path()
        .and_then(|p| std::fs::read(p).map_err(|e| err!("{e}")))
        .and_then(|raw| crate::gameinfo::read_entries(&raw))
        .map(|list| list.iter().map(|e| format!("{:<20}{}", e.key, e.value)).collect::<Vec<_>>().join("\n"));
    let (ok, detail) = match core.gameinfo_ok() {
        Ok(true) if on => (Some(true), "gameinfo.gi loads the addons folder.".into()),
        Ok(true) => (Some(true), "gameinfo.gi does not load the addons folder. Your mods stay installed.".into()),
        Ok(false) => (Some(false), "The mod lines are not in the right place.".into()),
        Err(e) => (None, e.0),
    };
    let time = chrono::Local::now().format("%H:%M");
    let detail = if ok.is_some() { format!("{detail} Checked at {time}.") } else { detail };
    FileState { ok, detail, lines: lines.unwrap_or_else(|e| e.0) }
}

fn restart_note() -> &'static str {
    if desktop::game_running() { " Restart Deadlock to see the change." } else { "" }
}

fn icon() -> egui::IconData {
    match image::load_from_memory(include_bytes!("../../assets/icon.png")) {
        Ok(img) => {
            let img = img.into_rgba8();
            egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
        }
        Err(_) => egui::IconData::default(),
    }
}

pub fn run(link: &str) -> ExitCode {
    let listener = match single::start(link) {
        Start::HandedOver => return ExitCode::SUCCESS,
        Start::First(listener) => listener,
    };
    logger::start();
    let core = match Core::new() {
        Ok(core) => core,
        Err(e) => {
            eprintln!("{APP_NAME}: {e}");
            return ExitCode::FAILURE;
        }
    };
    let s = core.settings();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_app_id(APP_ID)
            .with_icon(icon())
            .with_inner_size(s.size)
            .with_min_inner_size(MIN_SIZE)
            .with_maximized(s.maximized)
            .with_clamp_size_to_monitor_size(true)
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Glow,
        ..eframe::NativeOptions::default()
    };
    let link = link.to_owned();
    let result = eframe::run_native(
        APP_ID,
        options,
        Box::new(move |cc| {
            let mut app = App::new(&cc.egui_ctx, core);
            if let Some(listener) = listener {
                let post = app.tasks.post();
                single::listen(listener, move |link| post.send(move |app| app.receive_link(&link)));
            }
            if !link.is_empty() {
                app.receive_link(&link);
            }
            Ok(Box::new(app))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            log::error!("The window could not open: {e}");
            retry_with_software(&e.to_string())
        }
    }
}

/// If the graphics driver does not work, start again with drawing on the processor.
fn retry_with_software(why: &str) -> ExitCode {
    const KEY: &str = "LIBGL_ALWAYS_SOFTWARE";
    if std::env::var_os(KEY).is_some() {
        eprintln!("{APP_NAME}: the window could not open: {why}");
        return ExitCode::FAILURE;
    }
    let args = std::env::args_os().skip(1);
    let path = std::env::current_exe().unwrap_or_else(|_| Path::new(APP_ID).into());
    match std::process::Command::new(path).args(args).env(KEY, "1").status() {
        Ok(s) if s.success() => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}
