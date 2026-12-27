//! The page with the installed mods and the state of gameinfo.gi.

use super::dialogs::Dialog;
use super::images::{Look, Source};
use super::theme::{self as t, AMETHYST, CORAL, DUSK, FAINT, INK, LILAC, PAPER, SEAM, SKY, VELVET};
use super::widgets::{
    Icon, Tone, bolt_at, button, button_at, button_if, button_width, centered, check_at, heading, icon_button_at, line, no_picture, one_line, paint_icon, plural,
    size_text, text,
};
use super::{App, Page};
use crate::library::{Mod, thumb_path};
use crate::service::Snapshot;
use eframe::egui::{
    self, Align, Color32, CursorIcon, FontId, Frame, Id, Key, Layout, Margin, Modifiers, Popup, Rect, RectAlign, Response, RichText, ScrollArea, Sense,
    SetOpenCommand, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};
use std::collections::HashSet;

/// The filter shows when there are this many mods.
pub const FILTER_FROM: usize = 6;
const ROW: f32 = 84.0;
/// An add-on, under its main mod.
const SUB: f32 = 56.0;
/// One VPK file of a mod that has more than one.
const FILE: f32 = 42.0;
const GAP: f32 = 6.0;
const INDENT: f32 = 34.0;
const MENU: f32 = 226.0;
/// Below this height, the top of the page scrolls away with the list.
const SHORT: f32 = 520.0;

#[derive(Default)]
pub struct State {
    filter: String,
    pub focus_filter: bool,
    drag: Option<Drag>,
    /// Check boxes show in front of all mods.
    selecting: bool,
    pub selected: HashSet<String>,
    /// The last mod that the user selected. A Shift click selects from here.
    last: Option<String>,
}

/// Mods that the user moves with the mouse.
struct Drag {
    ids: Vec<String>,
}

/// Where the dragged mods go.
#[derive(Clone, PartialEq)]
struct Drop {
    parent: String,
    before: Option<String>,
}

/// One row on the screen.
struct Line<'a> {
    m: &'a Mod,
    /// A VPK file of the mod, not the mod itself.
    file: Option<usize>,
    rect: Rect,
}

/// What the user did in the list. It runs after the list is drawn.
enum Act {
    Turn(Vec<String>, bool),
    TurnFile(String, usize, bool),
    Fold(String, bool),
    Select(String, Modifiers),
    Update(String),
    Reinstall(String),
    Comments(Mod),
    OpenPage(Mod),
    Web(String),
    Show(Dialog),
    Step(String, Option<i32>),
    Place(Vec<String>, String, Option<String>),
    Deselect,
}

impl App {
    pub fn installed_page(&mut self, ui: &mut Ui) {
        if ui.available_height() < SHORT {
            // In a low window everything scrolls, so that the list keeps its space.
            ScrollArea::vertical().id_salt("low").auto_shrink([false, false]).show(ui, |ui| {
                self.strip(ui);
                centered(ui, t::CONTENT_MAX, 16.0, |ui| self.installed_content(ui, true));
            });
        } else {
            self.strip(ui);
            centered(ui, t::CONTENT_MAX, 16.0, |ui| self.installed_content(ui, false));
        }
    }

