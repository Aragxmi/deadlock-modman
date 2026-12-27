//! Shared widgets. They are painted by hand, so that they look the same everywhere.

use super::theme::{self as t, AMETHYST, AMETHYST_LIGHT, CORAL, DUSK, INK, LILAC, PAPER, SEAM, VELVET};
use crate::richtext::{Block, Kind, Mark};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Galley, Label, Layout, Painter, Pos2, Rect, Response, RichText, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, Role, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use std::sync::Arc;

pub const BUTTON_HEIGHT: f32 = 36.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The one main action of a place.
    Main,
    Plain,
    /// No border until the pointer is over it.
    Quiet,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Dots,
    Comment,
    Back,
    Close,
    Play,
    Left,
    Right,
    Up,
    Down,
}

/// Text on one line. It ends in "…" if there is no room.
pub fn one_line(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    lines(ui, text, font, color, width, 1)
}

pub fn lines(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.replace(['\n', '\r'], " "), font, color, width.max(8.0));
    job.wrap = TextWrapping { max_width: width.max(8.0), max_rows: rows, break_anywhere: rows == 1, ..TextWrapping::default() };
    ui.painter().layout_job(job)
}

/// One line of text that takes the full width. The full text shows as a tooltip.
pub fn line(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    let galley = one_line(ui, text, font, color, ui.available_width());
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), galley.size().y), Sense::hover());
    ui.painter().galley(rect.min, galley.clone(), color);
    r.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    if galley.elided { r.on_hover_text(text) } else { r }
}

/// Text that wraps.
pub fn text(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    ui.add(Label::new(RichText::new(text).color(color)).wrap())
}

pub fn small(ui: &mut Ui, text: impl Into<String>, color: Color32) -> Response {
    ui.add(Label::new(RichText::new(text).font(t::body(14.0)).color(color)).wrap())
}

pub fn heading(ui: &mut Ui, text: impl Into<String>, size: f32) -> Response {
    ui.add(Label::new(RichText::new(text).font(t::title(size)).color(PAPER)).wrap())
}

pub fn rule(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, SEAM));
}

fn focus_ring(p: &Painter, r: &Response, rect: Rect, radius: u8) {
    if r.has_focus() {
        p.rect_stroke(rect.expand(2.0), radius + 2, Stroke::new(2.0, AMETHYST_LIGHT), StrokeKind::Outside);
    }
}

fn tone_colors(tone: Tone, r: &Response) -> (Color32, Color32, Color32) {
    let (over, down) = (r.hovered(), r.is_pointer_button_down_on());
    match tone {
        Tone::Main => (if down { Color32::from_rgb(0x95, 0x78, 0xE6) } else if over { AMETHYST_LIGHT } else { AMETHYST }, Color32::TRANSPARENT, INK),
        Tone::Plain => (if down { INK } else if over { VELVET } else { DUSK }, if over { LILAC } else { SEAM }, PAPER),
        Tone::Quiet => (if down { INK } else if over { VELVET } else { Color32::TRANSPARENT }, Color32::TRANSPARENT, if over { PAPER } else { LILAC }),
        Tone::Danger => (if over { CORAL } else { Color32::TRANSPARENT }, CORAL, if over { INK } else { CORAL }),
    }
}

pub fn button_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.into(), t::bold(15.0), PAPER).size().x.ceil() + 28.0
}

pub fn button(ui: &mut Ui, text: &str, tone: Tone) -> Response {
    let size = vec2(button_width(ui, text), BUTTON_HEIGHT);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    paint_button(ui, rect, &r, text, tone);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A button that can be off. In a row that wraps, it goes to the next line when there is no room.
pub fn button_if(ui: &mut Ui, enabled: bool, text: &str, tone: Tone) -> Response {
    if ui.layout().main_wrap() && ui.available_size_before_wrap().x < button_width(ui, text) {
        ui.end_row();
    }
    ui.add_enabled_ui(enabled, |ui| button(ui, text, tone)).inner
}

/// A button at a fixed place.
pub fn button_at(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, text: &str, tone: Tone) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    paint_button(ui, rect, &r, text, tone);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

fn paint_button(ui: &Ui, rect: Rect, r: &Response, text: &str, tone: Tone) {
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), text));
    if ui.is_rect_visible(rect) {
        let (fill, border, ink) = tone_colors(tone, r);
        let p = ui.painter();
        p.rect(rect, t::RADIUS, fill, Stroke::new(1.0, border), StrokeKind::Inside);
        let galley = one_line(ui, text, t::bold(15.0), ink, rect.width() - 10.0);
        p.galley(rect.center() - galley.size() / 2.0 + vec2(0.0, 0.5), galley, ink);
        focus_ring(p, r, rect, t::RADIUS);
    }
}

