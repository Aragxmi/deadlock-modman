//! Installs, order, updates and failures, against a local copy of the API.

mod common;

use common::{Mock, SAMPLE, home, isolated, make_game, stock};
use deadbolt::archive::extract_vpks;
use deadbolt::index::{Ask, Store};
use deadbolt::gamebanana::{Model, PageId, Stop, Thread, Order};
use deadbolt::library::{Edit, Library, Mod, PageEdit, Place, Placed, Staged};
use deadbolt::service::Core;
use deadbolt::vpk::write_for_tests;
use deadbolt::{Result, desktop, single, steam};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

fn page(id: u64) -> PageId {
    PageId { model: Model::Mod, id }
}

struct Env {
    mock: Mock,
    core: Core,
    game: PathBuf,
}

impl Env {
    fn new() -> Self {
        let game = make_game();
        Self { mock: Mock::start(), core: Core::new().unwrap(), game }
    }

    /// Install a file of a page, and return the id of the mod.
    fn get(&self, id: u64, file: Option<u64>, chosen: Option<&[usize]>, replace: Option<&str>) -> Result<String> {
        let p = self.core.gb.page(page(id))?;
        let f = p.files.iter().find(|f| file.is_none_or(|id| f.id == id)).unwrap().clone();
        let package = self.core.fetch(p.card, f, &|_, _| {}, &AtomicBool::new(false)).map_err(|e| match e {
            Stop::Failed(e) => e,
            Stop::Cancelled => panic!(),
        })?;
        let chosen = chosen.map(<[_]>::to_vec).or_else(|| package.known_choice(None)).unwrap_or_else(|| package.suggestion());
        self.core.install(&package, &chosen, &replace.map_or(Place::End, |id| Place::Replace(id.into())))?;
        Ok(replace.map_or_else(|| self.mods().last().unwrap().id.clone(), Into::into))
    }

    /// Install a file as an add-on.
    fn add_on(&self, id: u64, file: u64, main: &str) -> String {
        let before = self.mods();
        let p = self.core.gb.page(page(id)).unwrap();
        let f = p.files.iter().find(|f| f.id == file).unwrap().clone();
        let package = self.core.fetch(p.card, f, &|_, _| {}, &AtomicBool::new(false)).ok().unwrap();
        self.core.install(&package, &[0], &Place::Under(main.into())).unwrap();
        self.mods().into_iter().find(|m| before.iter().all(|b| b.id != m.id)).unwrap().id
    }

    /// A page like "Shiv Resharpened": a main file, the same without animations, and optional files.
    fn shiv(&self) {
        let body = |n: usize| (0..n).map(|i| format!("models/heroes_staging/shiv/part{i}.vmdl_c")).collect::<Vec<_>>();
        self.mock.add("Mod", 756_293, "Shiv Resharpened (NEW STYLE)", "PloobisMDL", 33295, 33323, "1.1", "show");
        for (id, name, files, about) in [
            (1_933_454, "shiv_resharpened_v1_1.zip", body(10), "Shiv model + Default Textures + Anims"),
            (1_933_453, "shiv_no_anims_v1_1.zip", body(9), "NO ANIMS + Shiv model + Default Textures"),
            (1_944_540, "golden_gun_11.zip", body(1), "Optional GOLDEN GUN recolor for all Skins"),
            (1_933_347, "fine_shade_of_purple.zip", body(3), "Optional PURPLE + GOLD recolor + Shoutout FineOkay"),
        ] {
            let files: Vec<(&str, &[u8])> = files.iter().map(|f| (f.as_str(), name.as_bytes())).collect();
            self.mock.zip(756_293, id, name, &[("pak01_dir.vpk", &files)], "1", about, 1_797_156_000);
        }
    }

    fn mods(&self) -> Vec<Mod> {
        self.core.snapshot().mods
    }

    fn one(&self, id: &str) -> Mod {
        self.core.snapshot().find(id).unwrap().clone()
    }

    fn slots(&self, id: &str) -> Vec<usize> {
        self.one(id).slots().collect()
    }

    /// The bytes of the first VPK of a mod.
    fn body(&self, id: &str) -> Vec<u8> {
        fs::read(self.one(id).paks[0].main_file(&self.game.join("addons"))).unwrap()
    }

    fn names(&self) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(self.game.join("addons")).into_iter().flatten().flatten().filter(|e| e.path().is_file()).map(|e| e.file_name().into_string().unwrap()).collect();
        v.sort();
        v
    }

    fn lib<T>(&self, work: impl FnOnce(&mut Library) -> Result<T>) -> T {
        self.core.with_library(work).unwrap()
    }

    fn vpk(&self, name: &str, file: &str, body: &[u8]) {
        write_for_tests(&self.game.join("addons").join(name), &[(file, body)], None);
    }
}

fn paks(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("pak{i:02}_dir.vpk")).collect()
}

