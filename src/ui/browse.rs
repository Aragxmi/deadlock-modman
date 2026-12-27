//! Browse and search GameBanana.

use super::App;
use super::images::{Look, Source};
use super::tasks::Lane;
use super::theme::{self as t, AMETHYST, CORAL, DUSK, FAINT, INK, LILAC, PAPER};
use super::widgets::{BUTTON_HEIGHT, Tone, ago, button, lines, no_picture, number, one_line, short_number, tag, text};
use crate::Result;
use crate::gamebanana::{Listing, ModCard, Model, Order, SKINS, parse_link};
use crate::index::{Ask, hot};
use eframe::egui::{self, Align, Align2, Color32, ComboBox, CursorIcon, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

const GAP: f32 = 16.0;
/// The space for the text under a picture.
const INFO: f32 = 74.0;
/// How often to look for new mods while the page is open, and how soon to try again after a problem.
const LOOK_AGAIN: Duration = Duration::from_secs(600);
const TRY_AGAIN: Duration = Duration::from_secs(60);

/// Where a list comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum From {
    /// The list on this computer.
    Index,
    /// The list on this computer, but it is not there yet.
    Soon,
    Site,
}

/// What this page knows about the list on this computer, one for mods and one for sounds.
#[derive(Debug, Clone, Copy, Default)]
struct Known {
    read: bool,
    recent: bool,
    complete: bool,
    percent: u64,
    /// The app reads new mods from the site now.
    busy: bool,
    failed: bool,
    asked: Option<Instant>,
}

pub struct State {
    pub focus: bool,
    search: String,
    /// When the user typed last. The search starts a moment later.
    typed: Option<Instant>,
    model: Model,
    order: Order,
    index: [Known; 2],
    /// The site answers this search, because the list on this computer has no result.
    ask_site: bool,
    /// The list has only the newest mods, because the app still reads the others.
    partial: bool,
    at_top: bool,
    category: (u64, String),
    hero: (u64, String),
    categories: Vec<(u64, String)>,
    heroes: Vec<(u64, String)>,
    cards: Vec<Arc<ModCard>>,
    seen: HashSet<u64>,
    total: u64,
    page: u64,
    last: bool,
    busy: bool,
    /// The page is empty until the list on this computer is there.
    waits: bool,
    started: bool,
    problem: Option<String>,
    /// Number of the newest request, so that late answers are ignored.
    ask: u64,
    to_top: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            focus: false,
            search: String::new(),
            typed: None,
            model: Model::Mod,
            order: Order::Hot,
            index: [Known::default(); 2],
            ask_site: false,
            partial: false,
            at_top: true,
            category: (0, String::new()),
            hero: (0, String::new()),
            categories: Vec::new(),
            heroes: Vec::new(),
            cards: Vec::new(),
            seen: HashSet::new(),
            total: 0,
            page: 0,
            last: false,
            busy: false,
            waits: false,
            started: false,
            problem: None,
            ask: 0,
            to_top: false,
        }
    }
}