pub fn icon_button_at(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, icon: Icon, tone: Tone, name: &str) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    let (fill, border, ink) = tone_colors(tone, &r);
    ui.painter().rect(rect, t::RADIUS, fill, Stroke::new(1.0, border), StrokeKind::Inside);
    paint_icon(ui.painter(), rect.center(), icon, ink);
    focus_ring(ui.painter(), &r, rect, t::RADIUS);
    r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(name)
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tone: Tone, name: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(BUTTON_HEIGHT), Sense::hover());
    icon_button_at(ui, rect, name, icon, tone, name)
}

pub fn paint_icon(p: &Painter, c: Pos2, icon: Icon, color: Color32) {
    let s = Stroke::new(1.8, color);
    let at = |x: f32, y: f32| c + vec2(x, y);
    match icon {
        Icon::Dots => {
            for y in [-6.0, 0.0, 6.0] {
                p.circle_filled(at(0.0, y), 1.9, color);
            }
        }
        Icon::Comment => {
            p.rect_stroke(Rect::from_center_size(at(0.0, -1.5), vec2(17.0, 12.5)), 3.5, s, StrokeKind::Middle);
            p.line(vec![at(-4.5, 4.7), at(-4.5, 9.0), at(0.0, 4.9)], s);
        }
        Icon::Back => {
            p.line(vec![at(-1.0, -6.0), at(-7.0, 0.0), at(-1.0, 6.0)], s);
            p.line_segment([at(-6.5, 0.0), at(7.0, 0.0)], s);
        }
        Icon::Close => {
            p.line_segment([at(-5.0, -5.0), at(5.0, 5.0)], s);
            p.line_segment([at(-5.0, 5.0), at(5.0, -5.0)], s);
        }
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(vec![at(-3.5, -6.0), at(6.5, 0.0), at(-3.5, 6.0)], color, Stroke::NONE));
        }
        Icon::Left => drop(p.line(vec![at(3.0, -6.0), at(-3.0, 0.0), at(3.0, 6.0)], s)),
        Icon::Up => drop(p.line(vec![at(-5.0, 2.5), at(0.0, -2.5), at(5.0, 2.5)], s)),
        Icon::Down => drop(p.line(vec![at(-5.0, -2.5), at(0.0, 2.5), at(5.0, -2.5)], s)),
        Icon::Right => drop(p.line(vec![at(-3.0, -6.0), at(3.0, 0.0), at(-3.0, 6.0)], s)),
    }
}

/// An on/off switch in the form of a deadbolt. The bolt slides into the strike when it is on.
pub fn bolt_at(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, on: bool, enabled: bool, name: &str) -> Response {
    let id = ui.scope_id().with(id);
    let r = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, on, name));
    let travel = ui.ctx().animate_bool_with_time(id, on, 0.16);
    if ui.is_rect_visible(rect) {
        paint_bolt(ui.painter(), rect, travel, enabled, r.hovered() && enabled);
        focus_ring(ui.painter(), &r, rect, t::RADIUS);
    }
    if enabled { r.on_hover_cursor(CursorIcon::PointingHand) } else { r }
}

fn mix(a: Color32, b: Color32, by: f32) -> Color32 {
    a.lerp_to_gamma(b, by.clamp(0.0, 1.0))
}

pub fn paint_bolt(p: &Painter, r: Rect, travel: f32, enabled: bool, hover: bool) {
    let h = r.height();
    let radius = CornerRadius::same((h * 0.16).round().clamp(3.0, 12.0) as u8);
    let strike_w = h * 0.5;
    let gap = (h * 0.12).max(2.5);
    let case = Rect::from_min_max(r.min, pos2(r.right() - strike_w - gap, r.bottom()));
    let strike = Rect::from_min_max(pos2(r.right() - strike_w, r.top()), r.max);
    let edge = Stroke::new(1.0, if hover { LILAC } else { SEAM });
    for part in [case, strike] {
        p.rect(part, radius, if hover { VELVET } else { DUSK }, edge, StrokeKind::Inside);
    }
    let slot_h = (h * 0.44).round();
    let slot = |a: f32, b: f32| Rect::from_min_max(pos2(a, r.center().y - slot_h / 2.0), pos2(b, r.center().y + slot_h / 2.0));
    let inner = CornerRadius::same((h * 0.06).round() as u8);
    p.rect_filled(slot(case.left() + h * 0.2, case.right() - 1.0), CornerRadius { ne: 0, se: 0, ..inner }, INK);
    p.rect_filled(slot(strike.left() + 1.0, strike.left() + strike_w * 0.66), CornerRadius { nw: 0, sw: 0, ..inner }, INK);

    let length = case.width() * 0.62;
    let (start, end) = (case.left() + h * 0.26, strike.left() + strike_w * 0.56 - length);
    let x = start + (end - start) * travel;
    let bolt_h = slot_h - (h * 0.1).max(2.0);
    let off = Color32::from_rgb(0x7C, 0x6F, 0x97);
    let strength = if enabled { travel } else { travel * 0.3 };
    let body = Rect::from_min_size(pos2(x, r.center().y - bolt_h / 2.0), vec2(length, bolt_h));
    p.rect_filled(body, inner, mix(off, AMETHYST, strength));
    let knob = Rect::from_center_size(pos2(x + length * 0.3, r.center().y), vec2((h * 0.15).max(3.5), h * 0.7));
    p.rect(knob, CornerRadius::same((knob.width() / 2.0) as u8), mix(LILAC, PAPER, strength), Stroke::new(1.0, INK), StrokeKind::Outside);
}