    fn installed_content(&mut self, ui: &mut Ui, low: bool) {
        if self.snap.game_dir.is_none() {
            if self.loaded {
                self.no_game(ui);
            }
            return;
        }
        ui.add_space(12.0);
        self.tools(ui);
        ui.add_space(6.0);
        if self.snap.mods.is_empty() {
            ui.add_space(24.0);
            heading(ui, "No mods yet", 28.0);
            text(ui, "Browse GameBanana to find one. The app downloads it and turns it on. You can also add a file from this computer, or import a list from a friend.", LILAC);
            ui.add_space(10.0);
            if button(ui, "Browse mods", Tone::Main).clicked() {
                self.go(Page::Browse);
            }
            return;
        }
        if low {
            self.list(ui);
        } else {
            ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.list(ui));
        }
    }

    fn no_game(&mut self, ui: &mut Ui) {
        ui.add_space(36.0);
        heading(ui, "Choose the Deadlock folder", 28.0);
        text(ui, "The app looked in your Steam libraries and did not find the game. The folder is usually steamapps/common/Deadlock.", LILAC);
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            if button(ui, "Choose the folder", Tone::Main).clicked() {
                self.choose_game();
            }
            if button(ui, "Look again", Tone::Plain).clicked() {
                self.find_game();
            }
        });
    }

    /// The top strip. The big bolt is the state of gameinfo.gi.
    fn strip(&mut self, ui: &mut Ui) {
        let has_game = self.snap.game_dir.is_some();
        let on = self.settings.mods_on && self.file.ok == Some(true);
        let title = match (self.loaded, has_game, self.file.ok) {
            (false, ..) => "Loading",
            (_, false, _) => "Deadlock was not found",
            (_, _, None) => "gameinfo.gi has a problem",
            _ if !self.settings.mods_on => "Mods are off",
            (_, _, Some(true)) => "Mods are on",
            _ => "gameinfo.gi needs an update",
        };
        let detail = if has_game { self.file.detail.clone() } else { String::new() };
        Frame::new().fill(INK).inner_margin(Margin::symmetric(0, 16)).show(ui, |ui| {
            centered(ui, t::CONTENT_MAX, 16.0, |ui| {
                let buttons = button_width(ui, "Update gameinfo.gi") + button_width(ui, "Update mods") + 8.0;
                let wide = ui.available_width() > buttons + 460.0;
                let bolt = if ui.available_width() > 620.0 { vec2(178.0, 64.0) } else { vec2(118.0, 44.0) };
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(bolt, Sense::hover());
                    if bolt_at(ui, rect, "all mods", on, has_game && self.loaded, "Turn all mods on or off").on_hover_text("Turn all mods on or off").clicked() {
                        self.set_mods_on(!on);
                    }
                    ui.add_space(12.0);
                    let room = (ui.available_width() - if wide { buttons + 16.0 } else { 0.0 }).max(0.0);
                    ui.allocate_ui_with_layout(vec2(room, bolt.y), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(room);
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.add_space((bolt.y - 54.0).max(0.0) / 2.0);
                        line(ui, title, t::title(if wide { 32.0 } else { 27.0 }), PAPER);
                        let color = if self.loaded && has_game && self.file.ok != Some(true) { CORAL } else { LILAC };
                        line(ui, &detail, t::body(15.0), color);
                    });
                    if wide {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| self.update_buttons(ui));
                    }
                });
                if !wide {
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| self.update_buttons(ui));
                }
            });
        });
    }

    fn update_buttons(&mut self, ui: &mut Ui) {
        let ready = self.snap.game_dir.is_some() && self.loaded;
        let free = ready && self.checking.is_none() && self.batch.is_none() && self.import.is_none();
        if button_if(ui, free, "Update mods", Tone::Main).on_hover_text("Write the mod lines into gameinfo.gi, then install new versions from GameBanana").clicked() {
            self.update_mods();
        }
        if button_if(ui, ready, "Update gameinfo.gi", Tone::Plain).on_hover_text("Write the mod lines in the right place in gameinfo.gi").clicked() {
            self.update_gameinfo();
        }
    }

    fn tools(&mut self, ui: &mut Ui) {
        self.list_keys(ui);
        if self.installed.selecting || !self.installed.selected.is_empty() {
            return self.selection_bar(ui);
        }
        let mods = &self.snap.mods;
        let on = mods.iter().filter(|m| self.snap.is_on(m) && !m.missing()).count();
        let mods = self.snap.mods.clone();
        let count = format!("{}, {on} on", plural(mods.len(), "mod"));
        let filter = mods.len() >= FILTER_FROM || !self.installed.filter.is_empty();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let narrow = ui.available_width() < 640.0;
            if !narrow && self.snap.mods.len() > 1 {
                ui.label(RichText::new(count).color(LILAC));
                ui.add_space(8.0);
            }
            if filter {
                let buttons: f32 = ["Select", "Add a file", "Open the folder", "Import", "Export"].iter().map(|b| button_width(ui, b) + 8.0).sum::<f32>() + 8.0;
                let width = if narrow { ui.available_width() } else { (ui.available_width() - buttons).clamp(120.0, 340.0) };
                let edit = TextEdit::singleline(&mut self.installed.filter).hint_text("Filter by name, author or hero").desired_width(width).margin(Margin::symmetric(11, 8));
                let r = ui.add(edit);
                if std::mem::take(&mut self.installed.focus_filter) {
                    r.request_focus();
                }
                if r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.installed.filter.clear();
                }
            }
            if mods.len() > 1 && button(ui, "Select", Tone::Plain).on_hover_text("Choose mods to turn them on or off, group them, or remove them. You can also use a Ctrl click or a Shift click.").clicked() {
                self.installed.selecting = true;
            }
            if button(ui, "Add a file", Tone::Plain).on_hover_text("Install a mod from a file on this computer").clicked() {
                self.add_file();
            }
            if button(ui, "Open the folder", Tone::Plain).clicked() {
                self.open_addons();
            }
            if button(ui, "Import", Tone::Plain).on_hover_text("Install the mods from a code or a text file").clicked() {
                self.dialog = Some(Dialog::import(String::new()));
            }
            if button_if(ui, !self.snap.mods.is_empty(), "Export", Tone::Plain).on_hover_text("Share your list of mods as a code or a text file").clicked() {
                self.dialog = Some(Dialog::export(&self.snap.mods, false));
            }
        });
    }

    fn list_keys(&mut self, ui: &mut Ui) {
        // Mods can disappear while they are selected.
        let snap = self.snap.clone();
        self.installed.selected.retain(|id| snap.find(id).is_some());
        if self.dialog.is_some() || ui.memory(|m| m.focused().is_some()) || Popup::is_any_open(ui.ctx()) {
            return;
        }
        let pressed = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
        if pressed(Modifiers::COMMAND, Key::A) {
            self.select_all();
        }
        if !self.installed.selected.is_empty() && pressed(Modifiers::NONE, Key::Delete) {
            self.dialog = Some(Dialog::remove(&self.snap, self.chosen()));
        }
        if (self.installed.selecting || !self.installed.selected.is_empty()) && pressed(Modifiers::NONE, Key::Escape) {
            self.deselect();
        }
    }

    fn select_all(&mut self) {
        let snap = self.snap.clone();
        self.installed.selected = self.shown(&snap).iter().map(|m| m.id.clone()).collect();
    }

    fn deselect(&mut self) {
        self.installed.selecting = false;
        self.installed.selected.clear();
        self.installed.last = None;
    }

    /// The selected mods, in the order of the list.
    fn chosen(&self) -> Vec<String> {
        self.snap.mods.iter().map(|m| m.id.clone()).filter(|id| self.installed.selected.contains(id)).collect()
    }

    /// The actions for all selected mods. It takes the place of the other tools.
    fn selection_bar(&mut self, ui: &mut Ui) {
        let ids = self.chosen();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.label(RichText::new(format!("{} selected", ids.len())).font(t::bold(15.5)).color(PAPER));
            ui.add_space(8.0);
            let some = !ids.is_empty();
            let press = |ui: &mut Ui, name: &str, tone: Tone| button_if(ui, some, name, tone);
            if press(ui, "Turn on", Tone::Plain).clicked() {
                self.turn(ids.clone(), true);
            }
            if press(ui, "Turn off", Tone::Plain).clicked() {
                self.turn(ids.clone(), false);
            }
            if press(ui, "Make add-ons", Tone::Plain).on_hover_text("Put the selected mods under a main mod").clicked() {
                self.dialog = Some(Dialog::nest(&self.snap, ids.clone()));
            }
            if press(ui, "Remove", Tone::Danger).clicked() {
                self.dialog = Some(Dialog::remove(&self.snap, ids.clone()));
            }
            if button(ui, "Select all", Tone::Quiet).clicked() {
                self.select_all();
            }
            if button(ui, "Done", Tone::Quiet).clicked() {
                self.deselect();
            }
        });
    }

    /// The mods that match the filter. A group shows if one of its mods matches.
    fn shown<'a>(&self, snap: &'a Snapshot) -> Vec<&'a Mod> {
        let words: Vec<String> = self.installed.filter.to_lowercase().split_whitespace().map(Into::into).collect();
        let hit = |m: &Mod| {
            let all = format!("{} {} {} {} {}", m.name, m.author, m.category, m.subcategory, m.option()).to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        };
        snap.mods.iter().filter(|m| hit(m) || snap.find(&m.parent).is_some_and(hit) || snap.add_ons(&m.id).any(hit)).collect()
    }

    fn list(&mut self, ui: &mut Ui) {
        let snap = self.snap.clone();
        let shown = self.shown(&snap);
        if shown.is_empty() {
            ui.add_space(20.0);
            heading(ui, "No mod matches the filter", 26.0);
            ui.add_space(6.0);
            if button(ui, "Clear the filter", Tone::Plain).clicked() {
                self.installed.filter.clear();
            }
            return;
        }
        let filtered = !self.installed.filter.trim().is_empty();
        let can_drag = !filtered && shown.len() > 1;

        // Give each row its place. Then only the visible ones are drawn.
        let width = ui.available_width().max(0.0);
        let start = ui.cursor().min;
        let mut y = start.y;
        let mut lines: Vec<Line> = Vec::new();
        for main in shown.iter().filter(|m| m.parent.is_empty()) {
            let open = filtered || !main.folded;
            let files = |m: &Mod| 0..if open && m.paks.len() > 1 { m.paks.len() } else { 0 };
            let mut group = vec![(*main, None, 0.0, ROW)];
            for sub in shown.iter().filter(|m| open && m.parent == main.id) {
                group.push((sub, None, 1.0, SUB));
                group.extend(files(sub).map(|i| (*sub, Some(i), 2.0, FILE)));
            }
            group.extend(files(main).map(|i| (*main, Some(i), 1.0, FILE)));
            for (m, file, depth, h) in group {
                let x = INDENT * depth;
                lines.push(Line { m, file, rect: Rect::from_min_size(pos2(start.x + x, y), vec2((width - x).max(0.0), h)) });
                y += h + 3.0;
            }
            y += if files(main).is_empty() && !lines.last().is_some_and(|l| l.m.id != main.id) { GAP - 3.0 } else { GAP + 2.0 };
        }
        // Space under the list, where a mod can be dropped.
        let end = y + if self.installed.drag.is_some() { 60.0 } else { 12.0 };
        ui.allocate_exact_size(vec2(width, end - start.y), Sense::hover());
        let view = ui.clip_rect();

        let mut act = None;
        let dragged = self.installed.drag.as_ref().map(|d| d.ids.clone()).unwrap_or_default();
        for l in lines.iter().filter(|l| l.rect.expand(4.0).intersects(view)) {
            let moving = dragged.contains(&l.m.id) || dragged.contains(&l.m.parent);
            if l.file.is_some() || !l.m.parent.is_empty() {
                self.connector(ui, &lines, l);
            }
            if moving {
                ui.painter().rect(l.rect, t::RADIUS, INK, Stroke::new(1.0, SEAM), StrokeKind::Inside);
                continue;
            }
            let done = match l.file {
                Some(i) => file_row(ui, l, i, &snap),
                None => self.row(ui, l, can_drag),
            };
            act = done.or(act);
        }
        if let Some(done) = self.drag(ui, &lines, &snap, view) {
            act = Some(done);
        }
        if let Some(act) = act {
            self.do_act(act, &lines);
        }
    }

    /// The line from a main mod to a row of its group.
    fn connector(&self, ui: &Ui, lines: &[Line], l: &Line) {
        let owner = if l.file.is_some() { &l.m.id } else { &l.m.parent };
        if let Some(from) = lines.iter().find(|x| x.file.is_none() && x.m.id == *owner) {
            let x = l.rect.left() - INDENT / 2.0;
            let s = Stroke::new(1.5, SEAM);
            ui.painter().vline(x, from.rect.bottom()..=l.rect.center().y, s);
            ui.painter().hline(x..=l.rect.left(), l.rect.center().y, s);
        }
    }

    /// Draw the mods that move with the pointer, and the place where they go.
    fn drag(&mut self, ui: &mut Ui, lines: &[Line], snap: &Snapshot, view: Rect) -> Option<Act> {
        let d = self.installed.drag.as_ref()?;
        let ids = d.ids.clone();
        if ui.input(|i| i.key_pressed(Key::Escape)) || ids.iter().any(|id| snap.find(id).is_none()) {
            self.installed.drag = None;
            return None;
        }
        let pointer = ui.ctx().pointer_latest_pos()?;
        let drop = drop_place(lines, snap, &ids, pointer);
        if let Some((_, mark)) = &drop {
            if mark.height() > 4.0 {
                ui.painter().rect_stroke(*mark, t::RADIUS, Stroke::new(2.0, AMETHYST), StrokeKind::Outside);
            } else {
                ui.painter().rect_filled(*mark, 2.0, AMETHYST);
            }
        }
        // A small card follows the pointer. It says what happens, and it leaves the target free.
        let what = match &drop {
            Some((to, _)) if to.parent.is_empty() && ids.iter().any(|id| snap.find(id).is_some_and(|m| !m.parent.is_empty())) => "Take out of the group".to_owned(),
            Some((to, _)) if to.parent.is_empty() => "Move here".to_owned(),
            Some((to, _)) if ids.iter().all(|id| snap.find(id).is_some_and(|m| m.parent == to.parent)) => "Move here in the group".to_owned(),
            Some((to, _)) => format!("Add to {}", snap.find(&to.parent).map_or("this mod", |m| m.name.as_str())),
            None => String::new(),
        };
        let name = one_line(ui, &snap.name_all(&ids), t::bold(15.5), PAPER, 300.0);
        let what = one_line(ui, &what, t::body(14.0), AMETHYST, 300.0);
        let size = vec2(name.size().x.max(what.size().x) + 28.0, name.size().y + what.size().y + 18.0);
        let window = ui.ctx().content_rect();
        let at = pos2((pointer.x + 18.0).min(window.right() - size.x - 8.0), (pointer.y + 14.0).min(window.bottom() - size.y - 8.0));
        let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("dragged mods")));
        let card = Rect::from_min_size(at, size);
        p.rect_filled(card.translate(vec2(0.0, 4.0)), t::RADIUS, Color32::from_black_alpha(100));
        p.rect(card, t::RADIUS, VELVET, Stroke::new(1.0, AMETHYST), StrokeKind::Inside);
        p.galley(card.min + vec2(14.0, 9.0), name.clone(), PAPER);
        p.galley(card.min + vec2(14.0, 9.0 + name.size().y), what, AMETHYST);
        // Scroll when the pointer is near an edge.
        let speed = if pointer.y < view.top() + 40.0 { 9.0 } else if pointer.y > view.bottom() - 40.0 { -9.0 } else { 0.0 };
        if speed != 0.0 {
            ui.scroll_with_delta(vec2(0.0, speed));
        }
        ui.ctx().request_repaint();
        if ui.input(|i| i.pointer.any_down()) {
            return None;
        }
        self.installed.drag = None;
        drop.map(|(to, _)| Act::Place(ids, to.parent, to.before))
    }

    fn do_act(&mut self, act: Act, lines: &[Line]) {
        match act {
            Act::Turn(ids, on) => self.turn(ids, on),
            Act::TurnFile(id, file, on) => self.turn_file(id, file, on),
            Act::Fold(id, folded) => self.fold(id, folded),
            Act::Select(id, keys) => self.select(id, keys, lines),
            Act::Update(id) => self.update_one(&id),
            Act::Reinstall(id) => self.reinstall(&id),
            Act::Comments(m) => {
                if let Some(page) = m.page() {
                    self.open_mod(page, Some(crate::service::card_of(&m)), true);
                }
            }
            Act::OpenPage(m) => {
                if let Some(page) = m.page() {
                    self.open_mod(page, Some(crate::service::card_of(&m)), false);
                }
            }
            Act::Web(url) => self.open(&url),
            Act::Show(d) => self.dialog = Some(d),
            Act::Step(id, by) => self.move_step(&id, by),
            Act::Place(ids, parent, before) => self.move_mods(ids, parent, before),
            Act::Deselect => self.deselect(),
        }
    }

    /// A click selects one mod more or less. With Shift, all mods from the last one to here.
    fn select(&mut self, id: String, keys: Modifiers, lines: &[Line]) {
        let s = &mut self.installed;
        let ids: Vec<&String> = lines.iter().filter(|l| l.file.is_none()).map(|l| &l.m.id).collect();
        let at = |id: &String| ids.iter().position(|x| *x == id);
        if keys.shift
            && let (Some(a), Some(b)) = (s.last.as_ref().and_then(at), at(&id))
        {
            s.selected.extend(ids[a.min(b)..=a.max(b)].iter().map(|x| (*x).clone()));
        } else if !s.selected.remove(&id) {
            s.selected.insert(id.clone());
        }
        s.last = Some(id);
    }

    /// The lines of text under the name of a mod.
    fn facts(&self, m: &Mod) -> Vec<(String, FontId, Color32)> {
        let snap = &self.snap;
        let main = snap.find(&m.parent);
        let same_page = main.is_some_and(|main| main.page().is_some() && main.page() == m.page());
        let mut out: Vec<String> = Vec::new();
        let about = m.about();
        let options = snap.by_page_of(m) > 1 && !m.option().is_empty() && snap.label(m) == m.name;
        let changes = m.paks.first().and_then(|p| snap.about.get(&p.sha256)).map_or("", |a| a.1.as_str());
        let by = match m.page() {
            Some(_) if same_page && !changes.is_empty() => format!("It changes {changes}"),
            Some(_) if about.is_empty() => format!("by {}", m.author),
            Some(_) => format!("{about} by {}", m.author),
            None if !m.author.is_empty() => format!("by {}", m.author),
            None if !m.file_name.is_empty() => format!("Added from the file {}", m.file_name),
            None if !changes.is_empty() => format!("Not identified. It changes {changes}."),
            None => "Not identified. You can link its GameBanana page from the menu.".into(),
        };
        out.push(if options { format!("{}. {by}", m.option()) } else { by });
        let small = t::body(13.5);
        let mut list = vec![(out.remove(0), t::body(if main.is_some() { 14.0 } else { 15.0 }), if snap.is_on(m) { LILAC } else { FAINT })];
        if m.missing() {
            list.push(("The files are missing from the addons folder.".into(), t::body(14.0), CORAL));
        } else if m.folded && snap.add_ons(&m.id).any(|a| self.updates.contains_key(&a.id)) {
            list.push(("An add-on has a new version.".into(), small, SKY));
        } else if m.page().is_some() && m.file_id == 0 {
            list.push(("Choose the installed file in Edit details to get updates.".into(), small, FAINT));
        } else if let Some((other, n)) = self.overlaps.get(&m.id).filter(|_| snap.is_on(m)).and_then(|o| o.first()) {
            let more = self.overlaps[&m.id].len() - 1;
            let name = snap.find(other).map_or("Another mod", |m| snap.label(m));
            let (more, verb) = if more > 0 { (format!(" and {}", plural(more, "other mod")), "change") } else { (String::new(), "changes") };
            list.push((format!("{name}{more} {verb} {} of this mod.", plural(*n, "file")), small, FAINT));
        }
        list
    }

    /// One mod: a large row at the top level, or a smaller one for an add-on.
    fn row(&mut self, ui: &mut Ui, l: &Line, can_drag: bool) -> Option<Act> {
        let (m, row) = (l.m, l.rect);
        let mut act = None;
        let snap = self.snap.clone();
        let sub = !m.parent.is_empty();
        let (on, missing) = (snap.is_on(m), m.missing());
        let selecting = self.installed.selecting || !self.installed.selected.is_empty();
        let selected = self.installed.selected.contains(&m.id);
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(&m.id).max_rect(row));
        let ui = &mut ui;
        // The row itself is under its buttons, so a click on it selects or does nothing.
        let whole = ui.interact(row, ui.scope_id().with("row"), Sense::click());
        let hover = self.installed.drag.is_none() && ui.rect_contains_pointer(row);
        let back = if selected { Color32::from_rgb(0x3A, 0x2E, 0x5A) } else if hover { Color32::from_rgb(0x2D, 0x24, 0x40) } else { DUSK };
        ui.painter().rect_filled(row, t::RADIUS, back);
        if selected {
            ui.painter().rect_stroke(row, t::RADIUS, Stroke::new(1.0, AMETHYST), StrokeKind::Inside);
        }
        let mid = row.center().y;
        let (compact, tiny) = (row.width() < 720.0, row.width() < 440.0);
        let keys = ui.input(|i| i.modifiers);
        let picks = |r: &Response| r.clicked() && (selecting || keys.command || keys.shift);

        // From the left: the handle, the number or a check box, and the picture.
        let mut x = row.left() + 8.0;
        if can_drag {
            let grip = Rect::from_center_size(pos2(x + 9.0, mid), vec2(22.0, row.height() - 12.0));
            let r = ui.interact(grip, ui.scope_id().with("grip"), Sense::drag()).on_hover_and_drag_cursor(CursorIcon::Grab);
            let color = if r.hovered() { PAPER } else { FAINT };
            for (dx, dy) in [(-3.0, -7.0), (3.0, -7.0), (-3.0, 0.0), (3.0, 0.0), (-3.0, 7.0), (3.0, 7.0)] {
                ui.painter().circle_filled(grip.center() + vec2(dx, dy), 1.7, color);
            }
            if r.drag_started() {
                let ids = if selected { self.chosen() } else { vec![m.id.clone()] };
                self.installed.drag = Some(Drag { ids });
            }
            x += 22.0;
        }
        if !tiny || selecting {
            let r = Rect::from_center_size(pos2(x + 17.0, mid), vec2(34.0, 40.0));
            if selecting || hover {
                let r = check_at(ui, r, "select", selected, &format!("Select {}", snap.label(m)));
                if r.clicked() {
                    act = Some(Act::Select(m.id.clone(), keys));
                }
            } else {
                let number = m.slots().next().filter(|_| !missing).map(|s| format!("{s:02}")).unwrap_or_default();
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, number, t::title(if sub { 21.0 } else { 27.0 }), LILAC);
            }
            x += 38.0;
        }
        // An add-on from the page of its main mod has the same picture, so it shows none.
        let own_picture = !sub || snap.find(&m.parent).is_none_or(|main| main.page() != m.page());
        if own_picture && !(tiny && sub) {
            let size = if sub { vec2(68.0, 40.0) } else if tiny { vec2(54.0, 46.0) } else { vec2(if compact { 84.0 } else { 114.0 }, 64.0) };
            let picture = Rect::from_min_size(pos2(x, mid - size.y / 2.0), size);
            let look = Look { radius: 6, blur: m.mature && !self.settings.show_mature, opacity: if on { 1.0 } else { 0.4 }, ..Look::default() };
            if !thumb_path(m).is_some_and(|p| self.paint_picture(ui, picture, &Source::File(p), look)) {
                no_picture(ui.painter(), picture, m.model == "Sound", m.mod_id);
            }
            x = picture.right() + if tiny { 10.0 } else { 14.0 };
        } else {
            x += 6.0;
        }

        // From the right: the menu, the bolt, and the buttons.
        let mut right = row.right() - 10.0;
        let mut place = |w: f32, h: f32, gap: f32| {
            let r = Rect::from_min_size(pos2(right - w, mid - h / 2.0), vec2(w, h));
            right -= w + gap;
            r
        };
        let menu = icon_button_at(ui, place(34.0, 36.0, 6.0), "menu", Icon::Dots, Tone::Quiet, "More actions");
        let bolt = place(64.0, 25.0, 12.0);
        ui.scope(|ui| {
            // The switch of an add-on stays as it is while the main mod is off.
            ui.set_opacity(if m.enabled && !on { 0.45 } else { 1.0 });
            if bolt_at(ui, bolt, "bolt", m.enabled, !missing, &format!("Turn {} on or off", snap.label(m))).clicked() {
                act = Some(Act::Turn(vec![m.id.clone()], !m.enabled));
            }
        });
        if m.page().is_some() && own_picture && row.width() >= 560.0 && icon_button_at(ui, place(36.0, 36.0, 8.0), "comments", Icon::Comment, Tone::Quiet, "Read the newest comments").clicked() {
            act = Some(Act::Comments(m.clone()));
        }
        if sub && !own_picture && !compact {
            place(36.0, 36.0, 8.0); // keep the columns in line
        }
        if let Some(u) = self.updates.get(&m.id) {
            let name = if u.pick.is_some() || compact { "Update" } else { "Choose update" };
            let w = button_width(ui, name);
            if button_at(ui, place(w, 36.0, 10.0), "update", name, Tone::Main).clicked() {
                act = Some(Act::Update(m.id.clone()));
            }
        } else if missing && m.page().is_some() {
            let w = button_width(ui, "Install again");
            if button_at(ui, place(w, 36.0, 10.0), "again", "Install again", Tone::Main).clicked() {
                act = Some(Act::Reinstall(m.id.clone()));
            }
        }
        if !compact {
            let r = place(92.0, 40.0, 14.0);
            let g = one_line(ui, &m.version, t::body(14.5), LILAC, r.width());
            let s = one_line(ui, &size_text(m.size()), t::body(13.5), FAINT, r.width());
            let top = if m.version.is_empty() { mid - s.size().y / 2.0 } else { mid - 1.0 };
            ui.painter().galley(pos2(r.right() - g.size().x, mid - g.size().y - 1.0), g, LILAC);
            ui.painter().galley(pos2(r.right() - s.size().x, top), s, FAINT);
        }
        // The button that shows or hides the group.
        let add_ons = snap.add_ons(&m.id).count();
        if !sub && (add_ons > 0 || m.paks.len() > 1) {
            let name = if add_ons > 0 { plural(add_ons, "add-on") } else { plural(m.paks.len(), "file") };
            let g = one_line(ui, &name, t::bold(14.0), LILAC, 90.0);
            let r = place(if compact { 32.0 } else { g.size().x + 42.0 }, 34.0, 8.0);
            if fold_button(ui, r, &name, (!compact).then_some(g), m.folded) {
                act = Some(Act::Fold(m.id.clone(), !m.folded));
            }
        }

        // The text gets the space between.
        let info = self.facts(m);
        let label = snap.label(m);
        let space = Rect::from_min_max(pos2(x, row.top()), pos2(right.max(x + 40.0), row.bottom()));
        let r = text_block(ui, space, label, if sub { t::bold(15.5) } else { t::title(24.0) }, on, &info, m.page().is_some());
        if picks(&r) || picks(&whole) {
            act = Some(Act::Select(m.id.clone(), keys));
        } else if r.clicked() && m.page().is_some() {
            act = Some(Act::OpenPage(m.clone()));
        }
        // The button opens the menu to the inside of the window. A right click opens it at the pointer.
        let right_click = whole.contains_pointer() && self.dialog.is_none() && ui.input(|i| i.pointer.secondary_clicked());
        let from_button = Popup::menu(&menu).align(RectAlign::BOTTOM_END).width(MENU);
        let at_pointer = Popup::menu(&whole).id(Id::unique(("context menu", &m.id))).at_pointer_fixed().width(MENU).open_memory(right_click.then_some(SetOpenCommand::Bool(true)));
        for popup in [from_button, at_pointer] {
            popup.show(|ui| {
                let many = self.installed.selected.len() > 1 && selected;
                act = if many { self.many_menu(ui) } else { self.row_menu(ui, m) }.or(act.take());
            });
        }
        act
    }

    fn row_menu(&self, ui: &mut Ui, m: &Mod) -> Option<Act> {
        let mut menu = Menu::new(ui);
        let id = || m.id.clone();
        menu.item(ui, if m.enabled { "Turn off" } else { "Turn on" }, !m.missing(), Act::Turn(vec![id()], !m.enabled));
        menu.item(ui, "Select", true, Act::Select(id(), Modifiers::NONE));
        ui.separator();
        menu.item(ui, "Show details", true, Act::Show(Dialog::Details { id: id() }));
        menu.item(ui, if m.page().is_some() { "Edit details" } else { "Link a GameBanana page" }, true, Act::Show(Dialog::edit(m)));
        if m.page().is_some() {
            menu.item(ui, "Read comments", true, Act::Comments(m.clone()));
            menu.item(ui, "Open the mod page", true, Act::OpenPage(m.clone()));
            menu.item(ui, "Open in the web browser", true, Act::Web(m.url.clone()));
        }
        ui.separator();
        if m.parent.is_empty() {
            menu.item(ui, "Make it an add-on", self.snap.mods.iter().any(|x| x.parent.is_empty() && x.id != m.id), Act::Show(Dialog::nest(&self.snap, vec![id()])));
        } else {
            // It goes above its old main mod, so that it still wins.
            menu.item(ui, "Take it out of the group", true, Act::Place(vec![id()], String::new(), Some(m.parent.clone())));
            menu.item(ui, "Choose another main mod", true, Act::Show(Dialog::nest(&self.snap, vec![id()])));
        }
        let near: Vec<&str> = self.snap.mods.iter().filter(|x| x.parent == m.parent).map(|x| x.id.as_str()).collect();
        let at = near.iter().position(|x| *x == m.id).unwrap_or(0);
        menu.item(ui, "Move to the top", at > 0, Act::Step(id(), None));
        menu.item(ui, "Move up", at > 0, Act::Step(id(), Some(-1)));
        menu.item(ui, "Move down", at + 1 < near.len(), Act::Step(id(), Some(1)));
        ui.separator();
        menu.item(ui, "Remove", true, Act::Show(Dialog::remove(&self.snap, vec![id()])));
        menu.act
    }

    /// The menu for all selected mods.
    fn many_menu(&self, ui: &mut Ui) -> Option<Act> {
        let ids = self.chosen();
        let count = plural(ids.len(), "mod");
        let first = self.snap.mods.iter().find(|m| m.parent.is_empty()).map(|m| m.id.clone());
        let mut menu = Menu::new(ui);
        menu.item(ui, &format!("Turn on {count}"), true, Act::Turn(ids.clone(), true));
        menu.item(ui, &format!("Turn off {count}"), true, Act::Turn(ids.clone(), false));
        ui.separator();
        menu.item(ui, "Make them add-ons", true, Act::Show(Dialog::nest(&self.snap, ids.clone())));
        if ids.iter().any(|id| self.snap.find(id).is_some_and(|m| !m.parent.is_empty())) {
            menu.item(ui, "Take them out of their groups", true, Act::Place(ids.clone(), String::new(), first));
        }
        ui.separator();
        menu.item(ui, &format!("Remove {count}"), true, Act::Show(Dialog::remove(&self.snap, ids)));
        menu.item(ui, "Select nothing", true, Act::Deselect);
        menu.act
    }
}

