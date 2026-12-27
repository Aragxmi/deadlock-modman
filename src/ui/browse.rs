//! Browse and search GameBanana.

use super::App;
use super::images::{Look, Source};
use super::tasks::Lane;
use super::theme::{self as t, AMETHYST, CORAL, DUSK, FAINT, INK, LILAC, PAPER};
use super::widgets::{BUTTON_HEIGHT, Tone, button, lines, no_picture, number, one_line, short_number, tag, text};
use crate::Result;
use crate::gamebanana::{Listing, ModCard, Model, SKINS, SORTS, parse_link};
use eframe::egui::{self, Align, Align2, Color32, ComboBox, CursorIcon, Key, Layout, Margin, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const GAP: f32 = 16.0;
/// The space for the text under a picture.
const INFO: f32 = 74.0;

pub struct State {
    pub focus: bool,
    search: String,
    /// When the user typed last. The search starts a moment later.
    typed: Option<Instant>,
    model: Model,
    sort: usize,
    category: (u64, String),
    hero: (u64, String),
    categories: Vec<(u64, String)>,
    heroes: Vec<(u64, String)>,
    cards: Vec<ModCard>,
    seen: HashSet<u64>,
    total: u64,
    page: u64,
    last: bool,
    busy: bool,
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
            sort: 0,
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
    }

    pub fn is_busy(&self) -> bool {
        self.busy || self.typed.is_some()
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
        let b = &mut self.browse;
        b.ask += 1;
        b.cards.clear();
        b.seen.clear();
        (b.page, b.total, b.last, b.busy, b.problem, b.typed, b.to_top) = (0, 0, false, false, None, None, true);
        self.next_page();
    }

    fn next_page(&mut self) {
        let b = &mut self.browse;
        if b.busy || b.last {
            return;
        }
        b.busy = true;
        b.problem = None;
        let (ask, page, model, sort, query) = (b.ask, b.page + 1, b.model, SORTS[b.sort].1, b.search.trim().to_owned());
        let category = if b.hero.0 > 0 { b.hero.0 } else { b.category.0 };
        let core = self.core.clone();
        self.tasks.run(
            Lane::Net,
            move || core.gb.browse(model, page, sort, category, &query),
            move |app, result: Result<Listing>| {
                let b = &mut app.browse;
                if ask != b.ask {
                    return;
                }
                b.busy = false;
                match result {
                    Ok(l) => {
                        (b.page, b.total, b.last) = (page, l.total, l.last);
                        // The site can move a mod to the next page while the user scrolls.
                        let seen = &mut b.seen;
                        b.cards.extend(l.cards.into_iter().filter(|c| seen.insert(c.page.id)));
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
        if let Some(at) = self.browse.typed {
            match Duration::from_millis(450).checked_sub(at.elapsed()) {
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
            let filters = 104.0 + 170.0 + 170.0 + if hero { 150.0 + 8.0 } else { 0.0 } + 24.0;
            let width = if one_row { full - filters } else { full };
            let edit = TextEdit::singleline(&mut b.search).hint_text("Search, or paste a GameBanana link").desired_width(width).margin(Margin::symmetric(11, 8));
            let r = ui.add(edit);
            if std::mem::take(&mut b.focus) {
                r.request_focus();
            }
            if r.changed() {
                b.typed = Some(Instant::now());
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
            // A search without a category always comes in the order of the best match.
            let best = !b.search.trim().is_empty() && b.category.0 == 0;
            ui.add_enabled_ui(!best, |ui| {
                let shown = if best { "Best match" } else { SORTS[b.sort].0 };
                reload |= choice(ui, "sort", "Order", &mut b.sort, shown, part(170.0), SORTS.iter().enumerate().map(|(i, s)| (i, s.0.into())));
            });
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
            text(ui, format!("{} results on GameBanana", number(self.browse.total)), LILAC);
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
            self.open_mod(card.page, Some(card), false);
        }
    }

    /// One mod in the grid. Returns true if the user clicked it.
    fn card(&mut self, ui: &mut Ui, rect: Rect, card: &ModCard) -> bool {
        let r = ui.interact(rect, ui.scope_id().with(card.page.id), Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} by {}", card.name, card.author)));
        let pic = Rect::from_min_size(rect.min, vec2(rect.width(), rect.height() - INFO));
        let name = lines(ui, &card.name, t::title(20.5), PAPER, rect.width(), 2);
        let likes = if card.likes == 1 { "1 like".into() } else { format!("{} likes", short_number(card.likes)) };
        let likes = one_line(ui, &likes, t::body(13.5), FAINT, 90.0);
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

