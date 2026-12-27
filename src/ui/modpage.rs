//! The page of one mod: pictures, description, files and comments.

use super::images::{Look, Source};
use super::tasks::Lane;
use super::theme::{self as t, AMETHYST, CORAL, DUSK, FAINT, INK, LILAC, NIGHT, PAPER, SEAM, SKY};
use super::widgets::{
    BUTTON_HEIGHT, Icon, Tone, ago, button, centered, date_text, heading, icon_button, icon_button_at, line, number, one_line, plural,
    rich, short_number, size_text, small, text,
};
use super::{App, Page};
use crate::Result;
use crate::gamebanana::{Comment, ModCard, ModFile, ModPage, Model, PageId, Picture, Thread};
use crate::richtext::{Block, Mark, mark_status, parse};
use eframe::egui::{self, Align, Color32, CursorIcon, Frame, Key, Layout, Margin, Mesh, Modifiers, Rect, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};

/// The files get their own column from this width.
const TWO_COLUMNS: f32 = 900.0;
const FOLDED: f32 = 150.0;
/// More than any description needs.
const TALL: f32 = 200_000.0;

pub struct View {
    /// The number of this view. Answers for an older view are ignored.
    number: u64,
    page: PageId,
    /// Where the Back button goes.
    from: Page,
    card: Option<ModCard>,
    files: Vec<ModFile>,
    pictures: Vec<Picture>,
    about: Vec<Block>,
    loading: bool,
    problem: Option<String>,
    picture: usize,
    /// Show one picture in the whole window.
    large: bool,
    /// The user wants to see the mature pictures of this page.
    reveal: bool,
    unfolded: bool,
    about_height: f32,
    about_width: f32,
    archived: bool,
    list: Posts,
    /// Go to the comments in this many frames, because the text above them gets its height first.
    to_comments: u8,
}

/// A list of comments, or the replies to one comment.
#[derive(Default)]
struct Posts {
    items: Vec<Item>,
    total: u64,
    pages: u64,
    last: bool,
    busy: bool,
    problem: Option<String>,
}

struct Item {
    post: Comment,
    blocks: Vec<Block>,
    problem: bool,
    good: bool,
    replies: Posts,
    /// Height at a width, so that comments outside of the window are not drawn.
    size: Option<Vec2>,
}

impl Item {
    fn new(post: Comment) -> Self {
        let mut blocks = parse(&post.text);
        mark_status(&mut blocks);
        let has = |m: Mark| blocks.iter().flat_map(|b| &b.spans).any(|s| s.mark == m);
        let (problem, good) = (has(Mark::Problem), has(Mark::Good));
        Self { post, blocks, problem, good, replies: Posts::default(), size: None }
    }
}

impl View {
    /// The picture that shows now.
    fn address(&self) -> Option<String> {
        self.pictures.get(self.picture).map(|p| &p.full).or(self.card.as_ref().map(|c| &c.thumb)).filter(|u| !u.is_empty()).cloned()
    }

    pub fn stop_waiting(&mut self) {
        self.loading = false;
        self.list.busy = false;
        self.list.items.iter_mut().for_each(|i| i.replies.busy = false);
    }

    pub fn is_busy(&self) -> bool {
        self.loading || self.list.busy || self.list.items.iter().any(|i| i.replies.busy)
    }

    /// The date of the newest file that is not archived.
    fn latest_file(&self) -> i64 {
        self.files.iter().filter(|f| !f.archived).map(|f| f.added).max().unwrap_or(0)
    }

    fn posts(&mut self, thread: Thread) -> Option<&mut Posts> {
        match thread {
            Thread::Page(_) => Some(&mut self.list),
            Thread::Replies(id) => self.list.items.iter_mut().find(|i| i.post.id == id).map(|i| {
                i.size = None;
                &mut i.replies
            }),
        }
    }
}

/// What the user clicked on the page.
#[derive(Default)]
struct Clicked {
    link: Option<String>,
    install: Option<ModFile>,
    load: Vec<Thread>,
    retry: bool,
}

