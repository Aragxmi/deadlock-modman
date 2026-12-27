//! A local copy of the GameBanana API. The response shapes come from the live site.
#![allow(dead_code)]

use deadbolt::vpk::write_for_tests;
use md5::{Digest, Md5};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const SAMPLE: &[u8] = include_bytes!("../fixtures/gameinfo_sample.gi");
const LONG_TEXT: &str = "<h2>What it does</h2>Changes the model, the materials and the ability effects. It also has a <a href=\"https://gamebanana.com/mods/691863\">matching skin</a>.<ul><li>New model with <b>8K materials</b> and custom cloth</li><li>New ability effects</li><li>Custom <i>scope</i>, which you can leave out</li></ul><h2>Install</h2>Put the VPK file in the addons folder. If you use a mod manager, it does this for you.<br><br><img src=\"https://images.gamebanana.com/x.png\"><br><br>Thanks to everybody who helped with the tests. If something does not look right, send me a comment with a picture and tell me which other mods you use.<h2>Known problems</h2>In the hideout, the wings can be invisible.<br><blockquote>The cloth moves too much on slow computers.</blockquote>";
const HEROES: [(u64, &str); 5] = [(33306, "Abrams"), (33311, "Haze"), (33324, "Vindicta"), (33327, "Wraith"), (33328, "Yamato")];
const CATS: [(u64, &str); 4] = [(31713, "HUD"), (33154, "Model Replacement"), (46154, "Quality of Life/Fixes"), (33295, "Skins")];

/// Run a test in its own process, with its own home folder and API address.
/// Rust can change the environment only for a new process without unsafe code.
pub fn isolated(name: &str, body: impl FnOnce()) {
    if std::env::var("DEADBOLT_TEST").is_ok() {
        return body();
    }
    let home = tempfile::tempdir().unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env("DEADBOLT_TEST", "1")
        .env("DEADBOLT_API_BASE", format!("http://127.0.0.1:{port}"))
        .env("HOME", home.path())
        .env("XDG_RUNTIME_DIR", home.path())
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_CACHE_HOME")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"), "the test {name} did not run");
}

pub fn home() -> PathBuf {
    std::env::home_dir().unwrap()
}

/// A Deadlock folder with a gameinfo.gi that has the mod lines.
pub fn make_game() -> PathBuf {
    let g = home().join(".local/share/Steam/steamapps/common/Deadlock/game/citadel");
    std::fs::create_dir_all(&g).unwrap();
    std::fs::write(g.join("gameinfo.gi"), SAMPLE).unwrap();
    g
}

/// The file after a game update: Valve's own two lines only.
pub fn stock() -> Vec<u8> {
    let mut text = String::from_utf8(SAMPLE.to_vec()).unwrap();
    for l in ["Game                citadel/addons", "Mod                 citadel", "Write               citadel", "Write               core", "Mod                 core"] {
        text = text.replacen(&format!("\t\t\t{l}\r\n"), "", 1);
    }
    assert_ne!(text.as_bytes(), SAMPLE);
    text.into_bytes()
}

#[derive(Default)]
struct Data {
    mods: BTreeMap<(String, u64), Value>,
    files: BTreeMap<u64, Vec<u8>>,
    posts: BTreeMap<String, Vec<Value>>,
    hits: Vec<String>,
    /// Answer "too many requests" to addresses with this text.
    refuse: Option<String>,
}

#[derive(Clone)]
pub struct Mock {
    pub base: String,
    data: Arc<Mutex<Data>>,
    stopped: Arc<AtomicBool>,
}

pub type Vpks<'a> = &'a [(&'a str, &'a [(&'a str, &'a [u8])])];

