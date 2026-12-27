//! Fill a new home folder with mods, and answer as GameBanana does. For pictures of the interface.
//! Start it with DEADBOLT_API_BASE and HOME set, then start the app with the same values.

#[path = "../tests/common/mod.rs"]
mod common;

use common::{Mock, make_game};
use deadbolt::gamebanana::{Model, PageId, Stop};
use deadbolt::library::Place;
use deadbolt::service::Core;
use std::sync::atomic::AtomicBool;

fn main() {
    let game = make_game();
    let mock = Mock::start();
    let now = chrono::Utc::now().timestamp();
    let day = 86_400;
    mock.add("Mod", 800_001, "Deadlock Performance and Visibility Overhaul with Custom Particle Colors, Minimap Icons and Ability Timers", "a_very_long_author_name_for_a_test", 31713, 0, "12.10.3-beta", "show");
    mock.add("Mod", 800_002, "ヴィンディクタ 夜の都市 Скин для Виндикты", "日本語の作者", 33295, 33324, "", "show");
    mock.zip(800_001, 3_000_001, "overhaul.zip", &[("pak33_dir.vpk", &[("panorama/a.vxml_c", b"1"), ("models/heroes_staging/haze/1.vmdl_c", b"2")])], "12.10.3-beta", "", now - 40 * day);
    mock.zip(800_002, 3_000_002, "cjk.zip", &[("pak33_dir.vpk", &[("models/heroes_staging/hornet/hornet.vmdl_c", b"cjk")])], "", "", now - 90 * day);
    let core = Core::new().unwrap();
    for (id, file, on) in [(650_634, 0, true), (694_568, 1_852_033, true), (691_863, 1_851_504, true), (691_863, 1_851_502, false), (800_001, 0, true), (800_002, 0, true), (700_001, 0, true), (700_002, 0, false), (689_161, 0, true)] {
        if id == 689_161 {
            mock.zip(id, 3_000_003, "warn.zip", &[("pak01_dir.vpk", &[("sounds/x.vsnd_c", b"w")])], "", "", now - 5 * day);
        }
        let p = core.gb.page(PageId { model: Model::Mod, id }).unwrap();
        let f = p.files.iter().find(|f| file == 0 || f.id == file).unwrap().clone();
        let package = match core.fetch(p.card, f, &|_, _| {}, &AtomicBool::new(false)) {
            Ok(p) => p,
            Err(Stop::Failed(e)) => panic!("{e}"),
            Err(Stop::Cancelled) => return,
        };
        core.install(&package, &package.suggestion(), &Place::End).unwrap();
        if !on {
            let last = core.snapshot().mods.last().unwrap().id.clone();
            core.with_library(|l| l.set_enabled(&[last], false)).unwrap();
        }
    }
    deadbolt::vpk::write_for_tests(&game.join("addons/pak40_dir.vpk"), &[("models/heroes_staging/yamato/x.vmdl_c", b"?")], None);
    // A main file with optional files, as on many pages.
    let parts: Vec<String> = (0..10).map(|i| format!("models/heroes_staging/shiv/part{i}.vmdl_c")).collect();
    mock.add("Mod", 756_293, "Shiv Resharpened (NEW STYLE)", "PloobisMDL", 33295, 33323, "1.1", "show");
    let mut main = String::new();
    for (file, name, n, about, extra) in [
        (1_933_454, "shiv_resharpened_v1_1.zip", 10, "Shiv model + Default Textures + Anims", None),
        (1_933_453, "shiv_no_anims_v1_1.zip", 9, "NO ANIMS + Shiv model + Default Textures", None),
        (1_933_346, "fenmores_roar.zip", 4, "Optional BLACK + WHITE recolor", None),
        (1_933_347, "fine_shade_of_purple.zip", 3, "Optional PURPLE + GOLD recolor + Shoutout FineOkay", Some(true)),
        (1_944_540, "golden_gun_11.zip", 1, "Optional GOLDEN GUN recolor for all Skins", Some(true)),
        (1_933_338, "experimental_quick_melee.zip", 1, "OPTIONAL Quick Melee Anims", Some(false)),
    ] {
        let files: Vec<(&str, &[u8])> = parts[..n].iter().map(|f| (f.as_str(), name.as_bytes())).collect();
        mock.zip(756_293, file, name, &[("pak01_dir.vpk", &files)], "1.1", about, now - 12 * day);
        if file == 1_933_454 || extra.is_some() {
            let p = core.gb.page(PageId { model: Model::Mod, id: 756_293 }).unwrap();
            let f = p.files.iter().find(|f| f.id == file).unwrap().clone();
            let package = core.fetch(p.card, f, &|_, _| {}, &AtomicBool::new(false)).ok().unwrap();
            let to = if main.is_empty() { Place::End } else { Place::Under(main.clone()) };
            core.install(&package, &[0], &to).unwrap();
            let mods = core.snapshot().mods;
            if main.is_empty() {
                main = mods.last().unwrap().id.clone();
            } else if extra == Some(false) {
                let id = mods.iter().find(|m| m.file_id == file).unwrap().id.clone();
                core.with_library(|l| l.set_enabled(&[id], false)).unwrap();
            }
        }
    }
    let sound = core.snapshot().mods.iter().find(|m| m.mod_id == 700_002).unwrap().id.clone();
    let top = core.snapshot().mods[0].id.clone();
    core.with_library(|l| {
        l.move_to(&[main.clone()], "", Some(&top))?;
        l.move_to(&[sound], &main, None)
    }).unwrap();
    // A new version for one mod, and a page with real talk.
    mock.archive_files(700_001);
    mock.zip(700_001, 3_100_000, "mod_1_new.zip", &[("pak20_dir.vpk", &[("models/heroes_staging/haze/1.vmdl_c", b"new")])], "1.1", "", now - 2 * day);
    mock.archive_files(694_568);
    mock.zip(694_568, 3_100_001, "vatican_vindicta_fix.zip", &[("pak96_dir.vpk", &[("models/heroes_staging/hornet/hornet.vmdl_c", b"n1")])], "1.2.3", "Works with the December update", now - 6 * day);
    mock.zip(694_568, 3_100_002, "vatican_vindicta_noscope_fix.zip", &[("pak96_dir.vpk", &[("models/heroes_staging/hornet/hornet.vmdl_c", b"n2")])], "1.2.3", "Without the custom scope", now - 6 * day);
    let talk: [(u64, i64, &str, &str, u64, &[&str]); 8] = [
        (9001, now - 2400, "kestrel", "<p>still works after today's patch, thanks!</p>", 0, &[]),
        (9002, now - 9 * 3600, "MoleOnWheels", "<p>The wings are <b>invisible</b> in the hideout for me. In a match it works. Is it a known bug?</p>", 2, &[]),
        (9003, now - 30 * 3600, "bopper with a rather long user name", "<p>It is not working with the custom scope mod, the game crashes when I pick her.</p><p>My log: https://example.com/a/very/long/link/that/has/no/spaces/and/goes/on/and/on/and/on/log.txt</p>", 0, &[]),
        (9004, now - 3 * day, "neoNote", "<p>1.2.3 is out:</p><ul><li>fixed the missing textures</li><li>new color for the ult</li></ul>", 0, &["Submitter"]),
        (9005, now - 5 * day, "Юлия", "<p>Очень красиво! 최고예요 ❤ 😀</p>", 0, &[]),
        (9006, now - 8 * day, "tarkin", "<p>broken since the last update</p>", 1, &[]),
        (9007, now - 9 * day, "tarkin", "<p>can you make one for <a href=\"https://gamebanana.com/mods/691863\">Yamato</a>?</p>", 0, &[]),
        (9008, now - 12 * day, "ok", "<p>ok</p>", 0, &[]),
    ];
    for (id, at, who, text, replies, labels) in talk {
        mock.post("Mod/694568", id, at, who, text, replies, labels);
    }
    mock.post("Post/9002", 9101, now - 8 * 3600, "neoNote", "<p>Yes, I will fix it this week.</p>", 0, &["Submitter"]);
    mock.post("Post/9002", 9102, now - 7 * 3600, "MoleOnWheels", "<p>Nice, thank you</p>", 0, &[]);
    mock.post("Post/9006", 9103, now - 7 * day, "neoNote", "<p>Please try the new file.</p>", 0, &["Submitter"]);
    // Numbers for the order of the list.
    mock.make_quiet(now - 80 * day);
    for i in 0..60u64 {
        mock.stats(700_000 + i, (i * 37) % 90, (i * 997) % 30_000, now - (i as i64 * 13 % 400) * day, now - (i as i64 * 7 % 200) * day);
    }
    for (id, likes, views, added, updated) in [(650_634, 330, 271_701, 326, 4), (756_293, 80, 12_733, 14, 7), (694_568, 412, 80_100, 60, 6), (730_715, 36, 5_020, 58, 58), (691_863, 210, 40_300, 74, 70), (800_001, 55, 9_100, 40, 3)] {
        mock.stats(id, likes, views, now - added * day, now - updated * day);
    }
    // As many mods as the real site has: DEMO_MODS=8600
    let more: u64 = std::env::var("DEMO_MODS").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    for i in 0..more {
        mock.add("Mod", 100_000 + i, &format!("Number {i} with a name of the usual length"), &format!("author{}", i % 700), 33295, [33306, 33311, 33324, 33327, 33328][i as usize % 5], "1.0", "show");
        mock.stats(100_000 + i, i % 60, i * 3 % 9000, now - (i as i64 % 700 + 1) * day, now - (i as i64 % 600 + 1) * day);
    }
    println!("ready");
    loop {
        std::thread::park();
    }
}
