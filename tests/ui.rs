//! The window, driven like a user does it: clicks and keys, without a screen.

mod common;

use common::{Mock, SAMPLE, isolated, make_game, stock};
use deadbolt::service::Core;
use deadbolt::ui::App;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use eframe::egui::{Key, Modifiers, Role, vec2};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

struct Env {
    ui: Harness<'static, App>,
    mock: Mock,
    game: PathBuf,
}

impl Env {
    fn new() -> Self {
        let game = make_game();
        let mock = Mock::start();
        Self { ui: window(1180.0, 780.0), mock, game }.ready()
    }

    fn ready(mut self) -> Self {
        self.settle();
        self
    }

    /// Run until all work is done.
    fn settle(&mut self) {
        let start = Instant::now();
        let mut quiet = 0;
        while quiet < 4 {
            self.ui.step();
            quiet = if self.ui.state().busy() { 0 } else { quiet + 1 };
            std::thread::sleep(Duration::from_millis(12));
            assert!(start.elapsed() < Duration::from_secs(40), "the app is still busy: {:?}", self.ui.state().working());
        }
    }

    #[track_caller]
    fn wait(&mut self, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            self.settle();
            assert!(start.elapsed() < Duration::from_secs(10), "it did not happen");
        }
    }

    #[track_caller]
    fn wait_for(&mut self, text: &str) {
        self.wait(|e| e.has(text));
    }

    fn has(&self, text: &str) -> bool {
        self.ui.query_all_by_label_contains(text).next().is_some()
    }

    #[track_caller]
    fn see(&self, text: &str) {
        if !self.has(text) {
            let all: Vec<String> = self.ui.root().children_recursive().filter_map(|n| n.accesskit_node().label().or(n.accesskit_node().value())).collect();
            panic!("{text:?} is not in the window. It has: {all:#?}");
        }
    }

    #[track_caller]
    fn click(&mut self, text: &str) {
        self.see(text);
        if self.ui.query_all_by_role_and_label(Role::Button, text).next().is_some() {
            return self.click_nth(text, 0);
        }
        self.ui.query_all_by_label(text).next().unwrap_or_else(|| panic!("no exact label {text:?}")).click();
        self.ui.step();
        self.settle();
    }

    #[track_caller]
    fn click_nth(&mut self, text: &str, n: usize) {
        self.ui.query_all_by_role_and_label(Role::Button, text).nth(n).unwrap_or_else(|| panic!("no {text:?} number {n}")).click();
        self.ui.step();
        self.settle();
    }

    fn message(&self) -> String {
        self.ui.state().dock_text().unwrap_or_default().to_owned()
    }

    fn link(&mut self, link: &str) {
        self.ui.state_mut().open_text(link);
        self.settle();
    }

    fn gameinfo(&self) -> Vec<u8> {
        fs::read(self.game.join("gameinfo.gi")).unwrap()
    }

    fn vpks(&self) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.game.join("addons")).into_iter().flatten().flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }
}

fn window(w: f32, h: f32) -> Harness<'static, App> {
    Harness::builder().with_size(vec2(w, h)).with_max_steps(8).build_eframe(|cc| App::new(&cc.egui_ctx, Core::new().unwrap()))
}

#[test]
fn both_buttons_write_the_lines() {
    isolated("both_buttons_write_the_lines", || {
        let mut e = Env::new();
        e.see("Mods are on");
        e.see("No mods yet");
        for name in ["Update gameinfo.gi", "Update mods"] {
            // The app must also repair the file when the watcher is slow, so write and click at once.
            fs::write(e.game.join("gameinfo.gi"), stock()).unwrap();
            e.click(name);
            assert_eq!(e.gameinfo(), SAMPLE, "{name}");
        }
        assert!(e.message().contains("gameinfo.gi has the right lines."), "{}", e.message());
        // Off removes only our line. A click on an update button turns the mods on again.
        e.click("Turn all mods on or off");
        e.see("Mods are off");
        assert!(!String::from_utf8(e.gameinfo()).unwrap().contains("citadel/addons"));
        e.click("Update gameinfo.gi");
        e.see("Mods are on");
        assert_eq!(e.gameinfo(), SAMPLE);
    });
}

#[test]
fn another_program_replaces_the_file() {
    isolated("another_program_replaces_the_file", || {
        let mut e = Env::new();
        let new = e.game.join("new.gi");
        fs::write(&new, stock()).unwrap();
        fs::rename(&new, e.game.join("gameinfo.gi")).unwrap();
        let start = Instant::now();
        while e.gameinfo() != SAMPLE && start.elapsed() < Duration::from_secs(10) {
            e.settle();
        }
        assert_eq!(e.gameinfo(), SAMPLE);
    });
}