/// Show or hide a group. In a narrow window it is only an arrow.
fn fold_button(ui: &mut Ui, rect: Rect, name: &str, text: Option<std::sync::Arc<egui::Galley>>, folded: bool) -> bool {
    let r = ui.interact(rect, ui.scope_id().with("fold"), Sense::click());
    let hint = format!("{} {name}", if folded { "Show" } else { "Hide" });
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &hint));
    let ink = if r.hovered() || r.has_focus() { PAPER } else { LILAC };
    if r.hovered() || r.has_focus() {
        ui.painter().rect_filled(rect, t::RADIUS, VELVET);
    }
    let arrow = if text.is_some() { pos2(rect.right() - 15.0, rect.center().y) } else { rect.center() };
    if let Some(g) = text {
        ui.painter().galley_with_override_text_color(pos2(rect.left() + 10.0, rect.center().y - g.size().y / 2.0), g, ink);
    }
    paint_icon(ui.painter(), arrow, if folded { Icon::Down } else { Icon::Up }, ink);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(hint).clicked()
}

struct Menu {
    act: Option<Act>,
}

impl Menu {
    fn new(ui: &mut Ui) -> Self {
        ui.set_width(MENU);
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.spacing_mut().button_padding = vec2(10.0, 4.0);
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::NONE;
        Self { act: None }
    }

