//! Questions that the app asks, and the details of a mod.

use super::App;
use super::jobs::Failed;
use super::theme::{self as t, CORAL, DUSK, FAINT, LILAC, PAPER, SEAM};
use super::widgets::{BUTTON_HEIGHT, Tone, button, date_text, heading, line, plural, rule, size_text, small, text};
use crate::gamebanana::{ModCard, ModFile, PageId, parse_link};
use crate::library::{Edit, Mod, PageEdit, Place};
use crate::Result;
use crate::share::{self, Entry};
use crate::service::{Package, Snapshot, Update, guess_file};
use crate::vpk::describe;
use eframe::egui::{self, Align, Color32, Frame, Id, Key, Label, Layout, Margin, Modal, RichText, ScrollArea, Stroke, TextEdit, Ui, vec2};
use std::time::{Duration, Instant};

pub enum Dialog {
    AlreadyHave(Box<Have>),
    ChooseVpks { job: u64, package: Box<Package>, on: Vec<bool>, about: Vec<String> },
    ChooseFile { update: Update, had: String, chosen: Option<usize> },
    Remove { ids: Vec<String>, what: String, add_ons: usize, with: bool, known: bool },
    Details { id: String },
    Edit(Box<Form>),
    /// Choose the main mod for these add-ons.
    Nest { ids: Vec<String>, what: String, filter: String, to: Option<String> },
    Export { only_on: bool, left_out: usize, list: Vec<Entry>, code: String },
    Import { text: String, others_off: bool, read: Result<Vec<Entry>> },
    ImportProblems { failed: Vec<Failed> },
}

/// The user installs another file of a page that is already in the list.
pub struct Have {
    card: ModCard,
    file: ModFile,
    way: Way,
    /// Mods that can get the file as an add-on, and mods that it can replace: id and name.
    mains: Vec<(String, String)>,
    olds: Vec<(String, String)>,
    main: usize,
    old: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    AddOn,
    Keep,
    Replace,
}

/// Authors write such words next to the files that belong to a main file.
fn looks_like_add_on(f: &ModFile) -> bool {
    let words = format!("{} {}", f.name, f.description).to_lowercase();
    ["optional", "addon", "add-on", "add on", "recolor", "recolour", "retexture", "extra", "patch", "audio", "sound", "voice", "sfx", "music", "requires", "needs the"]
        .iter()
        .any(|w| words.contains(w))
}

/// The form for the details of a mod.
pub struct Form {
    id: String,
    link: String,
    name: String,
    author: String,
    version: String,
    /// The page of the mod now. The form can keep it without the network.
    old: Option<PageId>,
    /// The user typed a link. The app reads its page a moment later.
    typed: Option<Instant>,
    asked: Option<PageId>,
    reading: bool,
    problem: Option<String>,
    page: Option<(ModCard, Vec<ModFile>, Option<Vec<u8>>)>,
    /// None: the user must still answer. Some(0): the user does not know the file.
    file: Option<u64>,
}

impl Form {
    fn new(m: &Mod) -> Self {
        Self {
            id: m.id.clone(),
            link: m.url.clone(),
            name: m.name.clone(),
            author: m.author.clone(),
            version: m.version.clone(),
            old: m.page(),
            typed: None,
            asked: None,
            reading: false,
            problem: None,
            page: None,
            file: None,
        }
    }

    /// The page is here, or the reason why not.
    pub fn page_read(&mut self, m: &Mod, page: PageId, result: Result<(ModCard, Vec<ModFile>, Option<Vec<u8>>)>) {
        if self.asked != Some(page) {
            return;
        }
        self.reading = false;
        match result {
            Err(e) => self.problem = Some(e.0),
            Ok((card, mut files, thumb)) => {
                let new = self.old != Some(page);
                if new || !m.own_name {
                    self.name.clone_from(&card.name);
                }
                if new || self.author.is_empty() {
                    self.author.clone_from(&card.author);
                }
                files.sort_by_key(|f| (f.archived, std::cmp::Reverse(f.added)));
                self.file = guess_file(m, &files);
                if let ([only], None) = (&files[..], self.file) {
                    self.file = Some(only.id);
                }
                if new {
                    self.version = self.file.and_then(|id| files.iter().find(|f| f.id == id)).map_or_else(String::new, |f| version_of(f, &card));
                }
                self.page = Some((card, files, thumb));
            }
        }
    }