#[test]
fn finds_the_game() {
    isolated("finds_the_game", || {
        assert_eq!(steam::find_game(), None);
        let lib = home().join("big drive/SteamLibrary");
        let game = lib.join("steamapps/common/Deadlock/game/citadel");
        fs::create_dir_all(game.join("addons")).unwrap();
        fs::write(game.join("gameinfo.gi"), SAMPLE).unwrap();
        let root = home().join(".local/share/Steam/steamapps");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n \"0\"\n {{\n \"path\" \"{}\"\n }}\n}}\n", lib.display())).unwrap();
        assert_eq!(steam::find_game().as_deref(), Some(&*game));
        for sub in ["", "game", "game/citadel", "game/citadel/addons", "game/citadel/gameinfo.gi", "game/bin"] {
            assert_eq!(steam::normalize(&lib.join("steamapps/common/Deadlock").join(sub)).as_deref(), Some(&*game), "{sub}");
        }
        assert_eq!(steam::normalize(&lib).as_deref(), Some(&*game));
        assert_eq!(steam::normalize(&home()), None);
    });
}

#[test]
fn browse_and_comments() {
    isolated("browse_and_comments", || {
        let e = Env::new();
        let gb = &e.core.gb;
        let first = gb.browse(Model::Mod, 1, Order::Downloaded, 0, "").unwrap();
        assert!(first.cards.len() == 24 && !first.last && first.total == 65);
        assert!(gb.browse(Model::Mod, 3, Order::Downloaded, 0, "").unwrap().last);
        assert!(gb.browse(Model::Mod, 1, Order::Name, 0, "content warning").unwrap().cards[0].mature);
        assert!(gb.browse(Model::Mod, 1, Order::Downloaded, 33324, "scope").unwrap().cards.iter().all(|c| c.subcategory == "Vindicta"));
        assert_eq!(gb.browse(Model::Mod, 1, Order::Hot, 0, "vatican").unwrap().cards.len(), 1);
        assert!(gb.browse(Model::Mod, 1, Order::Hot, 0, "é").is_err());
        assert_eq!(gb.browse(Model::Sound, 1, Order::Hot, 0, "").unwrap().cards[0].thumb, "");
        assert_eq!(gb.categories(Model::Mod, 33295).unwrap().len(), 5);
        assert!(gb.page(page(5)).unwrap_err().0.contains("no longer exists"));

        let a = gb.comments(Thread::Page(page(694568)), 1).unwrap();
        let b = gb.comments(Thread::Page(page(694568)), 2).unwrap();
        assert!(a.total == 20 && a.list.len() == 15 && !a.last && b.list.len() == 5 && b.last);
        let all: Vec<i64> = a.list.iter().chain(&b.list).map(|c| c.added).collect();
        assert!(all.is_sorted_by(|x, y| x > y), "newest first");
        let bad = a.list.iter().chain(&b.list).find(|c| c.text.contains("not working")).unwrap();
        let reply = &gb.comments(Thread::Replies(bad.id), 1).unwrap().list[0];
        assert!(bad.replies == 1 && !bad.by_mod_author && reply.by_mod_author && reply.author == "neoNote");
    });
}

/// Change the times in the saved search list, as if the app read it so many seconds ago.
fn age_index(seconds: i64) {
    let path = home().join(".cache/deadbolt/index/mod.json");
    let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for key in ["all", "recent", "new"] {
        v["times"][key] = (v["times"][key].as_i64().unwrap() - seconds).into();
    }
    for row in v["cards"].as_array_mut().unwrap() {
        row[0] = (row[0].as_i64().unwrap() - seconds).into();
    }
    fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
}

