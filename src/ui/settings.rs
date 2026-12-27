//! The settings page.

use super::tasks::Lane;
use super::theme::{self as t, AMETHYST, CORAL, INK, LILAC, PAPER, SEAM};
use super::widgets::{Tone, button, centered, check, heading, rule, text};
use super::App;
use crate::config::{Settings, backup_dir};
use crate::{APP_NAME, Result, VERSION, desktop};
use eframe::egui::{Frame, FontId, Label, Margin, RichText, ScrollArea, Slider, Stroke, Ui};

const WIDTH: f32 = 780.0;

#[derive(Default)]
pub struct State {
    /// If the app is in the application menu. None: look again.
    menu: Option<bool>,
    zoom: Option<f32>,
}

impl State {
    pub fn refresh(&mut self) {
        self.menu = None;
    }
}

fn code(ui: &mut Ui, value: &str) {
    Frame::new().fill(INK).stroke(Stroke::new(1.0, SEAM)).corner_radius(t::RADIUS).inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
        ScrollArea::horizontal().id_salt(value).auto_shrink([false, true]).show(ui, |ui| {
            ui.add(Label::new(RichText::new(value).font(FontId::monospace(13.5)).color(PAPER)).extend().selectable(true));
        });
    });
}

fn section(ui: &mut Ui, name: &str, first: bool) {
    if !first {
        ui.add_space(20.0);
        rule(ui);
        ui.add_space(14.0);
    }
    heading(ui, name, 26.0);
}

/// Text under a check box, in line with its label.
fn note(ui: &mut Ui, value: &str) {
    Frame::new().inner_margin(Margin { left: 28, bottom: 6, ..Margin::ZERO }).show(ui, |ui| text(ui, value, LILAC));
}