#[test]
fn install_switch_and_remove_options() {
    isolated("install_switch_and_remove_options", || {
        let mut e = Env::new();
        e.click("Browse");
        e.see("65 results on GameBanana");
        e.click("Yamato remodel by thiagolima13D");
        e.see("yamato_remodel_color_2_white.zip");
        e.click_nth("Install", 0);
        assert!(e.message().contains("Yamato remodel is installed and on."), "{:?}", (e.message(), e.vpks()));
        assert_eq!(e.vpks(), ["pak01_dir.vpk"]);
        // The second color: keep both, and only the new one is on.
        e.click_nth("Install", 0);
        e.see("You already have Yamato remodel");
        e.click("Keep both");
        assert!(e.message().contains("turned off"), "{}", e.message());
        e.click("Back to the list");
        e.click("Installed");
        e.see("2 mods, 1 on");
        e.click("Turn Yamato remodel on or off");
        assert!(e.message().contains("The app turned off"), "{}", e.message());
        e.see("2 mods, 1 on");
        e.click_nth("More actions", 0);
        e.click("Remove");
        e.see("Remove Yamato remodel?");
        e.ui.key_press(Key::Escape);
        e.settle();
        assert!(!e.has("Remove Yamato remodel?"));
        e.click_nth("More actions", 0);
        e.click("Remove");
        e.click_nth("Remove", 0);
        assert_eq!(e.message(), "Yamato remodel is removed.");
        assert_eq!(e.ui.query_all_by_label("More actions").count(), 1);
    });
}

#[test]
fn choose_files_from_one_download() {
    isolated("choose_files_from_one_download", || {
        let mut e = Env::new();
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/1900001,Mod,650634");
        e.see("Choose what to install");
        e.click("Red version/pak11_dir.vpk");
        e.see("change the same files");
        e.click("Blue version/pak11_dir.vpk");
        assert!(!e.has("change the same files"));
        e.click("Install");
        assert_eq!(e.vpks(), ["pak01_dir.vpk", "pak02_dir.vpk"]);
        // Install again remembers the choice.
        e.click("Install again");
        e.see("Choose what to install");
        e.click("Cancel");
        assert!(!e.ui.state().busy());
        assert_eq!(e.vpks().len(), 2);
    });
}

#[test]
fn comments_show_newest_first() {
    isolated("comments_show_newest_first", || {
        let mut e = Env::new();
        e.link("https://gamebanana.com/mods/694568");
        e.see("Comments");
        let tops = |e: &Env| -> Vec<(String, f32)> {
            let name = |n: &egui_kittest::Node<'_>| n.accesskit_node().label().or(n.accesskit_node().value()).unwrap_or_default();
            e.ui.query_all_by_label_contains("comment ").map(|n| (name(&n), n.rect().top())).filter(|x| x.0.starts_with("comment ") && x.0.len() < 12).collect()
        };
        // Scroll to the end, so that the second page loads too.
        for _ in 0..30 {
            e.ui.hover_at(eframe::egui::pos2(300.0, 500.0));
            e.ui.event(eframe::egui::Event::MouseWheel { source: eframe::egui::MouseWheelSource::Wheel, unit: eframe::egui::MouseWheelUnit::Point, delta: vec2(0.0, -250.0), phase: eframe::egui::TouchPhase::Move, modifiers: Modifiers::NONE });
            e.settle();
        }
        let mut t = tops(&e);
        t.sort_by(|a, b| a.1.total_cmp(&b.1));
        let numbers: Vec<u64> = t.iter().map(|x| x.0[8..].parse().unwrap()).collect();
        assert!(numbers.len() > 3, "{numbers:?}");
        assert_eq!(e.mock.hits("Mod/694568/Posts"), 2);
        assert!(e.mock.hits("Post/5013/Posts") == 1);
        // In the mock, comment i has the time (7 * i) % 20.
        assert!(numbers.windows(2).all(|w| (w[0] * 7) % 20 > (w[1] * 7) % 20), "{numbers:?}");
    });
}