#[test]
fn search_list() {
    isolated("search_list", || {
        let e = Env::new();
        let now = chrono::Utc::now().timestamp();
        let day = 86_400;
        // 65 mods on two long pages.
        e.mock.make_quiet(now - 50 * day);
        e.mock.stats(694568, 900, 200_000, now - 700 * day, now - 690 * day); // loved, but old
        e.mock.stats(730715, 80, 12_700, now - 14 * day, now - 7 * day); // popular and recent
        e.mock.stats(700002, 1, 40, now - 3600, now - 3600); // new
        let pages = || e.mock.hits("_nPerpage=50");
        let store = Store::default();
        let refresh = |s: &Store| s.refresh(&e.core.gb, Model::Mod, &|| ());
        let find = |s: &Store, text: &str, hero: &str, order| {
            let ask = Ask { text: text.into(), category: String::new(), hero: hero.into(), order };
            s.with(Model::Mod, |i| i.search(&ask, now)).unwrap().iter().map(|c| c.page.id).collect::<Vec<_>>()
        };
        assert!(store.with(Model::Mod, |_| ()).is_none());

        // The site stops the app in the middle. It goes on from there the next time.
        e.mock.refuse(Some("_nPerpage=50&_nPage=2"));
        assert!(refresh(&store).unwrap_err().0.contains("too many requests"));
        assert_eq!(store.with(Model::Mod, |i| (i.is_complete(), i.percent())), Some((false, 76)));
        e.mock.refuse(None);
        refresh(&store).unwrap();
        assert_eq!(store.with(Model::Mod, |i| (i.is_complete(), i.percent())), Some((true, 100)));
        assert_eq!(find(&store, "", "", Order::Hot).len(), 65);
        assert_eq!(find(&store, "vindicta", "", Order::Hot)[0], 730715);
        assert_eq!(find(&store, "vindicta", "", Order::Liked)[0], 694568);
        assert_eq!(find(&store, "vindicta", "", Order::Newest)[0], 700002);
        assert!(find(&store, "midnight", "Haze", Order::Hot).len() == 12 && find(&store, "abrams", "Haze", Order::Hot).is_empty());

        // The next start reads the file, and asks for nothing.
        let n = pages();
        let store = Store::default();
        refresh(&store).unwrap();
        assert!(pages() == n && find(&store, "", "", Order::Hot).len() == 65);

        // Later it reads only the first page, which has the new mods.
        age_index(2 * 3600);
        e.mock.add("Mod", 800_100, "Vindicta in space", "neoNote", 33295, 33324, "", "show");
        e.mock.stats(800_100, 500, 9_000, now - 600, now - 600);
        e.mock.remove(700_059);
        let store = Store::default();
        refresh(&store).unwrap();
        assert_eq!(pages(), n + 1);
        assert_eq!(find(&store, "vindicta", "", Order::Hot)[..2], [800_100, 730715]);
        assert_eq!(find(&store, "", "", Order::Hot).len(), 66);

        // After two weeks it reads all pages, and forgets the mod that is gone.
        age_index(15 * day);
        let store = Store::default();
        refresh(&store).unwrap();
        assert_eq!((pages(), find(&store, "", "", Order::Hot).len()), (n + 3, 65));

        // A damaged file is the same as no file. An empty answer changes nothing.
        fs::write(home().join(".cache/deadbolt/index/mod.json"), b"{\"format\":1,").unwrap();
        let store = Store::default();
        refresh(&store).unwrap();
        assert_eq!(find(&store, "", "", Order::Hot).len(), 65);
        assert_eq!(fs::read_dir(home().join(".cache/deadbolt/index")).unwrap().count(), 1);
    });
}

#[test]
fn install_saves_details_and_repairs_gameinfo() {
    isolated("install_saves_details_and_repairs_gameinfo", || {
        let e = Env::new();
        fs::write(e.game.join("gameinfo.gi"), stock()).unwrap();
        let id = e.get(730715, None, None, None).unwrap(); // a .rar with a folder inside
        assert_eq!(e.names(), paks(1));
        assert_eq!(fs::read(e.game.join("gameinfo.gi")).unwrap(), SAMPLE);
        let m = Library::open(&e.game).mods.remove(0);
        assert_eq!((m.id.as_str(), m.name.as_str(), m.author.as_str(), m.about(), m.file_id), (id.as_str(), "Custom Vindicta scope (cyan dot)", "vveil", "Vindicta", 1858937));
        assert_eq!((m.option(), m.paks[0].name.as_str()), ("Vindicta Scope Cyan Dot", "scope/pak01_dir.vpk"));
        assert!(deadbolt::library::thumb_path(&m).is_some());
        assert_eq!(fs::read_dir(e.game.join("addons/disabled")).unwrap().count(), 0);
        assert_eq!(fs::read_dir(home().join(".cache/deadbolt/work")).unwrap().count(), 0);
    });
}

#[test]
fn reads_the_list_of_version_1() {
    isolated("reads_the_list_of_version_1", || {
        let e = Env::new();
        let id = e.get(700001, None, None, None).unwrap();
        // Version 1 wrote the same fields, but not "version": 2, and it had other settings.
        let db = home().join(".local/share/deadbolt/library.json");
        let text = fs::read_to_string(&db).unwrap().replace("\"version\": 2,", "\"version\": 1, \"game_dir\": \"/x\",");
        fs::write(&db, text).unwrap();
        fs::write(home().join(".config/deadbolt/settings.json"), format!("{{\"game_dir\": \"{}\", \"mods_on\": false, \"window\": \"AdnQ\", \"zoom\": \"bad\"}}", e.game.display())).unwrap();
        let core = Core::new().unwrap();
        assert!(!core.with_library(Library::scan).unwrap());
        assert_eq!(core.snapshot().mods[0].id, id);
        assert!(!core.settings().mods_on && core.settings().zoom == 1.0);
    });
}

#[test]
fn options_in_one_download() {
    isolated("options_in_one_download", || {
        let e = Env::new();
        let p = e.core.gb.page(page(650634)).unwrap();
        let fetch = || e.core.fetch(p.card.clone(), p.files[0].clone(), &|_, _| {}, &AtomicBool::new(false)).unwrap();
        let package = fetch();
        let names: Vec<_> = package.sets.iter().map(|s| s.name.clone()).collect();
        assert_eq!(names, ["Blue version/pak11_dir.vpk", "Main/pak10_dir.vpk", "Red version/pak11_dir.vpk"]);
        assert_eq!((package.known_choice(None), package.suggestion()), (None, vec![0, 1]));
        e.core.install(&package, &[1, 2], &Place::End).unwrap();
        assert_eq!(e.names(), paks(2));
        // Blue and Red have the same file name. The last choice must still be clear.
        assert_eq!(fetch().known_choice(Some(&e.mods()[0])), Some(vec![1, 2]));
    });
}

