//! What the app does, without any interface code. All of it can run on any thread.

use crate::archive::{VpkSet, default_choice, extract_vpks};
use crate::config::{Settings, backup_dir, cache_dir};
use crate::gamebanana::{GameBanana, ModCard, ModFile, Model, PageId, Stop, find_update, same_variant};
use crate::gameinfo::{self, Outcome};
use crate::index::Store;
use crate::library::{self, Library, Mod, Place, Staged};
use crate::vpk::describe;
use crate::{Result, err, io_reason, steam};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Lock, also after a panic on another thread. The data is checked against the disk anyway.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A folder that is deleted when nothing uses it any more.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new() -> Result<Self> {
        let path = cache_dir().join("work").join(uuid::Uuid::new_v4().simple().to_string());
        fs::create_dir_all(&path).map_err(|e| err!("The download folder could not be made: {}.", io_reason(&e)))?;
        Ok(Self(path))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A download that is unpacked and ready to install.
pub struct Package {
    pub card: ModCard,
    pub file: ModFile,
    pub sets: Vec<VpkSet>,
    pub thumb: Option<Vec<u8>>,
    _folder: WorkDir,
}

impl Package {
    /// Which VPK files to install. None means that the user must choose.
    pub fn known_choice(&self, previous: Option<&Mod>) -> Option<Vec<usize>> {
        if self.sets.len() == 1 {
            return Some(vec![0]);
        }
        let previous = previous?;
        // The full path first: options often have the same file name in different folders.
        let full = |s: &str| s.to_lowercase();
        let base = |s: &str| s.rsplit('/').next().unwrap_or(s).to_lowercase();
        [&full as &dyn Fn(&str) -> String, &base].into_iter().find_map(|key| {
            let mut had: Vec<String> = previous.paks.iter().map(|p| key(&p.name)).collect();
            let hits: Vec<usize> = (0..self.sets.len()).filter(|i| had.contains(&key(&self.sets[*i].name))).collect();
            let mut found: Vec<String> = hits.iter().map(|i| key(&self.sets[*i].name)).collect();
            had.sort();
            found.sort();
            (had == found).then_some(hits)
        })
    }

    pub fn suggestion(&self) -> Vec<usize> {
        default_choice(&self.sets)
    }
}

#[derive(Debug, Clone)]
pub struct Update {
    pub mod_id: String,
    pub options: Vec<ModFile>,
    /// None if the user must choose.
    pub pick: Option<ModFile>,
}

#[derive(Debug, Clone, Default)]
pub struct UpdateReport {
    pub updates: Vec<Update>,
    pub failed: Vec<(String, String)>,
    pub checked: usize,
}

/// What the interface draws. It is a copy, so drawing never waits for the disk.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub game_dir: Option<PathBuf>,
    pub mods: Vec<Mod>,
    /// For each VPK checksum: the number of files, and what they change.
    pub about: HashMap<String, (usize, String)>,
}

impl Snapshot {
    pub fn find(&self, id: &str) -> Option<&Mod> {
        self.mods.iter().find(|m| m.id == id)
    }

    /// Is the mod on, and its main mod too?
    pub fn is_on(&self, m: &Mod) -> bool {
        library::is_on(&self.mods, m)
    }

    pub fn add_ons(&self, id: &str) -> impl Iterator<Item = &Mod> {
        self.mods.iter().filter(move |m| !id.is_empty() && m.parent == id)
    }

    /// The short name: an add-on from the page of its main mod has the same name, so use its note.
    pub fn label<'a>(&'a self, m: &'a Mod) -> &'a str {
        let same = self.find(&m.parent).is_some_and(|main| main.page().is_some() && main.page() == m.page() && main.name == m.name);
        if same && !m.option().is_empty() { m.option() } else { &m.name }
    }

    /// A name for one mod, or the number of mods.
    pub fn name_all(&self, ids: &[String]) -> String {
        match ids {
            [id] => self.find(id).map_or_else(String::new, |m| self.label(m).to_owned()),
            _ => format!("{} mods", ids.len()),
        }
    }

    /// How many options of the same page are installed.
    pub fn by_page_of(&self, m: &Mod) -> usize {
        m.page().map_or(0, |p| self.by_page(p).count())
    }

    pub fn by_page(&self, page: PageId) -> impl Iterator<Item = &Mod> {
        self.mods.iter().filter(move |m| m.page() == Some(page))
    }
}

pub struct Installed {
    pub name: String,
    /// Other options of the same page that were turned off.
    pub turned_off: Vec<String>,
}

pub struct Core {
    pub gb: GameBanana,
    pub index: Store,
    settings: Mutex<Settings>,
    library: Mutex<Option<Library>>,
    about: Mutex<HashMap<String, (usize, String)>>,
}

impl Core {
    pub fn new() -> Result<Self> {
        let settings = Settings::load();
        let game = Some(settings.game_dir.clone()).filter(|p| steam::is_game_dir(p)).or_else(steam::find_game);
        let core = Self {
            gb: GameBanana::new()?,
            index: Store::default(),
            settings: Mutex::new(settings),
            library: Mutex::default(),
            about: Mutex::default(),
        };
        if let Some(game) = game {
            core.set_game(&game);
        }
        Ok(core)
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        let mut s = lock(&self.settings);
        let old = s.clone();
        change(&mut s);
        if *s != old {
            s.save();
        }
    }

