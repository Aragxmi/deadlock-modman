//! The list of installed mods, and the files behind it.
//!
//! Enabled mods live in citadel/addons as pak01_dir.vpk, pak02_dir.vpk and so on.
//! A lower number wins when two mods change the same thing. Disabled mods live in
//! citadel/addons/disabled, where the game does not look. The metadata lives in
//! library.json in the user's data folder.
//!
//! A mod can have add-ons, for example a recolor or a sound file. In the list they
//! follow their main mod. For the game they come before it, so they win. An add-on
//! loads only while its main mod is on.

use crate::archive::{VpkSet, group_vpks, split_part};
use crate::config::{data_dir, write_atomic, write_json};
use crate::gamebanana::{ModCard, ModFile, Model, PageId};
use crate::vpk::{VpkIndex, read_index};
use crate::{Result, err, io_reason};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const MAX_PAKS: usize = 99;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pak {
    /// Name in the download, for the user to read.
    pub name: String,
    /// Current file name without "_dir.vpk". It starts with "disabled/" when off.
    pub stem: String,
    /// "_000", "_001"
    pub parts: Vec<String>,
    /// The file on disk is "stem.vpk", not "stem_dir.vpk".
    pub single: bool,
    pub size: u64,
    /// Of the main file, in nanoseconds.
    pub mtime: i64,
    pub sha256: String,
    pub missing: bool,
    /// The user turned off this one file of the mod.
    pub off: bool,
}

impl Pak {
    /// Paths of the main file and each part, with the end of each name.
    fn files(&self, addons: &Path) -> Vec<(PathBuf, String)> {
        let main = if self.single { "" } else { "_dir" };
        std::iter::once(main).chain(self.parts.iter().map(String::as_str)).map(|s| (addons.join(format!("{}{s}.vpk", self.stem)), s.to_owned())).collect()
    }

    pub fn main_file(&self, addons: &Path) -> PathBuf {
        addons.join(format!("{}{}.vpk", self.stem, if self.single { "" } else { "_dir" }))
    }

    /// The number in "pak07", or None when the game does not load the file.
    pub fn slot(&self) -> Option<usize> {
        let digits = self.stem.get(..3).filter(|p| p.eq_ignore_ascii_case("pak")).map(|_| &self.stem[3..])?;
        (!self.single && digits.len() == 2).then(|| digits.parse().ok()).flatten().filter(|n| *n > 0)
    }

    fn point_to(&mut self, set: &VpkSet, addons: &Path) {
        let name = set.main.strip_prefix(addons).unwrap_or(&set.main).to_string_lossy().into_owned();
        let base = name.strip_suffix(".vpk").unwrap_or(&name);
        self.single = !base.ends_with("_dir");
        self.stem = base.strip_suffix("_dir").unwrap_or(base).to_owned();
        self.parts = set.parts.keys().cloned().collect();
        self.mtime = mtime(&set.main);
        self.missing = false;
    }