#[test]
fn order_toggle_and_remove() {
    isolated("order_toggle_and_remove", || {
        let e = Env::new();
        let ids: Vec<String> = [700001, 700002, 700003].map(|i| e.get(i, None, None, None).unwrap()).into();
        let [a, b, c] = &ids[..] else { panic!() };
        let bodies: Vec<_> = ids.iter().map(|i| e.body(i)).collect();
        e.lib(|l| l.move_to(std::slice::from_ref(c), "", Some(a)));
        assert_eq!([c, a, b].map(|i| e.slots(i)), [[1], [2], [3]]);
        e.lib(|l| l.set_enabled(std::slice::from_ref(a), false));
        assert!(e.slots(b) == [2] && e.names() == paks(2) && e.slots(a).is_empty());
        e.lib(|l| l.set_enabled(std::slice::from_ref(a), true));
        assert!(e.slots(a) == [2] && ids.iter().map(|i| e.body(i)).eq(bodies));
        e.lib(|l| l.remove(std::slice::from_ref(c), false));
        assert!(e.slots(a) == [1] && e.slots(b) == [2] && e.names() == paks(2));
    });
}

#[test]
fn files_that_are_already_there() {
    isolated("files_that_are_already_there", || {
        let e = Env::new();
        e.vpk("pak03_dir.vpk", "models/heroes_staging/haze/haze.vmdl_c", b"x");
        write_for_tests(&e.game.join("addons/pak07_dir.vpk"), &[("sounds/a.vsnd_c", b"yyy")], Some(0));
        e.vpk("My Skin.vpk", "materials/a.vmat_c", b"z");
        e.vpk("PAK09_DIR.VPK", "materials/b.vmat_c", b"zz");
        assert!(e.lib(Library::scan) && !e.lib(Library::scan));
        let got: Vec<_> = e.mods().iter().map(|m| (m.name.clone(), m.enabled)).collect();
        assert_eq!(got, [("pak03".into(), true), ("pak07".into(), true), ("PAK09".into(), true), ("My Skin".to_owned(), false)]);
        let s = e.core.snapshot();
        assert_eq!(s.about[&s.mods[0].paks[0].sha256], (1, "Haze: models".into()));
        // A new mod never overwrites a file, although each download here has the same name.
        let new = e.get(700001, None, None, None).unwrap();
        assert_eq!(e.slots(&new), [4]);
        assert_eq!(e.names(), ["pak01_dir.vpk", "pak02_000.vpk", "pak02_dir.vpk", "pak03_dir.vpk", "pak04_dir.vpk"]);
        let skin = e.mods().into_iter().find(|m| m.name == "My Skin").unwrap().id;
        e.lib(|l| l.set_enabled(std::slice::from_ref(&skin), true));
        assert_eq!(e.slots(&skin).len(), 1);
        let card = e.core.gb.page(page(694568)).unwrap().card;
        let edit = Edit { name: card.name.clone(), author: card.author.clone(), version: String::new(), page: PageEdit::Set(Box::new(card), None), thumb: None };
        e.lib(|l| l.edit(&skin, &edit));
        assert_eq!((e.one(&skin).name.as_str(), e.one(&skin).version.as_str()), ("Vatican Vindicta (CITY NEVERS SLEEPS)", ""));
    });
}

#[test]
fn files_renamed_or_deleted_by_hand() {
    isolated("files_renamed_or_deleted_by_hand", || {
        let e = Env::new();
        let (a, b) = (e.get(700001, None, None, None).unwrap(), e.get(700002, None, None, None).unwrap());
        let ad = e.game.join("addons");
        fs::rename(ad.join("pak01_dir.vpk"), ad.join("x")).unwrap();
        fs::rename(ad.join("pak02_dir.vpk"), ad.join("pak01_dir.vpk")).unwrap();
        fs::rename(ad.join("x"), ad.join("pak44_dir.vpk")).unwrap();
        e.lib(Library::scan);
        assert!(e.mods().len() == 2 && e.slots(&a) == [44] && e.slots(&b) == [1]);
        fs::remove_file(ad.join("pak44_dir.vpk")).unwrap();
        e.lib(Library::scan);
        assert!(e.one(&a).missing() && !e.one(&b).missing());
        e.get(700001, None, None, Some(&a)).unwrap();
        assert!(!e.one(&a).missing() && e.mods().len() == 2);
        // The whole folder disappears, as with a drive that is not connected, and comes back.
        fs::rename(&ad, e.game.join("gone")).unwrap();
        e.lib(Library::scan);
        assert!(e.mods().iter().all(Mod::missing));
        fs::rename(e.game.join("gone"), &ad).unwrap();
        e.lib(Library::scan);
        assert!(e.mods().iter().all(|m| !m.missing() && m.enabled));
    });
}