    fn item(&mut self, ui: &mut Ui, name: &str, enabled: bool, what: Act) {
        let b = egui::Button::new(RichText::new(name).font(t::body(15.5))).min_size(vec2(ui.available_width(), 30.0));
        if ui.add_enabled(enabled, b).clicked() {
            self.act = Some(what);
            ui.close();
        }
    }
}

/// A name with lines of small text under it, in the middle of a space.
fn text_block(ui: &mut Ui, space: Rect, name: &str, font: FontId, on: bool, info: &[(String, FontId, Color32)], click: bool) -> Response {
    let title = one_line(ui, name, font, PAPER, space.width());
    let rest: Vec<_> = info.iter().map(|(s, f, c)| (one_line(ui, s, f.clone(), *c, space.width()), *c)).collect();
    // A low row has space for the name and one line. A problem or a warning is more important than the rest.
    let fit = if space.height() < ROW - 10.0 { &rest[rest.len().saturating_sub(1)..] } else { &rest[..] };
    let tall = title.size().y + fit.iter().map(|g| g.0.size().y + 1.0).sum::<f32>();
    let mut at = pos2(space.left(), space.center().y - tall / 2.0);
    let r = ui.interact(space, ui.scope_id().with("name"), Sense::click());
    let all = || std::iter::once(name).chain(info.iter().map(|i| i.0.as_str())).collect::<Vec<_>>().join("\n");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, all()));
    ui.painter().galley_with_override_text_color(at, title.clone(), if on { PAPER } else { LILAC });
    at.y += title.size().y + 1.0;
    for (g, c) in fit {
        ui.painter().galley(at, g.clone(), *c);
        at.y += g.size().y + 1.0;
    }
    let cut = title.elided || rest.len() > fit.len() || rest.iter().any(|g| g.0.elided);
    let r = if click { r.on_hover_cursor(CursorIcon::PointingHand) } else { r };
    if cut { r.on_hover_text(all()) } else { r }
}

