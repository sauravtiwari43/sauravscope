//! Colours, type and widget styling.
//!
//! Colour is reserved for file types. Everything else is neutral, so the map
//! stays the only colourful thing on screen.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme,
    Visuals,
};
use sauravscope::category::{CATEGORY_COUNT, Category};
use std::sync::Arc;

#[derive(Clone)]
pub struct Colors {
    pub dark: bool,
    pub canvas: Color32,
    pub panel: Color32,
    pub raised: Color32,
    pub raised_hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub danger: Color32,
    pub warn: Color32,
    cats: [Color32; CATEGORY_COUNT],
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

// The eight hues are a palette checked for colour-blind separation on these
// surfaces, one set per theme. "Other" is a neutral grey.
const DARK: Colors = Colors {
    dark: true,
    canvas: rgb(0x0f1012),
    panel: rgb(0x191a1d),
    raised: rgb(0x26282c),
    raised_hover: rgb(0x32353a),
    line: rgb(0x303236),
    text: rgb(0xefefef),
    dim: rgb(0xa2a5ab),
    danger: rgb(0xeb6263),
    warn: rgb(0xfbb315),
    cats: [
        rgb(0x338ced),
        rgb(0xe76624),
        rgb(0x00a888),
        rgb(0xd28e05),
        rgb(0xe24d8b),
        rgb(0x0aac23),
        rgb(0x9887ef),
        rgb(0xeb6263),
        rgb(0x73767d),
    ],
};

const LIGHT: Colors = Colors {
    dark: false,
    canvas: rgb(0xeceef1),
    panel: rgb(0xffffff),
    raised: rgb(0xeff0f2),
    raised_hover: rgb(0xe2e4e8),
    line: rgb(0xdfe1e5),
    text: rgb(0x191919),
    dim: rgb(0x5f6368),
    danger: rgb(0xc62f30),
    warn: rgb(0x8a5a00),
    cats: [
        rgb(0x257de0),
        rgb(0xf47230),
        rgb(0x00b894),
        rgb(0xf2a600),
        rgb(0xee7fac),
        rgb(0x008a17),
        rgb(0x6a4ce2),
        rgb(0xec4647),
        rgb(0x9a9ea6),
    ],
};

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn luminance(c: Color32) -> f32 {
    let l = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
}

impl Colors {
    pub fn of(ctx: &egui::Context) -> &'static Colors {
        match ctx.theme() {
            Theme::Dark => &DARK,
            Theme::Light => &LIGHT,
        }
    }
    pub fn category(&self, c: Category) -> Color32 {
        self.cats[c as usize]
    }
    /// Folder background: one small step per level, so nesting reads without lines.
    pub fn folder(&self, depth: u16) -> Color32 {
        let t = depth.min(6) as f32 / 6.0;
        if self.dark { mix(rgb(0x202226), rgb(0x3c4047), t) } else { mix(rgb(0xffffff), rgb(0xd3d7dd), t) }
    }
    /// White on deep colours, black on bright ones.
    pub fn ink_on(&self, fill: Color32) -> Color32 {
        let l = luminance(fill);
        if 1.05 / (l + 0.05) >= (l + 0.05) / 0.05 * 0.55 { Color32::WHITE } else { rgb(0x0b0b0b) }
    }
}

pub fn icons() -> FontFamily {
    FontFamily::Name("icons".into())
}
pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, semibold())
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn icon(size: f32) -> FontId {
    FontId::new(size, icons())
}

#[cfg(windows)]
const TEXT_FONT: &[&str] = &["segoeui.ttf"];
#[cfg(windows)]
const SEMIBOLD_FONT: &[&str] = &["seguisb.ttf", "segoeuib.ttf"];
#[cfg(windows)]
const WIDE_FONTS: &[(&str, &[&str])] = &[
    ("cjk", &["msyh.ttc", "msgothic.ttc"]),
    ("hangul", &["malgun.ttf"]),
    ("indic", &["Nirmala.ttc", "Nirmala.ttf"]),
    ("symbols", &["seguisym.ttf"]),
];
#[cfg(target_os = "macos")]
const TEXT_FONT: &[&str] = &["SFNS.ttf", "HelveticaNeue.ttc"];
#[cfg(target_os = "macos")]
const SEMIBOLD_FONT: &[&str] = &["SFNS.ttf"];
#[cfg(target_os = "macos")]
const WIDE_FONTS: &[(&str, &[&str])] = &[
    ("cjk", &["Hiragino Sans GB.ttc", "PingFang.ttc", "STHeiti Light.ttc"]),
    ("hangul", &["AppleSDGothicNeo.ttc"]),
    ("indic", &["Kohinoor.ttc", "Supplemental/DevanagariMT.ttc"]),
    ("other", &["Supplemental/Arial Unicode.ttf"]),
    ("symbols", &["Apple Symbols.ttf"]),
];