#[test]
fn interrupted_rename_is_undone() {
    isolated("interrupted_rename_is_undone", || {
        let e = Env::new();
        let ids: Vec<String> = [700001, 700002, 700003].map(|i| e.get(i, None, None, None).unwrap()).into();
        let bodies: Vec<_> = ids.iter().map(|i| e.body(i)).collect();
        let (ad, journal) = (e.game.join("addons"), home().join(".local/share/deadbolt/moves.json"));
        // Build every state that a crash can leave while 1, 2, 3 become 3, 1, 2.
        let steps: Vec<_> = [(1, 2), (2, 3), (3, 1)].map(|(a, b)| (ad.join(format!("pak{a:02}_dir.vpk")), ad.join(format!(".deadbolt-t-{a}")), ad.join(format!("pak{b:02}_dir.vpk")))).into();
        for stop in 0..=6 {
            let phase = if stop > 3 { 2 } else { 1 };
            fs::write(&journal, serde_json::to_vec(&serde_json::json!({"phase": phase, "steps": steps})).unwrap()).unwrap();
            for (a, t, _) in steps.iter().take(stop) {
                fs::rename(a, t).unwrap();
            }
            for (_, t, b) in steps.iter().take(stop.saturating_sub(3)) {
                fs::rename(t, b).unwrap();
            }
            let mut fresh = Library::open(&e.game);
            assert!(!fresh.scan().unwrap(), "stop {stop}");
            assert_eq!(e.names(), paks(3), "stop {stop}");
            assert!(ids.iter().map(|i| e.body(i)).eq(bodies.clone()), "stop {stop}");
            assert!(!journal.exists());
        }
        fs::write(&journal, "{ broken").unwrap();
        assert!(!Library::open(&e.game).scan().unwrap() && !journal.exists());
    });
}

#[test]
fn colors_of_one_skin() {
    isolated("colors_of_one_skin", || {
        let e = Env::new();
        let ids: Vec<String> = [1851504, 1851505, 1851502].map(|f| e.get(691863, Some(f), None, None).unwrap()).into();
        let on = || ids.iter().map(|i| e.one(i).enabled).collect::<Vec<_>>();
        assert_eq!(on(), [false, false, true]); // the newest install is on
        assert!(e.names() == paks(1) && e.one(&ids[2]).version.is_empty()); // "RED" is not a version
        assert_eq!(e.lib(|l| l.set_enabled(&[ids[1].clone()], true)), ["yamato_remodel_color_3_red_6aa60.zip"]);
        assert_eq!(on(), [false, true, false]);
        assert!(e.body(&ids[1]).ends_with(b"color1"));
        // Options that change different files can be on together.
        e.mock.zip(691863, 9, "sword.zip", &[("pak20_dir.vpk", &[("models/heroes_staging/yamato/sword.vmdl_c", b"s")])], "", "", 1_792_206_040);
        e.get(691863, Some(9), None, None).unwrap();
        assert!(on()[1] && e.names() == paks(2));
        // Each color gets the update of the same color.
        e.mock.archive_files(691863);
        for (i, n) in ["yamato_remodel_base_corlor_1b2c3.zip", "yamato_remodel_color_2_white_9f8e7.zip", "yamato_remodel_color_3_red_0a1b2.zip"].into_iter().enumerate() {
            e.mock.zip(691863, 10 + i as u64, n, &[("pak20_dir.vpk", &[("a/b.txt", b"n")])], "", "", 1_799_000_000 + i as i64);
        }
        let r = e.core.find_updates(&|_, _| {});
        for (i, id) in ids.iter().enumerate() {
            assert_eq!(r.updates.iter().find(|u| u.mod_id == *id).unwrap().pick.as_ref().unwrap().id, 10 + i as u64);
        }
    });
}

#[test]
fn update_keeps_variant_place_and_state() {
    isolated("update_keeps_variant_place_and_state", || {
        let e = Env::new();
        let other = e.get(700001, None, None, None).unwrap();
        let ns = e.get(694568, Some(1852032), None, None).unwrap();
        e.lib(|l| l.move_to(std::slice::from_ref(&ns), "", Some(&other)));
        e.lib(|l| l.set_enabled(std::slice::from_ref(&ns), false));
        assert!(e.core.find_updates(&|_, _| {}).updates.is_empty());
        e.mock.archive_files(694568);
        e.mock.zip(694568, 1955431, "vaticanvindicta.zip", &[("pak96_dir.vpk", &[("models/a.vmdl_c", b"new")])], "1.2.3", "Fixed scope clicking noise", 1_798_289_059);
        e.mock.zip(694568, 1955432, "vaticanvindicta_-_noscope.zip", &[("pak96_dir.vpk", &[("models/a.vmdl_c", b"new-ns")])], "1.2.3", "Without the custom scope", 1_798_289_063);
        let r = e.core.find_updates(&|_, _| {});
        assert!(r.updates.len() == 1 && r.updates[0].pick.as_ref().unwrap().id == 1955432 && r.updates[0].options.len() == 2);
        e.get(694568, Some(1955432), None, Some(&ns)).unwrap();
        let m = e.one(&ns);
        assert!(m.version == "1.2.3" && m.file_id == 1955432 && !m.enabled && e.mods()[0].id == ns && e.body(&ns).ends_with(b"new-ns"));
        assert_eq!(fs::read_dir(e.game.join("addons/disabled")).unwrap().count(), 1);
        // The page goes down. The mod and its details stay.
        e.mock.withhold(694568);
        let r = e.core.find_updates(&|_, _| {});
        assert!(r.updates.is_empty() && r.failed.len() == 1 && e.one(&ns).author == "neoNote");
    });
}