    fn matches(&mut self, set: &VpkSet) -> bool {
        if set.size() != self.size {
            return false;
        }
        let now = mtime(&set.main);
        if now != self.mtime {
            if sha256(&set.main).ok().as_ref() != Some(&self.sha256) {
                return false;
            }
            self.mtime = now;
        }
        true
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mod {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub paks: Vec<Pak>,
    // From GameBanana. Empty for a mod that was found in the folder.
    pub model: String,
    pub mod_id: u64,
    pub file_id: u64,
    pub file_name: String,
    pub file_description: String,
    pub file_added: i64,
    pub md5: String,
    pub url: String,
    pub author: String,
    pub author_url: String,
    pub category: String,
    pub subcategory: String,
    pub version: String,
    pub mature: bool,
    /// File name in the data folder.
    pub thumb: String,
    pub installed_at: i64,
    pub updated_at: i64,
    /// The id of the main mod. Empty if this is not an add-on.
    pub parent: String,
    /// Hide the add-ons in the list.
    pub folded: bool,
    /// The user wrote the name, so an update must not change it.
    pub own_name: bool,
}

impl Mod {
    pub fn page(&self) -> Option<PageId> {
        Model::parse(&self.model).filter(|_| self.mod_id > 0).map(|model| PageId { model, id: self.mod_id })
    }

    pub fn missing(&self) -> bool {
        self.paks.iter().any(|p| p.missing)
    }

    pub fn size(&self) -> u64 {
        self.paks.iter().map(|p| p.size).sum()
    }

    /// The files that the game gets while the mod is on.
    pub fn active(&self) -> impl Iterator<Item = &Pak> {
        self.paks.iter().filter(|p| !p.missing && !p.off)
    }

    pub fn slots(&self) -> impl Iterator<Item = usize> + '_ {
        self.paks.iter().filter_map(Pak::slot)
    }

    /// Which file of the page this is, for example one color of a skin.
    pub fn option(&self) -> &str {
        match (self.page(), self.file_description.is_empty()) {
            (None, _) => "",
            (_, false) => &self.file_description,
            _ => &self.file_name,
        }
    }

    pub fn about(&self) -> &str {
        if self.subcategory.is_empty() { &self.category } else { &self.subcategory }
    }

    fn set_metadata(&mut self, card: &ModCard, file: Option<&ModFile>) {
        if !self.own_name {
            self.name = card.name.clone();
        }
        if card.page.id > 0 {
            self.model = card.page.model.name().into();
            self.mod_id = card.page.id;
            self.url = card.page.url();
        }
        self.author = card.author.clone();
        self.author_url = card.author_url.clone();
        self.category = card.category.clone();
        self.subcategory = card.subcategory.clone();
        self.mature = card.mature;
        self.version = file.map(|f| &f.version).filter(|v| !v.is_empty()).unwrap_or(&card.version).clone();
        if let Some(f) = file {
            self.file_id = f.id;
            self.file_name = f.name.clone();
            self.file_description = f.description.clone();
            self.file_added = f.added;
            self.md5 = f.md5.clone();
        }
    }
}

/// Where a new mod goes in the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Place {
    #[default]
    End,
    Replace(String),
    /// Add-on of this mod.
    Under(String),
}

#[derive(Debug, Clone)]
pub enum PageEdit {
    Keep,
    /// The mod has no page.
    Remove,
    /// The GameBanana page, and which of its files this is. None: the user does not know.
    Set(Box<ModCard>, Option<ModFile>),
}

/// New details for a mod, from the user.
#[derive(Debug, Clone)]
pub struct Edit {
    pub name: String,
    pub author: String,
    pub version: String,
    pub page: PageEdit,
    pub thumb: Option<Vec<u8>>,
}

/// One mod of an imported list.
#[derive(Debug, Clone, Default)]
pub struct Placed {
    pub id: String,
    pub on: bool,
    /// The main mod, or an empty text for the top level. None: the list does not say it.
    pub parent: Option<String>,
    /// For each file of the mod: is it off?
    pub off: Vec<bool>,
}

// The order of the mods. These work on a plain list, so that the interface can use them too.

/// Is the mod on, and its main mod too?
pub fn is_on(mods: &[Mod], m: &Mod) -> bool {
    m.enabled && (m.parent.is_empty() || mods.iter().find(|p| p.id == m.parent).is_none_or(|p| p.enabled))
}

/// The order for the game: each add-on comes before its main mod.
fn load_order(mods: &[Mod]) -> Vec<usize> {
    let mut out = Vec::with_capacity(mods.len());
    for (i, main) in mods.iter().enumerate().filter(|(_, m)| m.parent.is_empty()) {
        out.extend((0..mods.len()).filter(|c| mods[*c].parent == main.id));
        out.push(i);
    }
    out
}

/// Put each add-on after its main mod, and repair links that make no sense.
pub fn tidy(mods: &mut [Mod]) {
    let up: HashMap<String, String> = mods.iter().map(|m| (m.id.clone(), m.parent.clone())).collect();
    for m in mods.iter_mut() {
        // An add-on of an add-on belongs to the main mod. A lost main mod or a circle gives none.
        let mut main = std::mem::take(&mut m.parent);
        for _ in 0..up.len() {
            match up.get(&main) {
                Some(next) if next.is_empty() => {
                    m.parent = main;
                    break;
                }
                Some(next) => main.clone_from(next),
                None => break,
            }
        }
        // A mod with all files off is off.
        if !m.paks.is_empty() && m.paks.iter().all(|p| p.off) {
            m.enabled = false;
            m.paks.iter_mut().for_each(|p| p.off = false);
        }
    }
    let at: HashMap<String, usize> = mods.iter().enumerate().map(|(i, m)| (m.id.clone(), i)).collect();
    mods.sort_by_key(|m| {
        let own = at[&m.id];
        if m.parent.is_empty() { (own, 0) } else { (at[&m.parent], own + 1) }
    });
}