impl App {
    pub fn open_mod(&mut self, page: PageId, card: Option<ModCard>, to_comments: bool) {
        let from = match &self.view {
            Some(v) => v.from,
            None => self.page,
        };
        self.page = Page::Browse;
        self.next_job += 1;
        self.view = Some(View {
            number: self.next_job,
            page,
            from,
            card,
            files: Vec::new(),
            pictures: Vec::new(),
            about: Vec::new(),
            loading: false,
            problem: None,
            picture: 0,
            large: false,
            reveal: false,
            unfolded: false,
            about_height: 0.0,
            about_width: 0.0,
            archived: false,
            list: Posts::default(),
            to_comments: if to_comments { 3 } else { 0 },
        });
        self.load_view();
        self.load_posts(Thread::Page(page));
    }

    pub fn close_view(&mut self) {
        if let Some(v) = &mut self.view
            && v.large {
                v.large = false;
                return;
            }
        if let Some(v) = self.view.take() {
            self.page = v.from;
        }
    }

    fn load_view(&mut self) {
        let Some(v) = &mut self.view else { return };
        v.loading = true;
        v.problem = None;
        let (number, page, core) = (v.number, v.page, self.core.clone());
        self.tasks.run(Lane::Net, move || core.gb.page(page).map(|p| (parse(&p.text), p)), move |app, result: Result<(Vec<Block>, ModPage)>| {
            let Some(v) = app.view.as_mut().filter(|v| v.number == number) else { return };
            v.loading = false;
            match result {
                Err(e) => v.problem = Some(e.0),
                Ok((about, p)) => {
                    v.about = about;
                    v.card = Some(p.card);
                    v.files = p.files;
                    v.files.sort_by_key(|f| (f.archived, std::cmp::Reverse(f.added)));
                    v.pictures = p.images;
                }
            }
        });
    }

    fn load_posts(&mut self, thread: Thread) {
        let core = self.core.clone();
        let Some(v) = &mut self.view else { return };
        let number = v.number;
        let Some(posts) = v.posts(thread).filter(|p| !p.busy && !p.last) else { return };
        posts.busy = true;
        posts.problem = None;
        let page = posts.pages + 1;
        self.tasks.run(
            Lane::Net,
            move || core.gb.comments(thread, page).map(|c| (c.total, c.last, c.list.into_iter().map(Item::new).collect::<Vec<_>>())),
            move |app, result: Result<(u64, bool, Vec<Item>)>| {
                let Some(posts) = app.view.as_mut().filter(|v| v.number == number).and_then(|v| v.posts(thread)) else { return };
                posts.busy = false;
                match result {
                    Err(e) => posts.problem = Some(e.0),
                    Ok((total, last, mut new)) => {
                        // A new comment can move an old one to the next page.
                        new.retain(|n| posts.items.iter().all(|i| i.post.id != n.post.id));
                        (posts.total, posts.last, posts.pages) = (total, last, page);
                        if matches!(thread, Thread::Page(_)) {
                            posts.items.extend(new);
                        } else {
                            // Replies read like a conversation: the oldest one is at the top.
                            new.reverse();
                            posts.items.splice(0..0, new);
                        }
                    }
                }
            },
        );
    }