#[test]
fn bad_downloads_change_nothing() {
    isolated("bad_downloads_change_nothing", || {
        let e = Env::new();
        e.mock.break_checksum(700001);
        assert!(e.get(700001, None, None, None).unwrap_err().0.contains("checksum"));
        e.mock.raw(700002, 77, "cfg.zip", b"not a zip".into(), "", "", 1);
        assert!(e.get(700002, Some(77), None, None).unwrap_err().0.contains("damaged"));
        e.mock.zip(700003, 78, "cfg.zip", &[], "", "", 1);
        assert!(e.get(700003, Some(78), None, None).unwrap_err().0.contains("no .vpk"));
        let fake = home().join("b.vpk");
        fs::write(&fake, b"not a vpk at all").unwrap();
        assert!(e.core.open_local(&fake).err().unwrap().0.contains("not a VPK"));
        let p = e.core.gb.page(page(700004)).unwrap();
        assert!(matches!(e.core.fetch(p.card, p.files[0].clone(), &|_, _| {}, &AtomicBool::new(true)), Err(Stop::Cancelled)));
        assert!(e.mods().is_empty() && e.names().is_empty());
        assert_eq!(fs::read_dir(home().join(".cache/deadbolt/work")).unwrap().count(), 0);
        e.mock.stop();
        // A copy that fails leaves no files behind.
        let sets = deadbolt::archive::group_vpks(&[home().join("gone_dir.vpk")], &home());
        assert!(Staged::copy(&e.game, "x", &sets.iter().collect::<Vec<_>>()).is_err());
        assert_eq!(fs::read_dir(e.game.join("addons/disabled")).unwrap().count(), 0);
    });
}

#[test]
fn archive_cannot_write_outside_or_follow_links() {
    isolated("archive_cannot_write_outside_or_follow_links", || {
        let (src, work) = (home().join("src"), home().join("x/y/w"));
        write_for_tests(&src.join("ok_dir.vpk"), &[("a/b.txt", b"1")], None);
        fs::create_dir_all(&work).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", src.join("link_dir.vpk")).unwrap();
        let zip = home().join("evil.7z");
        let tool = concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/bin/7zzs");
        // -snl stores the link itself.
        assert!(std::process::Command::new(tool).args(["a", "-snl"]).arg(&zip).arg("./*").current_dir(&src).output().unwrap().status.success());
        let sets = extract_vpks(&zip, "evil.7z", &work).unwrap_or_default();
        assert!(sets.iter().all(|s| s.main.starts_with(&work) && !s.main.is_symlink()));
    });
}

#[test]
fn damaged_list_and_the_limit_of_99() {
    isolated("damaged_list_and_the_limit_of_99", || {
        let e = Env::new();
        let a = e.get(700001, None, None, None).unwrap();
        e.lib(|l| l.save());
        let db = home().join(".local/share/deadbolt/library.json");
        fs::write(&db, "{ broken").unwrap();
        let mut lib = Library::open(&e.game);
        lib.scan().unwrap();
        assert_eq!(lib.mods[0].id, a);
        assert!(fs::read_dir(db.parent().unwrap()).unwrap().flatten().any(|f| f.file_name().to_string_lossy().starts_with("library-damaged")));
        for i in 2..=99 {
            e.vpk(&format!("pak{i:02}_dir.vpk"), &format!("a/{i}.txt"), format!("{i}").as_bytes());
        }
        e.lib(Library::scan);
        assert!(e.get(700002, None, None, None).unwrap_err().0.contains("99"));
        assert!(e.names().len() == 99 && e.mods().len() == 99);
        // Two mods that change the same file.
        let over = e.lib(|l| Ok(l.overlaps()));
        assert!(over.is_empty());
        e.vpk("pak05_dir.vpk", "a/2.txt", b"same file");
        e.lib(Library::scan);
        assert_eq!(e.lib(|l| Ok(l.overlaps())).values().next().unwrap()[0].1, 1);
    });
}

#[test]
fn desktop_entry_and_second_start() {
    isolated("desktop_entry_and_second_start", || {
        desktop::write_menu_entry(true).unwrap();
        let entry = home().join(".local/share/applications/deadbolt.desktop");
        let text = fs::read_to_string(&entry).unwrap();
        assert!(text.contains("%u\n") && text.contains("x-scheme-handler/deadlock-mod-manager;"));
        let list = home().join(".config/mimeapps.list");
        fs::create_dir_all(list.parent().unwrap()).unwrap();
        fs::write(&list, "[Default Applications]\nx-scheme-handler/deadlock-mod-manager=deadbolt.desktop\ntext/plain=a.desktop\n").unwrap();
        desktop::remove_menu_entry();
        assert!(!entry.exists() && fs::read_to_string(&list).unwrap() == "[Default Applications]\ntext/plain=a.desktop\n");

        let single::Start::First(Some(listener)) = single::start("") else { panic!() };
        let (tx, rx) = std::sync::mpsc::channel();
        single::listen(listener, move |l| tx.send(l).unwrap());
        assert!(matches!(single::start("https://gamebanana.com/mods/1"), single::Start::HandedOver));
        assert_eq!(rx.recv().unwrap(), "https://gamebanana.com/mods/1");
    });
}