/// Uses the fonts the system already has. `wide` adds the large Asian and Indic
/// fonts, which are only worth their memory once a file name needs them.
pub fn install_fonts(ctx: &egui::Context, wide: bool) {
    #[cfg(windows)]
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()) + r"\Fonts\";
    #[cfg(target_os = "macos")]
    let dir = "/System/Library/Fonts/";
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, key: &str, files: &[&str]| -> bool {
        files.iter().any(|f| match std::fs::read(format!("{dir}{f}")) {
            Ok(data) => {
                fonts.font_data.insert(key.into(), Arc::new(FontData::from_owned(data)));
                true
            }
            Err(_) => false,
        })
    };
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let mut text = Vec::new();
    let mut heavy = Vec::new();
    if add(&mut fonts, "text", TEXT_FONT) {
        text.push("text".to_owned());
    }
    if add(&mut fonts, "semibold", SEMIBOLD_FONT) {
        // The Mac font holds every weight in one file.
        #[cfg(target_os = "macos")]
        if let Some(f) = fonts.font_data.get_mut("semibold") {
            Arc::make_mut(f).tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", 600.0)]);
        }
        heavy.push("semibold".to_owned());
    }
    let mut rest = fallback;
    if wide {
        for &(key, files) in WIDE_FONTS {
            if add(&mut fonts, key, files) {
                rest.push(key.to_owned());
            }
        }
    }
    text.extend(rest.iter().cloned());
    heavy.extend(text.iter().cloned());
    let mut symbol = Vec::new();
    #[cfg(windows)]
    let found = add(&mut fonts, "icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    // Other systems have no such font, so the app brings its own icons.
    #[cfg(not(windows))]
    let found = {
        let own = FontData::from_static(include_bytes!("../assets/icons.ttf"));
        fonts.font_data.insert("icons".into(), Arc::new(own)).is_none()
    };
    if found {
        symbol.push("icons".to_owned());
    }
    symbol.extend(rest);
    fonts.families.insert(FontFamily::Proportional, text);
    fonts.families.insert(semibold(), heavy);
    fonts.families.insert(icons(), symbol);
    ctx.set_fonts(fonts);
}

pub fn install_style(ctx: &egui::Context) {
    for (theme, c) in [(Theme::Dark, &DARK), (Theme::Light, &LIGHT)] {
        let mut v = if c.dark { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = c.panel;
        v.window_fill = c.panel;
        v.window_stroke = Stroke::new(1.0, c.line);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        let shade = Color32::from_black_alpha(if c.dark { 120 } else { 40 });
        v.window_shadow = Shadow { offset: [0, 12], blur: 36, spread: 0, color: shade };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: shade };
        v.extreme_bg_color = c.raised;
        v.faint_bg_color = c.raised;
        v.text_edit_bg_color = Some(c.raised);
        v.weak_text_color = Some(c.dim);
        v.selection.bg_fill = if c.dark { rgb(0x1b4a7d) } else { rgb(0xb6d5f8) };
        v.selection.stroke = Stroke::new(1.0, c.text);
        v.hyperlink_color = c.category(Category::Video);
        v.error_fg_color = c.danger;
        v.warn_fg_color = c.warn;
        for (w, fill) in [
            (&mut v.widgets.noninteractive, c.panel),
            (&mut v.widgets.inactive, c.raised),
            (&mut v.widgets.hovered, c.raised_hover),
            (&mut v.widgets.active, c.raised_hover),
            (&mut v.widgets.open, c.raised_hover),
        ] {
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.fg_stroke = Stroke::new(1.0, c.text);
            w.corner_radius = CornerRadius::same(6);
            w.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c.line);
        ctx.style_mut_of(theme, |s| {
            s.visuals = v;
            s.spacing.item_spacing = egui::vec2(8.0, 6.0);
            s.spacing.button_padding = egui::vec2(10.0, 6.0);
            s.spacing.menu_margin = egui::Margin::same(6);
            s.interaction.selectable_labels = false;
            s.interaction.tooltip_delay = 0.35;
            s.text_styles = [
                (TextStyle::Small, regular(11.5)),
                (TextStyle::Body, regular(13.5)),
                (TextStyle::Button, regular(13.5)),
                (TextStyle::Heading, bold(20.0)),
                (TextStyle::Monospace, FontId::monospace(12.5)),
            ]
            .into();
        });
    }
}