    fn edit(self) -> (String, Edit) {
        let page = match self.page {
            Some((card, files, thumb)) => (PageEdit::Set(Box::new(card), files.into_iter().find(|f| Some(f.id) == self.file)), thumb),
            None if self.link.trim().is_empty() => (PageEdit::Remove, None),
            None => (PageEdit::Keep, None),
        };
        (self.id, Edit { name: self.name, author: self.author, version: self.version, page: page.0, thumb: page.1 })
    }
}

fn version_of(f: &ModFile, card: &ModCard) -> String {
    if f.version.is_empty() { card.version.clone() } else { f.version.clone() }
}

fn field(ui: &mut Ui, name: &str, value: &mut String, hint: &str) -> egui::Response {
    ui.add_space(4.0);
    let label = small(ui, name, LILAC);
    let edit = TextEdit::singleline(value).hint_text(hint).desired_width(f32::INFINITY).margin(Margin::symmetric(11, 8));
    ui.add(edit).labelled_by(label.id)
}

/// A radio button with a line of small text under it.
fn option<T: PartialEq>(ui: &mut Ui, value: &mut T, this: T, name: &str, about: &str) -> bool {
    let r = ui.radio_value(value, this, RichText::new(name).color(PAPER));
    if !about.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(28.0);
            small(ui, about, FAINT);
        });
    }
    r.changed()
}

fn about_file(f: &ModFile) -> String {
    let name = if f.description.is_empty() { "" } else { &f.name };
    let version = if f.version.is_empty() { String::new() } else { format!("version {}", f.version) };
    let old = if f.archived { "an older file" } else { "" };
    let facts = [name.to_owned(), version, size_text(f.size), date_text(f.added), old.into()];
    facts.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")
}

impl Dialog {
    pub fn already_have(snap: &Snapshot, card: ModCard, file: ModFile) -> Self {
        let have: Vec<&Mod> = snap.by_page(card.page).collect();
        let label = |m: &Mod| [m.option(), &m.version, &m.name].into_iter().find(|s| !s.is_empty()).unwrap_or_default().to_owned();
        let olds: Vec<_> = have.iter().map(|m| (m.id.clone(), label(m))).collect();
        let mut mains: Vec<(String, String)> = Vec::new();
        for m in &have {
            let main = snap.find(&m.parent).unwrap_or(m);
            if mains.iter().all(|x| x.0 != main.id) {
                mains.push((main.id.clone(), if main.page() == Some(card.page) { label(main) } else { main.name.clone() }));
            }
        }
        // The mod that is on is most likely the one that the user means.
        let on = |list: &[(String, String)]| list.iter().position(|x| snap.find(&x.0).is_some_and(|m| snap.is_on(m))).unwrap_or(0);
        let way = if looks_like_add_on(&file) { Way::AddOn } else { Way::Keep };
        Self::AlreadyHave(Box::new(Have { main: on(&mains), old: on(&olds), card, file, way, mains, olds }))
    }

    pub fn edit(m: &Mod) -> Self {
        Self::Edit(Box::new(Form::new(m)))
    }

    pub fn remove(snap: &Snapshot, ids: Vec<String>) -> Self {
        let what = snap.name_all(&ids);
        let left: Vec<&Mod> = snap.mods.iter().filter(|m| ids.contains(&m.parent) && !ids.contains(&m.id)).collect();
        let known = ids.iter().filter_map(|id| snap.find(id)).all(|m| m.page().is_some());
        Self::Remove { add_ons: left.len(), with: left.iter().all(|m| m.page().is_some()), ids, what, known }
    }

    pub fn nest(snap: &Snapshot, ids: Vec<String>) -> Self {
        Self::Nest { what: snap.name_all(&ids), ids, filter: String::new(), to: None }
    }

    pub fn export(mods: &[Mod], only_on: bool) -> Self {
        let (list, left_out) = share::entries(mods, only_on);
        let code = share::to_code(&list);
        Self::Export { only_on, left_out, list, code }
    }

    pub fn import(text: String) -> Self {
        let read = share::read(&text);
        Self::Import { text, others_off: false, read }
    }