    pub fn mod_page(&mut self, ui: &mut Ui) {
        // Take the view out, so that the rest of the app stays usable while it is drawn.
        let Some(mut v) = self.view.take() else { return };
        let mut c = Clicked::default();
        let mut back = false;
        if v.pictures.len() > 1 && ui.ctx().memory(|m| m.focused().is_none()) && self.dialog.is_none() {
            let step = ui.input_mut(|i| i32::from(i.consume_key(Modifiers::NONE, Key::ArrowRight)) - i32::from(i.consume_key(Modifiers::NONE, Key::ArrowLeft)));
            v.step(step);
        }
        centered(ui, t::CONTENT_MAX, 16.0, |ui| {
            ui.add_space(12.0);
            back = self.view_header(ui, &mut v, &mut c);
            ui.add_space(8.0);
            let height = ui.available_height();
            if ui.available_width() >= TWO_COLUMNS {
                let side = (ui.available_width() * 0.31).clamp(300.0, 390.0);
                let all = ui.available_rect_before_wrap();
                let left = Rect::from_min_max(all.min, pos2(all.right() - side - 22.0, all.bottom()));
                let right = Rect::from_min_max(pos2(all.right() - side, all.top()), all.max);
                let mut ui_left = ui.new_child(UiBuilder::new().max_rect(left).layout(Layout::top_down(Align::Min)));
                ScrollArea::vertical().id_salt(("view", v.number)).auto_shrink([false, false]).show(&mut ui_left, |ui| {
                    self.gallery(ui, &mut v, height);
                    about(ui, &mut v, &mut c);
                    self.comments(ui, &mut v, &mut c);
                });
                let mut ui_right = ui.new_child(UiBuilder::new().max_rect(right).layout(Layout::top_down(Align::Min)));
                ScrollArea::vertical().id_salt(("files", v.number)).auto_shrink([false, false]).show(&mut ui_right, |ui| {
                    self.files(ui, &mut v, &mut c);
                    ui.add_space(16.0);
                });
            } else {
                ScrollArea::vertical().id_salt(("view", v.number)).auto_shrink([false, false]).show(ui, |ui| {
                    self.gallery(ui, &mut v, height);
                    self.files(ui, &mut v, &mut c);
                    ui.add_space(10.0);
                    about(ui, &mut v, &mut c);
                    self.comments(ui, &mut v, &mut c);
                });
            }
        });
        if v.large {
            self.large_picture(ui, &mut v);
        }
        let card = v.card.clone();
        self.view = Some(v);
        if back {
            self.close_view();
            return;
        }
        for thread in c.load {
            self.load_posts(thread);
        }
        if c.retry {
            self.load_view();
        }
        if let (Some(file), Some(mut card)) = (c.install, card) {
            if !file.version.is_empty() {
                card.version.clone_from(&file.version);
            }
            self.install(card, file);
        }
        if let Some(link) = c.link {
            self.follow(&link);
        }
    }

