//! Questions that the app asks, and the details of a mod.

use super::App;
use super::jobs::Failed;
use super::theme::{self as t, CORAL, DUSK, FAINT, LILAC, PAPER, SEAM};
use super::widgets::{BUTTON_HEIGHT, Tone, button, date_text, heading, line, plural, rule, size_text, small, text};
use crate::gamebanana::{ModCard, ModFile, parse_link};
use crate::library::Mod;
use crate::Result;
use crate::share::{self, Entry};
use crate::service::{Package, Update};
use crate::vpk::describe;
use eframe::egui::{self, Align, Color32, Frame, Id, Key, Label, Layout, Margin, Modal, RichText, ScrollArea, Stroke, TextEdit, Ui, vec2};

pub enum Dialog {
    AlreadyHave { have: Vec<String>, old: (String, String), card: Box<ModCard>, file: Box<ModFile> },
    ChooseVpks { job: u64, package: Box<Package>, on: Vec<bool>, about: Vec<String> },
    ChooseFile { update: Update, had: String, chosen: Option<usize> },
    Remove { id: String, name: String, known: bool },
    Details { id: String },
    Link { id: String, name: String, text: String },
    Export { only_on: bool, left_out: usize, list: Vec<Entry>, code: String },
    Import { text: String, others_off: bool, read: Result<Vec<Entry>> },
    ImportProblems { failed: Vec<Failed> },
}

impl Dialog {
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
            Dialog::AlreadyHave { have, old, card, file } => {
                let keep = if have.len() == 1 { "Keep both" } else { "Keep all" };
                let act = modal(ctx, &format!("You already have {}", card.name), &[("Cancel", Tone::Plain, true), (keep, Tone::Plain, true), ("Replace", Tone::Main, true)], |ui| {
                    text(ui, format!("Installed: {}.\nNew: {}.", have.join(", "), file.label()), PAPER);
                    ui.add_space(6.0);
                    text(ui, format!("Replace removes {}. If you keep them, you can switch between them in the list. If they change the same files, only one of them can be on.", old.1), LILAC);
                });
                match act {
                    Act::Stay => return Some(Dialog::AlreadyHave { have, old, card, file }),
                    Act::Press(i @ (1 | 2)) => drop(self.start_job(*card, *file, (i == 2).then_some(old.0), true)),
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
                        ui.radio_value(&mut chosen, Some(i), RichText::new(f.label()).color(PAPER));
                        ui.horizontal(|ui| {
                            ui.add_space(28.0);
                            let name = if f.description.is_empty() { "" } else { &f.name };
                            let version = if f.version.is_empty() { String::new() } else { format!("version {}", f.version) };
                            let facts = [name.to_owned(), version, size_text(f.size), date_text(f.added)];
                            small(ui, facts.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "), FAINT);
                        });
                    }
                });
                match (act, chosen.and_then(|i| update.options.get(i)).cloned()) {
                    (Act::Stay, _) => return Some(Dialog::ChooseFile { update, had, chosen }),
                    (Act::Press(1), Some(file)) => self.update_with(&update, file),
                    _ => {}
                }
            }
            Dialog::Remove { id, name, known } => {
                let act = modal(ctx, &format!("Remove {name}?"), &[("Cancel", Tone::Plain, true), ("Remove", Tone::Danger, true)], |ui| {
                    let more = if known { "You can download the mod again only if its page is still online." } else { "This mod has no GameBanana page, so you cannot download it again from here." };
                    text(ui, format!("The app deletes the mod files from the addons folder. {more}"), LILAC);
                });
                match act {
                    Act::Stay => return Some(Dialog::Remove { id, name, known }),
                    Act::Press(1) => self.remove(id, name),
                    _ => {}
                }
            }
            Dialog::Link { id, name, text: mut link } => {
                let found = parse_link(&link);
                let act = modal(ctx, "Link a GameBanana page", &[("Cancel", Tone::Plain, true), ("Link the page", Tone::Main, found.is_some())], |ui| {
                    text(ui, format!("Paste the link of the page for {name}. The app then saves its name, author and picture."), LILAC);
                    ui.add_space(6.0);
                    let r = ui.add(TextEdit::singleline(&mut link).hint_text("https://gamebanana.com/mods/").desired_width(f32::INFINITY).margin(Margin::symmetric(11, 8)));
                    if link.is_empty() && ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                });
                match (act, found) {
                    (Act::Press(1), Some((page, _))) => self.identify(id, page),
                    (Act::Stay, _) => return Some(Dialog::Link { id, name, text: link }),
                    _ => {}
                }
            }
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

    /// Everything that the app knows about one mod.
    fn details(&self, ui: &mut Ui, m: &Mod) {
        ui.spacing_mut().item_spacing.y = 5.0;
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
                Some((n, what)) if what.is_empty() => format!("{}.", plural(*n, "file")),
                Some((n, what)) => format!("{}. It changes {what}.", plural(*n, "file")),
                None => "The file cannot be read.".to_owned(),
            };
            line(ui, &about, t::body(14.0), if pak.missing { CORAL } else { FAINT });
            ui.add_space(3.0);
        }
    }
}