impl State {
    pub fn stop_waiting(&mut self) {
        self.busy = false;
        for k in &mut self.index {
            (k.failed, k.busy) = (k.failed || k.busy, false);
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy || self.typed.is_some() || self.index.iter().any(|k| k.busy)
    }

    /// Show a full list.
    fn show(&mut self, cards: Vec<Arc<ModCard>>) {
        (self.total, self.page, self.last, self.busy, self.problem) = (cards.len() as u64, 1, true, false, None);
        self.cards = cards;
        self.partial = !self.known().complete;
    }

    fn known(&self) -> &Known {
        &self.index[self.model as usize]
    }

    fn source(&self) -> From {
        let k = self.known();
        let all = self.search.trim().is_empty() && self.category.0 == 0;
        if self.order == Order::Downloaded || self.ask_site {
            From::Site
        } else if k.complete {
            From::Index
        } else if !all || !matches!(self.order, Order::Hot | Order::Updated) {
            // Wait only for the file. The first walk through all pages takes a minute.
            if !k.read && k.busy { From::Soon } else { From::Site }
        } else if k.recent {
            From::Index
        } else if k.busy {
            From::Soon
        } else {
            From::Site
        }
    }
}

/// A list of choices. Returns true if the user picked another one.
pub fn choice<T: PartialEq + Clone>(ui: &mut Ui, id: &str, name: &str, value: &mut T, shown: &str, width: f32, items: impl Iterator<Item = (T, String)>) -> bool {
    let old = value.clone();
    // The box cuts its text only at the edge of its own space.
    ui.allocate_ui_with_layout(vec2(width, BUTTON_HEIGHT), Layout::left_to_right(Align::Center), |ui| {
        let chevron = |ui: &Ui, r: Rect, _: &egui::style::WidgetVisuals, _: bool| {
            let c = r.center() + vec2(3.0, 0.0);
            ui.painter().line(vec![c + vec2(-4.5, -2.0), c + vec2(0.0, 2.5), c + vec2(4.5, -2.0)], Stroke::new(1.6, LILAC));
        };
        let r = ComboBox::from_id_salt(id).width(width).truncate().icon(chevron).selected_text(RichText::new(shown).color(PAPER)).show_ui(ui, |ui| {
            ui.set_min_width((width - 14.0).max(150.0));
            for (v, label) in items {
                ui.selectable_value(value, v, RichText::new(label).font(t::body(15.5)).color(PAPER));
            }
        });
        r.response.accessible_name(name);
    });
    *value != old
}

impl App {
    pub fn reload_browse(&mut self) {
        self.refresh_index();
        let b = &mut self.browse;
        b.ask += 1;
        b.cards.clear();
        b.seen.clear();
        (b.page, b.total, b.last, b.busy, b.problem, b.typed, b.to_top) = (0, 0, false, false, None, None, true);
        (b.ask_site, b.waits, b.partial) = (false, false, false);
        match b.source() {
            From::Index => {
                let cards = self.search_index();
                let b = &mut self.browse;
                // The search of the site also finds words with small mistakes.
                b.ask_site = cards.is_empty() && b.search.trim().chars().count() > 1;
                if b.ask_site { self.next_page() } else { b.show(cards) }
            }
            From::Soon => (b.busy, b.waits) = (true, true),
            From::Site => self.next_page(),
        }
    }

    /// Search the list on this computer. This takes a few milliseconds.
    fn search_index(&self) -> Vec<Arc<ModCard>> {
        let b = &self.browse;
        let name = |c: &(u64, String)| if c.0 == 0 { String::new() } else { c.1.clone() };
        let ask = Ask { text: b.search.clone(), category: name(&b.category), hero: name(&b.hero), order: b.order };
        self.core.index.with(b.model, |i| i.search(&ask, chrono::Utc::now().timestamp())).unwrap_or_default()
    }

    /// Look for new mods now. The list on this computer still does not ask more often than every two minutes.
    pub fn refresh_now(&mut self) {
        self.browse.index.iter_mut().for_each(|k| k.asked = None);
        self.refresh_index();
    }

    /// The mods at the start of the list. For the tests.
    pub fn first_mods(&self, n: usize) -> Vec<u64> {
        self.browse.cards.iter().take(n).map(|c| c.page.id).collect()
    }

    /// Read new mods from the site, if the last time was long ago.
    fn refresh_index(&mut self) {
        let model = self.browse.model;
        let k = &mut self.browse.index[model as usize];
        let wait = if k.failed { TRY_AGAIN } else { LOOK_AGAIN };
        if k.busy || k.asked.is_some_and(|at| at.elapsed() < wait) {
            return;
        }
        (k.busy, k.failed, k.asked) = (true, false, Some(Instant::now()));
        let (core, post) = (self.core.clone(), self.tasks.post());
        self.tasks.run(
            Lane::Index,
            move || core.index.refresh(&core.gb, model, &|| post.send(move |app| app.index_changed(model, false))),
            move |app, result| {
                let k = &mut app.browse.index[model as usize];
                k.busy = false;
                if let Err(e) = result {
                    log::warn!("The search list is not up to date: {e}");
                    k.failed = true;
                }
                app.index_changed(model, true);
            },
        );
    }