/// Move mods. With a parent they become its add-ons, else they go to the top level.
/// They land before the given mod, or at the end.
pub fn place(mods: &mut Vec<Mod>, ids: &[String], parent: &str, before: Option<&str>) {
    let main = mods.iter().find(|m| m.id == parent).map_or("", |m| if m.parent.is_empty() { &m.id } else { &m.parent }).to_owned();
    if ids.contains(&main) {
        return;
    }
    let (mut moved, mut rest): (Vec<Mod>, Vec<Mod>) = mods.drain(..).partition(|m| ids.contains(&m.id));
    for m in &mut moved {
        m.parent.clone_from(&main);
    }
    let at = before.and_then(|b| rest.iter().position(|m| m.id == b)).unwrap_or(rest.len());
    rest.splice(at..at, moved);
    *mods = rest;
    tidy(mods);
}

#[derive(Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    version: u32,
    mods: Vec<Mod>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn mtime(path: &Path) -> i64 {
    fs::metadata(path).map_or(0, |m| m.mtime().saturating_mul(1_000_000_000).saturating_add(m.mtime_nsec()))
}

fn sha256(path: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => hash.update(&buf[..n]),
        }
    }
}

fn slug(name: &str) -> String {
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(Into::into).collect();
    let mut s = words.join("-");
    s.truncate(40);
    let s = s.trim_end_matches('-');
    if s.is_empty() { "mod".into() } else { s.into() }
}

/// The addons folder. Wine ignores case, so an "Addons" folder also counts.
pub fn addons_dir(game_dir: &Path) -> PathBuf {
    let exact = game_dir.join("addons");
    if exact.is_dir() {
        return exact;
    }
    let same = |e: &fs::DirEntry| e.file_name().eq_ignore_ascii_case("addons") && e.path().is_dir();
    fs::read_dir(game_dir).into_iter().flatten().flatten().find(same).map_or(exact, |e| e.path())
}

/// VPK files in one folder. Endings such as _DIR.VPK become lower case.
fn vpk_files(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(folder).into_iter().flatten().flatten() {
        let mut path = e.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else { continue };
        let low = name.to_lowercase();
        let Some(stem) = low.strip_suffix(".vpk") else { continue };
        if name.starts_with('.') || !path.is_file() {
            continue;
        }
        let tail = if stem.ends_with("_dir") || split_part(stem).is_some() { 8 } else { 4 };
        if let Some((head, end)) = name.split_at_checked(name.len() - tail) {
            let fixed = path.with_file_name(format!("{head}{}", end.to_lowercase()));
            if fixed != path && !fixed.exists() && fs::rename(&path, &fixed).is_ok() {
                path = fixed;
            }
        }
        out.push(path);
    }
    out
}

/// VPK files that are copied into the addons folder but not active yet.
/// They have ".part" names, so that [`Library::scan`] does not see them.
pub struct Staged {
    paks: Vec<Pak>,
    files: Vec<(PathBuf, PathBuf)>,
}