    /// The title. Returns true if the user clicked Back.
    fn view_header(&mut self, ui: &mut Ui, v: &mut View, c: &mut Clicked) -> bool {
        let mut back = false;
        ui.horizontal(|ui| {
            back = icon_button(ui, Icon::Back, Tone::Plain, if v.from == Page::Installed { "Back to your mods" } else { "Back to the list" }).clicked();
            ui.add_space(6.0);
            let wide = ui.available_width() > 480.0;
            let web = if wide { super::widgets::button_width(ui, "Open on GameBanana") + 12.0 } else { 0.0 };
            let room = (ui.available_width() - web).max(0.0);
            ui.allocate_ui_with_layout(vec2(room, 52.0), Layout::top_down(Align::Min), |ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 0.0;
                let Some(card) = &v.card else {
                    line(ui, if v.loading { "Loading" } else { "The page could not be loaded" }, t::title(30.0), PAPER);
                    return;
                };
                line(ui, &card.name, t::title(30.0), PAPER);
                let mut facts = vec![format!("by {}", card.author)];
                if card.views > 0 {
                    facts.push(format!("{} likes", short_number(card.likes)));
                    facts.push(format!("{} views", short_number(card.views)));
                }
                if card.updated > card.added {
                    facts.push(format!("updated {}", ago(card.updated)));
                } else if card.added > 0 {
                    facts.push(format!("added {}", ago(card.added)));
                }
                line(ui, &facts.join(", "), t::body(15.0), LILAC);
            });
            if wide {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Open on GameBanana", Tone::Plain).clicked() {
                        self.open(&v.page.url());
                    }
                });
            }
        });
        if let Some(p) = &v.problem {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                text(ui, p, CORAL);
                c.retry = button(ui, "Try again", Tone::Plain).clicked();
            });
        }
        back
    }

    fn gallery(&mut self, ui: &mut Ui, v: &mut View, room: f32) {
        let sound = v.page.model == Model::Sound;
        let known = v.address();
        if known.is_none() && (sound || !v.loading) {
            return;
        }
        let width = ui.available_width().max(0.0);
        let size = vec2(width, (width * 9.0 / 16.0).min((room * 0.62).max(180.0)).round());
        let (rect, r) = ui.allocate_exact_size(size, Sense::click());
        ui.painter().rect_filled(rect, t::RADIUS, INK);
        let hidden = v.card.as_ref().is_some_and(|c| c.mature) && !self.settings.show_mature && !v.reveal;
        if let Some(url) = &known {
            // While the large picture loads, the small one shows.
            let look = Look { cover: false, blur: hidden, grow: true, ..Look::default() };
            if !self.paint_picture(ui, rect, &Source::Url(url.clone()), look) {
                let small = v.pictures.get(v.picture).map(|p| &p.small).or(v.card.as_ref().map(|c| &c.thumb));
                if let Some(small) = small.filter(|s| !s.is_empty() && *s != url) {
                    self.paint_picture(ui, rect, &Source::Url(small.clone()), look);
                }
            }
        }
        if hidden {
            ui.painter().text(rect.center() - vec2(0.0, 28.0), egui::Align2::CENTER_CENTER, "This page has mature content", t::bold(16.0), PAPER);
            let w = super::widgets::button_width(ui, "Show the pictures");
            let place = Rect::from_center_size(rect.center() + vec2(0.0, 12.0), vec2(w, BUTTON_HEIGHT));
            if super::widgets::button_at(ui, place, "reveal", "Show the pictures", Tone::Plain).clicked() {
                v.reveal = true;
            }
        } else if known.is_some() && r.on_hover_cursor(CursorIcon::ZoomIn).clicked() {
            v.large = true;
        }
        if v.pictures.len() > 1 {
            steps(ui, rect, v);
            // A row of small pictures.
            let h = 54.0;
            let pictures = v.pictures.clone();
            ui.add_space(2.0);
            ScrollArea::horizontal().id_salt("small pictures").auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (i, picture) in pictures.iter().enumerate() {
                        let (rect, r) = ui.allocate_exact_size(vec2(h * 16.0 / 9.0, h), Sense::click());
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Picture {}", i + 1)));
                        ui.painter().rect_filled(rect, 5, INK);
                        let on = i == v.picture;
                        let opacity = if on || r.hovered() { 1.0 } else { 0.55 };
                        self.paint_picture(ui, rect, &Source::Url(picture.small.clone()), Look { radius: 5, blur: hidden, opacity, ..Look::default() });
                        if on || r.has_focus() {
                            ui.painter().rect_stroke(rect, 5, Stroke::new(2.0, AMETHYST), StrokeKind::Inside);
                        }
                        if r.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            v.picture = i;
                        }
                    }
                });
            });
        }
        ui.add_space(12.0);
    }

    fn large_picture(&mut self, ui: &mut Ui, v: &mut View) {
        let Some(url) = v.address() else {
            v.large = false;
            return;
        };
        let screen = ui.ctx().content_rect();
        egui::Area::new(egui::Id::unique("large picture")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ui.ctx(), |ui| {
            let r = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0.0, Color32::from_rgba_unmultiplied(12, 8, 19, 245));
            self.paint_picture(ui, screen.shrink(18.0), &Source::Url(url), Look { cover: false, grow: true, radius: 0, ..Look::default() });
            if v.pictures.len() > 1 {
                steps(ui, screen, v);
            }
            let close = Rect::from_min_size(screen.right_top() + vec2(-52.0, 14.0), Vec2::splat(38.0));
            if icon_button_at(ui, close, "close", Icon::Close, Tone::Plain, "Close").clicked() || r.on_hover_cursor(CursorIcon::ZoomOut).clicked() {
                v.large = false;
            }
        });
    }

    fn files(&mut self, ui: &mut Ui, v: &mut View, c: &mut Clicked) {
        if v.card.is_none() || (v.loading && v.files.is_empty()) {
            return;
        }
        heading(ui, "Files", 25.0);
        if v.problem.is_some() && v.files.is_empty() {
            return;
        }
        let current = v.files.iter().filter(|f| !f.archived).count();
        if current == 0 {
            text(ui, "This page has no file to download.", LILAC);
        }
        for f in v.files.iter().filter(|f| !f.archived) {
            self.file(ui, v.page, f, c);
        }
        let old = v.files.len() - current;
        if old > 0 {
            ui.add_space(4.0);
            let name = if v.archived { "Hide the older files".to_owned() } else { format!("Show {}", plural(old, "older file")) };
            if button(ui, &name, Tone::Quiet).clicked() {
                v.archived = !v.archived;
            }
            if v.archived {
                for f in v.files.iter().filter(|f| f.archived) {
                    self.file(ui, v.page, f, c);
                }
            }
        }
    }

    fn file(&mut self, ui: &mut Ui, page: PageId, f: &ModFile, c: &mut Clicked) {
        let installed = self.snap.by_page(page).any(|m| m.file_id == f.id);
        Frame::new().fill(DUSK).corner_radius(t::RADIUS).inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
            ui.set_width(ui.available_width().max(0.0));
            ui.spacing_mut().item_spacing.y = 3.0;
            ui.add(egui::Label::new(egui::RichText::new(f.label()).font(t::bold(15.5)).color(PAPER)).wrap());
            if !f.description.is_empty() && f.name != f.label() {
                line(ui, &f.name, t::body(13.5), FAINT);
            }
            let version = if f.version.is_empty() { String::new() } else { format!("Version {}", f.version) };
            let facts = [version, size_text(f.size), ago(f.added), format!("{} downloads", number(f.downloads))];
            small(ui, facts.into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "), LILAC).on_hover_text(date_text(f.added));
            if !f.clean {
                small(ui, "The virus scan of GameBanana has no clean result for this file.", CORAL);
            }
            ui.add_space(5.0);
            ui.horizontal(|ui| {
                let busy = self.is_downloading(f.id);
                let (name, tone) = match (busy, installed) {
                    (true, _) => ("Downloading", Tone::Plain),
                    (_, true) => ("Install again", Tone::Plain),
                    _ => ("Install", if f.archived { Tone::Plain } else { Tone::Main }),
                };
                if ui.add_enabled_ui(!busy, |ui| button(ui, name, tone)).inner.clicked() {
                    c.install = Some(f.clone());
                }
                if installed && !busy {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("Installed").font(t::bold(14.5)).color(AMETHYST));
                }
            });
        });
        ui.add_space(2.0);
    }

    // Comments

    fn comments(&mut self, ui: &mut Ui, v: &mut View, c: &mut Clicked) {
        if v.problem.is_some() && v.list.items.is_empty() {
            return; // the page is gone, and the text at the top says so
        }
        let title = heading(ui, "Comments", 25.0);
        if v.to_comments > 0 && !v.loading && (v.list.pages > 0 || v.list.problem.is_some()) {
            ui.scroll_to_rect_animation(title.rect, Some(Align::Min), egui::style::ScrollAnimation::none());
            v.to_comments -= 1;
            ui.ctx().request_repaint();
        }
        let since = v.latest_file();
        summary(ui, &v.list, since);
        ui.add_space(6.0);
        let mut divider = since > 0;
        let mut newer = 0;
        let mut items = std::mem::take(&mut v.list.items);
        for item in &mut items {
            // Comments above this line are about the file that you get now.
            if divider && !item.post.pinned && item.post.added < since {
                if newer > 0 {
                    ui.add_space(4.0);
                    divide(ui, &format!("Latest file, {}", date_text(since)));
                    ui.add_space(4.0);
                }
                divider = false;
            }
            newer += usize::from(!item.post.pinned);
            self.comment(ui, item, c, true);
        }
        v.list.items = items;
        self.end_of(ui, &v.list, Thread::Page(v.page), c);
        ui.add_space(28.0);
    }

    /// The end of a list: load more, or say why not.
    fn end_of(&mut self, ui: &mut Ui, list: &Posts, thread: Thread, c: &mut Clicked) {
        if let Some(p) = &list.problem {
            ui.horizontal_wrapped(|ui| {
                text(ui, p, CORAL);
                if button(ui, "Try again", Tone::Plain).clicked() {
                    c.load.push(thread);
                }
            });
        } else if !list.last {
            let r = small(ui, if list.pages == 0 { "Loading the comments" } else { "Loading older comments" }, LILAC);
            // Older comments load before the user gets to the end.
            if list.pages > 0 && !list.busy && ui.clip_rect().expand(600.0).intersects(r.rect) {
                c.load.push(thread);
            }
        }
    }

    fn comment(&mut self, ui: &mut Ui, item: &mut Item, c: &mut Clicked, top: bool) {
        let width = ui.available_width().max(0.0);
        if let Some(size) = item.size.filter(|s| (s.x - width).abs() < 0.5) {
            let place = Rect::from_min_size(ui.cursor().min, size);
            if !ui.is_rect_visible(place.expand(200.0)) {
                ui.allocate_exact_size(size, Sense::hover());
                return;
            }
        }
        let start = ui.cursor().min;
        let avatar = if top { 38.0 } else { 28.0 };
        let gap = 12.0;
        let r = ui.scope_builder(UiBuilder::new().id_salt(item.post.id).layout(Layout::top_down(Align::Min)), |ui| {
            ui.set_width(width);
            ui.spacing_mut().interact_size.y = 20.0;
            ui.add_space(10.0);
            let face = Rect::from_min_size(pos2(start.x, start.y + 11.0), Vec2::splat(avatar));
            ui.painter().rect_filled(face, avatar / 2.0, DUSK);
            let there = !item.post.avatar.is_empty() && self.paint_picture(ui, face, &Source::Url(item.post.avatar.clone()), Look { radius: (avatar / 2.0) as u8, ..Look::default() });
            if !there {
                let first = item.post.author.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().to_string()).unwrap_or_default();
                ui.painter().text(face.center(), egui::Align2::CENTER_CENTER, first, t::bold(avatar * 0.42), LILAC);
            }
            let left = avatar + gap;
            Frame::new().inner_margin(Margin { left: left as i8, ..Margin::ZERO }).show(ui, |ui| {
                ui.set_width(ui.available_width().max(0.0));
                ui.spacing_mut().item_spacing = vec2(8.0, 2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(&item.post.author).font(t::bold(15.0)).color(PAPER));
                    if item.post.by_mod_author {
                        ui.label(egui::RichText::new("made this mod").font(t::bold(13.5)).color(AMETHYST));
                    }
                    if item.post.pinned {
                        ui.label(egui::RichText::new("pinned").font(t::bold(13.5)).color(LILAC));
                    }
                    let when = ago(item.post.added) + if item.post.edited { ", edited" } else { "" };
                    ui.label(egui::RichText::new(when).font(t::body(13.5)).color(FAINT)).on_hover_text(date_text(item.post.added));
                });
                if let Some(link) = rich(ui, &item.blocks, PAPER.gamma_multiply(0.94)) {
                    c.link = Some(link);
                }
                if !item.post.stamps.is_empty() {
                    let stamps: Vec<String> = item.post.stamps.iter().map(|(name, n)| if *n > 1 { format!("{name} {n}") } else { name.clone() }).collect();
                    small(ui, stamps.join(", "), FAINT);
                }
                if top && item.post.replies > 0 {
                    self.replies(ui, item, c);
                }
            });
            ui.add_space(6.0);
        });
        let used = vec2(width, r.response.rect.height());
        // While the replies load, the height is not final.
        let waits = top && item.post.replies > 0 && (item.replies.busy || item.replies.pages == 0);
        item.size = (!waits).then_some(used);
    }

    fn replies(&mut self, ui: &mut Ui, item: &mut Item, c: &mut Clicked) {
        let thread = Thread::Replies(item.post.id);
        let list = &mut item.replies;
        if list.pages == 0 && !list.busy && list.problem.is_none() {
            c.load.push(thread);
        }
        if list.pages == 0 {
            if list.problem.is_some() {
                self.end_of(ui, list, thread, c);
            } else {
                small(ui, "Loading the replies", FAINT);
            }
            return;
        }
        if !list.last && button(ui, if list.busy { "Loading" } else { "Show older replies" }, Tone::Quiet).clicked() {
            c.load.push(thread);
        }
        for reply in &mut list.items {
            self.comment(ui, reply, c, false);
        }
    }
}