    pub fn game_dir(&self) -> Option<PathBuf> {
        lock(&self.library).as_ref().map(|l| l.game_dir.clone())
    }

    pub fn set_game(&self, path: &Path) {
        *lock(&self.library) = Some(Library::open(path));
        self.change_settings(|s| s.game_dir = path.into());
    }

    /// Use the library. The work must not download or copy large files.
    pub fn with_library<T>(&self, work: impl FnOnce(&mut Library) -> Result<T>) -> Result<T> {
        match lock(&self.library).as_mut() {
            Some(lib) => work(lib),
            None => Err(err!("Choose the Deadlock folder first.")),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut about = lock(&self.about);
        let mut guard = lock(&self.library);
        let Some(lib) = guard.as_mut() else { return Snapshot::default() };
        let mods = lib.mods.clone();
        let mut used = HashMap::new();
        for pak in mods.iter().flat_map(|m| &m.paks).filter(|p| !p.missing) {
            let known = about.remove(&pak.sha256).or_else(|| lib.index(pak).map(|i| (i.files.len(), describe(&i))));
            if let Some(known) = known {
                used.insert(pak.sha256.clone(), known);
            }
        }
        about.clone_from(&used);
        Snapshot { game_dir: Some(lib.game_dir.clone()), mods, about: used }
    }

    // gameinfo.gi

    pub fn gameinfo_path(&self) -> Result<PathBuf> {
        self.game_dir().map(|d| d.join("gameinfo.gi")).ok_or_else(|| err!("The Deadlock folder was not found. Choose it in Settings."))
    }

    pub fn gameinfo_ok(&self) -> Result<bool> {
        gameinfo::check_file(&self.gameinfo_path()?, self.settings().mods_on)
    }

    /// Put the right lines in the right place. Does nothing if they are there.
    pub fn repair_gameinfo(&self) -> Result<Outcome> {
        gameinfo::update_file(&self.gameinfo_path()?, &backup_dir(), self.settings().mods_on)
    }

    /// Turn mods on or off in gameinfo.gi. "On" always writes the seven lines.
    pub fn set_mods_on(&self, on: bool) -> Result<Outcome> {
        let outcome = gameinfo::update_file(&self.gameinfo_path()?, &backup_dir(), on)?;
        self.change_settings(|s| s.mods_on = on);
        Ok(outcome)
    }

    // Install

    /// Remove what an interrupted install left behind. Call it only at the start.
    pub fn clear_leftovers(&self) {
        let _ = fs::remove_dir_all(cache_dir().join("work"));
        let _ = self.with_library(|l| {
            l.clear_partial_copies();
            Ok(())
        });
    }

    pub fn fetch(&self, card: ModCard, file: ModFile, progress: &dyn Fn(u64, u64), cancelled: &AtomicBool) -> std::result::Result<Package, Stop> {
        let folder = WorkDir::new()?;
        if let Ok(disk) = rustix::fs::statvfs(&folder.0) {
            let free = disk.f_bavail.saturating_mul(disk.f_frsize);
            // The archive and its files are on the disk at the same time.
            if free < file.size.saturating_mul(3).saturating_add(100 << 20) {
                return Err(err!("There is not enough free disk space to download this mod.").into());
            }
        }
        let archive = folder.0.join("download");
        self.gb.download(&file, &archive, progress, cancelled)?;
        let sets = extract_vpks(&archive, &file.name, &folder.0)?;
        let _ = fs::remove_file(&archive);
        let thumb = Some(&card.thumb).filter(|t| !t.is_empty()).and_then(|t| self.gb.image(t).ok());
        if cancelled.load(Ordering::Relaxed) {
            return Err(Stop::Cancelled);
        }
        Ok(Package { card, file, sets, thumb, _folder: folder })
    }

    pub fn open_local(&self, path: &Path) -> Result<Package> {
        let folder = WorkDir::new()?;
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let sets = extract_vpks(path, &name, &folder.0)?;
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        Ok(Package { card: local_card(stem.strip_suffix("_dir").unwrap_or(&stem)), file: local_file(&name, path), sets, thumb: None, _folder: folder })
    }

    /// Install the chosen VPK files, then make sure that gameinfo.gi loads them.
    pub fn install(&self, package: &Package, chosen: &[usize], to: &Place) -> Result<Installed> {
        let game = self.game_dir().ok_or_else(|| err!("Choose the Deadlock folder first."))?;
        let sets: Vec<&VpkSet> = chosen.iter().filter_map(|i| package.sets.get(*i)).collect();
        if sets.is_empty() {
            return Err(err!("Choose at least one file to install."));
        }
        self.with_library(|l| l.check_room(sets.len(), to))?;
        let staged = Staged::copy(&game, &package.card.name, &sets)?;
        let (_, turned_off) = self.with_library(|l| l.add(&package.card, &package.file, staged, package.thumb.as_deref(), to))?;
        self.repair_gameinfo()?;
        Ok(Installed { name: package.card.name.clone(), turned_off })
    }

    /// Get the pictures that are not here, for example because the network failed during the install.
    pub fn fill_thumbnails(&self) -> bool {
        let mut found = false;
        for m in self.snapshot().mods.iter().filter(|m| m.model == Model::Mod.name() && crate::library::thumb_path(m).is_none()) {
            let Some(Ok(page)) = m.page().map(|p| self.gb.page(p)) else { continue };
            if let Ok(raw) = self.gb.image(&page.card.thumb) {
                found |= self.with_library(|l| l.set_thumb(&m.id, &raw)).is_ok();
            }
        }
        found
    }

    // Update

    pub fn find_updates(&self, progress: &(dyn Fn(usize, usize) + Sync)) -> UpdateReport {
        let mods: Vec<Mod> = self.snapshot().mods.into_iter().filter(|m| m.page().is_some() && m.file_id > 0).collect();
        let report = Mutex::new(UpdateReport { checked: mods.len(), ..UpdateReport::default() });
        let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..mods.len().min(4) {
                scope.spawn(|| {
                    while let Some(m) = mods.get(next.fetch_add(1, Ordering::Relaxed)) {
                        match m.page().map(|p| self.gb.files(p)) {
                            Some(Ok(files)) => {
                                let (options, replaced) = find_update(&files, m.file_id, m.file_added, &m.version);
                                if !options.is_empty() {
                                    let pick = same_variant(&options, replaced, &m.file_name, &m.file_description);
                                    lock(&report).updates.push(Update { mod_id: m.id.clone(), options, pick });
                                }
                            }
                            Some(Err(e)) => lock(&report).failed.push((m.name.clone(), e.0)),
                            None => {}
                        }
                        progress(done.fetch_add(1, Ordering::Relaxed) + 1, mods.len());
                    }
                });
            }
        });
        report.into_inner().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Which file of a page is this? Authors pack a mod and then upload it, so the time of the
/// VPK is a little before the time of the upload. None if that does not give one clear answer.
pub fn guess_file(m: &Mod, files: &[ModFile]) -> Option<u64> {
    let known = files.iter().find(|f| f.id == m.file_id || (!m.file_name.is_empty() && f.name.eq_ignore_ascii_case(&m.file_name)));
    if let Some(f) = known {
        return Some(f.id);
    }
    let made = m.paks.iter().map(|p| p.mtime / 1_000_000_000).max()?;
    let mut near: Vec<(i64, u64)> = files.iter().map(|f| (f.added - made, f.id)).filter(|n| (0..2 * 86_400).contains(&n.0)).collect();
    near.sort_unstable();
    match near[..] {
        [one] => Some(one.1),
        [one, two, ..] if two.0 - one.0 > 6 * 3600 => Some(one.1),
        _ => None,
    }
}

/// Details of an installed mod, in the form that an update needs.
pub fn card_of(m: &Mod) -> ModCard {
    ModCard {
        page: m.page().unwrap_or(PageId { model: Model::Mod, id: 0 }),
        name: m.name.clone(),
        author: m.author.clone(),
        author_url: m.author_url.clone(),
        category: m.category.clone(),
        subcategory: m.subcategory.clone(),
        version: m.version.clone(),
        likes: 0,
        views: 0,
        posts: 0,
        added: 0,
        updated: 0,
        mature: m.mature,
        thumb: String::new(),
        has_files: true,
    }
}

fn local_card(name: &str) -> ModCard {
    ModCard { name: name.to_owned(), ..card_of(&Mod::default()) }
}

fn local_file(name: &str, path: &Path) -> ModFile {
    ModFile {
        id: 0,
        name: name.to_owned(),
        size: fs::metadata(path).map_or(0, |m| m.len()),
        added: 0,
        downloads: 0,
        md5: String::new(),
        version: String::new(),
        description: String::new(),
        url: String::new(),
        clean: true,
        archived: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Pak;

    #[test]
    fn the_time_of_a_file_gives_a_good_guess() {
        let file = |id, name: &str, added| ModFile { id, added, ..local_file(name, Path::new("/none")) };
        let hour = 3600;
        let files = [file(1, "base.zip", 100 * hour), file(2, "gun.zip", 160 * hour), file(3, "red.zip", 160 * hour + 60)];
        let packed = |hours: i64| Mod { paks: vec![Pak { mtime: hours * hour * 1_000_000_000, ..Pak::default() }], ..Mod::default() };
        assert_eq!(guess_file(&packed(99), &files), Some(1));
        assert_eq!(guess_file(&packed(159), &files), None); // two files at the same time
        assert_eq!(guess_file(&packed(300), &files), None); // copied later, so the time says nothing
        assert_eq!(guess_file(&Mod { file_name: "GUN.zip".into(), ..packed(300) }, &files), Some(2));
        assert_eq!(guess_file(&Mod { file_id: 3, ..packed(99) }, &files), Some(3));
    }
}
