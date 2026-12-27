//! The page with the installed mods and the state of gameinfo.gi.

use super::dialogs::Dialog;
use super::images::{Look, Source};
use super::theme::{self as t, CORAL, DUSK, FAINT, INK, LILAC, PAPER, SEAM, VELVET};
use super::widgets::{Icon, Tone, bolt_at, button, button_at, button_width, centered, heading, icon_button_at, line, no_picture, one_line, plural, size_text, text};
use super::{App, Page};
use crate::library::{Mod, thumb_path};
use eframe::egui::{
    self, Align, Color32, CursorIcon, Frame, Id, Layout, Margin, Popup, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

/// The filter shows when there are this many mods.
pub const FILTER_FROM: usize = 6;
const ROW: f32 = 84.0;
const GAP: f32 = 6.0;
/// Below this height, the top of the page scrolls away with the list.
const SHORT: f32 = 520.0;

#[derive(Default)]
pub struct State {
    filter: String,
    pub focus_filter: bool,
    drag: Option<Drag>,
}

/// A row that the user moves with the mouse.
struct Drag {
    id: String,
    /// From the top of the row to the pointer.
    grab: f32,
    order: Vec<String>,
}

/// What the user did in the list. It runs after the list is drawn.
enum Act {
    Toggle(String, bool),
    Update(String),
    Reinstall(String),
    Comments(Mod),
    OpenPage(Mod),
    Web(String),
    Show(Dialog),
    Move(String, usize),
    Drop,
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
        ui.add_enabled_ui(ready && self.checking.is_none() && self.batch.is_none(), |ui| {
            if button(ui, "Update mods", Tone::Main).on_hover_text("Write the mod lines into gameinfo.gi, then install new versions from GameBanana").clicked() {
                self.update_mods();
            }
        });
        ui.add_enabled_ui(ready, |ui| {
            if button(ui, "Update gameinfo.gi", Tone::Plain).on_hover_text("Write the mod lines in the right place in gameinfo.gi").clicked() {
                self.update_gameinfo();
            }
        });
    }

    fn tools(&mut self, ui: &mut Ui) {
        let mods = &self.snap.mods;
        let on = mods.iter().filter(|m| m.enabled && !m.missing()).count();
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
                let buttons: f32 = ["Add a file", "Open the folder", "Import", "Export"].iter().map(|b| button_width(ui, b) + 8.0).sum::<f32>() + 8.0;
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
            if button(ui, "Add a file", Tone::Plain).on_hover_text("Install a mod from a file on this computer").clicked() {
                self.add_file();
            }
            if button(ui, "Open the folder", Tone::Plain).clicked() {
                self.open_addons();
            }
            if button(ui, "Import", Tone::Plain).on_hover_text("Install the mods from a code or a text file").clicked() {
                self.dialog = Some(Dialog::import(String::new()));
            }
            ui.add_enabled_ui(!self.snap.mods.is_empty(), |ui| {
                if button(ui, "Export", Tone::Plain).on_hover_text("Share your list of mods as a code or a text file").clicked() {
                    self.dialog = Some(Dialog::export(&self.snap.mods, false));
                }
            });
        });
    }

    fn list(&mut self, ui: &mut Ui) {
        let snap = self.snap.clone();
        let words: Vec<String> = self.installed.filter.to_lowercase().split_whitespace().map(Into::into).collect();
        let hit = |m: &&Mod| {
            let all = format!("{} {} {} {} {}", m.name, m.author, m.category, m.subcategory, m.option()).to_lowercase();
            words.iter().all(|w| all.contains(w.as_str()))
        };
        let mut shown: Vec<&Mod> = snap.mods.iter().filter(hit).collect();
        if shown.is_empty() {
            ui.add_space(20.0);
            heading(ui, "No mod matches the filter", 26.0);
            ui.add_space(6.0);
            if button(ui, "Clear the filter", Tone::Plain).clicked() {
                self.installed.filter.clear();
            }
            return;
        }
        if let Some(d) = &self.installed.drag {
            shown.sort_by_key(|m| d.order.iter().position(|id| *id == m.id));
        }
        let can_drag = words.is_empty() && shown.len() > 1;
        let mut act = None;
        let step = ROW + GAP;
        let width = ui.available_width().max(0.0);
        let (all, _) = ui.allocate_exact_size(vec2(width, shown.len() as f32 * step + 12.0), Sense::hover());
        let (left, top) = (all.left(), all.top());
        let view = ui.clip_rect();
        let row_at = |y: f32| Rect::from_min_size(pos2(left, y), vec2(width, ROW));
        let dragged = self.installed.drag.as_ref().map(|d| d.id.clone());
        for (i, m) in shown.iter().enumerate() {
            let row = row_at(top + i as f32 * step);
            if dragged.as_deref() == Some(&*m.id) {
                // The place where the row will go.
                ui.painter().rect(row, t::RADIUS, INK, Stroke::new(1.0, SEAM), StrokeKind::Inside);
            } else if row.intersects(view)
                && let Some(a) = self.row(ui, row, m, can_drag, false) {
                    act = Some(a);
                }
        }
        if let (Some(m), Some(pointer)) = (shown.iter().find(|m| Some(&m.id) == dragged.as_ref()), ui.ctx().pointer_latest_pos()) {
            let grab = self.installed.drag.as_ref().map_or(0.0, |d| d.grab);
            let y = (pointer.y - grab).clamp(top - 10.0, top + shown.len() as f32 * step);
            self.row(ui, row_at(y), m, can_drag, true);
            let to = (((y - top) / step).round().max(0.0) as usize).min(shown.len() - 1);
            if let Some(d) = &mut self.installed.drag
                && let Some(from) = d.order.iter().position(|id| *id == d.id).filter(|from| *from != to) {
                    let id = d.order.remove(from);
                    d.order.insert(to, id);
                }
            // Scroll when the pointer is near an edge.
            let speed = if pointer.y < view.top() + 40.0 { 9.0 } else if pointer.y > view.bottom() - 40.0 { -9.0 } else { 0.0 };
            if speed != 0.0 {
                ui.scroll_with_delta(vec2(0.0, speed));
            }
            ui.ctx().request_repaint();
            if !ui.input(|i| i.pointer.any_down()) {
                act = Some(Act::Drop);
            }
        }
        if let Some(act) = act {
            self.do_act(act);
        }
    }

    fn do_act(&mut self, act: Act) {
        match act {
            Act::Toggle(id, on) => self.toggle(&id, on),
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
            Act::Move(id, to) => self.move_mod(&id, to),
            Act::Drop => {
                if let Some(d) = self.installed.drag.take()
                    && d.order.iter().ne(self.snap.mods.iter().map(|m| &m.id)) {
                        self.set_order(d.order);
                    }
            }
        }
    }

    fn row(&mut self, ui: &mut Ui, row: Rect, m: &Mod, can_drag: bool, lifted: bool) -> Option<Act> {
        let mut act = None;
        let mut ui = ui.new_child(egui::UiBuilder::new().id_salt((&m.id, lifted)).max_rect(row));
        let ui = &mut ui;
        let hover = !lifted && self.installed.drag.is_none() && ui.rect_contains_pointer(row);
        let back = if lifted { VELVET } else if hover { Color32::from_rgb(0x2D, 0x24, 0x40) } else { DUSK };
        if lifted {
            ui.painter().rect_filled(row.translate(vec2(0.0, 4.0)), t::RADIUS, Color32::from_black_alpha(90));
        }
        ui.painter().rect_filled(row, t::RADIUS, back);
        let missing = m.missing();
        let mid = row.center().y;
        let (compact, tiny) = (row.width() < 720.0, row.width() < 440.0);

        // From the left: the handle, the number, and the picture.
        let mut x = row.left() + 8.0;
        if can_drag {
            let grip = Rect::from_center_size(pos2(x + 9.0, mid), vec2(22.0, ROW - 16.0));
            let r = ui.interact(grip, ui.scope_id().with("grip"), Sense::drag()).on_hover_and_drag_cursor(if lifted { CursorIcon::Grabbing } else { CursorIcon::Grab });
            let color = if r.hovered() || lifted { PAPER } else { FAINT };
            for (dx, dy) in [(-3.0, -7.0), (3.0, -7.0), (-3.0, 0.0), (3.0, 0.0), (-3.0, 7.0), (3.0, 7.0)] {
                ui.painter().circle_filled(grip.center() + vec2(dx, dy), 1.7, color);
            }
            if r.drag_started() && !lifted {
                let at = r.interact_pointer_pos().map_or(ROW / 2.0, |p| p.y - row.top());
                self.installed.drag = Some(Drag { id: m.id.clone(), grab: at, order: self.snap.mods.iter().map(|m| m.id.clone()).collect() });
            }
            x += 22.0;
        }
        if !tiny {
            let number = m.slots().next().filter(|_| !missing).map(|s| format!("{s:02}")).unwrap_or_default();
            let r = Rect::from_center_size(pos2(x + 17.0, mid), vec2(34.0, 40.0));
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, number, t::title(27.0), LILAC);
            let names: Vec<String> = m.slots().map(|s| format!("pak{s:02}_dir.vpk")).collect();
            if !names.is_empty() {
                ui.interact(r, ui.scope_id().with("number"), Sense::hover()).on_hover_text(format!("The game loads it as {}", names.join(", ")));
            }
            x += 38.0;
        }
        let picture = Rect::from_min_size(pos2(x, mid - 32.0), vec2(if compact { 84.0 } else { 114.0 }, 64.0));
        let blur = m.mature && !self.settings.show_mature;
        let dim = if m.enabled { 1.0 } else { 0.4 };
        let path = if tiny { None } else { thumb_path(m) };
        if !tiny {
            let there = path.is_some_and(|p| self.paint_picture(ui, picture, &Source::File(p), Look { radius: 6, blur, opacity: dim, ..Look::default() }));
            if !there {
                no_picture(ui.painter(), picture, m.model == "Sound", m.mod_id);
            }
            x = picture.right() + 14.0;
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
        let bolt = bolt_at(ui, place(64.0, 25.0, 12.0), "bolt", m.enabled, !missing, &format!("Turn {} on or off", m.name));
        if bolt.clicked() {
            act = Some(Act::Toggle(m.id.clone(), !m.enabled));
        }
        if m.page().is_some()
            && icon_button_at(ui, place(36.0, 36.0, 8.0), "comments", Icon::Comment, Tone::Quiet, "Read the newest comments").clicked() {
                act = Some(Act::Comments(m.clone()));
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

        // The text gets the space between.
        let mut info: Vec<(String, egui::FontId, Color32)> = Vec::new();
        let about = m.about();
        let options = self.snap.by_page_of(m) > 1 && !m.option().is_empty();
        let by = match m.page() {
            Some(_) if about.is_empty() => format!("by {}", m.author),
            Some(_) => format!("{about} by {}", m.author),
            None if !m.file_name.is_empty() => format!("Added from the file {}", m.file_name),
            None => match m.paks.first().and_then(|p| self.snap.about.get(&p.sha256)).map(|a| a.1.as_str()) {
                Some(what) if !what.is_empty() => format!("Not identified. It changes {what}."),
                _ => "Not identified. You can link its GameBanana page from the menu.".into(),
            },
        };
        info.push((if options { format!("{}. {by}", m.option()) } else { by }, t::body(15.0), if m.enabled { LILAC } else { FAINT }));
        if missing {
            info.push(("The files are missing from the addons folder.".into(), t::body(14.0), CORAL));
        } else if let Some((other, n)) = self.overlaps.get(&m.id).filter(|_| m.enabled).and_then(|o| o.first()) {
            let more = self.overlaps[&m.id].len() - 1;
            let name = self.snap.find(other).map_or("another mod", |m| m.name.as_str());
            let more = if more > 0 { format!(" and {}", plural(more, "other mod")) } else { String::new() };
            info.push((format!("Shares {} with {name}{more}. The higher mod wins.", plural(*n, "file")), t::body(13.5), FAINT));
        }
        let space = Rect::from_min_max(pos2(x, row.top()), pos2(right.max(x + 40.0), row.bottom()));
        let name = one_line(ui, &m.name, t::title(24.0), PAPER, space.width());
        let rest: Vec<_> = info.iter().map(|(s, f, c)| (one_line(ui, s, f.clone(), *c, space.width()), *c)).collect();
        let tall = name.size().y + rest.iter().map(|g| g.0.size().y + 1.0).sum::<f32>();
        let mut at = Pos2::new(x, mid - tall / 2.0);
        let label = ui.interact(space, ui.scope_id().with("name"), if m.page().is_some() { Sense::click() } else { Sense::hover() });
        let all = || std::iter::once(m.name.as_str()).chain(info.iter().map(|i| i.0.as_str())).collect::<Vec<_>>().join("\n");
        label.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, all()));
        let color = if !m.enabled { LILAC } else { PAPER };
        ui.painter().galley_with_override_text_color(at, name.clone(), color);
        at.y += name.size().y + 1.0;
        let cut = name.elided || rest.iter().any(|g| g.0.elided);
        for (g, c) in rest {
            ui.painter().galley(at, g.clone(), c);
            at.y += g.size().y + 1.0;
        }
        let label = if m.page().is_some() { label.on_hover_cursor(CursorIcon::PointingHand) } else { label };
        if label.clicked() {
            act = Some(Act::OpenPage(m.clone()));
        }
        if cut {
            label.on_hover_text(all());
        }

        // A right click anywhere on the row opens the same menu.
        let whole = ui.interact(row, ui.scope_id().with("row"), Sense::hover());
        let right_click = whole.contains_pointer() && ui.input(|i| i.pointer.secondary_clicked()) && self.dialog.is_none();
        let popup = Id::unique(("row menu", &m.id));
        if right_click {
            Popup::open_id(ui.ctx(), popup);
        }
        Popup::menu(&menu).id(popup).show(|ui| {
            if let Some(a) = self.row_menu(ui, m) {
                act = Some(a);
            }
        });
        if lifted { None } else { act }
    }

    fn row_menu(&self, ui: &mut Ui, m: &Mod) -> Option<Act> {
        ui.set_min_width(210.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        ui.spacing_mut().button_padding = vec2(10.0, 4.0);
        ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
        ui.visuals_mut().widgets.hovered.bg_stroke = Stroke::NONE;
        let mut act = None;
        let mut item = |ui: &mut Ui, name: &str, enabled: bool, what: Act| {
            let b = egui::Button::new(RichText::new(name).font(t::body(15.5))).min_size(vec2(ui.available_width(), 32.0));
            if ui.add_enabled(enabled, b).clicked() {
                act = Some(what);
                ui.close();
            }
        };
        item(ui, "Show details", true, Act::Show(Dialog::Details { id: m.id.clone() }));
        if m.page().is_some() {
            item(ui, "Read comments", true, Act::Comments(m.clone()));
            item(ui, "Open the mod page", true, Act::OpenPage(m.clone()));
            item(ui, "Open in the web browser", true, Act::Web(m.url.clone()));
        } else {
            item(ui, "Link a GameBanana page", true, Act::Show(Dialog::Link { id: m.id.clone(), name: m.name.clone(), text: String::new() }));
        }
        ui.separator();
        let (at, last) = (self.snap.mods.iter().position(|x| x.id == m.id).unwrap_or(0), self.snap.mods.len().saturating_sub(1));
        item(ui, "Move to the top", at > 0, Act::Move(m.id.clone(), 0));
        item(ui, "Move up", at > 0, Act::Move(m.id.clone(), at.saturating_sub(1)));
        item(ui, "Move down", at < last, Act::Move(m.id.clone(), at + 1));
        ui.separator();
        item(ui, "Remove", true, Act::Show(Dialog::Remove { id: m.id.clone(), name: m.name.clone(), known: m.page().is_some() }));
        act
    }
}