#[test]
fn update_button_installs_new_versions() {
    isolated("update_button_installs_new_versions", || {
        let mut e = Env::new();
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/2000001,Mod,700001");
        assert!(e.message().contains("installed and on"), "{}", e.message());
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/1852033,Mod,694568");
        for (page, name) in [(700_001, "mod_1b.zip"), (694_568, "one.zip"), (694_568, "two.zip")] {
            if name != "two.zip" {
                e.mock.archive_files(page);
            }
            let id = 3_000_000 + name.len() as u64 * 10 + u64::from(name.as_bytes()[0]);
            e.mock.zip(page, id, name, &[("pak01_dir.vpk", &[("models/x.vmdl_c", name.as_bytes())])], "2.0", "", 1_799_000_000);
        }
        e.click("Installed");
        fs::write(e.game.join("gameinfo.gi"), stock()).unwrap();
        e.click("Update mods");
        let m = e.message();
        assert!(m.contains("1 mod updated.") && m.contains("1 mod needs you to choose a file."), "{m}");
        assert_eq!(e.gameinfo(), SAMPLE);
        e.click("Choose update");
        e.click("two.zip");
        e.click("Install");
        assert!(e.message().contains("is updated"), "{}", e.message());
        e.click("Update mods");
        assert!(e.message().contains("All mods are up to date."), "{}", e.message());
    });
}

/// Every page must work at every size, and nothing may stick out of the window.
#[test]
fn all_sizes() {
    isolated("all_sizes", || {
        let mut e = Env::new();
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/2000001,Mod,700001");
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/1852033,Mod,694568");
        for (w, h) in [(420.0, 360.0), (480.0, 900.0), (640.0, 480.0), (899.0, 700.0), (900.0, 420.0), (1280.0, 720.0), (3840.0, 1200.0)] {
            e.ui.set_size(vec2(w, h));
            for page in ["Installed", "Settings", "Browse", "mod", "large"] {
                match page {
                    "mod" => e.link("https://gamebanana.com/mods/694568"),
                    "large" => continue,
                    name => e.click(name),
                }
                for n in e.ui.query_all_by_role(Role::Button) {
                    let r = n.rect();
                    assert!(r.left() >= -0.5 && r.right() <= w + 0.5, "{page} at {w} x {h}: {:?} is at {r:?}", n.accesskit_node().label());
                }
            }
            e.ui.key_press(Key::Escape);
            e.settle();
        }
        // A tiling window manager can make the window smaller than the limit. Nothing may panic.
        for (w, h) in [(150.0, 90.0), (1.0, 1.0), (3000.0, 60.0)] {
            e.ui.set_size(vec2(w, h));
            for page in [Key::Num1, Key::Num2, Key::Num3] {
                e.ui.key_press_modifiers(Modifiers::COMMAND, page);
                e.settle();
            }
            e.link("https://gamebanana.com/mods/694568");
            e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/1852032,Mod,694568");
            e.ui.key_press(Key::Escape);
            e.settle();
        }
    });
}

#[test]
fn keys() {
    isolated("keys", || {
        let mut e = Env::new();
        e.ui.key_press_modifiers(Modifiers::COMMAND, Key::Num3);
        e.settle();
        e.see("Deadlock folder");
        e.ui.key_press_modifiers(Modifiers::COMMAND, Key::F);
        e.settle();
        e.ui.step();
        e.ui.event(eframe::egui::Event::Text("scope".into()));
        e.settle();
        e.see("1 results on GameBanana");
        e.click("Custom Vindicta scope (cyan dot) by vveil");
        e.see("Vindicta Scope Cyan Dot");
        e.ui.key_press(Key::Escape);
        e.settle();
        e.see("1 results on GameBanana");
    });
}

#[test]
fn no_network_and_no_game() {
    isolated("no_network_and_no_game", || {
        let mut ui = window(900.0, 600.0);
        let start = Instant::now();
        while ui.state().busy() || start.elapsed() < Duration::from_millis(300) {
            ui.step();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ui.query_by_label("Choose the Deadlock folder").is_some());
        ui.get_by_label("Browse").click();
        let start = Instant::now();
        while ui.query_by_label("Try again").is_none() {
            ui.step();
            std::thread::sleep(Duration::from_millis(10));
            assert!(start.elapsed() < Duration::from_secs(20));
        }
    });
}

