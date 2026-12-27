//! A copy of the GameBanana list on this computer. With it, a search is instant,
//! and it can put the mods first that are popular and recent.

use crate::config::{cache_dir, write_atomic};
use crate::gamebanana::{GameBanana, ModCard, Model, Order};
use crate::service::lock;
use crate::{Result, err};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;
/// Change this number when the form of the file changes. The app then makes a new file.
const FORMAT: u32 = 1;
/// The likes and views of all mods are read again after this time.
const ALL_AGAIN: i64 = 14 * DAY;
/// The likes and views of recent mods change fast, so they are read again each day.
const RECENT: i64 = 30 * DAY;
/// So many of the newest mods are enough for a first list.
const ENOUGH: usize = 500;
/// The first pages come without a pause. After them, the app leaves time for other visitors of the site.
const FAST_PAGES: u64 = 10;
const PAUSE: Duration = Duration::from_millis(200);

/// How popular and how recent a mod is, in one number.
///
/// Likes count most, because a view is only a click. The number becomes smaller with the age.
/// An update makes a mod recent again, but a new mod still comes before an old one with the same numbers.
pub fn hot(card: &ModCard, now: i64) -> f64 {
    let days = |at: i64| (now - at).max(0) as f64 / DAY as f64;
    let popular = 1.0 + card.likes as f64 + card.views as f64 / 200.0;
    let age = 0.8 * days(card.updated) + 0.2 * days(card.added);
    popular / (age + 7.0).powf(1.2)
}