/// A check box at a fixed place.
pub fn check_at(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, on: bool, name: &str) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, ui.is_enabled(), on, name));
    let b = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
    let p = ui.painter();
    p.rect(b, 5, if on { AMETHYST } else { INK }, Stroke::new(1.5, if on || r.hovered() { AMETHYST_LIGHT } else { t::FAINT }), StrokeKind::Inside);
    if on {
        let at = |x: f32, y: f32| b.center() + vec2(x, y);
        p.line(vec![at(-4.5, 0.0), at(-1.5, 3.5), at(5.0, -4.0)], Stroke::new(2.2, INK));
    }
    focus_ring(p, &r, b, 5);
    r.on_hover_cursor(CursorIcon::PointingHand)
}

/// A check box with a line of text.
pub fn check(ui: &mut Ui, on: bool, name: &str) -> bool {
    let mut value = on;
    ui.add(egui::Checkbox::new(&mut value, RichText::new(name).color(PAPER)));
    value != on
}

/// Put content in the middle of a wide window, with a limit on its width.
pub fn centered<R>(ui: &mut Ui, max: f32, margin: f32, content: impl FnOnce(&mut Ui) -> R) -> R {
    let full = ui.available_rect_before_wrap();
    let width = (full.width() - 2.0 * margin).min(max).max(120.0);
    let left = full.left() + ((full.width() - width) / 2.0).max(margin);
    let rect = Rect::from_min_size(pos2(left, full.top()), vec2(width, full.height()));
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
    let out = content(&mut child);
    ui.advance_cursor_after_rect(Rect::from_min_max(full.min, pos2(full.right().min(full.left() + full.width()), child.min_rect().bottom())));
    out
}

/// Draw text from GameBanana. Returns the link that the user clicked.
pub fn rich(ui: &mut Ui, blocks: &[Block], color: Color32) -> Option<String> {
    let mut clicked = None;
    for block in blocks {
        let (indent, font_size) = match block.kind {
            Kind::Item(depth) => (18.0 * f32::from(depth), 15.5),
            Kind::Quote | Kind::Code => (14.0, 15.0),
            Kind::Heading => (0.0, 21.0),
            Kind::Text => (0.0, 15.5),
        };
        if block.kind == Kind::Heading {
            ui.add_space(5.0);
        }
        let full = ui.available_rect_before_wrap();
        // The label uses this height for its first row, and the block grows with the text.
        let inner = Rect::from_min_size(full.min + vec2(indent, 0.0), vec2((full.width() - indent).max(60.0), font_size + 4.0));
        let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::left_to_right(Align::Min).with_main_wrap(true)));
        child.spacing_mut().item_spacing = Vec2::new(0.0, 2.0);
        for span in &block.spans {
            let font = match (block.kind, span.bold) {
                (Kind::Heading, _) => t::title(font_size),
                (Kind::Code, _) => FontId::monospace(13.5),
                (_, true) => t::bold(font_size),
                _ => t::body(font_size),
            };
            let mut rt = RichText::new(&span.text).font(font).color(match span.mark {
                Mark::Problem => CORAL,
                Mark::Good => t::SKY,
                Mark::None => color,
            });
            if span.italic {
                rt = rt.italics();
            }
            match &span.link {
                Some(link) => {
                    let r = child.add(Label::new(rt.color(AMETHYST_LIGHT).underline()).wrap().sense(Sense::click()));
                    if r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&**link).clicked() {
                        clicked = Some(link.to_string());
                    }
                }
                None => drop(child.add(Label::new(rt).wrap().selectable(true))),
            }
        }
        let used = child.min_rect();
        match block.kind {
            Kind::Item(_) => drop(ui.painter().circle_filled(pos2(inner.left() - 9.0, used.top() + 10.0), 2.3, LILAC)),
            Kind::Quote => drop(ui.painter().vline(inner.left() - 9.0, used.y_range(), Stroke::new(2.0, SEAM))),
            _ => {}
        }
        ui.advance_cursor_after_rect(Rect::from_min_max(full.min, used.max));
    }
    clicked
}