#[test]
fn add_ons_follow_their_main_mod() {
    isolated("add_ons_follow_their_main_mod", || {
        let e = Env::new();
        e.shiv();
        let other = e.get(700001, None, None, None).unwrap();
        let base = e.get(756_293, Some(1_933_454), None, None).unwrap();
        let gun = e.add_on(756_293, 1_944_540, &base);
        // The add-on loads before its main mod, so it wins. In the list it comes after it.
        assert_eq!([&other, &gun, &base].map(|i| e.slots(i)), [[1], [2], [3]]);
        let purple = e.add_on(756_293, 1_933_347, &gun); // under an add-on: goes to the main mod
        let order = |e: &Env| e.mods().iter().map(|m| m.id.clone()).collect::<Vec<_>>();
        assert_eq!(order(&e), [&other, &base, &purple, &gun].map(Clone::clone));
        assert_eq!([&other, &purple, &gun, &base].map(|i| e.slots(i)), [[1], [2], [3], [4]]);
        // The golden gun must win over all: move it up in the group.
        e.lib(|l| l.move_to(std::slice::from_ref(&gun), &base, Some(&purple)));
        assert_eq!([&gun, &purple, &base].map(|i| e.slots(i)), [[2], [3], [4]]);
        // Both change the same file, and the main mod does not complain about its add-ons.
        let o = e.lib(|l| Ok(l.overlaps()));
        assert!(o.len() == 1 && o[&purple] == [(gun.clone(), 1)], "{o:?}");

        // The main switch turns off the group. Each add-on keeps its own switch.
        e.lib(|l| l.set_enabled(std::slice::from_ref(&purple), false));
        e.lib(|l| l.set_enabled(std::slice::from_ref(&base), false));
        assert_eq!(e.names(), paks(1));
        assert!(!Library::open(&e.game).scan().unwrap());
        e.lib(|l| l.set_enabled(std::slice::from_ref(&base), true));
        assert_eq!(e.names(), paks(3));
        assert!(e.one(&gun).enabled && !e.one(&purple).enabled);

        // The version without animations is an option, not an extra, so the group goes off.
        let plain = e.get(756_293, Some(1_933_453), None, None).unwrap();
        assert!(!e.one(&base).enabled && e.one(&gun).enabled && e.slots(&gun).is_empty() && e.slots(&plain) == [2]);
        e.lib(|l| l.set_enabled(std::slice::from_ref(&base), true));
        assert!(!e.one(&plain).enabled && e.names() == paks(3));
        // A small file at the top level is not an option of the large one.
        e.lib(|l| l.move_to(std::slice::from_ref(&gun), "", Some(&base)));
        e.lib(|l| l.set_enabled(std::slice::from_ref(&gun), true));
        assert!(e.one(&base).enabled && e.slots(&gun) == [2] && e.slots(&base) == [3]);

        // A group that goes under another mod brings its add-ons.
        e.lib(|l| l.move_to(std::slice::from_ref(&base), &other, None));
        assert!([&base, &purple].iter().all(|i| e.one(i).parent == other));
        // Nothing can go under itself.
        e.lib(|l| l.move_to(&[other.clone(), base.clone()], &base, None));
        assert!(e.one(&other).parent.is_empty() && e.one(&base).parent == other);
        // Without the main mod, its add-ons are normal mods again.
        e.lib(|l| l.remove(std::slice::from_ref(&other), false));
        assert!(e.mods().len() == 4 && e.mods().iter().all(|m| m.parent.is_empty()));
        e.lib(|l| l.move_to(&[purple.clone(), gun.clone()], &base, None));
        e.lib(|l| l.remove(std::slice::from_ref(&base), true));
        assert_eq!(order(&e), [plain]);
        assert_eq!(fs::read_dir(e.game.join("addons/disabled")).unwrap().count(), 1);
    });
}

#[test]
fn many_mods_at_once() {
    isolated("many_mods_at_once", || {
        let e = Env::new();
        let ids: Vec<String> = [700001, 700002, 700003].map(|i| e.get(i, None, None, None).unwrap()).into();
        let colors: Vec<String> = [1851504, 1851505].map(|f| e.get(691863, Some(f), None, None).unwrap()).into();
        e.lib(|l| l.set_enabled(&ids, false));
        assert_eq!(e.names(), paks(1));
        let all: Vec<String> = ids.iter().chain(&colors).cloned().collect();
        e.lib(|l| l.set_enabled(&all, true));
        // Only one color can be on. The higher one stays.
        assert!(e.names() == paks(4) && e.one(&colors[0]).enabled && !e.one(&colors[1]).enabled);
        assert!(e.core.with_library(|l| l.set_enabled(&["gone".into()], true)).is_err());
        assert_eq!(e.names(), paks(4));
        e.lib(|l| l.remove(&ids, true));
        assert!(e.mods().len() == 2 && e.names() == paks(1));
    });
}