/// Small letters and digits, with one space around each word.
fn plain(text: &str) -> String {
    let mut out = String::from(" ");
    for c in text.chars().filter(|c| !matches!(c, '\'' | '’' | '`')) {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

/// What the user wants to see.
#[derive(Debug, Clone)]
pub struct Ask {
    pub text: String,
    /// The name of a category, or nothing for all.
    pub category: String,
    pub hero: String,
    pub order: Order,
}

struct Row {
    card: Arc<ModCard>,
    /// When the app started the walk that saw this mod last.
    seen: i64,
    name: String,
    place: String,
    author: String,
}

impl Row {
    fn new(card: ModCard, seen: i64) -> Self {
        let place = plain(&format!("{} {}", card.category, card.subcategory));
        Self { seen, name: plain(&card.name), place, author: plain(&card.author), card: Arc::new(card) }
    }

    /// Does the mod have all words? Gives how good it fits, and whether each word is at the start of a word.
    fn fit(&self, words: &[String], text: &str) -> Option<(bool, f64)> {
        let mut result = (true, if words.len() > 1 && self.name == text { 30.0 } else { 1.0_f64 });
        for word in words {
            if self.name.contains(word) || self.place.contains(word) {
            } else if self.author.contains(word) {
                result.1 *= 0.5;
            } else {
                // One or two letters are inside almost every name.
                let inside = Some(word.trim_start()).filter(|w| w.chars().count() > 2)?;
                [&self.name, &self.author, &self.place].iter().any(|t| t.contains(inside)).then_some(())?;
                result.0 = false;
            }
        }
        Some(result)
    }
}

/// When the app read the list from the site. All times are the start of a walk through the pages.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
struct Times {
    /// All pages. 0 if this never happened.
    all: i64,
    /// The mods of the last 30 days.
    recent: i64,
    /// The mods that were new since the time before.
    new: i64,
    /// A walk through all pages that is not at its end: its start, and the next page.
    open: Option<(i64, u64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Walk {
    start: i64,
    page: u64,
    /// Stop at mods that are older than this.
    until: Option<i64>,
}

#[derive(Deserialize)]
struct Saved {
    format: u32,
    times: Times,
    cards: Vec<(i64, ModCard)>,
}

#[derive(Default)]
pub struct Index {
    rows: Vec<Row>,
    at: HashMap<u64, usize>,
    times: Times,
    /// How many mods the site has.
    total: u64,
}

impl Index {
    /// Does it have all mods?
    pub fn is_complete(&self) -> bool {
        self.times.all > 0
    }

    /// Does it have enough new mods for a first list?
    pub fn has_recent(&self) -> bool {
        self.is_complete() || self.rows.len() >= ENOUGH
    }

    pub fn percent(&self) -> u64 {
        if self.is_complete() { 100 } else { (self.rows.len() as u64 * 100 / self.total.max(1)).min(99) }
    }

    fn put(&mut self, card: ModCard, seen: i64) {
        let row = Row::new(card, seen);
        match self.at.get(&row.card.page.id) {
            Some(i) => self.rows[*i] = row,
            None => {
                self.at.insert(row.card.page.id, self.rows.len());
                self.rows.push(row);
            }
        }
    }

    /// Which pages to read now, if any.
    fn plan(&self, now: i64) -> Option<Walk> {
        // A clock that was wrong gives a time in the future. That is not a fresh list.
        let fresh = |at: i64, age: i64| (0..age).contains(&(now - at));
        if let Some((start, page)) = self.times.open
            && fresh(start, DAY)
        {
            // If the author of a mod removed it, the next mods moved up by one.
            return Some(Walk { start, page: page.saturating_sub(1).max(1), until: None });
        }
        if !fresh(self.times.all, ALL_AGAIN) {
            return Some(Walk { start: now, page: 1, until: None });
        }
        if fresh(self.times.new, 120) {
            return None;
        }
        let until = if fresh(self.times.recent, DAY) { self.times.new - HOUR } else { now - RECENT };
        Some(Walk { start: now, page: 1, until: Some(until) })
    }

    fn finish(&mut self, walk: &Walk) {
        let t = &mut self.times;
        t.new = walk.start;
        if walk.until.is_some_and(|u| u > walk.start - RECENT) {
            return;
        }
        t.recent = walk.start;
        if walk.until.is_some() {
            return;
        }
        (t.all, t.open) = (walk.start, None);
        // Forget the mods that the site no longer has, but never most of the list after a strange answer.
        let seen = self.rows.iter().filter(|r| r.seen >= walk.start).count();
        if seen * 10 >= self.rows.len() * 7 {
            self.rows.retain(|r| r.seen >= walk.start);
            self.at = self.rows.iter().enumerate().map(|(i, r)| (r.card.page.id, i)).collect();
        }
    }

    /// The mods that fit, with the best one first.
    pub fn search(&self, ask: &Ask, now: i64) -> Vec<Arc<ModCard>> {
        let text = plain(&ask.text);
        let words: Vec<String> = text.split_whitespace().map(|w| format!(" {w}")).collect();
        if words.is_empty() && !ask.text.trim().is_empty() {
            return Vec::new(); // only signs, such as "?!"
        }
        let mut hits: Vec<(bool, f64, &Row)> = self
            .rows
            .iter()
            .filter(|r| r.card.has_files)
            .filter(|r| ask.category.is_empty() || r.card.category == ask.category)
            .filter(|r| ask.hero.is_empty() || r.card.subcategory == ask.hero)
            .filter_map(|r| r.fit(&words, &text).map(|(whole, fit)| (whole, fit * hot(&r.card, now), r)))
            .collect();
        hits.sort_by(|(whole_a, hot_a, a), (whole_b, hot_b, b)| {
            let (x, y) = (&a.card, &b.card);
            let order = match ask.order {
                Order::Hot => Ordering::Equal,
                Order::Updated => y.updated.cmp(&x.updated),
                Order::Newest => y.added.cmp(&x.added),
                Order::Liked => y.likes.cmp(&x.likes),
                Order::Viewed | Order::Downloaded => y.views.cmp(&x.views),
                Order::Name => a.name.cmp(&b.name),
            };
            whole_b.cmp(whole_a).then(order).then(hot_b.total_cmp(hot_a)).then(y.page.id.cmp(&x.page.id))
        });
        hits.into_iter().map(|h| h.2.card.clone()).collect()
    }
}

/// The lists of mods and of sounds, in memory and on the disk.
#[derive(Default)]
pub struct Store {
    /// None until the file is read.
    parts: [Mutex<Option<Index>>; 2],
}

impl Store {
    fn path(model: Model) -> PathBuf {
        cache_dir().join("index").join(format!("{}.json", model.name().to_lowercase()))
    }

    /// Look at the list. The answer is None if the app did not read the file yet.
    pub fn with<T>(&self, model: Model, look: impl FnOnce(&Index) -> T) -> Option<T> {
        lock(&self.parts[model as usize]).as_ref().map(look)
    }

    /// Read what is new on the site. Only one thread may do this for each model.
    pub fn refresh(&self, gb: &GameBanana, model: Model, tell: &dyn Fn()) -> Result<()> {
        if self.with(model, |_| ()).is_none() {
            let index = read(model);
            *lock(&self.parts[model as usize]) = Some(index);
            tell();
        }
        let Some(walk) = self.with(model, |i| i.plan(chrono::Utc::now().timestamp())).flatten() else { return Ok(()) };
        let result = self.walk(gb, model, walk, tell);
        self.save(model);
        result
    }

    fn walk(&self, gb: &GameBanana, model: Model, mut walk: Walk, tell: &dyn Fn()) -> Result<()> {
        let mut pages = 0;
        loop {
            let l = gb.newest(model, walk.page)?;
            if l.total == 0 || l.cards.is_empty() && walk.page == 1 {
                return Err(err!("GameBanana returned an empty list."));
            }
            // The page is in order of time. One mod in a wrong place must not end the walk.
            let old = |t: i64| l.cards.iter().filter(|c| c.updated < t).count() * 2 > l.cards.len();
            let done = l.last || walk.until.is_some_and(old);
            walk.page += 1;
            pages += 1;
            if let Some(i) = lock(&self.parts[model as usize]).as_mut() {
                i.total = l.total;
                l.cards.into_iter().for_each(|c| i.put(c, walk.start));
                if done {
                    i.finish(&walk);
                } else if walk.until.is_none() {
                    i.times.open = Some((walk.start, walk.page));
                }
            }
            tell();
            if done {
                return Ok(());
            }
            if pages % 25 == 0 {
                self.save(model);
            }
            if pages >= FAST_PAGES && gb.is_live() {
                std::thread::sleep(PAUSE);
            }
        }
    }

    fn save(&self, model: Model) {
        #[derive(Serialize)]
        struct Out<'a> {
            format: u32,
            times: Times,
            cards: Vec<(i64, &'a ModCard)>,
        }
        // Copy only the pointers, so that a search does not wait for the disk.
        let Some((times, cards)) = self.with(model, |i| (i.times, i.rows.iter().map(|r| (r.seen, r.card.clone())).collect::<Vec<_>>())) else { return };
        let out = Out { format: FORMAT, times, cards: cards.iter().map(|(seen, c)| (*seen, &**c)).collect() };
        let saved = serde_json::to_vec(&out).map_err(std::io::Error::from).and_then(|raw| write_atomic(&Self::path(model), &raw, None));
        if let Err(e) = saved {
            log::warn!("The search list is not saved: {e}");
        }
    }
}

/// A file that is missing, damaged or from another version gives an empty list.
fn read(model: Model) -> Index {
    let saved = std::fs::read(Store::path(model)).ok().and_then(|raw| serde_json::from_slice::<Saved>(&raw).ok()).filter(|s| s.format == FORMAT);
    let mut index = Index::default();
    if let Some(s) = saved {
        index.times = s.times;
        s.cards.into_iter().for_each(|(seen, c)| index.put(c, seen));
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamebanana::PageId;

    const NOW: i64 = 1_798_356_800;

    fn card(id: u64, name: &str, likes: u64, views: u64, added: i64, updated: i64) -> ModCard {
        ModCard {
            page: PageId { model: Model::Mod, id },
            name: name.into(),
            author: format!("author{id}"),
            author_url: String::new(),
            category: "Skins".into(),
            subcategory: "Shiv".into(),
            version: String::new(),
            likes,
            views,
            posts: 0,
            added: NOW - added * DAY,
            updated: NOW - updated * DAY,
            mature: false,
            thumb: String::new(),
            has_files: true,
        }
    }

    fn ask(text: &str, order: Order) -> Ask {
        Ask { text: text.into(), category: String::new(), hero: String::new(), order }
    }

    fn ids(i: &Index, a: &Ask) -> Vec<u64> {
        i.search(a, NOW).iter().map(|c| c.page.id).collect()
    }

    /// Real numbers from the site for the first four.
    fn sample() -> Index {
        let mut i = Index::default();
        for c in [
            card(1, "Rakko Soul Container", 1, 813, 75, 62),
            card(2, "Shiv Refresh (VIOLET UDPATE)", 271, 77_004, 258, 36),
            card(3, "Shiv Resharpened (NEW STYLE)", 80, 12_733, 14, 7),
            card(4, "QOL Lock [INSTANT SAVE/LOAD UPDATE]", 330, 271_701, 326, 4),
            card(5, "Shiv's brand new hat", 0, 20, 0, 0),
            card(6, "Old but loved shiv", 900, 200_000, 700, 690),
            card(7, "Receshiving", 500, 90_000, 5, 5),
        ] {
            i.put(c, 1);
        }
        i
    }

    #[test]
    fn popular_and_recent_first() {
        let i = sample();
        assert_eq!(ids(&i, &ask("", Order::Hot))[..4], [7, 4, 3, 2]);
        // A mod with the letters only inside a word comes last, also when it is popular.
        let mut other = sample();
        other.rows[3].place = " ".into();
        other.rows[6].place = " ".into();
        other.rows[0].place = " ".into();
        assert_eq!(ids(&other, &ask("shiv", Order::Hot)), [3, 2, 6, 5, 7]);
        assert_eq!(ids(&other, &ask("SHIV", Order::Newest)), [5, 3, 2, 6, 7]);
        assert_eq!(ids(&other, &ask("shiv", Order::Liked)), [6, 2, 3, 5, 7]);
        assert_eq!(ids(&other, &ask("shiv", Order::Updated)), [5, 3, 2, 6, 7]);
    }

    #[test]
    fn words() {
        let i = sample();
        assert_eq!(plain("  Shiv's [NEW-STYLE] ヴィン  "), " shivs new style ヴィン ");
        assert_eq!(ids(&i, &ask("style shiv", Order::Hot)), [3]); // any order
        assert_eq!(ids(&i, &ask("shivs hat", Order::Hot)), [5]);
        assert_eq!(ids(&i, &ask("shiv's HAT", Order::Hot)), [5]);
        assert_eq!(ids(&i, &ask("author4", Order::Hot)), [4]);
        assert_eq!(ids(&i, &ask("shiv zzz", Order::Hot)), [0; 0]);
        assert_eq!(ids(&i, &ask("?!", Order::Hot)), [0; 0]);
        assert_eq!(ids(&i, &Ask { category: "HUD".into(), ..ask("", Order::Hot) }), [0; 0]);
        assert_eq!(ids(&i, &Ask { category: "Skins".into(), hero: "Shiv".into(), ..ask("qol", Order::Hot) }), [4]);
        // The full name of a mod finds that mod first.
        assert_eq!(ids(&i, &ask("rakko soul container", Order::Hot))[0], 1);
    }

    #[test]
    fn what_to_read_next() {
        let mut i = Index::default();
        let all = |start, page| Some(Walk { start, page, until: None });
        assert_eq!(i.plan(NOW), all(NOW, 1));
        i.times.open = Some((NOW - HOUR, 40));
        assert_eq!(i.plan(NOW), all(NOW - HOUR, 39));
        assert_eq!(i.plan(NOW + 2 * DAY), all(NOW + 2 * DAY, 1));
        i.finish(&Walk { start: NOW, page: 173, until: None });
        assert!(i.is_complete() && i.plan(NOW + 60).is_none());
        assert_eq!(i.plan(NOW + HOUR).unwrap().until, Some(NOW - HOUR));
        i.finish(&Walk { start: NOW + HOUR, page: 2, until: Some(NOW - HOUR) });
        assert_eq!((i.times.new, i.times.recent), (NOW + HOUR, NOW));
        assert_eq!(i.plan(NOW + 2 * DAY).unwrap().until, Some(NOW + 2 * DAY - RECENT));
        i.finish(&Walk { start: NOW + 2 * DAY, page: 9, until: Some(NOW + 2 * DAY - RECENT) });
        assert_eq!((i.times.recent, i.times.all), (NOW + 2 * DAY, NOW));
        assert_eq!(i.plan(NOW + 15 * DAY), all(NOW + 15 * DAY, 1));
        // The clock of the computer was wrong before.
        assert_eq!(i.plan(NOW - 400 * DAY), all(NOW - 400 * DAY, 1));
    }

    #[test]
    fn removed_mods_go_away_but_not_all() {
        let mut i = sample();
        for n in 1..=6 {
            i.put(card(n, "again", 1, 1, 1, 1), 50);
        }
        i.finish(&Walk { start: 50, page: 2, until: None });
        assert!(i.rows.len() == 6 && !i.at.contains_key(&7) && i.at.values().all(|n| *n < 6));
        i.put(card(1, "again", 1, 1, 1, 1), 60);
        i.finish(&Walk { start: 60, page: 2, until: None });
        assert_eq!(i.rows.len(), 6);
    }

    #[test]
    fn fast_with_many_mods() {
        let mut i = Index::default();
        for n in 0..9000 {
            i.put(card(n, &format!("Midnight number {n} with a rather long name for a mod"), n % 300, n * 7, (n % 700) as i64, (n % 300) as i64), 1);
        }
        let start = std::time::Instant::now();
        assert_eq!(i.search(&ask("mid long 77", Order::Hot), NOW).len(), 111);
        assert!(start.elapsed() < Duration::from_millis(400));
    }
}