/// One VPK file of a mod, with its own switch.
fn file_row(ui: &mut Ui, l: &Line, i: usize, snap: &Snapshot) -> Option<Act> {
    let (m, row) = (l.m, l.rect);
    let pak = m.paks.get(i)?;
    let on = snap.is_on(m) && !pak.off;
    let mut ui = ui.new_child(egui::UiBuilder::new().id_salt((&m.id, "file", i)).max_rect(row));
    let ui = &mut ui;
    let mid = row.center().y;
    ui.painter().rect_filled(row, t::RADIUS, Color32::from_rgb(0x21, 0x1A, 0x2F));
    let number = pak.slot().filter(|_| !pak.missing).map(|s| format!("{s:02}")).unwrap_or_default();
    ui.painter().text(pos2(row.left() + 25.0, mid), egui::Align2::CENTER_CENTER, number, t::title(19.0), LILAC);
    let bolt = Rect::from_min_size(pos2(row.right() - 114.0, mid - 11.0), vec2(56.0, 22.0));
    let mut act = None;
    ui.scope(|ui| {
        ui.set_opacity(if !pak.off && !on { 0.45 } else { 1.0 });
        if bolt_at(ui, bolt, "bolt", !pak.off, !pak.missing, &format!("Turn the file {} on or off", pak.name)).clicked() {
            act = Some(Act::TurnFile(m.id.clone(), i, pak.off));
        }
    });
    let what = match snap.about.get(&pak.sha256) {
        _ if pak.missing => ("The file is missing.".to_owned(), CORAL),
        Some((_, what)) if !what.is_empty() => (what.clone(), FAINT),
        _ => (size_text(pak.size), FAINT),
    };
    let space = Rect::from_min_max(pos2(row.left() + 48.0, row.top()), pos2((bolt.left() - 14.0).max(row.left() + 88.0), row.bottom()));
    let about = one_line(ui, &what.0, t::body(13.5), what.1, space.width() * 0.5);
    let name = one_line(ui, &pak.name, t::body(14.5), PAPER, space.width() - about.size().x - 12.0);
    let r = ui.interact(space, ui.scope_id().with("name"), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, format!("{}\n{}", pak.name, what.0)));
    ui.painter().galley(pos2(space.right() - about.size().x, mid - about.size().y / 2.0), about.clone(), what.1);
    ui.painter().galley_with_override_text_color(pos2(space.left(), mid - name.size().y / 2.0), name.clone(), if on { PAPER } else { LILAC });
    if name.elided || about.elided {
        r.on_hover_text(format!("{}\n{}", pak.name, what.0));
    }
    act
}