impl View {
    fn step(&mut self, by: i32) {
        let n = self.pictures.len() as i32;
        if n > 0 {
            self.picture = (self.picture as i32 + by).rem_euclid(n) as usize;
        }
    }
}

/// The arrows on the sides of a picture.
fn steps(ui: &mut Ui, rect: Rect, v: &mut View) {
    let y = rect.center().y;
    for (x, icon, by, name) in [(rect.left() + 30.0, Icon::Left, -1, "Previous picture"), (rect.right() - 30.0, Icon::Right, 1, "Next picture")] {
        let place = Rect::from_center_size(pos2(x, y), vec2(38.0, 46.0));
        if icon_button_at(ui, place, name, icon, Tone::Plain, name).clicked() {
            v.step(by);
        }
    }
    let label = format!("{} of {}", v.picture + 1, v.pictures.len());
    let g = one_line(ui, &label, t::bold(13.5), PAPER, 90.0);
    let back = Rect::from_min_size(rect.right_bottom() - g.size() - vec2(26.0, 18.0), g.size() + vec2(16.0, 8.0));
    ui.painter().rect_filled(back, 6, INK.gamma_multiply(0.85));
    ui.painter().galley(back.min + vec2(8.0, 4.0), g, PAPER);
}

/// The description. A long one starts folded, so that the comments are near.
fn about(ui: &mut Ui, v: &mut View, c: &mut Clicked) {
    if v.about.is_empty() {
        return;
    }
    heading(ui, "About", 25.0);
    let long = v.about_height > FOLDED + 60.0;
    let folded = !v.unfolded && (long || v.about_height == 0.0);
    let top = ui.cursor().min;
    let width = ui.available_width().max(0.0);
    let seen = Rect::from_min_size(top, vec2(width, if folded { FOLDED } else { v.about_height }));
    if v.about_width == width && !ui.is_rect_visible(seen.expand(100.0)) {
        ui.allocate_exact_size(vec2(width, seen.height().min(v.about_height)), Sense::hover());
        if long {
            button(ui, if v.unfolded { "Show less" } else { "Read more" }, Tone::Quiet);
        }
        ui.add_space(14.0);
        return;
    }
    let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(top, vec2(width, TALL))).layout(Layout::top_down(Align::Min)));
    let shown = Rect::from_min_size(top, vec2(width, if folded { FOLDED } else { TALL }));
    child.set_clip_rect(shown.intersect(ui.clip_rect()));
    let link = rich(&mut child, &v.about, PAPER.gamma_multiply(0.92));
    (v.about_width, v.about_height) = (width, child.min_rect().height());
    let height = if folded { FOLDED.min(v.about_height) } else { v.about_height };
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    c.link = c.link.take().or(link);
    if folded && long {
        // The text fades into the background.
        let mut m = Mesh::default();
        let fade = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 56.0), rect.max);
        for (p, color) in [(fade.left_top(), Color32::TRANSPARENT), (fade.right_top(), Color32::TRANSPARENT), (fade.right_bottom(), NIGHT), (fade.left_bottom(), NIGHT)] {
            m.colored_vertex(p, color);
        }
        m.add_triangle(0, 1, 2);
        m.add_triangle(0, 2, 3);
        ui.painter().add(m);
    }
    if long && button(ui, if v.unfolded { "Show less" } else { "Read more" }, Tone::Quiet).clicked() {
        v.unfolded = !v.unfolded;
    }
    ui.add_space(14.0);
}

