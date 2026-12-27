//! Colors, type and spacing. Violet night, with one amethyst accent.

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, TextStyle, Theme, Vec2, vec2,
};
use std::sync::Arc;

/// The deepest layer: the top strip, fields, the space behind pictures.
pub const INK: Color32 = Color32::from_rgb(0x15, 0x10, 0x1E);
/// The window.
pub const NIGHT: Color32 = Color32::from_rgb(0x1D, 0x17, 0x2A);
/// Rows and buttons.
pub const DUSK: Color32 = Color32::from_rgb(0x27, 0x1F, 0x38);
/// Under the pointer.
pub const VELVET: Color32 = Color32::from_rgb(0x34, 0x2A, 0x4A);
/// Lines and borders.
pub const SEAM: Color32 = Color32::from_rgb(0x45, 0x39, 0x60);
/// Second text color.
pub const LILAC: Color32 = Color32::from_rgb(0xB9, 0xAB, 0xD1);
pub const FAINT: Color32 = Color32::from_rgb(0x8B, 0x7D, 0xA5);
/// Main text.
pub const PAPER: Color32 = Color32::from_rgb(0xF4, 0xEF, 0xFB);
/// The bolt, and the main action.
pub const AMETHYST: Color32 = Color32::from_rgb(0xAE, 0x91, 0xFF);
pub const AMETHYST_LIGHT: Color32 = Color32::from_rgb(0xC6, 0xB1, 0xFF);
/// Problems.
pub const CORAL: Color32 = Color32::from_rgb(0xFF, 0x93, 0x82);
/// "Works" and "fixed" in comments.
pub const SKY: Color32 = Color32::from_rgb(0x8E, 0xD1, 0xFF);

pub const RADIUS: u8 = 8;
/// Lines of text and lists do not get wider than this on a large monitor.
pub const CONTENT_MAX: f32 = 1320.0;

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

pub fn apply(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    for (name, data) in [
        ("body", include_bytes!("../../assets/fonts/SofiaSans_400Regular.ttf") as &[u8]),
        ("bold", include_bytes!("../../assets/fonts/SofiaSans_600SemiBold.ttf")),
        ("title", include_bytes!("../../assets/fonts/SofiaSansExtraCondensed_600SemiBold.ttf")),
    ] {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(data)));
    }
    // The default fonts stay behind ours. They have symbols and emoji.
    let others = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    for (family, first) in [
        (FontFamily::Proportional, "body"),
        (FontFamily::Name("bold".into()), "bold"),
        (FontFamily::Name("title".into()), "title"),
    ] {
        fonts.families.insert(family, std::iter::once(first.to_owned()).chain(others.iter().cloned()).collect());
    }
    ctx.set_fonts(fonts);
    ctx.set_theme(Theme::Dark);
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Heading, title(30.0)),
            (TextStyle::Body, body(15.5)),
            (TextStyle::Button, bold(15.0)),
            (TextStyle::Small, body(13.5)),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.button_padding = vec2(12.0, 7.0);
        s.spacing.interact_size = Vec2::new(40.0, 34.0);
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.combo_height = 420.0;
        s.spacing.icon_width = 20.0;
        s.spacing.icon_width_inner = 12.0;
        s.spacing.icon_spacing = 8.0;
        s.spacing.scroll.floating = false;
        s.spacing.scroll.foreground_color = false; // the handle has the color in bg_fill
        s.spacing.scroll.bar_width = 9.0;
        s.spacing.scroll.bar_inner_margin = 5.0;
        s.spacing.scroll.bar_outer_margin = 3.0;
        s.interaction.selectable_labels = false;
        s.interaction.tooltip_delay = 0.35;
        s.animation_time = 0.14;

        let v = &mut s.visuals;
        v.dark_mode = true;
        v.panel_fill = NIGHT;
        v.window_fill = DUSK;
        v.window_stroke = Stroke::new(1.0, SEAM);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(RADIUS);
        v.extreme_bg_color = INK;
        v.text_edit_bg_color = Some(INK);
        v.faint_bg_color = DUSK;
        v.hyperlink_color = AMETHYST_LIGHT;
        v.override_text_color = None;
        v.selection.bg_fill = Color32::from_rgb(0x5B, 0x46, 0x96);
        v.selection.stroke = Stroke::new(1.5, AMETHYST);
        v.popup_shadow = egui::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(110) };
        v.window_shadow = v.popup_shadow;
        v.disabled_alpha = 0.45;
        v.button_frame = true;
        let w = &mut v.widgets;
        for (state, fill, line, text) in [
            (&mut w.noninteractive, DUSK, SEAM, PAPER),
            (&mut w.inactive, INK, SEAM, PAPER),
            (&mut w.hovered, VELVET, LILAC, PAPER),
            (&mut w.active, INK, AMETHYST, PAPER),
            (&mut w.open, VELVET, AMETHYST, PAPER),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(1.0, line);
            state.fg_stroke = Stroke::new(1.0, text);
            state.corner_radius = CornerRadius::same(RADIUS);
            state.expansion = 0.0;
        }
        w.inactive.bg_fill = SEAM;
        w.hovered.bg_fill = Color32::from_rgb(0x5E, 0x4F, 0x82);
        w.active.bg_fill = Color32::from_rgb(0x7C, 0x6A, 0xA8);
    });
}
