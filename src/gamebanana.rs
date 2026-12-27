//! Client for the GameBanana API that the website itself uses (apiv11).

use crate::{Error, Result, VERSION, err, io_reason};
use md5::{Digest, Md5};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const GAME_ID: u64 = 20948;
const SITE: &str = "https://gamebanana.com";
const PAGE: u64 = 24;
/// The site does not give more in one page.
const LONG_PAGE: u64 = 50;
const MAX_JSON: u64 = 16 * 1024 * 1024;
const MAX_IMAGE: u64 = 24 * 1024 * 1024;
const MAX_DOWNLOAD: u64 = 8 * 1024 * 1024 * 1024;
pub const SKINS: u64 = 33295;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    /// Popular and recent. The site does not have this order, so the app makes it.
    Hot,
    Downloaded,
    Updated,
    Newest,
    Liked,
    Viewed,
    Name,
}

impl Order {
    pub const ALL: [Self; 7] = [Self::Hot, Self::Downloaded, Self::Updated, Self::Newest, Self::Liked, Self::Viewed, Self::Name];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hot => "Popular and recent",
            Self::Downloaded => "Most downloaded",
            Self::Updated => "New and updated",
            Self::Newest => "Newest",
            Self::Liked => "Most liked",
            Self::Viewed => "Most viewed",
            Self::Name => "A to Z",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Downloaded => "Generic_MostDownloaded",
            Self::Hot | Self::Updated => "Generic_NewAndUpdated",
            Self::Newest => "Generic_Newest",
            Self::Liked => "Generic_MostLiked",
            Self::Viewed => "Generic_MostViewed",
            Self::Name => "Generic_Alphabetically",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Model {
    Mod,
    Sound,
}

impl Model {
    pub fn name(self) -> &'static str {
        match self {
            Self::Mod => "Mod",
            Self::Sound => "Sound",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Mod, Self::Sound].into_iter().find(|m| m.name().eq_ignore_ascii_case(text))
    }

    fn folder(self) -> &'static str {
        match self {
            Self::Mod => "mods",
            Self::Sound => "sounds",
        }
    }
}

/// Which GameBanana page a mod comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PageId {
    pub model: Model,
    pub id: u64,
}