    fn index_changed(&mut self, model: Model, done: bool) {
        let Some((recent, complete, percent)) = self.core.index.with(model, |i| (i.has_recent(), i.is_complete(), i.percent())) else { return };
        let b = &mut self.browse;
        let k = &mut b.index[model as usize];
        (k.read, k.recent, k.complete, k.percent) = (true, recent, complete, percent);
        if model != b.model || !b.started {
            return;
        }
        if b.waits {
            if b.source() != From::Soon {
                self.reload_browse();
            }
        } else if done && (b.at_top || b.partial) && b.typed.is_none() && b.source() == From::Index {
            let mut cards = self.search_index();
            let b = &mut self.browse;
            if !b.at_top {
                // Do not move a list that the user reads. The other mods go to the end.
                let shown: HashSet<u64> = b.cards.iter().map(|c| c.page.id).collect();
                cards.retain(|c| !shown.contains(&c.page.id));
                cards.splice(0..0, std::mem::take(&mut b.cards));
            }
            if !cards.is_empty() {
                b.ask += 1;
                b.show(cards);
            }
        }
    }

    fn next_page(&mut self) {
        let b = &mut self.browse;
        if b.busy || b.last {
            return;
        }
        b.busy = true;
        b.problem = None;
        let order = if b.ask_site { Order::Hot } else { b.order };
        let (ask, page, model, query) = (b.ask, b.page + 1, b.model, b.search.trim().to_owned());
        let category = if b.hero.0 > 0 { b.hero.0 } else { b.category.0 };
        let core = self.core.clone();
        self.tasks.run(
            Lane::Net,
            move || core.gb.browse(model, page, order, category, &query),
            move |app, result: Result<Listing>| {
                let b = &mut app.browse;
                if ask != b.ask {
                    return;
                }
                b.busy = false;
                match result {
                    Ok(mut l) => {
                        if order == Order::Hot {
                            let now = chrono::Utc::now().timestamp();
                            l.cards.sort_by(|x, y| hot(y, now).total_cmp(&hot(x, now)));
                        }
                        (b.page, b.total, b.last) = (page, l.total, l.last);
                        // The site can move a mod to the next page while the user scrolls.
                        let seen = &mut b.seen;
                        b.cards.extend(l.cards.into_iter().filter(|c| seen.insert(c.page.id)).map(Arc::new));
                    }
                    Err(e) => b.problem = Some(e.0),
                }
            },
        );
    }

    fn load_categories(&mut self, parent: u64) {
        let (core, model) = (self.core.clone(), self.browse.model);
        self.tasks.run(Lane::Net, move || core.gb.categories(model, parent), move |app, result| {
            if let (Ok(rows), true) = (result, app.browse.model == model) {
                if parent == 0 { app.browse.categories = rows } else { app.browse.heroes = rows }
            }
        });
    }