/// A small filled label, such as "Installed".
pub fn tag(p: &Painter, left_bottom: Pos2, label: &str, fill: Color32, ink: Color32) {
    let g = p.layout_no_wrap(label.into(), t::bold(13.0), ink);
    let rect = Rect::from_min_max(left_bottom - vec2(0.0, 24.0), left_bottom + vec2(g.size().x + 16.0, 0.0));
    p.rect_filled(rect, 6.0, fill);
    p.text(rect.center(), Align2::CENTER_CENTER, label, t::bold(13.0), ink);
}

/// Sounds get a waveform. Mods without a picture get a box.
pub fn no_picture(p: &Painter, r: Rect, sound: bool, seed: u64) {
    p.rect_filled(r, t::RADIUS, INK);
    if sound {
        let (n, step) = (21, r.width() * 0.7 / 21.0);
        let mut v = seed.wrapping_mul(2_654_435_761);
        for i in 0..n {
            v = v.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let shape = 1.0 - (i as f32 - 10.0).abs() / 21.0;
            let tall = r.height() * (0.1 + 0.5 * ((v >> 40) % 1000) as f32 / 1000.0 * shape);
            let x = r.left() + r.width() * 0.15 + i as f32 * step;
            p.rect_filled(Rect::from_min_size(pos2(x, r.center().y - tall / 2.0), vec2(step * 0.55, tall)), 1.5, SEAM);
        }
    } else {
        let s = r.height().min(r.width()) * 0.4;
        let b = Rect::from_center_size(r.center(), vec2(s * 1.2, s));
        p.rect_filled(b, 3.0, SEAM);
        p.hline(b.x_range(), b.top() + s * 0.3, Stroke::new((s * 0.07).max(1.5), INK));
        p.rect_filled(Rect::from_min_size(pos2(b.center().x - s * 0.14, b.top() + s * 0.3), vec2(s * 0.28, s * 0.2)), 1.0, INK);
    }
}

// Text for numbers and dates

pub fn size_text(n: u64) -> String {
    const K: f64 = 1024.0;
    let v = n as f64;
    match n {
        0 => "0 KB".into(),
        _ if v >= K * K * K => format!("{:.1} GB", v / (K * K * K)),
        _ if v >= 10.0 * K * K => format!("{:.0} MB", v / (K * K)),
        _ if v >= K * K => format!("{:.1} MB", v / (K * K)),
        _ => format!("{} KB", (v / K).ceil().max(1.0)),
    }
}

pub fn date_text(at: i64) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(at, 0).single() {
        Some(d) if at > 0 => d.format("%-d %b %Y").to_string(),
        _ => "unknown date".into(),
    }
}

/// "3 days ago". Older dates are written in full.
pub fn ago(at: i64) -> String {
    let s = chrono::Utc::now().timestamp() - at;
    let say = |n: i64, unit: &str| format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" });
    match s {
        _ if at <= 0 => "unknown date".into(),
        ..60 => "just now".into(),
        60..3600 => say(s / 60, "minute"),
        3600..86_400 => say(s / 3600, "hour"),
        86_400..2_592_000 => say(s / 86_400, "day"),
        _ => date_text(at),
    }
}

pub fn number(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub fn short_number(n: u64) -> String {
    match n {
        1_000_000.. => format!("{:.1}M", n as f64 / 1e6),
        10_000.. => format!("{}K", n / 1000),
        _ => number(n),
    }
}

pub fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_dates() {
        assert_eq!((number(1_234_567), number(999), short_number(271_661)), ("1,234,567".into(), "999".into(), "271K".into()));
        assert_eq!((size_text(0), size_text(1), size_text(33_849_842), size_text(5 << 30)), ("0 KB".into(), "1 KB".into(), "32 MB".into(), "5.0 GB".into()));
        let now = chrono::Utc::now().timestamp();
        assert_eq!((ago(now - 7200), ago(now + 50), ago(now - 90_000), ago(0)), ("2 hours ago".into(), "just now".into(), "1 day ago".into(), "unknown date".into()));
    }
}