    pub fn choose_vpks(job: u64, package: Package, chosen: &[usize]) -> Self {
        let on = (0..package.sets.len()).map(|i| chosen.contains(&i)).collect();
        let about = package.sets.iter().map(|s| [size_text(s.size()), describe(&s.index)].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")).collect();
        Self::ChooseVpks { job, package: Box::new(package), on, about }
    }
}

/// What the user did in a dialog.
enum Act {
    Stay,
    Close,
    /// The number of the button, from left to right.
    Press(usize),
}

/// A window in the middle. It is never larger than the app window.
fn modal(ctx: &egui::Context, title: &str, buttons: &[(&str, Tone, bool)], body: impl FnOnce(&mut Ui)) -> Act {
    let screen = ctx.content_rect().size();
    let width = (screen.x - 24.0).min(580.0);
    let mut act = Act::Stay;
    let frame = Frame::new().fill(DUSK).stroke(Stroke::new(1.0, SEAM)).corner_radius(12).inner_margin(Margin::symmetric(24, 20));
    let shown = Modal::new(Id::unique("dialog")).frame(frame).backdrop_color(Color32::from_rgba_unmultiplied(10, 6, 18, 170)).show(ctx, |ui| {
        ui.set_width((width - 50.0).max(0.0));
        heading(ui, title, 26.0);
        ui.add_space(2.0);
        ScrollArea::vertical().max_height((screen.y - 170.0).max(60.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width((ui.available_width() - 4.0).max(0.0));
            ui.spacing_mut().interact_size.y = 24.0;
            body(ui);
        });
        ui.add_space(14.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), BUTTON_HEIGHT), Layout::right_to_left(Align::Center), |ui| {
            for (i, (name, tone, enabled)) in buttons.iter().enumerate().rev() {
                if ui.add_enabled_ui(*enabled, |ui| button(ui, name, *tone)).inner.clicked() {
                    act = Act::Press(i);
                }
            }
        });
    });
    // Enter presses the main button.
    if matches!(act, Act::Stay) && ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(Key::Enter))
        && let Some(i) = buttons.iter().position(|b| b.1 == Tone::Main && b.2) {
            act = Act::Press(i);
        }
    if matches!(act, Act::Stay) && shown.should_close() { Act::Close } else { act }
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
    if value.is_empty() {
        return;
    }
    let wide = ui.available_width() > 360.0;
    if wide {
        ui.horizontal_top(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(130.0, 20.0), egui::Sense::hover());
            ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, name, t::body(15.0), FAINT);
            ui.add(Label::new(RichText::new(value).color(PAPER)).wrap().selectable(true));
        });
    } else {
        small(ui, name, FAINT);
        ui.add(Label::new(RichText::new(value).color(PAPER)).wrap().selectable(true));
    }
}

impl App {
    /// Show a question now, or after the open one.
    pub fn ask_later(&mut self, d: Dialog) {
        if self.dialog.is_none() {
            self.dialog = Some(d);
        } else {
            self.dialogs_waiting.push(d);
        }
    }

    pub fn dialogs(&mut self, ui: &mut Ui) {
        // A question about a download that was cancelled is not needed any more.
        let open: Vec<u64> = self.jobs.iter().map(|j| j.id).collect();
        let needed = |d: &Dialog| !matches!(d, Dialog::ChooseVpks { job, .. } if !open.contains(job));
        self.dialogs_waiting.retain(needed);
        self.dialog.take_if(|d| !needed(d));
        if self.dialog.is_none() && !self.dialogs_waiting.is_empty() {
            self.dialog = Some(self.dialogs_waiting.remove(0));
        }
        if let Some(d) = self.dialog.take() {
            let next = self.show_dialog(ui.ctx(), d);
            if self.dialog.is_none() {
                self.dialog = next;
            } else if let Some(d) = next {
                self.dialogs_waiting.insert(0, d);
            }
        }
    }

