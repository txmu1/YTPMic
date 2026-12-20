//! Оформление по образцу Даниила (лаунчер «VODKA»): боковое меню, светлее — панель со строками настроек,
//! снизу полоса статуса с большой кнопкой. Акцент — коричневый цвет кляксы из логотипа (Fable Checker).
//! Шрифты Fira Sans (SIL OFL 1.1).

use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Stroke, vec2};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1c);
pub const PANEL: Color32 = Color32::from_rgb(0x25, 0x25, 0x28);
pub const ROW_HI: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x30);
pub const NAV_SEL: Color32 = Color32::from_rgb(0x30, 0x30, 0x34);
pub const FIELD: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1f);
pub const HOVER: Color32 = Color32::from_rgb(0x36, 0x36, 0x3a);
pub const LINE: Color32 = Color32::from_rgb(0x34, 0x34, 0x38);
pub const RAIL: Color32 = Color32::from_rgb(0x3b, 0x3b, 0x40);
pub const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf1, 0xef);
pub const MUTED: Color32 = Color32::from_rgb(0x9d, 0x9b, 0x98);
pub const DIM: Color32 = Color32::from_rgb(0x6d, 0x6b, 0x69);
/// Коричневый акцент (клякса логотипа #8B4B1B, для кнопок чуть светлее).
pub const ACCENT: Color32 = Color32::from_rgb(0x9a, 0x54, 0x22);
pub const ACCENT_HI: Color32 = Color32::from_rgb(0xb0, 0x64, 0x2a);
/// Медный оттенок для мелких знаков и текста на тёмном.
pub const ACCENT_LIGHT: Color32 = Color32::from_rgb(0xd4, 0x8c, 0x52);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x4a, 0x2c, 0x16);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0xff, 0xf1, 0xe4);
pub const RED: Color32 = Color32::from_rgb(0xe5, 0x48, 0x4d);
pub const GREEN: Color32 = Color32::from_rgb(0x48, 0xc0, 0x6c);

pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

#[allow(dead_code)]
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let add = |fonts: &mut egui::FontDefinitions, name: &str, data: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_static(data)));
    };
    add(&mut fonts, "fira", include_bytes!("../assets/fonts/FiraSans-Regular.ttf"));
    add(&mut fonts, "fira-medium", include_bytes!("../assets/fonts/FiraSans-Medium.ttf"));
    add(&mut fonts, "fira-semibold", include_bytes!("../assets/fonts/FiraSans-SemiBold.ttf"));
    add(&mut fonts, "fira-xc", include_bytes!("../assets/fonts/FiraSansExtraCondensed-ExtraBold.ttf"));
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let family = |first: &str| {
        let mut v = vec![first.to_string()];
        v.extend(fallback.iter().cloned());
        v
    };
    fonts.families.insert(FontFamily::Proportional, family("fira"));
    fonts.families.insert(FontFamily::Name("title".into()), family("fira-xc"));
    fonts.families.insert(FontFamily::Name("bold".into()), family("fira-semibold"));
    fonts.families.insert(FontFamily::Name("medium".into()), family("fira-medium"));
    ctx.set_fonts(fonts);

    ctx.all_styles_mut(|style| {
        style.visuals = egui::Visuals::dark();
        let v = &mut style.visuals;
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = FIELD;
        v.faint_bg_color = ROW_HI;
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, ON_ACCENT);
        v.hyperlink_color = ACCENT_LIGHT;
        v.window_stroke = Stroke::new(1.0, LINE);
        v.window_corner_radius = CornerRadius::same(14);
        v.menu_corner_radius = CornerRadius::same(10);
        v.slider_trailing_fill = true;
        let w = &mut v.widgets;
        for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            s.corner_radius = CornerRadius::same(8);
            s.expansion = 0.0;
        }
        w.noninteractive.bg_fill = PANEL;
        w.noninteractive.weak_bg_fill = PANEL;
        w.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.bg_fill = FIELD;
        w.inactive.weak_bg_fill = FIELD;
        w.inactive.bg_stroke = Stroke::NONE;
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = HOVER;
        w.hovered.weak_bg_fill = HOVER;
        w.hovered.bg_stroke = Stroke::new(1.0, ACCENT_DIM);
        w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        w.active.bg_fill = ACCENT;
        w.active.weak_bg_fill = HOVER;
        w.active.bg_stroke = Stroke::new(1.0, ACCENT);
        w.active.fg_stroke = Stroke::new(1.0, TEXT);
        w.open.bg_fill = HOVER;
        w.open.weak_bg_fill = HOVER;
        w.open.bg_stroke = Stroke::new(1.0, ACCENT_DIM);
        w.open.fg_stroke = Stroke::new(1.0, TEXT);
        style.spacing.item_spacing = vec2(10.0, 8.0);
        style.spacing.button_padding = vec2(14.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.spacing.combo_height = 320.0;
        style.text_styles.insert(egui::TextStyle::Body, body(14.5));
        style.text_styles.insert(egui::TextStyle::Button, bold(14.0));
        style.text_styles.insert(egui::TextStyle::Small, body(12.0));
        style.text_styles.insert(egui::TextStyle::Heading, bold(22.0));
    });
}

/// Логотип YTP Mic (клякса и надпись, белый вариант) — заранее уменьшенный до 420×204, сырые RGBA.
pub fn logo_image() -> egui::ColorImage {
    egui::ColorImage::from_rgba_unmultiplied([420, 204], include_bytes!("../assets/logo/logo_420x204.rgba"))
}

/// Значок окна: клякса из логотипа.
pub fn icon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!("../assets/logo/icon_64.rgba").to_vec(), width: 64, height: 64 }
}