/// One line that helps to see if the mod works.
fn summary(ui: &mut Ui, list: &Posts, since: i64) {
    if list.pages == 0 {
        return;
    }
    if list.items.is_empty() {
        text(ui, "Nobody has written a comment yet.", LILAC);
        return;
    }
    let new: Vec<&Item> = list.items.iter().filter(|i| since == 0 || i.post.added >= since).collect();
    let count = |f: fn(&Item) -> bool| new.iter().filter(|i| f(i)).count();
    // The words of the author are often about old problems.
    let (problems, good) = (count(|i| i.problem && !i.post.by_mod_author), count(|i| i.good && !i.problem));
    let more = !list.last && new.len() == list.items.len();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 2.0);
        ui.spacing_mut().interact_size.y = 20.0;
        let mut say = |s: String, color: Color32| drop(ui.label(egui::RichText::new(s).font(t::body(15.5)).color(color)));
        let amount = if since == 0 {
            format!("{}, newest first.", plural(list.total as usize, "comment"))
        } else if new.is_empty() {
            format!("{}, newest first. All are older than the latest file.", plural(list.total as usize, "comment"))
        } else {
            let at_least = if more { "At least " } else { "" };
            format!("{at_least}{} since the latest file came out {}.", plural(new.len(), "comment"), ago(since))
        };
        say(amount, LILAC);
        if problems > 0 {
            say(format!("{problems} mention{} a problem.", if problems == 1 { "s" } else { "" }), CORAL);
        }
        if good > 0 {
            say(format!("{good} say{} that it works or is fixed.", if good == 1 { "s" } else { "" }), SKY);
        }
    });
}

/// A line with words in it.
fn divide(ui: &mut Ui, label: &str) {
    let g = one_line(ui, label, t::bold(13.5), LILAC, ui.available_width() - 40.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let y = r.center().y;
    ui.painter().galley(pos2(r.left(), y - g.size().y / 2.0), g.clone(), LILAC);
    ui.painter().hline(r.left() + g.size().x + 12.0..=r.right(), y, Stroke::new(1.0, SEAM));
}