    /// Draw one dialog. Returns it if it stays open.
    fn show_dialog(&mut self, ctx: &egui::Context, d: Dialog) -> Option<Dialog> {
        match d {
            Dialog::AlreadyHave(mut h) => {
                let act = modal(ctx, &format!("You already have {}", h.card.name), &[("Cancel", Tone::Plain, true), ("Install", Tone::Main, true)], |ui| {
                    text(ui, format!("New file: {}", h.file.label()), PAPER);
                    ui.add_space(8.0);
                    let choose = |ui: &mut Ui, id: &str, list: &[(String, String)], at: &mut usize| {
                        if list.len() > 1 {
                            ui.horizontal(|ui| {
                                ui.add_space(28.0);
                                let width = (ui.available_width() - 8.0).clamp(80.0, 380.0);
                                super::browse::choice(ui, id, "Which mod", at, &list[*at].1, width, list.iter().enumerate().map(|(i, x)| (i, x.1.clone())));
                            });
                        }
                    };
                    let main = h.mains[h.main].1.clone();
                    option(ui, &mut h.way, Way::AddOn, &format!("Add it to {main}"), "For recolors, sounds and other extras. Both stay on, and the new file wins.");
                    if h.way == Way::AddOn {
                        choose(ui, "main", &h.mains, &mut h.main);
                    }
                    ui.add_space(6.0);
                    option(ui, &mut h.way, Way::Keep, "Keep it next to the other one", "For another version. If they change mostly the same files, only one of them can be on.");
                    ui.add_space(6.0);
                    let old = h.olds[h.old].1.clone();
                    option(ui, &mut h.way, Way::Replace, &format!("Replace {old}"), "The app deletes the old file. The place in the list stays.");
                    if h.way == Way::Replace {
                        choose(ui, "old", &h.olds, &mut h.old);
                    }
                });
                match act {
                    Act::Stay => return Some(Dialog::AlreadyHave(h)),
                    Act::Press(1) => {
                        let to = match h.way {
                            Way::AddOn => Place::Under(h.mains[h.main].0.clone()),
                            Way::Keep => Place::End,
                            Way::Replace => Place::Replace(h.olds[h.old].0.clone()),
                        };
                        self.start_job(h.card, h.file, to, true);
                    }
                    _ => {}
                }
            }
            Dialog::ChooseVpks { job, package, mut on, about } => {
                let any = on.contains(&true);
                let act = modal(ctx, "Choose what to install", &[("Cancel", Tone::Plain, true), ("Install", Tone::Main, any)], |ui| {
                    text(ui, "This download has more than one mod file. Some of them can be versions of the same mod.", LILAC);
                    ui.add_space(6.0);
                    for (i, set) in package.sets.iter().enumerate() {
                        ui.checkbox(&mut on[i], RichText::new(&set.name).color(PAPER));
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            small(ui, about[i].as_str(), FAINT);
                        });
                    }
                    let picked: Vec<usize> = (0..on.len()).filter(|i| on[*i]).collect();
                    let clash = picked.iter().enumerate().find_map(|(n, j)| picked[..n].iter().find(|i| package.sets[**i].shares_files_with(&package.sets[*j])).map(|i| (*i, *j)));
                    if let Some((i, j)) = clash {
                        ui.add_space(4.0);
                        text(ui, format!("{} and {} change the same files, so only the first one will show. Choose one of them.", package.sets[i].name, package.sets[j].name), CORAL);
                    }
                });
                match act {
                    Act::Stay => return Some(Dialog::ChooseVpks { job, package, on, about }),
                    Act::Press(1) => {
                        let chosen = (0..on.len()).filter(|i| on[*i]).collect();
                        self.finish_install(job, *package, chosen);
                    }
                    _ => self.drop_job(job),
                }
            }
            Dialog::ChooseFile { update, had, mut chosen } => {
                let act = modal(ctx, "Choose the new file", &[("Cancel", Tone::Plain, true), ("Install", Tone::Main, chosen.is_some())], |ui| {
                    text(ui, format!("You have: {had}"), LILAC);
                    ui.add_space(6.0);
                    for (i, f) in update.options.iter().enumerate() {
                        option(ui, &mut chosen, Some(i), f.label(), &about_file(f));
                    }
                });
                match (act, chosen.and_then(|i| update.options.get(i)).cloned()) {
                    (Act::Stay, _) => return Some(Dialog::ChooseFile { update, had, chosen }),
                    (Act::Press(1), Some(file)) => self.update_with(&update, file),
                    _ => {}
                }
            }
            Dialog::Remove { ids, what, add_ons, mut with, known } => {
                let act = modal(ctx, &format!("Remove {what}?"), &[("Cancel", Tone::Plain, true), ("Remove", Tone::Danger, true)], |ui| {
                    let more = if known { "You can download them again only if the page is still online." } else { "A mod without a GameBanana page cannot be downloaded again from here." };
                    text(ui, format!("The app deletes the mod files from the addons folder. {more}"), LILAC);
                    if add_ons > 0 {
                        ui.add_space(4.0);
                        ui.checkbox(&mut with, RichText::new(format!("Also remove {}", plural(add_ons, "add-on"))).color(PAPER));
                    }
                });
                match act {
                    Act::Stay => return Some(Dialog::Remove { ids, what, add_ons, with, known }),
                    Act::Press(1) => self.remove(ids, with, what),
                    _ => {}
                }
            }
            Dialog::Nest { ids, what, mut filter, mut to } => {
                let snap = self.snap.clone();
                let first = ids.first().and_then(|id| snap.find(id));
                // Mods of the same page or the same hero are the best guess.
                let changes = |m: &Mod| m.paks.iter().filter_map(|p| snap.about.get(&p.sha256)).map(|a| a.1.as_str()).collect::<String>();
                let hero = first.map(|f| format!("{} {}", f.about(), changes(f))).unwrap_or_default();
                let near = |m: &Mod| match first {
                    Some(f) if f.page().is_some() && f.page() == m.page() => 0,
                    Some(_) if !m.about().is_empty() && hero.contains(m.about()) => 1,
                    _ => 2,
                };
                let mut mains: Vec<&Mod> = snap.mods.iter().filter(|m| m.parent.is_empty() && !ids.contains(&m.id)).collect();
                mains.sort_by_key(|m| near(m));
                let act = modal(ctx, "Choose the main mod", &[("Cancel", Tone::Plain, true), ("Add to this mod", Tone::Main, to.is_some())], |ui| {
                    text(ui, format!("Add-on: {what}. It loads only while the main mod is on, and it wins if both change the same file."), LILAC);
                    ui.add_space(4.0);
                    if mains.len() > 6 {
                        ui.add(TextEdit::singleline(&mut filter).hint_text("Filter").desired_width(f32::INFINITY).margin(Margin::symmetric(11, 8)));
                        ui.add_space(4.0);
                    }
                    if mains.is_empty() {
                        text(ui, "There is no other mod in the list.", PAPER);
                    }
                    let words = filter.to_lowercase();
                    for m in mains.iter().filter(|m| format!("{} {} {}", m.name, m.author, m.about()).to_lowercase().contains(words.trim())) {
                        option(ui, &mut to, Some(m.id.clone()), &m.name, m.option());
                    }
                });
                match (act, to) {
                    (Act::Stay, to) => return Some(Dialog::Nest { ids, what, filter, to }),
                    (Act::Press(1), Some(main)) => {
                        let first = snap.add_ons(&main).next().map(|m| m.id.clone());
                        self.move_mods(ids, main, first);
                    }
                    _ => {}
                }
            }
            Dialog::Edit(form) => return self.edit_details(ctx, form),
            Dialog::Export { mut only_on, left_out, list, code } => {
                let some = !list.is_empty();
                let act = modal(ctx, "Export your mods", &[("Close", Tone::Plain, true), ("Save a text file", Tone::Plain, some), ("Copy the code", Tone::Main, some)], |ui| {
                    text(ui, format!("Send the code or the text file to a friend. Both hold {}: the links, the order, and which mods are on.", plural(list.len(), "mod")), LILAC);
                    if left_out > 0 {
                        let (n, them) = if left_out == 1 { ("One mod has".into(), "it") } else { (format!("{left_out} mods have"), "them") };
                        text(ui, format!("{n} no GameBanana page, so the list cannot hold {them}. You can link a page in the menu of a mod."), CORAL);
                    }
                    ui.add_space(4.0);
                    ui.checkbox(&mut only_on, RichText::new("Only the mods that are on").color(PAPER));
                    if some {
                        ui.add_space(4.0);
                        Frame::new().fill(t::INK).stroke(Stroke::new(1.0, SEAM)).corner_radius(t::RADIUS).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                            ui.set_width(ui.available_width().max(0.0));
                            ScrollArea::vertical().id_salt("code").max_height(150.0).show(ui, |ui| {
                                ui.add(Label::new(RichText::new(&code).font(egui::FontId::monospace(13.5)).color(PAPER)).wrap_mode(egui::TextWrapMode::Wrap).selectable(true));
                            });
                        });
                    }
                });
                let changed = list.len() != share::entries(&self.snap.mods, only_on).0.len();
                match act {
                    Act::Stay if changed => return Some(Dialog::export(&self.snap.mods, only_on)),
                    Act::Stay => return Some(Dialog::Export { only_on, left_out, list, code }),
                    Act::Press(1) => self.save_list(share::to_text(&list)),
                    Act::Press(2) => {
                        ctx.copy_text(code);
                        self.say("The code is copied. In Deadbolt, click Import to use it.");
                    }
                    _ => {}
                }
            }
            Dialog::Import { text: mut value, mut others_off, mut read } => {
                let act = modal(ctx, "Import mods", &[("Cancel", Tone::Plain, true), ("Choose a file", Tone::Plain, true), ("Import", Tone::Main, read.is_ok())], |ui| {
                    text(ui, "Paste a code, or a text with GameBanana links. You can also choose a saved list.", LILAC);
                    ui.add_space(4.0);
                    ScrollArea::vertical().id_salt("paste").max_height(150.0).show(ui, |ui| {
                        let edit = TextEdit::multiline(&mut value).font(egui::FontId::monospace(13.5)).hint_text("DEADBOLT1-").desired_rows(4).desired_width(f32::INFINITY).margin(Margin::symmetric(11, 9));
                        let r = ui.add(edit);
                        if value.is_empty() && ui.memory(|m| m.focused().is_none()) {
                            r.request_focus();
                        }
                        if r.changed() {
                            read = share::read(&value);
                        }
                    });
                    ui.add_space(4.0);
                    match &read {
                        Ok(list) => {
                            let had = list.iter().filter(|e| self.snap.mods.iter().any(|m| e.is(m) && !m.missing())).count();
                            let more = match had {
                                0 => String::new(),
                                n if n == list.len() => " You already have all of them. Import sets their order, and turns them on or off.".into(),
                                n => format!(" You already have {n}."),
                            };
                            text(ui, format!("{} found.{more}", plural(list.len(), "mod")), PAPER);
                            ui.checkbox(&mut others_off, RichText::new("Turn off my other mods").color(PAPER));
                        }
                        Err(e) if !value.trim().is_empty() => drop(text(ui, &e.0, CORAL)),
                        Err(_) => {}
                    }
                });
                match (act, read) {
                    (Act::Stay, read) => return Some(Dialog::Import { text: value, others_off, read }),
                    (Act::Press(1), _) => self.choose_list(),
                    (Act::Press(2), Ok(list)) => self.start_import(list, others_off),
                    _ => {}
                }
            }
            Dialog::ImportProblems { failed } => {
                let mut open = None;
                let act = modal(ctx, &format!("{} could not be installed", plural(failed.len(), "mod")), &[("Close", Tone::Plain, true)], |ui| {
                    for f in &failed {
                        text(ui, &f.name, PAPER);
                        text(ui, &f.why, LILAC);
                        if button(ui, "Open the page", Tone::Plain).clicked() {
                            open = Some(f.page);
                        }
                        ui.add_space(8.0);
                    }
                });
                if let Some(page) = open {
                    self.open_mod(page, None, false);
                } else if matches!(act, Act::Stay) {
                    return Some(Dialog::ImportProblems { failed });
                }
            }
            Dialog::Details { id } => {
                let snap = self.snap.clone();
                let m = snap.find(&id)?;
                if matches!(modal(ctx, &m.name, &[("Close", Tone::Plain, true)], |ui| self.details(ui, m)), Act::Stay) {
                    return Some(Dialog::Details { id });
                }
            }
        }
        None
    }

    /// The form for the link, the file, the name, the author and the version.
    fn edit_details(&mut self, ctx: &egui::Context, mut f: Box<Form>) -> Option<Dialog> {
        let wanted = parse_link(&f.link).map(|l| l.0);
        // Read the page when the user stops typing.
        const PAUSE: Duration = Duration::from_millis(500);
        let ready = f.typed.is_none_or(|t| t.elapsed() >= PAUSE);
        if !ready {
            ctx.request_repaint_after(PAUSE);
        } else if wanted != f.asked {
            (f.asked, f.reading, f.problem, f.page, f.file) = (wanted, wanted.is_some(), None, None, None);
            if let Some(page) = wanted {
                self.read_page(f.id.clone(), page);
            }
        }
        let linked = f.page.is_some() && wanted == f.asked || f.link.trim().is_empty() || wanted.is_some() && wanted == f.old;
        let answered = f.page.is_none() || f.file.is_some();
        let ok = ready && !f.reading && linked && answered && !f.name.trim().is_empty();
        let mut again = false;
        let act = modal(ctx, "Edit details", &[("Cancel", Tone::Plain, true), ("Save", Tone::Main, ok)], |ui| {
            let r = field(ui, "GameBanana page", &mut f.link, "https://gamebanana.com/mods/");
            if r.changed() {
                f.typed = Some(Instant::now());
            }
            if f.link.is_empty() && f.old.is_none() && ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            if f.reading {
                small(ui, "Reading the page", LILAC);
            } else if let Some(p) = &f.problem {
                small(ui, p, CORAL);
                again = button(ui, "Try again", Tone::Plain).clicked();
            } else if wanted.is_none() && !f.link.trim().is_empty() {
                small(ui, "This is not a link to a mod or a sound on GameBanana.", CORAL);
            } else if f.link.trim().is_empty() {
                small(ui, "With a link, the app gets the name, the author and the picture, and finds new versions.", FAINT);
            }
            if let Some((card, files, _)) = &f.page {
                ui.add_space(8.0);
                heading(ui, "Which file is it?", 21.0);
                small(ui, "The app updates the file that you choose here.", LILAC);
                ui.add_space(2.0);
                let mut offer = |ui: &mut Ui, old: bool| {
                    for file in files.iter().filter(|x| x.archived == old) {
                        if option(ui, &mut f.file, Some(file.id), file.label(), &about_file(file)) {
                            f.version = version_of(file, card);
                        }
                    }
                };
                offer(ui, false);
                offer(ui, true);
                option(ui, &mut f.file, Some(0), "I do not know", "The app cannot update this mod until you choose its file.");
                ui.add_space(6.0);
                rule(ui);
            }
            field(ui, "Name", &mut f.name, "");
            field(ui, "Author", &mut f.author, "");
            field(ui, "Version", &mut f.version, "");
        });
        if again {
            f.asked = None;
        }
        match act {
            Act::Stay => return Some(Dialog::Edit(f)),
            Act::Press(1) => {
                let (id, edit) = f.edit();
                self.save_details(id, edit);
            }
            _ => {}
        }
        None
    }

    /// Everything that the app knows about one mod.
    fn details(&self, ui: &mut Ui, m: &Mod) {
        ui.spacing_mut().item_spacing.y = 5.0;
        if let Some(main) = self.snap.find(&m.parent) {
            fact(ui, "Add-on of", &main.name);
        }
        fact(ui, "Author", &m.author);
        fact(ui, "Category", &[m.category.as_str(), &m.subcategory].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "));
        fact(ui, "Version", &m.version);
        fact(ui, "Page", &m.url);
        fact(ui, "Download", &m.file_name);
        fact(ui, "Author's note", &m.file_description);
        if m.file_added > 0 && m.page().is_some() {
            fact(ui, "Released", &date_text(m.file_added));
        }
        fact(ui, "Installed", &date_text(m.installed_at));
        if m.updated_at > m.installed_at + 60 {
            fact(ui, "Updated", &date_text(m.updated_at));
        }
        fact(ui, "Size", &size_text(m.size()));
        ui.add_space(8.0);
        rule(ui);
        ui.add_space(4.0);
        heading(ui, "Mod files", 21.0);
        for pak in &m.paks {
            let now = format!("{}{}.vpk", pak.stem, if pak.single { "" } else { "_dir" });
            let label = if pak.name == now { now } else { format!("{} is stored as {now}", pak.name) };
            ui.add(Label::new(RichText::new(label).color(PAPER)).wrap().selectable(true));
            let about = match self.snap.about.get(&pak.sha256) {
                _ if pak.missing => "The file is missing.".to_owned(),
                _ if pak.off => "This file is off.".to_owned(),
                Some((n, what)) if what.is_empty() => format!("{}.", plural(*n, "file")),
                Some((n, what)) => format!("{}. It changes {what}.", plural(*n, "file")),
                None => "The file cannot be read.".to_owned(),
            };
            line(ui, &about, t::body(14.0), if pak.missing { CORAL } else { FAINT });
            ui.add_space(3.0);
        }
    }
}