impl App {
    pub fn settings_page(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            centered(ui, WIDTH, 20.0, |ui| {
                ui.add_space(18.0);
                self.settings_game(ui);
                self.settings_start(ui);
                self.settings_site(ui);
                self.settings_app(ui);
                ui.add_space(36.0);
            });
        });
    }

    fn settings_game(&mut self, ui: &mut Ui) {
        section(ui, "Deadlock folder", true);
        let (folder, color) = match &self.snap.game_dir {
            Some(g) => (g.display().to_string(), PAPER),
            None => ("The app did not find Deadlock.".into(), CORAL),
        };
        ui.add(Label::new(RichText::new(folder).color(color)).wrap().selectable(true));
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Choose the folder", Tone::Plain).clicked() {
                self.choose_game();
            }
            if button(ui, "Find it again", Tone::Plain).clicked() {
                self.find_game();
            }
        });

        section(ui, "gameinfo.gi", false);
        text(ui, "These lines are in the SearchPaths block of your file now. The app writes them again when it starts, when it starts the game, when it installs a mod, and each time you click Update mods or Update gameinfo.gi.", LILAC);
        ui.add_space(4.0);
        if !self.file.lines.is_empty() {
            let lines = self.file.lines.clone();
            code(ui, &lines);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.snap.game_dir.is_some(), |ui| {
                if button(ui, "Update gameinfo.gi", Tone::Main).clicked() {
                    self.update_gameinfo();
                }
            });
            if button(ui, "Open the backups", Tone::Plain).clicked() {
                let _ = std::fs::create_dir_all(backup_dir());
                self.open(&backup_dir().to_string_lossy());
            }
        });
    }

    fn settings_start(&mut self, ui: &mut Ui) {
        section(ui, "When you start Deadlock from Steam", false);
        text(ui, "A game update can replace gameinfo.gi while this app is closed. Choose one of these two ways to repair it.", LILAC);
        ui.add_space(6.0);
        let on = self.settings.background_fix;
        let clicked = ui.add_enabled_ui(self.snap.game_dir.is_some(), |ui| check(ui, on, "Repair gameinfo.gi in the background")).inner;
        if clicked {
            let say = if on { "Background repair is off." } else { "Background repair is on." };
            self.desktop_work(|s, v| s.background_fix = v, !on, say, move |gameinfo| desktop::set_background_fix(!on, gameinfo));
        }
        note(ui, "A small systemd service watches the file. It writes the lines again each time the file changes.");
        text(ui, "Or paste this text in Steam, under Deadlock, Properties, Launch options. It repairs the file before each start. If you have other launch options, put them after the semicolon, around %command%.", LILAC);
        ui.add_space(4.0);
        let option = desktop::launch_option();
        code(ui, &option);
        ui.add_space(4.0);
        if button(ui, "Copy the text", Tone::Plain).clicked() {
            ui.ctx().copy_text(option);
            self.say("Copied. Paste it in the Launch options of Deadlock in Steam.");
        }
    }

    fn settings_site(&mut self, ui: &mut Ui) {
        section(ui, "GameBanana", false);
        ui.add_space(4.0);
        let on = self.settings.one_click;
        if check(ui, on, "Open the 1-Click buttons on gamebanana.com with this app") {
            let say = if on { "1-Click buttons no longer open this app." } else { "1-Click buttons on gamebanana.com now open this app." };
            self.desktop_work(|s, v| s.one_click = v, !on, say, move |_| desktop::set_one_click(!on));
        }
        note(ui, "The button on the website says Deadlock Mod Manager, because GameBanana uses the link type of that app. While this setting is on, the link opens here instead.");
        let on = self.settings.show_mature;
        if check(ui, on, "Show pictures of mature content") {
            self.change_settings(|s| s.show_mature = !on);
        }
    }

    fn settings_app(&mut self, ui: &mut Ui) {
        section(ui, "Application", false);
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Size of text and buttons").color(PAPER));
            // Change the size after the user lets go. Else the slider moves away from the pointer.
            let now = ui.ctx().zoom_factor();
            let mut percent = self.settings_page.zoom.unwrap_or(now) * 100.0;
            ui.visuals_mut().widgets.inactive.bg_fill = SEAM;
            ui.visuals_mut().selection.bg_fill = AMETHYST;
            let r = ui.add(Slider::new(&mut percent, 70.0..=200.0).step_by(5.0).fixed_decimals(0).suffix("%").trailing_fill(true));
            if r.changed() {
                self.settings_page.zoom = Some(percent / 100.0);
            }
            if !r.dragged() && !ui.ctx().memory(|m| m.has_focus(r.id) && ui.input(|i| i.pointer.any_down()))
                && let Some(z) = self.settings_page.zoom.take() {
                    ui.ctx().set_zoom_factor(z);
                }
        });
        let on = *self.settings_page.menu.get_or_insert_with(desktop::menu_entry_exists);
        if check(ui, on, "Show the app in the application menu") {
            let one_click = self.settings.one_click;
            if on {
                // The 1-Click links need the menu entry, so both go off together.
                self.desktop_work(|s, _| s.one_click = false, false, "The app is not in the application menu any more.", |_| {
                    desktop::remove_menu_entry();
                    Ok(())
                });
            } else {
                self.desktop_work(|_, _| {}, true, "The app is in the application menu.", move |_| desktop::write_menu_entry(one_click));
            }
        }
        ui.add_space(10.0);
        text(ui, format!("{APP_NAME} {VERSION}. It is not made by Valve or GameBanana. It includes 7-Zip and the Sofia Sans fonts."), LILAC);
    }

    /// Change something outside the app. The setting changes only if this works.
    fn desktop_work(
        &mut self,
        set: impl Fn(&mut Settings, bool) + Send + Sync + 'static,
        value: bool,
        say: &'static str,
        work: impl FnOnce(Option<&std::path::Path>) -> Result<()> + Send + 'static,
    ) {
        let core = self.core.clone();
        self.tasks.run(Lane::Files, move || work(core.gameinfo_path().ok().as_deref()), move |app, result| {
            app.settings_page.refresh();
            match result {
                Ok(()) => {
                    app.change_settings(|s| set(s, value));
                    app.say(say);
                }
                Err(e) => app.say_problem(&e.0),
            }
        });
    }
}