    pub fn browse_page(&mut self, ui: &mut Ui) {
        if !self.browse.started {
            self.browse.started = true;
            self.load_categories(0);
            self.reload_browse();
        }
        self.refresh_index();
        if let Some(at) = self.browse.typed {
            // The list on this computer answers after each letter. The site gets only the full word.
            let here = self.browse.known().complete && self.browse.order != Order::Downloaded && parse_link(&self.browse.search).is_none();
            match Duration::from_millis(if here { 0 } else { 450 }).checked_sub(at.elapsed()) {
                Some(left) => ui.ctx().request_repaint_after(left),
                None => match parse_link(&self.browse.search) {
                    Some(link) => self.open_pasted(link),
                    None => self.reload_browse(),
                },
            }
        }
        egui::Frame::new().inner_margin(Margin { left: 16, right: 4, top: 14, bottom: 0 }).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin { right: 23, ..Margin::ZERO }).show(ui, |ui| {
                self.browse_tools(ui);
                ui.add_space(4.0);
                self.browse_status(ui);
            });
            ui.add_space(4.0);
            self.grid(ui);
        });
    }

    fn browse_tools(&mut self, ui: &mut Ui) {
        let full = ui.available_width();
        let one_row = full > 860.0;
        let b = &mut self.browse;
        let mut reload = false;
        let mut kind_changed = false;
        let mut category_changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let hero = b.model == Model::Mod && b.category.0 == SKINS;
            let filters = 104.0 + 170.0 + 188.0 + if hero { 150.0 + 8.0 } else { 0.0 } + 24.0;
            let width = if one_row { full - filters } else { full };
            let edit = TextEdit::singleline(&mut b.search).hint_text("Search, or paste a GameBanana link").desired_width(width).margin(Margin::symmetric(11, 8));
            let r = ui.add(edit);
            if std::mem::take(&mut b.focus) {
                r.request_focus();
            }
            if r.changed() {
                b.typed = Some(Instant::now());
                ui.ctx().request_repaint();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                reload = true;
            }
            let part = |w: f32| if one_row { w } else { ((full + 8.0) / if hero { 4.0 } else { 3.0 } - 8.5).clamp(84.0, 300.0) };
            let name = if b.model == Model::Mod { "Mods" } else { "Sounds" };
            kind_changed = choice(ui, "kind", "What to show", &mut b.model, name, part(104.0), [(Model::Mod, "Mods".into()), (Model::Sound, "Sounds".into())].into_iter());
            let shown = if b.category.0 == 0 { "All categories" } else { &b.category.1 }.to_owned();
            let all = std::iter::once((0, String::new())).chain(b.categories.iter().cloned()).map(|c| (c.clone(), if c.0 == 0 { "All categories".into() } else { c.1 }));
            category_changed = choice(ui, "category", "Category", &mut b.category, &shown, part(170.0), all);
            if hero {
                let shown = if b.hero.0 == 0 { "All heroes" } else { &b.hero.1 }.to_owned();
                let all = std::iter::once((0, String::new())).chain(b.heroes.iter().cloned()).map(|c| (c.clone(), if c.0 == 0 { "All heroes".into() } else { c.1 }));
                reload |= choice(ui, "hero", "Hero", &mut b.hero, &shown, part(150.0), all);
            }
            let shown = b.order.label();
            reload |= choice(ui, "order", "Order", &mut b.order, shown, part(188.0), Order::ALL.into_iter().map(|o| (o, o.label().into())));
        });
        if kind_changed {
            self.browse.category = (0, String::new());
            self.browse.hero = (0, String::new());
            self.browse.categories.clear();
            self.load_categories(0);
        }
        if category_changed {
            self.browse.hero = (0, String::new());
            if self.browse.category.0 == SKINS && self.browse.heroes.is_empty() {
                self.load_categories(SKINS);
            }
        }
        // A link opens with Enter, or when the user stops typing.
        if let Some(link) = parse_link(&self.browse.search).filter(|_| reload) {
            self.open_pasted(link);
        } else if reload || kind_changed || category_changed {
            self.reload_browse();
        }
    }

    fn open_pasted(&mut self, link: (crate::gamebanana::PageId, Option<u64>)) {
        self.browse.search.clear();
        self.browse.typed = None;
        self.reload_browse();
        self.open_link(link);
    }

    fn browse_status(&mut self, ui: &mut Ui) {
        if let Some(p) = self.browse.problem.clone() {
            ui.horizontal_wrapped(|ui| {
                text(ui, p, CORAL);
                if button(ui, "Try again", Tone::Plain).clicked() {
                    self.next_page();
                }
            });
        } else if self.browse.page == 0 {
            text(ui, "Loading", LILAC);
        } else if self.browse.cards.is_empty() && self.browse.last {
            text(ui, "GameBanana has no result for this search. Try a shorter word, or choose all categories.", LILAC);
        } else {
            let (n, k) = (self.browse.total, self.browse.known());
            let mut say = if self.browse.partial { "These are the newest mods".into() } else { format!("{} result{} on GameBanana", number(n), if n == 1 { "" } else { "s" }) };
            if k.busy && !k.complete {
                say = format!("{say}. The app reads the full list for fast searches: {}%", k.percent);
            }
            text(ui, say, LILAC);
        }
    }

    fn grid(&mut self, ui: &mut Ui) {
        let mut area = ScrollArea::vertical().id_salt("grid").auto_shrink([false, false]);
        if std::mem::take(&mut self.browse.to_top) {
            area = area.vertical_scroll_offset(0.0);
        }
        let mut open = None;
        let mut more = false;
        area.show_viewport(ui, |ui, view| {
            self.browse.at_top = view.top() < 1.0;
            let width = ui.available_width() - 6.0;
            let columns = ((width + GAP) / (238.0 + GAP)).floor().max(1.0);
            let w = (width - GAP * (columns - 1.0)) / columns;
            let cell = vec2(w, (w * 9.0 / 16.0).round() + INFO);
            let step = cell.y + 10.0;
            let columns = columns as usize;
            let count = self.browse.cards.len();
            // While the first page loads, show empty places.
            let places = if count == 0 && self.browse.busy { columns * 3 } else { count };
            let rows = places.div_ceil(columns);
            ui.set_height(rows as f32 * step + 20.0);
            let origin = ui.min_rect().min;
            let first = (view.top() / step).floor().max(0.0) as usize;
            let end = ((view.bottom() / step).ceil() as usize).min(rows);
            for i in first * columns..(end * columns).min(places) {
                let (col, row) = ((i % columns) as f32, (i / columns) as f32);
                let rect = Rect::from_min_size(origin + vec2(col * (w + GAP), row * step), cell);
                if i < count {
                    let card = self.browse.cards[i].clone();
                    if self.card(ui, rect, &card) {
                        open = Some(card);
                    }
                } else {
                    let p = ui.painter();
                    p.rect_filled(Rect::from_min_size(rect.min, vec2(w, cell.y - INFO)), t::RADIUS, DUSK);
                    p.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, cell.y - INFO + 12.0), vec2(w * 0.7, 14.0)), 4.0, DUSK);
                }
            }
            more = count > 0 && view.bottom() + 900.0 > rows as f32 * step;
        });
        if more && self.browse.problem.is_none() {
            self.next_page();
        }
        if let Some(card) = open {
            self.open_mod(card.page, Some(ModCard::clone(&card)), false);
        }
    }

    /// One mod in the grid. Returns true if the user clicked it.
    fn card(&mut self, ui: &mut Ui, rect: Rect, card: &ModCard) -> bool {
        let r = ui.interact(rect, ui.scope_id().with(card.page.id), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} by {}", card.name, card.author)));
        let pic = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() - INFO));
        let name = lines(ui, &card.name, t::title(20.5), PAPER, rect.width(), 2);
        let likes = if card.likes == 1 { "1 like".into() } else { format!("{} likes", short_number(card.likes)) };
        // The list puts popular and recent mods first, so show both numbers.
        let likes = one_line(ui, &format!("{likes}, {}", ago(card.updated)), t::body(13.5), FAINT, rect.width() * 0.62);
        let by = one_line(ui, &format!("by {}", card.author), t::body(13.5), LILAC, rect.width() - likes.size().x - 10.0);
        let by_top = pic.bottom() + 7.0 + name.size().y;
        let lift = ui.ctx().animate_bool_with_time(r.id.with("over"), r.hovered() || r.has_focus(), 0.12);
        if lift > 0.0 {
            ui.painter().rect_filled(rect.with_max_y(by_top + by.size().y).expand(7.0), t::RADIUS + 4, DUSK.gamma_multiply(lift));
        }
        let hidden = card.mature && !self.settings.show_mature;
        if card.thumb.is_empty() {
            no_picture(ui.painter(), pic, card.page.model == Model::Sound, card.page.id);
        } else {
            ui.painter().rect_filled(pic, t::RADIUS, INK);
            self.paint_picture(ui, pic, &Source::Url(card.thumb.clone()), Look { blur: hidden, ..Look::default() });
        }
        if hidden {
            ui.painter().rect_filled(pic, t::RADIUS, Color32::from_rgba_unmultiplied(21, 16, 30, 120));
            ui.painter().text(pic.center(), Align2::CENTER_CENTER, "Mature content", t::bold(14.0), PAPER);
        }
        if self.is_installed(card.page) {
            tag(ui.painter(), pic.left_bottom() + vec2(8.0, -8.0), "Installed", AMETHYST, INK);
        }
        if r.has_focus() {
            ui.painter().rect_stroke(pic, t::RADIUS, Stroke::new(2.0, AMETHYST), StrokeKind::Outside);
        }
        ui.painter().galley(pos2(rect.left(), pic.bottom() + 6.0), name.clone(), PAPER);
        ui.painter().galley(pos2(rect.right() - likes.size().x, by_top), likes, FAINT);
        ui.painter().galley(pos2(rect.left(), by_top), by, LILAC);
        let r = if name.elided { r.on_hover_text(&card.name) } else { r };
        r.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }
}