/// Where the dragged mods land, and what to draw there: a thin line, or a frame around a main mod.
fn drop_place(lines: &[Line], snap: &Snapshot, ids: &[String], pointer: egui::Pos2) -> Option<(Drop, Rect)> {
    let rows: Vec<&Line> = lines.iter().filter(|l| !ids.contains(&l.m.id) && !ids.contains(&l.m.parent)).collect();
    let y = pointer.y;
    let far = |l: &Line| (l.rect.top() - y).max(y - l.rect.bottom()).max(0.0);
    let l = rows.iter().min_by(|a, b| far(a).total_cmp(&far(b)))?;
    let bar = |r: Rect, y: f32| Rect::from_x_y_ranges(r.x_range(), y - 1.5..=y + 1.5);
    let to = |parent: &str, before: Option<&str>| Drop { parent: parent.into(), before: before.map(Into::into) };
    // The next mod on the same level that does not move.
    let next = |m: &Mod| {
        let mut near = snap.mods.iter().filter(|x| x.parent == m.parent && !ids.contains(&x.id)).skip_while(|x| x.id != m.id);
        near.nth(1).map(|x| x.id.as_str())
    };
    let part = ((y - l.rect.top()) / l.rect.height().max(1.0)).clamp(0.0, 1.0);
    let first = |main: &Mod| snap.add_ons(&main.id).find(|a| !ids.contains(&a.id)).map(|a| a.id.as_str());
    let group_open = |main: &Mod| rows.iter().any(|x| x.m.parent == main.id || x.file.is_some() && x.m.id == main.id);
    Some(match l.file {
        // Next to the files of a mod: the end of the group. Under the last row: after the group.
        Some(_) if part >= 1.0 && rows.last().is_some_and(|last| std::ptr::eq(*last, *l)) => (to("", None), bar(rows[0].rect, l.rect.bottom() + 6.0)),
        Some(_) => {
            let main = if l.m.parent.is_empty() { l.m } else { snap.find(&l.m.parent)? };
            (to(&main.id, None), bar(l.rect, l.rect.top() - 1.5))
        }
        None if l.m.parent.is_empty() => {
            if part < 0.25 {
                (to("", Some(&l.m.id)), bar(l.rect, l.rect.top() - 3.0))
            } else if part > 0.75 && !group_open(l.m) {
                (to("", next(l.m)), bar(l.rect, l.rect.bottom() + 3.0))
            } else {
                (to(&l.m.id, first(l.m)), l.rect)
            }
        }
        // After the last add-on at the end of the list: out of the group.
        None if part >= 1.0 && y > l.rect.bottom() + 14.0 => (to("", None), bar(rows[0].rect, l.rect.bottom() + 6.0)),
        None if part < 0.5 => (to(&l.m.parent, Some(&l.m.id)), bar(l.rect, l.rect.top() - 1.5)),
        None => (to(&l.m.parent, next(l.m)), bar(l.rect, l.rect.bottom() + 1.5)),
    })
}