impl Staged {
    /// Copy the files. This can be slow, so it does not need the library.
    pub fn copy(game_dir: &Path, name: &str, sets: &[&VpkSet]) -> Result<Self> {
        let addons = addons_dir(game_dir);
        let token = &new_id()[..8];
        let mut out = Self { paks: Vec::new(), files: Vec::new() };
        let mut work = || -> std::io::Result<()> {
            fs::create_dir_all(addons.join("disabled"))?;
            for (i, set) in sets.iter().enumerate() {
                let mut pak = Pak {
                    name: set.name.clone(),
                    stem: format!("disabled/{}-{token}-{}", slug(name), i + 1),
                    parts: set.parts.keys().cloned().collect(),
                    size: set.size(),
                    ..Pak::default()
                };
                for (n, (target, tail)) in pak.files(&addons).into_iter().enumerate() {
                    let part = PathBuf::from(format!("{}.part", target.display()));
                    out.files.push((part.clone(), target));
                    fs::copy(set.parts.get(&tail).unwrap_or(&set.main), &part)?;
                    if n == 0 {
                        pak.sha256 = sha256(&part)?;
                        pak.mtime = mtime(&part);
                    }
                }
                out.paks.push(pak);
            }
            Ok(())
        };
        work().map_err(|e| err!("The mod could not be copied to the addons folder: {}.", io_reason(&e)))?;
        Ok(out)
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        for (part, _) in &self.files {
            let _ = fs::remove_file(part);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Journal {
    phase: u8,
    /// Old path, temporary path, new path.
    steps: Vec<(PathBuf, PathBuf, PathBuf)>,
}

pub struct Library {
    pub game_dir: PathBuf,
    pub mods: Vec<Mod>,
    root: PathBuf,
    indexes: HashMap<String, Option<Arc<VpkIndex>>>,
}

impl Library {
    pub fn open(game_dir: &Path) -> Self {
        let mut lib = Self { game_dir: game_dir.into(), mods: Vec::new(), root: data_dir(), indexes: HashMap::new() };
        lib.load();
        lib
    }

    pub fn addons(&self) -> PathBuf {
        addons_dir(&self.game_dir)
    }

    fn db(&self) -> PathBuf {
        self.root.join("library.json")
    }

    fn journal(&self) -> PathBuf {
        self.root.join("moves.json")
    }

    fn load(&mut self) {
        for path in [self.db(), self.db().with_extension("bak")] {
            let Ok(raw) = fs::read(&path) else { continue };
            match serde_json::from_slice::<Saved>(&raw) {
                Ok(saved) => {
                    self.mods = saved.mods;
                    tidy(&mut self.mods);
                    return;
                }
                Err(e) => {
                    log::error!("{}: {e}", path.display());
                    // Keep the damaged file, so that nothing is lost.
                    let _ = fs::copy(&path, self.root.join(format!("library-damaged-{}.json", now())));
                }
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        // Only a readable list may become the backup.
        if let Some(old) = fs::read(self.db()).ok().filter(|raw| serde_json::from_slice::<Saved>(raw).is_ok()) {
            let _ = write_atomic(&self.db().with_extension("bak"), &old, None);
        }
        let saved = Saved { version: 3, mods: self.mods.clone() };
        write_json(&self.db(), &saved).map_err(|e| err!("The list of mods could not be saved: {}.", io_reason(&e)))
    }

    fn at(&self, id: &str) -> Result<usize> {
        self.mods.iter().position(|m| m.id == id).ok_or_else(|| err!("This mod is no longer in the list."))
    }

    pub fn get(&self, id: &str) -> Result<&Mod> {
        self.at(id).map(|i| &self.mods[i])
    }

    // Compare the list with the folder

    /// Match the list to the files on disk. Returns true if the list changed.
    pub fn scan(&mut self) -> Result<bool> {
        self.undo_moves();
        let addons = self.addons();
        let before = self.mods.clone();
        let key = |p: &Path| p.strip_prefix(&addons).unwrap_or(p).to_string_lossy().to_lowercase();
        let mut found: Vec<PathBuf> = vpk_files(&addons);
        found.extend(vpk_files(&addons.join("disabled")));
        let mut on_disk: HashMap<String, VpkSet> = group_vpks(&found, &addons).into_iter().map(|s| (key(&s.main), s)).collect();

        let mut lost = Vec::new();
        for (m, md) in self.mods.iter_mut().enumerate() {
            for (p, pak) in md.paks.iter_mut().enumerate() {
                let k = key(&pak.main_file(&addons));
                if on_disk.get(&k).is_some_and(|s| pak.matches(s)) {
                    if let Some(set) = on_disk.remove(&k) {
                        pak.parts = set.parts.keys().cloned().collect();
                        pak.missing = false;
                    }
                } else {
                    lost.push((m, p));
                }
            }
        }
        // A file may have been renamed by hand. Look for the same content.
        for (m, p) in lost {
            let pak = &self.mods[m].paks[p];
            let hit = on_disk
                .iter()
                .find(|(_, s)| !pak.sha256.is_empty() && s.size() == pak.size && sha256(&s.main).ok().as_ref() == Some(&pak.sha256))
                .map(|(k, _)| k.clone());
            match hit.and_then(|k| on_disk.remove(&k)) {
                Some(set) => {
                    let md = &mut self.mods[m];
                    md.paks[p].point_to(&set, &addons);
                    // Moved by hand into or out of the folder of the game.
                    let on = md.paks[p].slot().is_some();
                    if md.paks.len() > 1 {
                        md.paks[p].off = !on;
                    }
                    md.enabled = on || md.paks.len() > 1 && md.enabled;
                }
                None => self.mods[m].paks[p].missing = true,
            }
        }
        // Anything left was put here by hand or by another tool.
        let mut new: Vec<Mod> = Vec::new();
        for set in on_disk.into_values() {
            let name = set.main.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let Ok(sum) = sha256(&set.main) else { continue };
            let mut pak = Pak { name: name.clone(), size: set.size(), sha256: sum, ..Pak::default() };
            pak.point_to(&set, &addons);
            let stem = name.strip_suffix(".vpk").unwrap_or(&name);
            new.push(Mod {
                id: new_id(),
                name: stem.strip_suffix("_dir").unwrap_or(stem).to_owned(),
                enabled: pak.slot().is_some(),
                installed_at: pak.mtime / 1_000_000_000,
                paks: vec![pak],
                ..Mod::default()
            });
        }
        new.sort_by_key(|m| (m.paks[0].slot().unwrap_or(1000), m.name.clone()));
        for md in new {
            let slot = md.paks[0].slot().unwrap_or(1000);
            let at = self.mods.iter().position(|m| m.parent.is_empty() && m.slots().min().is_some_and(|s| s > slot)).unwrap_or(self.mods.len());
            self.mods.insert(at, md);
        }
        tidy(&mut self.mods);
        let changed = self.mods != before;
        if changed {
            self.save()?;
        }
        Ok(changed)
    }

    // Move files

    /// Rename files so that they match the list: order and on/off.
    pub fn apply(&mut self) -> Result<()> {
        let addons = self.addons();
        tidy(&mut self.mods);
        let mut slot = 0;
        let mut plan: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut mods = self.mods.clone();
        for at in load_order(&self.mods) {
            let on = is_on(&self.mods, &self.mods[at]);
            let md = &mut mods[at];
            for (i, pak) in md.paks.iter_mut().enumerate().filter(|(_, p)| !p.missing) {
                let stem = if on && !pak.off {
                    slot += 1;
                    format!("pak{slot:02}")
                } else if pak.stem.starts_with("disabled/") {
                    continue;
                } else {
                    format!("disabled/{}-{}-{}", slug(&md.name), md.id.get(..6).unwrap_or(&md.id), i + 1)
                };
                if stem != pak.stem || pak.single {
                    for (path, tail) in pak.files(&addons) {
                        let tail = if tail.is_empty() { "_dir" } else { &tail };
                        plan.push((path, addons.join(format!("{stem}{tail}.vpk"))));
                    }
                    pak.stem = stem;
                    pak.single = false;
                }
            }
        }
        if slot > MAX_PAKS {
            return Err(too_many());
        }
        self.move_files(plan)?;
        self.mods = mods;
        let saved = self.save();
        if saved.is_ok() {
            let _ = fs::remove_file(self.journal());
        }
        saved
    }

    fn move_files(&mut self, plan: Vec<(PathBuf, PathBuf)>) -> Result<()> {
        if plan.is_empty() {
            return Ok(());
        }
        let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let sources: HashSet<&PathBuf> = plan.iter().map(|(a, _)| a).collect();
        for (a, b) in &plan {
            if !a.is_file() {
                return Err(err!("{} is missing from the addons folder.", name(a)));
            }
            if b.exists() && !sources.contains(b) {
                return Err(err!("{} is already in the addons folder. Reload the list, then try again.", name(b)));
            }
        }
        let token = &new_id()[..8];
        let steps: Vec<_> = plan.into_iter().enumerate().map(|(i, (a, b))| (a.clone(), a.with_file_name(format!(".deadbolt-{token}-{i}")), b)).collect();
        // If the app stops in the middle, the next start uses the journal to undo the moves.
        let mut journal = Journal { phase: 1, steps };
        let work = |journal: &mut Journal, path: &Path| -> std::io::Result<()> {
            for (_, _, b) in &journal.steps {
                fs::create_dir_all(b.parent().unwrap_or(b))?;
            }
            write_json(path, journal)?;
            for (a, t, _) in &journal.steps {
                fs::rename(a, t)?;
            }
            journal.phase = 2;
            write_json(path, journal)?;
            for (_, t, b) in &journal.steps {
                fs::rename(t, b)?;
            }
            Ok(())
        };
        work(&mut journal, &self.journal()).map_err(|e| {
            self.undo_moves();
            err!("The mod files could not be renamed: {}.", io_reason(&e))
        })
    }

    /// Undo a move that was interrupted. The saved list still has the old names.
    fn undo_moves(&mut self) {
        let path = self.journal();
        let Ok(raw) = fs::read(&path) else { return };
        if let Ok(mut journal) = serde_json::from_slice::<Journal>(&raw) {
            if journal.phase == 2 {
                for (_, t, b) in &journal.steps {
                    if !t.exists() && b.exists() {
                        let _ = fs::rename(b, t);
                    }
                }
                journal.phase = 1;
                let _ = write_json(&path, &journal);
            }
            for (a, t, _) in &journal.steps {
                if t.exists() && !a.exists() {
                    let _ = fs::rename(t, a);
                }
            }
        }
        let _ = fs::remove_file(&path);
    }

    // Actions

    /// Fails if the new files do not fit in the 99 names that the game loads.
    pub fn check_room(&self, new: usize, to: &Place) -> Result<()> {
        if let Place::Replace(id) | Place::Under(id) = to
            && !is_on(&self.mods, self.get(id)?)
        {
            return Ok(());
        }
        let used: usize = self.mods.iter().filter(|m| is_on(&self.mods, m) && *to != Place::Replace(m.id.clone())).map(|m| m.active().count()).sum();
        if used + new > MAX_PAKS { Err(too_many()) } else { Ok(()) }
    }

    /// Put copied files in the list. A mod that is replaced keeps its place and its add-ons.
    /// Returns the id, and the other options that this turned off.
    pub fn add(&mut self, card: &ModCard, file: &ModFile, mut staged: Staged, thumb: Option<&[u8]>, to: &Place) -> Result<(String, Vec<String>)> {
        self.check_room(staged.paks.len(), to)?;
        let failed = |e: std::io::Error| err!("The mod could not be copied to the addons folder: {}.", io_reason(&e));
        for (part, target) in &staged.files {
            fs::rename(part, target).map_err(failed)?;
        }
        let mut paks = std::mem::take(&mut staged.paks);
        let (at, old) = match to {
            Place::Replace(id) => {
                let at = self.at(id)?;
                for pak in &mut paks {
                    pak.off = self.mods[at].paks.iter().any(|o| o.off && o.name.eq_ignore_ascii_case(&pak.name));
                }
                (at, std::mem::replace(&mut self.mods[at].paks, paks))
            }
            Place::End | Place::Under(_) => {
                let mut md = Mod { id: new_id(), enabled: true, installed_at: now(), paks, ..Mod::default() };
                let mut at = self.mods.len();
                if let Place::Under(id) = to {
                    let main = self.get(id)?;
                    md.parent = if main.parent.is_empty() { main.id.clone() } else { main.parent.clone() };
                    // The newest add-on goes to the top of the group, so that it wins.
                    at = self.at(&md.parent)? + 1;
                }
                self.mods.insert(at, md);
                (at, Vec::new())
            }
        };
        let md = &mut self.mods[at];
        md.updated_at = now();
        md.set_metadata(card, Some(file));
        let id = md.id.clone();
        self.save_thumb(at, thumb);
        self.save()?;
        self.delete_files(&old);
        let names = self.turn_off_rivals(at);
        self.apply()?;
        Ok((id, names))
    }

    fn save_thumb(&mut self, at: usize, data: Option<&[u8]>) {
        if let Some(data) = data {
            let name = format!("{}.img", self.mods[at].id);
            if write_atomic(&self.root.join("thumbnails").join(&name), data, None).is_ok() {
                self.mods[at].thumb = name;
            }
        }
    }

    pub fn set_thumb(&mut self, id: &str, raw: &[u8]) -> Result<()> {
        let at = self.at(id)?;
        self.save_thumb(at, Some(raw));
        self.save()
    }

    /// Put the mods of an imported list first, in its order, and turn each one on or off.
    pub fn arrange(&mut self, list: &[Placed], others_off: bool) -> Result<()> {
        let before = self.mods.clone();
        let at = |m: &Mod| list.iter().position(|p| p.id == m.id);
        self.mods.sort_by_key(|m| at(m).unwrap_or(usize::MAX));
        for i in 0..self.mods.len() {
            let Some(p) = at(&self.mods[i]) else {
                // An add-on of a listed mod follows its main mod.
                self.mods[i].enabled &= !others_off;
                continue;
            };
            let md = &mut self.mods[i];
            md.enabled = list[p].on;
            if let Some(parent) = &list[p].parent {
                md.parent.clone_from(parent);
            }
            if list[p].off.len() == md.paks.len() {
                md.paks.iter_mut().zip(&list[p].off).for_each(|(pak, off)| pak.off = *off);
            }
        }
        tidy(&mut self.mods);
        // Two options of one page cannot be on together. The one from the list stays.
        for at in 0..self.mods.len() {
            self.turn_off_rivals(at);
        }
        self.apply().inspect_err(|_| self.mods = before)
    }

    /// Save new details. The user can do this as often as they want.
    pub fn edit(&mut self, id: &str, edit: &Edit) -> Result<()> {
        let at = self.at(id)?;
        let md = &mut self.mods[at];
        let old_name = md.name.clone();
        let mut known = if md.own_name { String::new() } else { old_name };
        if matches!(edit.page, PageEdit::Remove | PageEdit::Set(_, None)) {
            if md.file_id > 0 {
                md.file_name.clear();
            }
            (md.file_id, md.file_added) = (0, 0);
            md.file_description.clear();
            md.md5.clear();
        }
        match &edit.page {
            PageEdit::Keep => {}
            PageEdit::Remove => {
                md.mod_id = 0;
                md.mature = false;
                for s in [&mut md.model, &mut md.url, &mut md.author_url, &mut md.category, &mut md.subcategory, &mut md.thumb] {
                    s.clear();
                }
            }
            PageEdit::Set(card, file) => {
                md.set_metadata(card, file.as_ref());
                known.clone_from(&card.name);
            }
        }
        if !edit.name.trim().is_empty() {
            edit.name.trim().clone_into(&mut md.name);
        }
        md.own_name = md.mod_id > 0 && md.name != known;
        edit.author.trim().clone_into(&mut md.author);
        edit.version.trim().clone_into(&mut md.version);
        self.save_thumb(at, edit.thumb.as_deref());
        self.save()
    }

    fn delete_files(&self, paks: &[Pak]) {
        for pak in paks.iter().filter(|p| !p.missing) {
            for (path, _) in pak.files(&self.addons()) {
                if let Err(e) = fs::remove_file(&path) {
                    log::warn!("{}: {e}", path.display());
                }
            }
        }
    }

    /// Delete mods. Their add-ons go too, or they become normal mods.
    pub fn remove(&mut self, ids: &[String], add_ons: bool) -> Result<()> {
        let gone = |m: &Mod| ids.contains(&m.id) || add_ons && ids.contains(&m.parent);
        let (gone, rest): (Vec<Mod>, Vec<Mod>) = std::mem::take(&mut self.mods).into_iter().partition(gone);
        self.mods = rest;
        for md in &gone {
            self.delete_files(&md.paks);
            if let Some(thumb) = thumb_path(md) {
                let _ = fs::remove_file(thumb);
            }
        }
        tidy(&mut self.mods);
        self.save()?;
        self.apply()
    }

    /// Change the list, then rename the files. If that fails, the old list comes back.
    fn change<T>(&mut self, work: impl FnOnce(&mut Self) -> Result<T>) -> Result<T> {
        let before = self.mods.clone();
        work(self).and_then(|out| self.apply().map(|()| out)).inspect_err(|_| self.mods = before)
    }

    /// Turn mods on or off. Returns the other options that this turned off.
    pub fn set_enabled(&mut self, ids: &[String], on: bool) -> Result<Vec<String>> {
        self.change(|l| {
            let places = ids.iter().map(|id| l.at(id)).collect::<Result<Vec<_>>>()?;
            for at in &places {
                l.mods[*at].enabled = on;
            }
            // If two options are turned on together, the higher one stays on.
            Ok((0..l.mods.len()).filter(|at| on && places.contains(at)).flat_map(|at| l.turn_off_rivals(at)).collect())
        })
    }

    /// Turn one file of a mod on or off.
    pub fn set_file_on(&mut self, id: &str, file: usize, on: bool) -> Result<()> {
        self.change(|l| {
            let at = l.at(id)?;
            let md = &mut l.mods[at];
            if let Some(pak) = md.paks.get_mut(file) {
                pak.off = !on;
            }
            Ok(())
        })
    }

    pub fn move_to(&mut self, ids: &[String], parent: &str, before: Option<&str>) -> Result<()> {
        self.change(|l| {
            place(&mut l.mods, ids, parent, before);
            Ok(())
        })
    }

    pub fn set_folded(&mut self, id: &str, folded: bool) -> Result<()> {
        let at = self.at(id)?;
        self.mods[at].folded = folded;
        self.save()
    }

    fn turn_off_rivals(&mut self, at: usize) -> Vec<String> {
        let off = self.rivals(at);
        off.into_iter()
            .map(|i| {
                self.mods[i].enabled = false;
                self.mods[i].option().to_owned()
            })
            .collect()
    }

    /// Other options from the same page that are on and change mostly the same files.
    /// Only one color of a skin can show, so these cannot be on together.
    /// A small file that changes a part of a large one is not an option but an extra.
    fn rivals(&mut self, at: usize) -> Vec<usize> {
        let me = &self.mods[at];
        let Some(page) = me.page().filter(|_| me.enabled && me.parent.is_empty()) else { return Vec::new() };
        let mine = self.game_files(at);
        let others: Vec<usize> = (0..self.mods.len())
            .filter(|i| {
                let m = &self.mods[*i];
                *i != at && m.enabled && m.parent.is_empty() && m.page() == Some(page)
            })
            .collect();
        others
            .into_iter()
            .filter(|i| {
                let theirs = self.game_files(*i);
                let both = mine.intersection(&theirs).count();
                both > 0 && both * 2 >= mine.len().max(theirs.len())
            })
            .collect()
    }

    fn game_files(&mut self, at: usize) -> HashSet<Box<str>> {
        self.contents(at).iter().flat_map(|i| i.game_files().map(Into::into).collect::<Vec<Box<str>>>()).collect()
    }

    // Contents

    fn contents(&mut self, at: usize) -> Vec<Arc<VpkIndex>> {
        let paks: Vec<Pak> = self.mods[at].active().cloned().collect();
        paks.iter().filter_map(|p| self.index(p)).collect()
    }

    pub fn index(&mut self, pak: &Pak) -> Option<Arc<VpkIndex>> {
        let path = pak.main_file(&self.addons());
        self.indexes.entry(pak.sha256.clone()).or_insert_with(|| read_index(&path).ok().map(Arc::new)).clone()
    }

    /// For each mod that is on: the mods that win over it, with the file count.
    /// Add-ons always win over their main mod, so those are not in the answer.
    pub fn overlaps(&mut self) -> HashMap<String, Vec<(String, usize)>> {
        let known: HashSet<String> = self.mods.iter().flat_map(|m| &m.paks).map(|p| p.sha256.clone()).collect();
        self.indexes.retain(|k, _| known.contains(k));
        let mut owners: HashMap<Box<str>, Vec<usize>> = HashMap::new();
        let mut out = HashMap::new();
        for at in load_order(&self.mods).into_iter().filter(|i| is_on(&self.mods, &self.mods[*i])).collect::<Vec<_>>() {
            let mut hits: HashMap<usize, usize> = HashMap::new();
            for index in self.contents(at) {
                for f in index.game_files() {
                    let list = owners.entry(f.into()).or_default();
                    if list.last() != Some(&at) {
                        for o in list.iter() {
                            *hits.entry(*o).or_default() += 1;
                        }
                        list.push(at);
                    }
                }
            }
            hits.retain(|o, _| self.mods[*o].parent != self.mods[at].id);
            if !hits.is_empty() {
                let mut hits: Vec<_> = hits.into_iter().collect();
                hits.sort_by_key(|(i, n)| (std::cmp::Reverse(*n), *i));
                out.insert(self.mods[at].id.clone(), hits.into_iter().map(|(i, n)| (self.mods[i].id.clone(), n)).collect());
            }
        }
        out
    }

    /// Remove what an interrupted install left behind. Call it only at the start.
    pub fn clear_partial_copies(&self) {
        for e in fs::read_dir(self.addons().join("disabled")).into_iter().flatten().flatten() {
            if e.path().extension().is_some_and(|x| x == "part") {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

fn too_many() -> crate::Error {
    err!("Deadlock loads at most {MAX_PAKS} mod files. Turn off a mod first.")
}

pub fn thumb_path(md: &Mod) -> Option<PathBuf> {
    // Only a plain file name is safe here.
    let name = Path::new(&md.thumb).file_name().filter(|n| *n == md.thumb.as_str())?;
    Some(data_dir().join("thumbnails").join(name)).filter(|p| p.is_file())
}