impl Mock {
    pub fn start() -> Self {
        let base = std::env::var("DEADBOLT_API_BASE").unwrap();
        let server = TcpListener::bind(base.trim_start_matches("http://")).unwrap();
        let m = Self { base, data: Arc::default(), stopped: Arc::default() };
        let answering = m.clone();
        std::thread::spawn(move || {
            for stream in server.incoming().flatten() {
                if answering.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let m = answering.clone();
                std::thread::spawn(move || m.answer(stream));
            }
        });
        m.fill();
        m
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.base.trim_start_matches("http://"));
    }

    pub fn hits(&self, part: &str) -> usize {
        self.data.lock().unwrap().hits.iter().filter(|h| h.contains(part)).count()
    }

    fn fill(&self) {
        self.add("Mod", 650634, "QOL Lock [INSTANT SAVE/LOAD UPDATE]", "civo", 46154, 0, "4.1.1", "show");
        self.add("Mod", 694568, "Vatican Vindicta (CITY NEVERS SLEEPS)", "neoNote", 33295, 33324, "1.2.3", "show");
        self.add("Mod", 730715, "Custom Vindicta scope (cyan dot)", "vveil", 33295, 33324, "", "show");
        self.add("Mod", 689161, "A mod with a content warning", "someone", 33295, 33324, "", "warn");
        self.add("Mod", 691863, "Yamato remodel", "thiagolima13D", 33295, 33328, "RED", "show");
        for i in 0..60 {
            let hero = HEROES[i as usize % 5];
            self.add("Mod", 700_000 + i, &format!("Midnight {} {i}", hero.1), "author", 33295, hero.0, "1.0", "show");
            let path = format!("models/heroes_staging/haze/{}.vmdl_c", i % 7);
            self.zip(700_000 + i, 2_000_000 + i, &format!("mod_{i}.zip"), &[("pak20_dir.vpk", &[(&path, format!("body{i}").as_bytes())])], "1.0", "", 1_790_000_000);
        }
        for i in 0..3 {
            self.add("Sound", 97470 + i, &format!("Clicker {i}"), "ellieiscute", 5895, 0, "", "show");
        }
        let hornet = "models/heroes_staging/hornet/hornet.vmdl_c";
        self.zip(694568, 1852033, "vatican_vindicta_d16c0.zip", &[("pak96_dir.vpk", &[(hornet, b"old")])], "1.2.2", "Camera Fix", 1_792_229_082);
        self.zip(694568, 1852032, "vatican_vindicta_noscope_e9966.zip", &[("pak96_dir.vpk", &[(hornet, b"old-ns")])], "1.2.2", "Without the custom scope", 1_792_229_079);
        self.raw(730715, 1858937, "vindicta_cyan_dot_op.rar", include_bytes!("../fixtures/scope.rar").to_vec(), "", "Vindicta Scope Cyan Dot", 1_792_645_076);
        self.zip(650634, 1900001, "qol_lock.7z", &[
            ("Main/pak10_dir.vpk", &[("panorama/layout/hud.vxml_c", b"a")]),
            ("Blue version/pak11_dir.vpk", &[("panorama/styles/theme.vcss_c", b"blue")]),
            ("Red version/pak11_dir.vpk", &[("panorama/styles/theme.vcss_c", b"red")]),
        ], "4.1.1", "", 1_797_977_000);
        for (i, (id, name)) in [(1851504, "yamato_remodel_base_corlor.zip"), (1851505, "yamato_remodel_color_2_white.zip"), (1851502, "yamato_remodel_color_3_red_6aa60.zip")].into_iter().enumerate() {
            self.zip(691863, id, name, &[("pak20_dir.vpk", &[("models/heroes_staging/yamato/yamato.vmdl_c", format!("color{i}").as_bytes())])], "", "", 1_792_206_026 + i as i64);
        }
        // 20 comments, not in order, on two pages. One has a reply from the author.
        for i in 0..20u64 {
            let text = match i {
                19 => "<p>This is <b>not working</b> after the last game update &amp; it crashes</p>".into(),
                18 => "<p>still works for me</p>".into(),
                _ => format!("<p>comment {i}</p>"),
            };
            self.post("Mod/694568", 5000 + (i * 7) % 20, 1_798_000_000 + ((i * 7) % 20) as i64 * 3600, "reader", &text, u64::from(i == 19), &[]);
        }
        self.post("Post/5013", 6000, 1_798_400_000, "neoNote", "<p>i forgot to add this lol fixed</p>", 0, &["Submitter"]);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn post(&self, thread: &str, id: u64, at: i64, who: &str, text: &str, replies: u64, labels: &[&str]) {
        let v = json!({"_idRow": id, "_nStatus": "0", "_tsDateAdded": at, "_tsDateModified": 0, "_nReplyCount": replies, "_iPinLevel": 0,
            "_nStampScore": 0, "_aPreviewMedia": [], "_sText": text, "_aLabels": labels,
            "_aPoster": {"_idRow": 1, "_sName": who, "_sAvatarUrl": format!("{}/img/av/{who}.png", self.base)},
            "_aStamps": [{"_sTitle": "Agree", "_sCategory": "positive", "_nCount": id % 3}]});
        let mut d = self.data.lock().unwrap();
        let list = d.posts.entry(thread.into()).or_default();
        list.push(v);
        list.sort_by_key(|p| std::cmp::Reverse(p["_tsDateAdded"].as_i64()));
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add(&self, model: &str, id: u64, name: &str, author: &str, cat: u64, sub: u64, version: &str, visible: &str) {
        let label = |id: u64| CATS.iter().chain(&HEROES).find(|c| c.0 == id).map_or("Killstreak Music", |c| c.1);
        let plural = if model == "Mod" { "mods" } else { "sounds" };
        let media = if model == "Sound" { json!({"_aMetadata": {"_sAudioUrl": "https://files.gamebanana.com/x.mp3"}}) } else {
            json!({"_aImages": (0..3).map(|k| json!({"_sType": "screenshot", "_sBaseUrl": format!("{}/img/ss", self.base), "_sFile": format!("{id}-{k}.png"), "_sFile530": format!("530-90_{id}-{k}.png")})).collect::<Vec<_>>()})
        };
        let mut v = json!({"_idRow": id, "_sModelName": model, "_sName": name, "_sProfileUrl": format!("https://gamebanana.com/{plural}/{id}"),
            "_tsDateAdded": 1_770_149_407, "_tsDateUpdated": 1_797_977_815, "_bHasFiles": true, "_aPreviewMedia": media,
            "_aSubmitter": {"_idRow": 1, "_sName": author, "_sProfileUrl": "https://gamebanana.com/members/1"},
            "_aRootCategory": {"_sName": label(cat)}, "_sVersion": version, "_sInitialVisibility": visible,
            "_nLikeCount": id % 400, "_nViewCount": id, "_nPostCount": 20, "_aFiles": [], "_aArchivedFiles": [], "cats": [cat, sub]});
        if sub > 0 {
            v["_aSubCategory"] = json!({"_sName": label(sub)});
        }
        self.data.lock().unwrap().mods.insert((model.into(), id), v);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn zip(&self, page: u64, id: u64, name: &str, vpks: Vpks, version: &str, note: &str, added: i64) {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        for (path, files) in vpks {
            write_for_tests(&src.join(path), files, None);
        }
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("readme.txt"), "hello").unwrap();
        self.raw(page, id, name, pack(&src, name), version, note, added);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn raw(&self, page: u64, id: u64, name: &str, body: Vec<u8>, version: &str, note: &str, added: i64) {
        let md5: String = Md5::digest(&body).iter().map(|b| format!("{b:02x}")).collect();
        let mut f = json!({"_idRow": id, "_sFile": name, "_nFilesize": body.len(), "_tsDateAdded": added, "_nDownloadCount": 892,
            "_sDownloadUrl": format!("{}/dl/{id}", self.base), "_sMd5Checksum": md5, "_sAnalysisResult": "ok", "_sAvResult": "clean",
            "_bIsArchived": false, "_sDescription": note});
        if !version.is_empty() {
            f["_sVersion"] = version.into();
        }
        let mut d = self.data.lock().unwrap();
        d.files.insert(id, body);
        d.mods.get_mut(&("Mod".into(), page)).unwrap()["_aFiles"].as_array_mut().unwrap().push(f);
    }

    /// Likes, views, and the times when a mod was added and updated.
    pub fn stats(&self, id: u64, likes: u64, views: u64, added: i64, updated: i64) {
        let mut d = self.data.lock().unwrap();
        let m = d.mods.get_mut(&("Mod".into(), id)).unwrap();
        for (key, v) in [("_nLikeCount", likes as i64), ("_nViewCount", views as i64), ("_tsDateAdded", added), ("_tsDateUpdated", updated)] {
            m[key] = v.into();
        }
    }

    /// Nobody looks at the mods, and they are not new.
    pub fn make_quiet(&self, at: i64) {
        let ids: Vec<u64> = self.data.lock().unwrap().mods.keys().filter(|k| k.0 == "Mod").map(|k| k.1).collect();
        for id in ids {
            self.stats(id, 2, 300, at, at);
        }
    }

    pub fn remove(&self, id: u64) {
        self.data.lock().unwrap().mods.remove(&("Mod".into(), id));
    }

    pub fn refuse(&self, part: Option<&str>) {
        self.data.lock().unwrap().refuse = part.map(str::to_owned);
    }

    /// Mark all current files of a page as replaced.
    pub fn archive_files(&self, page: u64) {
        let mut d = self.data.lock().unwrap();
        let m = d.mods.get_mut(&("Mod".into(), page)).unwrap();
        let old = std::mem::take(m["_aFiles"].as_array_mut().unwrap());
        m["_aArchivedFiles"].as_array_mut().unwrap().extend(old.into_iter().map(|mut f| {
            f["_bIsArchived"] = true.into();
            f
        }));
    }

    pub fn break_checksum(&self, page: u64) {
        self.data.lock().unwrap().mods.get_mut(&("Mod".into(), page)).unwrap()["_aFiles"][0]["_sMd5Checksum"] = "0".repeat(32).into();
    }

    pub fn withhold(&self, page: u64) {
        self.data.lock().unwrap().mods.get_mut(&("Mod".into(), page)).unwrap()["_bIsWithheld"] = true.into();
    }

    /// One request for each connection.
    fn answer(&self, mut stream: TcpStream) {
        let mut head = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
        let Some(target) = head.next().and_then(|l| l.split(' ').nth(1).map(str::to_owned)) else { return };
        head.for_each(drop);
        let url = reqwest::Url::parse(&format!("http://x{target}")).unwrap();
        let q = |k: &str| url.query_pairs().find(|p| p.0 == k).map(|p| p.1.into_owned());
        let path = url.path().to_owned();
        let mut d = self.data.lock().unwrap();
        let refused = d.refuse.as_ref().is_some_and(|r| target.contains(r));
        d.hits.push(target);
        let mut send = |status: &str, body: &[u8]| {
            let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).and_then(|()| stream.write_all(body));
        };
        if refused {
            return send("429 Too Many Requests", b"slow down");
        }
        if let Some(id) = path.strip_prefix("/dl/") {
            return send(&format!("302 Found\r\nLocation: /files/{id}"), &[]);
        }
        if let Some(body) = path.strip_prefix("/files/").and_then(|id| d.files.get(&id.parse().ok()?)).cloned() {
            drop(d);
            return send("200 OK", &body);
        }
        if path.starts_with("/img/") {
            drop(d);
            return send("200 OK", &picture(&path));
        }
        let public = |m: &Value| -> Value {
            Value::Object(m.as_object().unwrap().iter().filter(|(k, _)| !["cats", "_aFiles", "_aArchivedFiles"].contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect::<Map<_, _>>())
        };
        let page = |rows: Vec<Value>, per: usize| {
            let n = q("_nPage").and_then(|n| n.parse().ok()).unwrap_or(1usize);
            json!({"_aMetadata": {"_nRecordCount": rows.len(), "_nPerpage": per}, "_aRecords": rows.into_iter().skip((n - 1) * per).take(per).collect::<Vec<_>>()})
        };
        let parts: Vec<&str> = path.trim_start_matches("/apiv11/").split('/').collect();
        let has = |m: &Value, text: &str| m["_sName"].as_str().unwrap().to_lowercase().contains(&text.to_lowercase());
        let of = |model: &str| d.mods.iter().filter(|(k, _)| k.0 == model).map(|(_, v)| v).collect::<Vec<_>>();
        let out = match parts[..] {
            [model, "Index"] => {
                let cat = q("_aFilters[Generic_Category]").and_then(|c| c.parse::<u64>().ok());
                let name = q("_aFilters[Generic_Name]").map(|n| n.trim_start_matches("contains,").to_owned()).unwrap_or_default();
                let key = match q("_sSort").as_deref() {
                    Some("Generic_NewAndUpdated") => "_tsDateUpdated",
                    Some("Generic_Newest") => "_tsDateAdded",
                    Some("Generic_MostLiked") => "_nLikeCount",
                    _ => "_nViewCount",
                };
                let mut all = of(model);
                all.sort_by_key(|m| std::cmp::Reverse(m[key].as_i64()));
                let rows = all.into_iter().filter(|m| cat.is_none_or(|c| m["cats"].as_array().unwrap().contains(&c.into())) && has(m, &name)).map(public).collect();
                page(rows, q("_nPerpage").unwrap().parse().unwrap())
            }
            ["Util", "Search", "Results"] => page(of(&q("_sModelName").unwrap()).into_iter().filter(|m| has(m, &q("_sSearchString").unwrap())).map(public).collect(), 15),
            [_, "Categories"] => {
                let rows: &[(u64, &str)] = if q("_idCategoryRow").is_some() { &HEROES } else { &CATS };
                rows.iter().map(|(id, name)| json!({"_idRow": id, "_sName": name})).collect()
            }
            [a, b, "Posts"] => page(d.posts.get(&format!("{a}/{b}")).cloned().unwrap_or_default(), 15),
            [model, id, what] => match d.mods.get(&(model.into(), id.parse().unwrap_or(0))) {
                Some(m) if what == "DownloadPage" => json!({"_bIsWithheld": m["_bIsWithheld"], "_aFiles": m["_aFiles"], "_aArchivedFiles": m["_aArchivedFiles"]}),
                Some(m) => {
                    let mut v = public(m);
                    let o = v.as_object_mut().unwrap();
                    let (root, sub) = (o.remove("_aRootCategory").unwrap(), o.remove("_aSubCategory"));
                    if sub.is_some() {
                        o.insert("_aSuperCategory".into(), root.clone());
                    }
                    o.insert("_aCategory".into(), sub.unwrap_or(root));
                    o.insert("_aFiles".into(), m["_aFiles"].clone());
                    o.insert("_aGame".into(), json!({"_idRow": 20948}));
                    o.insert("_sText".into(), LONG_TEXT.into());
                    v
                }
                None => json!({"_sErrorCode": "NO_SUCH_RECORD", "_sErrorMessage": "This Mod doesn't exist"}),
            },
            _ => json!({"_sErrorCode": "BAD", "_sErrorMessage": "?"}),
        };
        drop(d);
        send("200 OK", &serde_json::to_vec(&out).unwrap());
    }
}

fn pack(dir: &Path, name: &str) -> Vec<u8> {
    let out = dir.with_file_name(name);
    let tool = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/bin/7zzs");
    let ok = Command::new(tool).arg("a").arg(&out).arg("./*").current_dir(dir).stdout(Stdio::null()).status().unwrap();
    assert!(ok.success());
    std::fs::read(out).unwrap()
}

/// A picture with a few shapes, so that wrong sizes and cuts are easy to see.
fn picture(path: &str) -> Vec<u8> {
    let n = path.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b.into()));
    let (w, h) = if path.contains("/av/") { (64, 64) } else if path.contains("530-90") { (530, 298) } else { (1280, 720) };
    let tone = |k: u32| (60 + (n >> k) % 130) as f32;
    let (cx, cy, r) = (0.3 + ((n >> 3) % 40) as f32 / 100.0, 0.35 + ((n >> 7) % 30) as f32 / 100.0, 0.12 + ((n >> 11) % 12) as f32 / 100.0);
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let near = ((u - cx).powi(2) * 3.16 + (v - cy).powi(2)).sqrt();
        let light = if near < r { 1.5 } else if v > 0.72 + 0.1 * (u * 9.0 + n as f32).sin() { 0.35 } else { 0.55 + 0.6 * v };
        image::Rgb([0, 5, 9].map(|k| (tone(k) * light).min(255.0) as u8))
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}