#[test]
fn export_and_import() {
    isolated("export_and_import", || {
        let mut e = Env::new();
        // One download with chosen files, two colors of which one is off, and a file without a page.
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/1900001,Mod,650634");
        e.click("Red version/pak11_dir.vpk");
        e.click("Blue version/pak11_dir.vpk");
        e.click("Install");
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/1851505,Mod,691863");
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/1851502,Mod,691863");
        e.click("Keep both");
        deadbolt::vpk::write_for_tests(&e.game.join("addons/pak40_dir.vpk"), &[("models/a.vmdl_c", b"?")], None);
        e.click("Installed");
        e.wait_for("4 mods, 3 on");
        e.click("Export");
        e.see("One mod has no GameBanana page");
        let label = |e: &Env, start: &str| e.ui.query_all_by_label_contains(start).filter_map(|n| n.accesskit_node().value()).find(|v| v.starts_with(start)).unwrap();
        let code = label(&e, "DEADBOLT1-");
        assert!(code.len() < 90, "{code}");
        e.click("Close");

        // A friend: the list is empty, and one other mod is on.
        while e.ui.query_all_by_label("More actions").next().is_some() {
            e.click_nth("More actions", 0);
            e.click("Remove");
            e.click("Remove");
        }
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/2000001,Mod,700001");
        e.click("Installed");
        e.click("Import");
        assert!(!e.has("found."));
        e.ui.event(eframe::egui::Event::Paste("nonsense".into()));
        e.settle();
        e.see("This text has no code and no GameBanana link.");
        e.ui.key_press_modifiers(Modifiers::COMMAND, Key::A);
        e.settle();
        e.ui.event(eframe::egui::Event::Paste(format!("hey {code} gl")));
        e.settle();
        e.see("3 mods found.");
        e.click("Turn off my other mods");
        e.click_nth("Import", 1);
        assert_eq!(e.message(), "3 mods installed from the list.");
        e.see("4 mods, 2 on");
        assert_eq!(e.vpks(), ["pak01_dir.vpk", "pak02_dir.vpk", "pak03_dir.vpk"]);
        assert!(!e.has("pak20"));

        // The text form, with a page that is gone and one that needs a choice.
        let text = "https://gamebanana.com/mods/650634\nhttps://gamebanana.com/mods/999\nhttps://gamebanana.com/mods/694568\n name: Vindicta\n file: 77";
        let list = common::home().join("list.txt");
        fs::write(&list, text).unwrap();
        e.ui.state_mut().add_path(list);
        e.settle();
        e.see("3 mods found. You already have 1.");
        e.click_nth("Import", 1);
        e.see("2 mods could not be installed");
        e.see("Choose one of the current files.");
        e.click_nth("Open the page", 1);
        e.see("vatican_vindicta_d16c0.zip");

        // The file from the list is gone, and the page has one other file. It keeps its state.
        // A mod with lost files is installed again.
        fs::remove_file(e.game.join("addons/pak01_dir.vpk")).unwrap();
        e.wait(|e| e.ui.state().dock_text().is_none_or(|t| !t.is_empty()) && !e.game.join("addons/pak01_dir.vpk").exists());
        e.click("Installed");
        e.wait_for("The files are missing from the addons folder.");
        e.click("Import");
        e.ui.event(eframe::egui::Event::Paste("https://gamebanana.com/mods/700002\nfile: 5\nstate: off\nhttps://gamebanana.com/mods/650634".into()));
        e.settle();
        e.see("2 mods found.");
        e.click_nth("Import", 1);
        assert_eq!(e.message(), "2 mods installed from the list.");
        assert!(!e.has("The files are missing from the addons folder."));
        e.see("5 mods, 2 on");
    });
}

#[test]
fn pictures_show_and_come_back() {
    isolated("pictures_show_and_come_back", || {
        let mut e = Env::new();
        e.link("deadlock-mod-manager:https://gamebanana.com/mmdl/2000001,Mod,700001");
        let folder = common::home().join(".local/share/deadbolt/thumbnails");
        let one = |folder: &PathBuf| fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).collect::<Vec<_>>();
        let saved = one(&folder);
        assert!(saved.len() == 1 && deadbolt::gamebanana::is_picture(&fs::read(&saved[0]).unwrap()));
        // The picture is lost. The next start gets it again.
        fs::remove_file(&saved[0]).unwrap();
        e.ui = window(1180.0, 780.0);
        let start = Instant::now();
        while one(&folder).is_empty() {
            e.settle();
            assert!(start.elapsed() < Duration::from_secs(10));
        }
        // The grid and the mod page show them too.
        e.click("Browse");
        e.wait(|e| e.ui.state().pictures_ready() > 10);
        e.link("https://gamebanana.com/mods/694568");
        e.wait(|e| e.mock.hits("/img/ss/694568-0.png") > 0 && e.ui.state().pictures_waiting() == 0);
        assert_eq!(e.ui.state().pictures_failed(), 0);
    });
}