#[test]
fn files_of_one_download_have_their_own_switch() {
    isolated("files_of_one_download_have_their_own_switch", || {
        let e = Env::new();
        let id = e.get(650634, None, Some(&[0, 1]), None).unwrap();
        e.lib(|l| l.set_file_on(&id, 0, false));
        assert!(e.names() == paks(1) && e.one(&id).paks[1].stem == "pak01" && e.one(&id).enabled);
        assert!(!e.lib(Library::scan) && !Library::open(&e.game).scan().unwrap());
        // The same download again: the switch stays.
        e.get(650634, None, Some(&[0, 1]), Some(&id)).unwrap();
        assert!(e.one(&id).paks[0].off && e.names() == paks(1));
        // The last file off turns off the mod, and "on" then brings back all files.
        e.lib(|l| l.set_file_on(&id, 1, false));
        assert!(!e.one(&id).enabled && e.names().is_empty());
        e.lib(|l| l.set_enabled(std::slice::from_ref(&id), true));
        assert_eq!(e.names(), paks(2));
    });
}

#[test]
fn details_can_change_again_and_again() {
    isolated("details_can_change_again_and_again", || {
        let e = Env::new();
        e.vpk("pak03_dir.vpk", "models/heroes_staging/haze/haze.vmdl_c", b"x");
        e.lib(Library::scan);
        let id = e.mods()[0].id.clone();
        let set = |mod_id: u64, file: Option<u64>, name: &str| {
            let p = e.core.gb.page(page(mod_id)).unwrap();
            let file = file.map(|id| p.files.iter().find(|f| f.id == id).unwrap().clone());
            let name = if name.is_empty() { p.card.name.clone() } else { name.to_owned() };
            let edit = Edit { name, author: p.card.author.clone(), version: "1".into(), page: PageEdit::Set(Box::new(p.card), file), thumb: None };
            e.lib(|l| l.edit(&id, &edit));
            e.one(&id)
        };
        // The wrong page first, then the right page, then the file.
        assert_eq!(set(694568, None, "").name, "Vatican Vindicta (CITY NEVERS SLEEPS)");
        assert!(e.core.find_updates(&|_, _| {}).checked == 0);
        let m = set(700001, None, "");
        assert!(m.mod_id == 700001 && m.file_id == 0 && m.url.ends_with("/700001"));
        assert_eq!(set(700001, Some(2000001), "My Haze").file_id, 2000001);
        // Now updates work, and they keep the name of the user.
        e.mock.archive_files(700001);
        e.mock.zip(700001, 3_000_000, "new.zip", &[("pak01_dir.vpk", &[("models/a.vmdl_c", b"new")])], "2.0", "", 1_799_000_000);
        let r = e.core.find_updates(&|_, _| {});
        assert_eq!(r.updates[0].pick.as_ref().unwrap().id, 3_000_000);
        e.get(700001, Some(3_000_000), None, Some(&id)).unwrap();
        assert!(e.one(&id).name == "My Haze" && e.one(&id).version == "2.0" && e.body(&id).ends_with(b"new"));
        // Without the network only the text changes. Without a page, the mod is a normal file again.
        let keep = Edit { name: "Haze 2".into(), author: "me".into(), version: "3".into(), page: PageEdit::Keep, thumb: None };
        e.lib(|l| l.edit(&id, &keep));
        assert!(e.one(&id).file_id == 3_000_000 && e.one(&id).name == "Haze 2" && e.one(&id).own_name);
        e.lib(|l| l.edit(&id, &Edit { page: PageEdit::Remove, ..keep.clone() }));
        let m = e.one(&id);
        assert!(m.page().is_none() && m.file_id == 0 && m.name == "Haze 2" && m.author == "me" && m.url.is_empty());
    });
}

#[test]
fn imported_groups() {
    isolated("imported_groups", || {
        let e = Env::new();
        let ids: Vec<String> = [700001, 700002, 700003].map(|i| e.get(i, None, None, None).unwrap()).into();
        let placed = |i: usize, on: bool, parent: Option<&str>| Placed { id: ids[i].clone(), on, parent: parent.map(Into::into), off: Vec::new() };
        e.lib(|l| l.arrange(&[placed(2, true, Some("")), placed(0, true, Some(&ids[2]))], true));
        assert_eq!([0, 2].map(|i| e.slots(&ids[i])), [[1], [2]]);
        assert!(!e.one(&ids[1]).enabled);
        // A list that does not know groups leaves them alone.
        e.lib(|l| l.arrange(&[placed(1, true, None), placed(0, true, None), placed(2, true, None)], false));
        assert!(e.one(&ids[0]).parent == ids[2] && e.slots(&ids[1]) == [1] && e.slots(&ids[0]) == [2]);
        // A circle cannot make mods disappear.
        e.lib(|l| l.arrange(&[placed(0, true, Some(&ids[1])), placed(1, true, Some(&ids[0]))], false));
        assert!(e.mods().len() == 3 && e.names() == paks(3) && e.mods().iter().all(|m| m.parent.is_empty()));
    });
}