impl PageId {
    pub fn url(self) -> String {
        format!("{SITE}/{}/{}", self.model.folder(), self.id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModFile {
    pub id: u64,
    pub name: String,
    pub size: u64,
    pub added: i64,
    pub downloads: u64,
    pub md5: String,
    pub version: String,
    pub description: String,
    pub url: String,
    pub clean: bool,
    pub archived: bool,
}

impl ModFile {
    pub fn label(&self) -> &str {
        if self.description.is_empty() { &self.name } else { &self.description }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModCard {
    pub page: PageId,
    pub name: String,
    pub author: String,
    pub author_url: String,
    pub category: String,
    pub subcategory: String,
    pub version: String,
    pub likes: u64,
    pub views: u64,
    pub posts: u64,
    pub added: i64,
    pub updated: i64,
    pub mature: bool,
    pub thumb: String,
    pub has_files: bool,
}

/// A picture of a page, and a small copy of it.
#[derive(Debug, Clone, Default)]
pub struct Picture {
    pub full: String,
    pub small: String,
}

#[derive(Debug, Clone)]
pub struct ModPage {
    pub card: ModCard,
    pub files: Vec<ModFile>,
    pub images: Vec<Picture>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Listing {
    pub cards: Vec<ModCard>,
    pub total: u64,
    pub last: bool,
}

#[derive(Debug, Clone)]
pub struct Comment {
    pub id: u64,
    pub added: i64,
    pub edited: bool,
    pub author: String,
    pub avatar: String,
    /// The person who made the mod wrote this.
    pub by_mod_author: bool,
    pub pinned: bool,
    pub replies: u64,
    /// Reactions such as ("Agree", 3).
    pub stamps: Vec<(String, u64)>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Comments {
    pub list: Vec<Comment>,
    pub total: u64,
    pub last: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Thread {
    Page(PageId),
    Replies(u64),
}

/// Why a download did not finish.
#[derive(Debug)]
pub enum Stop {
    Cancelled,
    Failed(Error),
}

impl From<Error> for Stop {
    fn from(e: Error) -> Self {
        Self::Failed(e)
    }
}

// Read JSON. Every field can be missing or have a different type.

fn int(v: &Value) -> u64 {
    v.as_u64().or_else(|| v.as_str()?.trim().parse().ok()).unwrap_or(0)
}

fn time(v: &Value) -> i64 {
    i64::try_from(int(v)).unwrap_or(0)
}

fn text(v: &Value) -> String {
    html_escape::decode_html_entities(v.as_str().unwrap_or_default()).trim().to_owned()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn api_base() -> String {
    std::env::var("DEADBOLT_API_BASE").unwrap_or_else(|_| SITE.into())
}

fn link(v: &Value) -> String {
    let url = v.as_str().unwrap_or_default();
    if url.starts_with("https://") || is_test_url(url) { url.to_owned() } else { String::new() }
}

/// Only true in the tests, which use a server on this computer.
fn is_test_url(url: &str) -> bool {
    std::env::var("DEADBOLT_API_BASE").is_ok_and(|base| !base.is_empty() && url.starts_with(&base))
}

fn pictures(r: &Value) -> Vec<Picture> {
    list(&r["_aPreviewMedia"]["_aImages"])
        .iter()
        .filter_map(|img| {
            let base = link(&img["_sBaseUrl"]);
            let pick = |sizes: &[&str]| sizes.iter().map(|s| text(&img[*s])).find(|n| !n.is_empty()).map(|n| format!("{base}/{n}"));
            (!base.is_empty()).then_some(())?;
            Some(Picture { full: pick(&["_sFile800", "_sFile", "_sFile530"])?, small: pick(&["_sFile530", "_sFile220", "_sFile100", "_sFile"])? })
        })
        .collect()
}

/// Is this a picture that the app can show? A web page with an error is not.
pub fn is_picture(raw: &[u8]) -> bool {
    image::guess_format(raw).is_ok_and(|f| f.reading_enabled())
}

fn card(r: &Value, model: Model) -> Option<ModCard> {
    let model = r["_sModelName"].as_str().map_or(Some(model), Model::parse)?;
    let id = int(&r["_idRow"]);
    let name = |v: &Value| text(&v["_sName"]);
    // Lists give a root and a sub category. Pages give a super category and a category.
    let (category, subcategory) = if r["_aRootCategory"].is_object() {
        (name(&r["_aRootCategory"]), name(&r["_aSubCategory"]))
    } else if r["_aSuperCategory"].is_object() {
        (name(&r["_aSuperCategory"]), name(&r["_aCategory"]))
    } else {
        (name(&r["_aCategory"]), String::new())
    };
    let or = |s: String, other: &str| if s.is_empty() { other.to_owned() } else { s };
    let added = time(&r["_tsDateAdded"]);
    Some(ModCard {
        page: PageId { model, id: (id > 0).then_some(id)? },
        name: or(name(r), "Untitled"),
        author: or(name(&r["_aSubmitter"]), "Unknown author"),
        author_url: link(&r["_aSubmitter"]["_sProfileUrl"]),
        category,
        subcategory,
        // Some authors write a color here, such as "RED".
        version: Some(text(&r["_sVersion"])).filter(|v| v.contains(|c: char| c.is_ascii_digit())).unwrap_or_default(),
        likes: int(&r["_nLikeCount"]),
        views: int(&r["_nViewCount"]),
        posts: int(&r["_nPostCount"]),
        added,
        updated: time(&r["_tsDateUpdated"]).max(added),
        mature: matches!(r["_sInitialVisibility"].as_str(), Some("warn" | "hide")) || !list(&r["_aContentRatings"]).is_empty(),
        thumb: pictures(r).into_iter().next().unwrap_or_default().small,
        has_files: r["_bHasFiles"] != Value::Bool(false),
    })
}

fn files(r: &Value) -> Vec<ModFile> {
    let ok = |v: &Value, good: &str| v.as_str().is_none_or(|s| s.is_empty() || s == good);
    [("_aFiles", false), ("_aArchivedFiles", true)]
        .into_iter()
        .flat_map(|(key, old)| list(&r[key]).iter().map(move |f| (f, old)))
        .filter_map(|(f, old)| {
            let (id, url) = (int(&f["_idRow"]), link(&f["_sDownloadUrl"]));
            (id > 0 && !url.is_empty()).then(|| ModFile {
                id,
                name: Some(text(&f["_sFile"])).filter(|n| !n.is_empty()).unwrap_or_else(|| "download".into()),
                size: int(&f["_nFilesize"]),
                added: time(&f["_tsDateAdded"]),
                downloads: int(&f["_nDownloadCount"]),
                md5: text(&f["_sMd5Checksum"]).to_lowercase(),
                version: text(&f["_sVersion"]),
                description: text(&f["_sDescription"]),
                url,
                clean: ok(&f["_sAvResult"], "clean") && ok(&f["_sAnalysisResult"], "ok"),
                archived: old || f["_bIsArchived"] == Value::Bool(true),
            })
        })
        .collect()
}

fn comment(r: &Value) -> Option<Comment> {
    let raw = r["_sText"].as_str().unwrap_or_default();
    let id = int(&r["_idRow"]);
    (id > 0 && !raw.trim().is_empty()).then(|| Comment {
        id,
        added: time(&r["_tsDateAdded"]),
        edited: int(&r["_tsDateModified"]) > 0,
        author: Some(text(&r["_aPoster"]["_sName"])).filter(|n| !n.is_empty()).unwrap_or_else(|| "Deleted member".into()),
        avatar: link(&r["_aPoster"]["_sAvatarUrl"]),
        by_mod_author: list(&r["_aLabels"]).iter().any(|l| l == "Submitter"),
        pinned: int(&r["_iPinLevel"]) > 0,
        replies: int(&r["_nReplyCount"]),
        stamps: list(&r["_aStamps"]).iter().map(|s| (text(&s["_sTitle"]), int(&s["_nCount"]))).filter(|s| s.1 > 0).collect(),
        text: raw.to_owned(),
    })
}

/// Read a mod link. The file id is only there in a 1-Click link.
///
/// Accepts `https://gamebanana.com/mods/123` and
/// `deadlock-mod-manager:https://gamebanana.com/mmdl/456,Mod,123`.
pub fn parse_link(raw: &str) -> Option<(PageId, Option<u64>)> {
    fn strip<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
        s.get(..prefix.len()).filter(|p| p.eq_ignore_ascii_case(prefix)).map(|_| &s[prefix.len()..])
    }
    let number = |s: &str| (s.len() <= 12 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<u64>().ok()).flatten().filter(|n| *n > 0);
    let raw = raw.trim();
    let one_click = strip(raw, crate::desktop::SCHEME).and_then(|s| s.strip_prefix(':'));
    let mut rest = one_click.unwrap_or(raw).trim_start_matches('/');
    for scheme in ["https", "http"] {
        if let Some(s) = strip(rest, scheme).filter(|s| s.starts_with([':', '/'])) {
            rest = s.trim_start_matches([':', '/']);
            break;
        }
    }
    rest = strip(rest, "www.").unwrap_or(rest);
    rest = strip(rest, "gamebanana.com/")?;
    if one_click.is_some() {
        let rest = strip(rest, "mmdl/").or_else(|| strip(rest, "dl/"))?.replace("%2C", ",").replace("%2c", ",");
        let mut parts = rest.trim_end_matches('/').split(',');
        let file = number(parts.next()?)?;
        let model = Model::parse(parts.next()?)?;
        return Some((PageId { model, id: number(parts.next()?)? }, Some(file)));
    }
    let (model, rest) = [Model::Mod, Model::Sound].into_iter().find_map(|m| Some((m, strip(rest, m.folder())?.strip_prefix('/')?)))?;
    let rest = strip(rest, "download/").unwrap_or(rest);
    let id = rest.split(['/', '?', '#']).next()?;
    Some((PageId { model, id: number(id)? }, None))
}

type Categories = HashMap<(Model, u64), Vec<(u64, String)>>;

pub struct GameBanana {
    http: Client,
    base: String,
    categories: Mutex<Categories>,
}

impl GameBanana {
    pub fn new() -> Result<Self> {
        let base = api_base();
        let mut http = Client::builder()
            .user_agent(format!("Deadbolt/{VERSION} (Linux; Deadlock mod manager)"))
            .connect_timeout(Duration::from_secs(12))
            // This is the longest wait for the next piece of data, not for the whole download.
            .timeout(Duration::from_secs(45))
            .pool_idle_timeout(Duration::from_secs(60));
        if base != SITE {
            http = http.no_proxy();
        }
        let http = http.build().map_err(|e| err!("The connection could not be set up: {e}."))?;
        Ok(Self { http, base: format!("{base}/apiv11"), categories: Mutex::default() })
    }

    fn get(&self, path: &str, params: &[(&str, String)]) -> Result<Value> {
        let reply = self.http.get(format!("{}/{path}", self.base)).query(params).timeout(Duration::from_secs(20)).send().map_err(|e| {
            if e.is_timeout() { err!("GameBanana took too long to answer. Try again.") } else { offline() }
        })?;
        let status = reply.status();
        let mut raw = Vec::new();
        reply.take(MAX_JSON).read_to_end(&mut raw).map_err(|_| offline())?;
        let data: Option<Value> = serde_json::from_slice(&raw).ok();
        if let Some(code) = data.as_ref().and_then(|d| d["_sErrorCode"].as_str()) {
            return Err(match code {
                "NO_SUCH_RECORD" => err!("This page no longer exists on GameBanana."),
                _ => err!("GameBanana refused the request: {}", text(&data.as_ref().unwrap_or(&Value::Null)["_sErrorMessage"])),
            });
        }
        match data {
            _ if status.as_u16() == 429 => Err(err!("GameBanana received too many requests. Wait one minute, then try again.")),
            Some(data) if status.is_success() => Ok(data),
            _ => Err(err!("GameBanana returned an error ({}). Try again later.", status.as_u16())),
        }
    }

    /// Is this the real site, and not a test?
    pub fn is_live(&self) -> bool {
        self.base.starts_with(SITE)
    }

    /// One long page of all mods, with the last update first.
    pub fn newest(&self, model: Model, page: u64) -> Result<Listing> {
        let data = self.get(&format!("{}/Index", model.name()), &[
            ("_nPerpage", LONG_PAGE.to_string()),
            ("_nPage", page.to_string()),
            ("_sSort", Order::Updated.key().into()),
            ("_aFilters[Generic_Game]", GAME_ID.to_string()),
        ])?;
        let rows = list(&data["_aRecords"]);
        let (total, last) = paging(&data, page, rows.len());
        Ok(Listing { cards: rows.iter().filter_map(|r| card(r, model)).collect(), total, last })
    }

    pub fn browse(&self, model: Model, page: u64, order: Order, category: u64, query: &str) -> Result<Listing> {
        let query = query.trim();
        if !query.is_empty() && query.chars().count() < 2 {
            return Err(err!("Type at least two letters to search."));
        }
        // The search of the site has only its own order.
        let data = if !query.is_empty() && category == 0 && order == Order::Hot {
            self.get("Util/Search/Results", &[
                ("_sModelName", model.name().into()),
                ("_sOrder", "best_match".into()),
                ("_idGameRow", GAME_ID.to_string()),
                ("_sSearchString", query.into()),
                ("_nPage", page.to_string()),
            ])?
        } else {
            let mut params = vec![("_nPerpage", PAGE.to_string()), ("_nPage", page.to_string()), ("_sSort", order.key().into())];
            params.push(match category {
                0 => ("_aFilters[Generic_Game]", GAME_ID.to_string()),
                c => ("_aFilters[Generic_Category]", c.to_string()),
            });
            if !query.is_empty() {
                params.push(("_aFilters[Generic_Name]", format!("contains,{query}")));
            }
            self.get(&format!("{}/Index", model.name()), &params)?
        };
        let rows = list(&data["_aRecords"]);
        let (total, last) = paging(&data, page, rows.len());
        Ok(Listing { cards: rows.iter().filter_map(|r| card(r, model)).filter(|c| c.has_files).collect(), total, last })
    }

    pub fn categories(&self, model: Model, parent: u64) -> Result<Vec<(u64, String)>> {
        let key = (model, parent);
        if let Some(known) = self.categories.lock().ok().and_then(|c| c.get(&key).cloned()) {
            return Ok(known);
        }
        let filter = if parent == 0 { ("_idGameRow", GAME_ID) } else { ("_idCategoryRow", parent) };
        let data = self.get(&format!("{}/Categories", model.name()), &[
            (filter.0, filter.1.to_string()),
            ("_sSort", "a_to_z".into()),
            ("_bShowEmpty", "true".into()),
        ])?;
        let rows: Vec<_> = list(&data).iter().map(|r| (int(&r["_idRow"]), text(&r["_sName"]))).filter(|r| r.0 > 0).collect();
        if let Ok(mut c) = self.categories.lock() {
            c.insert(key, rows.clone());
        }
        Ok(rows)
    }

    pub fn page(&self, page: PageId) -> Result<ModPage> {
        let r = self.get(&format!("{}/{}/ProfilePage", page.model.name(), page.id), &[])?;
        if !matches!(int(&r["_aGame"]["_idRow"]), 0 | GAME_ID) {
            return Err(err!("This page is for a different game, not Deadlock."));
        }
        check_removed(&r)?;
        Ok(ModPage {
            card: card(&r, page.model).ok_or_else(|| err!("GameBanana returned a page that the app cannot read."))?,
            files: files(&r),
            images: pictures(&r),
            text: r["_sText"].as_str().unwrap_or_default().to_owned(),
        })
    }

    /// All files of a mod, with the replaced ones marked as archived.
    pub fn files(&self, page: PageId) -> Result<Vec<ModFile>> {
        let r = self.get(&format!("{}/{}/DownloadPage", page.model.name(), page.id), &[])?;
        check_removed(&r)?;
        Ok(files(&r))
    }

    /// Comments, newest first.
    pub fn comments(&self, thread: Thread, page: u64) -> Result<Comments> {
        let path = match thread {
            Thread::Page(p) => format!("{}/{}/Posts", p.model.name(), p.id),
            Thread::Replies(id) => format!("Post/{id}/Posts"),
        };
        let data = self.get(&path, &[("_nPage", page.to_string()), ("_nPerpage", "15".into()), ("_sSort", "newest".into())])?;
        let rows = list(&data["_aRecords"]);
        let (total, last) = paging(&data, page, rows.len());
        let mut list: Vec<_> = rows.iter().filter_map(comment).collect();
        list.sort_by_key(|c| std::cmp::Reverse((c.added, c.id)));
        Ok(Comments { list, total, last })
    }

    /// A picture. If a small copy is not there, get the full one.
    pub fn image(&self, url: &str) -> Result<Vec<u8>> {
        let full = url.rsplit_once('/').and_then(|(base, name)| {
            let (size, rest) = name.split_once('_')?;
            let small = size.split_once('-').is_some_and(|(w, q)| [w, q].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())));
            small.then(|| format!("{base}/{rest}"))
        });
        self.picture(url).or_else(|e| full.map_or(Err(e), |f| self.picture(&f)))
    }

    fn picture(&self, url: &str) -> Result<Vec<u8>> {
        let parsed = reqwest::Url::parse(url).map_err(|_| err!("The picture has a bad address."))?;
        let host = parsed.host_str().unwrap_or_default();
        if !is_test_url(url) && host != "gamebanana.com" && !host.ends_with(".gamebanana.com") {
            return Err(err!("The picture is not on GameBanana."));
        }
        for wait in [600, 0] {
            let reply = self.http.get(parsed.clone()).timeout(Duration::from_secs(20)).send();
            let again = match &reply {
                Ok(r) => r.status().is_server_error() || r.status().as_u16() == 429,
                Err(_) => true,
            };
            if again && wait > 0 {
                std::thread::sleep(Duration::from_millis(wait));
                continue;
            }
            let reply = reply.and_then(|r| r.error_for_status()).map_err(|e| err!("The picture could not be loaded: {}", e.without_url()))?;
            let mut raw = Vec::new();
            reply.take(MAX_IMAGE + 1).read_to_end(&mut raw).map_err(|_| err!("The picture could not be loaded."))?;
            return match raw.len() as u64 {
                n if n > MAX_IMAGE => Err(err!("The picture is too large.")),
                _ if !is_picture(&raw) => Err(err!("The file is not a picture.")),
                _ => Ok(raw),
            };
        }
        Err(err!("The picture could not be loaded."))
    }

    pub fn download(&self, file: &ModFile, target: &Path, progress: &dyn Fn(u64, u64), cancelled: &AtomicBool) -> std::result::Result<(), Stop> {
        let broken = || err!("The download stopped before the end. Try again.");
        let save = |e: std::io::Error| err!("The download could not be saved: {}.", io_reason(&e));
        let mut reply = self.http.get(&file.url).send().and_then(|r| r.error_for_status()).map_err(|e| match e.status() {
            Some(s) => err!("GameBanana did not give the file ({}). Try again later.", s.as_u16()),
            None => offline(),
        })?;
        let total = reply.content_length().unwrap_or(file.size);
        if total > MAX_DOWNLOAD {
            return Err(err!("The file is too large.").into());
        }
        let mut out = std::fs::File::create(target).map_err(save)?;
        let mut hash = Md5::new();
        let mut buf = vec![0u8; 128 * 1024];
        let mut done = 0u64;
        loop {
            if cancelled.load(Ordering::Relaxed) {
                return Err(Stop::Cancelled);
            }
            let n = match reply.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(broken().into()),
            };
            done += n as u64;
            if done > MAX_DOWNLOAD {
                return Err(err!("The file is too large.").into());
            }
            hash.update(&buf[..n]);
            out.write_all(&buf[..n]).map_err(save)?;
            progress(done, total);
        }
        out.flush().map_err(save)?;
        let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if !file.md5.is_empty() && digest != file.md5 {
            return Err(err!("The downloaded file does not match GameBanana's checksum, so it was not installed.").into());
        }
        if file.md5.is_empty() && file.size > 0 && done != file.size {
            return Err(broken().into());
        }
        Ok(())
    }
}

fn offline() -> Error {
    err!("GameBanana cannot be reached. Check the internet connection.")
}

fn check_removed(r: &Value) -> Result<()> {
    if r["_bIsTrashed"] == Value::Bool(true) || r["_bIsWithheld"] == Value::Bool(true) {
        return Err(err!("GameBanana has removed or withheld this mod."));
    }
    Ok(())
}

fn paging(data: &Value, page: u64, rows: usize) -> (u64, bool) {
    let meta = &data["_aMetadata"];
    let (total, per) = (int(&meta["_nRecordCount"]), int(&meta["_nPerpage"]).max(1));
    (total, rows == 0 || page.saturating_mul(per) >= total)
}

/// Returns the newer current files, and whether the author replaced the installed one.
pub fn find_update(files: &[ModFile], installed: u64, installed_added: i64, installed_version: &str) -> (Vec<ModFile>, bool) {
    let current = files.iter().filter(|f| !f.archived);
    let plain = |v: &str| v.to_lowercase().trim_start_matches('v').to_owned();
    match files.iter().find(|f| f.id == installed) {
        // The author left the old file up and added a newer version next to it.
        Some(mine) if !mine.archived => {
            let old = plain(if mine.version.is_empty() { installed_version } else { &mine.version });
            let newer = |f: &&ModFile| f.added > mine.added + 60 && !f.version.is_empty() && !old.is_empty() && plain(&f.version) != old;
            (current.filter(newer).cloned().collect(), false)
        }
        mine => {
            let since = if installed_added > 0 { installed_added } else { mine.map_or(0, |m| m.added) };
            (current.filter(|f| f.added > since).cloned().collect(), true)
        }
    }
}

/// The letters of a file name, without the ending that GameBanana adds to repeated names.
fn words(name: &str) -> String {
    let low = name.to_lowercase();
    let stem = low.rsplit_once('.').filter(|(_, e)| ["zip", "rar", "7z", "vpk"].contains(e)).map_or(&*low, |p| p.0);
    let stem = stem
        .rsplit_once('_')
        .filter(|(_, tail)| tail.len() == 5 && tail.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .map_or(stem, |p| p.0);
    stem.chars().filter(|c| c.is_alphabetic()).collect()
}

/// Pick the new version of the file that the user has. None means "ask".
pub fn same_variant(options: &[ModFile], replaced: bool, name: &str, description: &str) -> Option<ModFile> {
    if let ([one], true) = (options, replaced) {
        return Some(one.clone());
    }
    let only = |test: &dyn Fn(&ModFile) -> bool| {
        let mut hits = options.iter().filter(|f| test(f));
        hits.next().filter(|_| hits.next().is_none()).cloned()
    };
    only(&|f| !description.is_empty() && f.description.eq_ignore_ascii_case(description))
        .or_else(|| only(&|f| words(&f.name) == words(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        let page = |model, id| PageId { model, id };
        for (raw, want) in [
            ("https://gamebanana.com/mods/694568", Some((page(Model::Mod, 694568), None))),
            ("gamebanana.com/sounds/97479#comments", Some((page(Model::Sound, 97479), None))),
            (" https://www.gamebanana.com/mods/download/12?x=1 ", Some((page(Model::Mod, 12), None))),
            ("deadlock-mod-manager:https://gamebanana.com/mmdl/1955431,Mod,694568", Some((page(Model::Mod, 694568), Some(1955431)))),
            ("deadlock-mod-manager://https//gamebanana.com/mmdl/1955431%2CSound%2C5,zip/", Some((page(Model::Sound, 5), Some(1955431)))),
            ("deadlock-mod-manager:https://evil.example/mmdl/1,Mod,2", None),
            ("https://gamebanana.com.evil.example/mods/1", None),
            ("https://evil.example/gamebanana.com/mods/1", None),
            ("https://gamebanana.com/mods/0", None),
            ("https://gamebanana.com/mods/12345678901234567890", None),
            ("https://gamebanana.com/tools/1", None),
            ("vindicta", None),
            ("", None),
            ("é", None),
            ("https", None),
        ] {
            assert_eq!(parse_link(raw), want, "{raw}");
        }
    }

    fn file(id: u64, name: &str, desc: &str, version: &str, added: i64, archived: bool) -> ModFile {
        ModFile { id, name: name.into(), size: 1, added, downloads: 0, md5: String::new(), version: version.into(), description: desc.into(), url: "u".into(), clean: true, archived }
    }

    #[test]
    fn updates_keep_the_variant() {
        let files = [
            file(3, "vaticanvindicta.zip", "Fixed scope clicking noise", "1.2.3", 300, false),
            file(4, "vaticanvindicta_-_noscope.zip", "Without the custom scope", "1.2.3", 301, false),
            file(1, "vatican_vindicta_noscope_e9966.zip", "Without the custom scope", "1.2.2", 100, true),
        ];
        let (new, replaced) = find_update(&files, 1, 100, "1.2.2");
        assert!(replaced && new.len() == 2);
        assert_eq!(same_variant(&new, replaced, "x", "Without the custom scope").unwrap().id, 4);
        assert_eq!(same_variant(&new, replaced, "vaticanvindicta_0a1b2.zip", "").unwrap().id, 3);
        assert_eq!(same_variant(&new, replaced, "other.zip", "Camera fix"), None);
        assert!(find_update(&files, 3, 300, "1.2.3").0.is_empty());
        // The file is gone from the page, and nothing newer is there.
        assert!(find_update(&files, 99, 500, "9").0.is_empty());
    }

    #[test]
    fn odd_json_does_not_break_the_reader() {
        for raw in ["{}", "[]", "null", r#"{"_idRow":"7","_sName":5,"_aPreviewMedia":{"_aImages":{}},"_aRootCategory":[]}"#] {
            let v: Value = serde_json::from_str(raw).unwrap();
            let _ = (card(&v, Model::Mod), files(&v), comment(&v), paging(&v, 1, 0));
        }
        let v: Value = serde_json::from_str(r#"{"_idRow":7,"_sName":"A &amp; B","_sVersion":"RED","_aFiles":[{"_idRow":1,"_sDownloadUrl":"http://x"}]}"#).unwrap();
        let c = card(&v, Model::Mod).unwrap();
        assert_eq!((c.name.as_str(), c.version.as_str(), files(&v).len()), ("A & B", "", 0));
    }
}
