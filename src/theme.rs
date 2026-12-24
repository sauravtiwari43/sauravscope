//! Colours, type and widget styling.
//!
//! A look sets the surfaces, the block colours and how blocks are finished.
//! Every look is checked in `tests` for readable names and colours that can be
//! told apart.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Painter, Pos2, Rect, Shadow, Shape,
    Stroke, StrokeKind, TextStyle, Theme, ThemePreference, Visuals, pos2, vec2,
};
use sauravscope::category::{CATEGORY_COUNT, Category};
use sauravscope::paint::{Paint, SLOTS};
use std::sync::Arc;

/// The looks to choose from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Skin {
    #[default]
    Classic,
    Acrylic,
    Tinted,
    Aurora,
    Neon,
    Ocean,
    Sunset,
    Forest,
    Pastel,
}

impl Skin {
    pub const ALL: [Skin; 9] = [
        Skin::Classic,
        Skin::Acrylic,
        Skin::Tinted,
        Skin::Aurora,
        Skin::Neon,
        Skin::Ocean,
        Skin::Sunset,
        Skin::Forest,
        Skin::Pastel,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Skin::Classic => "Classic",
            Skin::Acrylic => "Acrylic glass",
            Skin::Tinted => "Tinted glass",
            Skin::Aurora => "Aurora",
            Skin::Neon => "Neon night",
            Skin::Ocean => "Ocean",
            Skin::Sunset => "Sunset",
            Skin::Forest => "Forest",
            Skin::Pastel => "Pastel paper",
        }
    }
    pub fn key(self) -> &'static str {
        self.label().split(' ').next().unwrap()
    }
    /// Whether it is always dark or always light; None if it comes in both.
    pub fn dark(self) -> Option<bool> {
        match self {
            Skin::Classic | Skin::Acrylic => None,
            Skin::Tinted | Skin::Aurora | Skin::Neon | Skin::Sunset => Some(true),
            Skin::Ocean | Skin::Forest | Skin::Pastel => Some(false),
        }
    }
    pub fn is_glass(self) -> bool {
        matches!(self, Skin::Acrylic | Skin::Tinted)
    }
}

/// Glass tints: name and colour. The first one is no tint.
pub const TINTS: [(&str, Color32); 7] = [
    ("None", Color32::TRANSPARENT),
    ("Blue", rgb(0x2f6fe0)),
    ("Teal", rgb(0x10a08c)),
    ("Green", rgb(0x3f9a3a)),
    ("Amber", rgb(0xd98a10)),
    ("Rose", rgb(0xd84a7a)),
    ("Violet", rgb(0x7d55e0)),
];

/// Everything the person can choose about colour.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    pub skin: Skin,
    /// Index into `TINTS`.
    pub tint: usize,
    /// How much shows through the glass, 0 to 1.
    pub clear: f32,
    /// Block colours that stay apart for colour-blind readers.
    pub distinct: bool,
    /// The system blurs what is behind the window.
    pub behind: bool,
}

/// How a block's face is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Finish {
    Flat,
    Glass,
    Gradient,
    Neon,
}

/// A soft spot of colour in a painted background: centre and radius as a share
/// of the window, and colour.
type Spot = (f32, f32, f32, u32);

#[derive(Clone)]
pub struct Colors {
    pub dark: bool,
    pub canvas: Color32,
    /// Menus and dialogs, and the ink on strong buttons. Never see-through.
    pub panel: Color32,
    pub raised: Color32,
    pub raised_hover: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub danger: Color32,
    pub warn: Color32,
    /// What bars and side panels put over the background.
    pub bar: Color32,
    /// The same for the space around the map.
    pub ground: Color32,
    folders: (Color32, Color32),
    cats: [Color32; CATEGORY_COUNT],
    /// Second colour of each gradient.
    ends: [Color32; CATEGORY_COUNT],
    hot: Color32,
    finish: Finish,
    /// Opacity of a block's face.
    face: f32,
    base: Color32,
    spots: &'static [Spot],
    /// How much of the painted background covers what the system shows.
    backdrop: f32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

fn veil(c: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (alpha * 255.0).round() as u8)
}

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_premultiplied(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()), m(a.a(), b.a()))
}

/// `top` seen over the solid colour `under`.
fn over(under: Color32, top: Color32) -> Color32 {
    let k = 1.0 - top.a() as f32 / 255.0;
    let m = |u: u8, t: u8| (u as f32 * k + t as f32).round().min(255.0) as u8;
    Color32::from_rgb(m(under.r(), top.r()), m(under.g(), top.g()), m(under.b(), top.b()))
}

fn luminance(c: Color32) -> f32 {
    let l = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * l(c.r()) + 0.7152 * l(c.g()) + 0.0722 * l(c.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

const INK: Color32 = rgb(0x0b0b0b);

/// The plain parts of a look.
struct Sheet {
    /// canvas, panel, raised, raised_hover, line
    surface: [u32; 5],
    /// text, dim, danger, warn
    ink: [u32; 4],
    folders: (u32, u32),
    cats: [u32; CATEGORY_COUNT],
    hot: u32,
}

// Order of the block colours: video, archives, images, documents, audio, code,
// apps, system, other.
const DARK: Sheet = Sheet {
    surface: [0x0f1012, 0x191a1d, 0x26282c, 0x32353a, 0x303236],
    ink: [0xefefef, 0xa2a5ab, 0xeb6263, 0xfbb315],
    folders: (0x202226, 0x3c4047),
    cats: [0x338ced, 0xe76624, 0x00a888, 0xd28e05, 0xe24d8b, 0x0aac23, 0x9887ef, 0xeb6263, 0x73767d],
    hot: 0xff7a2f,
};
const LIGHT: Sheet = Sheet {
    surface: [0xeceef1, 0xffffff, 0xeff0f2, 0xe2e4e8, 0xdfe1e5],
    ink: [0x191919, 0x5f6368, 0xc62f30, 0x8a5a00],
    folders: (0xffffff, 0xd3d7dd),
    cats: [0x257de0, 0xf47230, 0x00b894, 0xf2a600, 0xee7fac, 0x008a17, 0x6a4ce2, 0xec4647, 0x9a9ea6],
    hot: 0xd9480f,
};
const FROST_LIGHT: Sheet = Sheet {
    surface: [0xdfe4ee, 0xf6f8fc, 0xffffff, 0xffffff, 0xffffff],
    ink: [0x10131c, 0x363c4a, 0xa81f24, 0x6b4400],
    folders: (0xffffff, 0xffffff),
    cats: [0x6fabff, 0xffa565, 0x5fd6b4, 0xffd04f, 0xff93bf, 0x93d977, 0xb39dff, 0xff8a84, 0xc3c9d4],
    hot: 0xff7a3c,
};
const FROST_DARK: Sheet = Sheet {
    surface: [0x14161c, 0x1d2028, 0xffffff, 0xffffff, 0xffffff],
    ink: [0xf4f6fb, 0xc6ccd8, 0xff9a98, 0xffc94d],
    folders: (0xffffff, 0xffffff),
    cats: [0x3f8ff0, 0xf07a35, 0x16b395, 0xe0a21a, 0xea5f9b, 0x35b34a, 0xa48ff5, 0xf0605f, 0x8a91a0],
    hot: 0xff7a2f,
};
const TINTED: Sheet = Sheet {
    surface: [0x0b0e15, 0x171b26, 0xffffff, 0xffffff, 0xffffff],
    ink: [0xf2f5fb, 0xbcc4d4, 0xff9a98, 0xffc94d],
    folders: (0xffffff, 0xffffff),
    cats: [0x3385ff, 0xf2702a, 0x12c4a0, 0xe3a412, 0xf05fa0, 0x3cc455, 0x9d7bff, 0xf34b4d, 0x98a2b4],
    hot: 0xff6a1f,
};
const AURORA: Sheet = Sheet {
    surface: [0x07121f, 0x0f1d2c, 0xffffff, 0xffffff, 0x9cffe2],
    ink: [0xe9fbf6, 0xa9c6c6, 0xff9a98, 0xffc94d],
    folders: (0x9cffe2, 0x9cffe2),
    cats: [0x1f6fd0, 0xb0561f, 0x0f7f6a, 0x86700f, 0xb03a86, 0x2f8434, 0x7a4fd8, 0xb63a48, 0x536075],
    hot: 0xe0561a,
};
const AURORA_ENDS: [u32; CATEGORY_COUNT] =
    [0x0f7f94, 0xa03a5a, 0x1f6a96, 0x4f7a24, 0x6b3fae, 0x137a72, 0x3f5cc8, 0x7a3a9a, 0x3f5270];
const NEON: Sheet = Sheet {
    surface: [0x07070c, 0x0f0f18, 0x1c1c2a, 0x2a2a3e, 0x2c2c42],
    ink: [0xececff, 0xa8a8c4, 0xff6d86, 0xffd93d],
    folders: (0x0d0d16, 0x161624),
    cats: [0x38b6ff, 0xff8a3d, 0x1effd2, 0xffe23d, 0xff5cf0, 0x7dff5a, 0xa98bff, 0xff4d6d, 0x9aa0b8],
    hot: 0xff5a1f,
};
const OCEAN: Sheet = Sheet {
    surface: [0xdbe8f0, 0xf5fafd, 0xe3eef5, 0xd2e3ee, 0xc9dbe7],
    ink: [0x0f2c42, 0x46637a, 0xb3282c, 0x7a5200],
    folders: (0xf7fbfd, 0xc3d8e5),
    cats: [0x155a8a, 0xc06a2c, 0x178a86, 0xd9b44a, 0xa8456f, 0x5f9a4a, 0x7377c9, 0xc23b37, 0x76899a],
    hot: 0xc8501e,
};
const SUNSET: Sheet = Sheet {
    surface: [0x1f111d, 0x2c1a28, 0x402a3a, 0x523748, 0x4a3043],
    ink: [0xffeee4, 0xd0aeb4, 0xff8f86, 0xffc94d],
    folders: (0x35202f, 0x5a3d4f),
    cats: [0xf58a5c, 0xb99af0, 0xf9b4cc, 0xf6cd58, 0xdc5c93, 0x93c99c, 0x7f9fe6, 0xe0483c, 0xa3919f],
    hot: 0xff6b35,
};
const FOREST: Sheet = Sheet {
    surface: [0xe4e1d2, 0xf8f6ee, 0xece9dc, 0xdfdbc9, 0xd3cfbd],
    ink: [0x222c1c, 0x5b6250, 0xa62b22, 0x7a5200],
    folders: (0xfaf8f1, 0xcfcab4),
    cats: [0x2f6b3c, 0xb5622c, 0x2f8791, 0xcfa53a, 0x96507a, 0x8fae4b, 0x5563a8, 0x8f2f2b, 0x8d8778],
    hot: 0xb5451b,
};
const PASTEL: Sheet = Sheet {
    surface: [0xefe8e0, 0xfffcf8, 0xf4eee7, 0xeae2d8, 0xe2d9ce],
    ink: [0x332c2a, 0x6b605c, 0xb3282c, 0x7a5200],
    folders: (0xfffdfa, 0xdfd4c8),
    cats: [0xa9cbf2, 0xf6bd8f, 0xa3dfcd, 0xf5e192, 0xefb0d2, 0xc3dea0, 0xc8b8f2, 0xf09f98, 0xd2cbc2],
    hot: 0xee8a55,
};
/// The widely used Okabe-Ito colours, which stay apart in every common kind of
/// colour blindness. One set for light and one for dark surfaces.
const DISTINCT_LIGHT: [u32; CATEGORY_COUNT] =
    [0x0072b2, 0xe69f00, 0x009e73, 0xf0e442, 0xcc79a7, 0x56b4e9, 0xd55e00, 0x2b2f36, 0xa3a7ad];
const DISTINCT_DARK: [u32; CATEGORY_COUNT] =
    [0x1f86cc, 0xe69f00, 0x009e73, 0xf0e442, 0xcc79a7, 0x7cc8f2, 0xd55e00, 0xeceff4, 0x7d828a];

const FROST_SPOTS: &[Spot] = &[
    (0.12, 0.15, 0.55, 0x8fb4ff),
    (0.88, 0.10, 0.50, 0xf0a9d0),
    (0.72, 0.95, 0.60, 0xf7c79a),
    (0.20, 0.95, 0.5, 0x9fe0d4),
];
const FROST_DARK_SPOTS: &[Spot] = &[
    (0.12, 0.15, 0.55, 0x2c4a86),
    (0.88, 0.10, 0.50, 0x6a3560),
    (0.72, 0.95, 0.60, 0x6b4426),
    (0.20, 0.95, 0.5, 0x1f5a56),
];
const TINTED_SPOTS: &[Spot] =
    &[(0.05, 0.05, 0.70, 0x24405f), (0.95, 0.95, 0.65, 0x452652), (0.9, 0.05, 0.45, 0x143a3c)];
const AURORA_SPOTS: &[Spot] =
    &[(0.15, 0.10, 0.65, 0x0d4a4c), (0.90, 0.20, 0.60, 0x33206a), (0.55, 1.0, 0.65, 0x0c3a5a)];

impl Colors {
    pub fn new(choice: &Choice, dark: bool) -> Colors {
        let dark = choice.skin.dark().unwrap_or(dark);
        let sheet = match (choice.skin, dark) {
            (Skin::Classic, true) => &DARK,
            (Skin::Classic, false) => &LIGHT,
            (Skin::Acrylic, true) => &FROST_DARK,
            (Skin::Acrylic, false) => &FROST_LIGHT,
            (Skin::Tinted, _) => &TINTED,
            (Skin::Aurora, _) => &AURORA,
            (Skin::Neon, _) => &NEON,
            (Skin::Ocean, _) => &OCEAN,
            (Skin::Sunset, _) => &SUNSET,
            (Skin::Forest, _) => &FOREST,
            (Skin::Pastel, _) => &PASTEL,
        };
        let [canvas, panel, raised, raised_hover, line] = sheet.surface.map(rgb);
        let [text, dim, danger, warn] = sheet.ink.map(rgb);
        let picked = if !choice.distinct {
            &sheet.cats
        } else if dark {
            &DISTINCT_DARK
        } else {
            &DISTINCT_LIGHT
        };
        let cats = picked.map(rgb);
        let mut c = Colors {
            dark,
            canvas,
            panel,
            raised,
            raised_hover,
            line,
            text,
            dim,
            danger,
            warn,
            bar: panel,
            ground: canvas,
            folders: (rgb(sheet.folders.0), rgb(sheet.folders.1)),
            cats,
            ends: cats,
            hot: rgb(sheet.hot),
            finish: Finish::Flat,
            face: if choice.skin == Skin::Classic && dark {
                0.82
            } else if choice.skin == Skin::Classic {
                0.92
            } else {
                1.0
            },
            base: canvas,
            spots: &[],
            backdrop: 1.0,
        };
        let clear = choice.clear.clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| a + (b - a) * clear;
        match choice.skin {
            Skin::Acrylic | Skin::Tinted => {
                c.finish = Finish::Glass;
                // Light glass is lifted with white, and so is dark glass.
                let edge = Color32::WHITE;
                [c.raised, c.raised_hover, c.line] = if dark {
                    [0.10, 0.17, 0.16].map(|a| veil(edge, a))
                } else {
                    [0.07, 0.12, 0.12].map(|a| veil(rgb(0x1c2540), a))
                };
                c.folders =
                    if dark { (veil(edge, 0.07), veil(edge, 0.05)) } else { (veil(edge, 0.34), veil(edge, 0.20)) };
                let (bar, ground) = match (choice.skin, dark) {
                    (Skin::Tinted, _) => ((0.72, 0.34), (0.45, 0.10)),
                    (_, true) => ((0.82, 0.42), (0.55, 0.12)),
                    (_, false) => ((0.82, 0.46), (0.50, 0.10)),
                };
                let mut tone = panel;
                if let Some(&(_, tint)) = TINTS.get(choice.tint).filter(|t| t.1.a() > 0) {
                    tone = mix(panel, tint, if dark { 0.34 } else { 0.26 });
                    c.base = mix(c.base, tint, 0.35);
                    c.panel = mix(panel, tint, if dark { 0.10 } else { 0.07 });
                }
                c.bar = veil(tone, lerp(bar.0, bar.1));
                c.ground = veil(tone, lerp(ground.0, ground.1));
                c.face = match (choice.skin, dark) {
                    (Skin::Tinted, _) => lerp(0.70, 0.44),
                    (_, true) => lerp(0.86, 0.62),
                    (_, false) => lerp(0.92, 0.70),
                };
                c.spots = match (choice.skin, dark) {
                    (Skin::Tinted, _) => TINTED_SPOTS,
                    (_, true) => FROST_DARK_SPOTS,
                    (_, false) => FROST_SPOTS,
                };
                if choice.behind {
                    // Tinted glass keeps some of its own depth in front.
                    c.backdrop = if choice.skin == Skin::Tinted { lerp(0.90, 0.35) } else { 0.0 };
                }
            }
            Skin::Aurora => {
                c.finish = Finish::Gradient;
                if !choice.distinct {
                    c.ends = AURORA_ENDS.map(rgb);
                }
                let edge = rgb(0x9cffe2);
                [c.raised, c.raised_hover, c.line] = [0.08, 0.15, 0.14].map(|a| veil(edge, a));
                c.folders = (veil(edge, 0.06), veil(edge, 0.05));
                c.bar = veil(panel, 0.55);
                c.ground = Color32::TRANSPARENT;
                c.spots = AURORA_SPOTS;
            }
            Skin::Neon => c.finish = Finish::Neon,
            _ => {}
        }
        c
    }

    pub fn of(ctx: &egui::Context) -> Arc<Colors> {
        let i = (ctx.theme() == Theme::Light) as usize;
        ctx.data(|d| d.get_temp::<Arc<[Arc<Colors>; 2]>>(Id::NULL))
            .map_or_else(|| Arc::new(PLAIN.build(i == 0)), |p| p[i].clone())
    }

    pub fn category(&self, c: Category) -> Color32 {
        self.cats[c as usize]
    }

    /// The colour that stands for `p` in lists and on the map.
    pub fn paint(&self, p: Paint) -> Color32 {
        match p {
            Paint::Type(c) => self.cats[c as usize],
            Paint::Folder(i) => self.cats[(i as usize).min(SLOTS)],
            Paint::Age(i) => {
                // One colour that grows stronger with age.
                let quiet = if self.finish == Finish::Neon || self.dark { rgb(0x5a6070) } else { rgb(0xccd1d9) };
                let t = [0.0, 0.25, 0.5, 0.75, 1.0].get(i as usize).copied().unwrap_or(0.0);
                mix(quiet, self.hot, t)
            }
        }
    }

    fn end(&self, p: Paint) -> Color32 {
        match p {
            Paint::Type(c) => self.ends[c as usize],
            Paint::Folder(i) => self.ends[(i as usize).min(SLOTS)],
            Paint::Age(_) => mix(self.paint(p), INK, 0.22),
        }
    }

    /// Folder background: one small step per level, so nesting reads without lines.
    pub fn folder(&self, depth: u16) -> Color32 {
        if self.folders.0.a() < 255 {
            // See-through layers add up by themselves.
            return if depth == 0 { self.folders.0 } else { self.folders.1 };
        }
        mix(self.folders.0, self.folders.1, depth.min(6) as f32 / 6.0)
    }

    /// The block of items too small to show.
    pub fn rest(&self, depth: u16) -> Color32 {
        if self.folders.0.a() < 255 {
            self.folders.1
        } else {
            mix(self.canvas, self.folder(depth.saturating_sub(1)), 0.7)
        }
    }

    /// A typical solid colour behind the blocks, for judging contrast.
    fn behind_blocks(&self) -> Color32 {
        let base = if self.finish == Finish::Glass && !self.dark { rgb(0xd4d9e2) } else { self.base };
        over(over(base, self.ground), self.folder(0))
    }

    /// White on deep colours, black on bright ones.
    pub fn ink_on(&self, fill: Color32) -> Color32 {
        let l = luminance(fill);
        if 1.05 / (l + 0.05) >= (l + 0.05) / 0.05 * 0.55 { Color32::WHITE } else { INK }
    }

    /// Ink for names on a block.
    pub fn ink(&self, p: Paint) -> Color32 {
        let face = self.paint(p);
        match self.finish {
            Finish::Neon => mix(face, Color32::WHITE, 0.25),
            Finish::Gradient => {
                let half = mix(face, self.end(p), 0.3);
                if contrast(half, Color32::WHITE) >= 4.0 { Color32::WHITE } else { INK }
            }
            Finish::Glass => {
                let seen = over(self.behind_blocks(), face.gamma_multiply(self.face));
                // Dark glass reads best with white, light glass with black.
                let (first, other) = if self.dark { (Color32::WHITE, INK) } else { (INK, Color32::WHITE) };
                if contrast(seen, first) >= 4.0 { first } else { other }
            }
            Finish::Flat if self.face < 1.0 => self.ink_on(face),
            Finish::Flat => {
                if contrast(face, Color32::WHITE) >= 4.5 {
                    Color32::WHITE
                } else {
                    INK
                }
            }
        }
    }

    /// Paints what lies behind everything, where the look has such a thing.
    /// `solid` is for when the system shows nothing behind the window.
    pub fn paint_backdrop(&self, p: &Painter, rect: Rect, solid: bool) {
        let backdrop = if solid { 1.0 } else { self.backdrop };
        if self.spots.is_empty() || backdrop <= 0.0 {
            return;
        }
        const N: usize = 20;
        let mut mesh = egui::Mesh::default();
        let base = egui::Rgba::from(self.base);
        for y in 0..=N {
            for x in 0..=N {
                let at = vec2(x as f32 / N as f32, y as f32 / N as f32);
                let mut c = base;
                for &(cx, cy, r, color) in self.spots {
                    let d = (((at.x - cx).powi(2) + (at.y - cy).powi(2)).sqrt() / r).min(1.0);
                    let k = (1.0 - d * d).powi(2);
                    c = c * (1.0 - k) + egui::Rgba::from(rgb(color)) * k;
                }
                mesh.colored_vertex(rect.min + at * rect.size(), Color32::from(c).gamma_multiply(backdrop));
            }
        }
        let w = N as u32 + 1;
        for i in (0..N as u32).flat_map(|y| (0..N as u32).map(move |x| y * w + x)) {
            mesh.add_triangle(i, i + 1, i + w);
            mesh.add_triangle(i + 1, i + w + 1, i + w);
        }
        p.add(Shape::mesh(mesh));
    }

    #[allow(clippy::too_many_arguments)]
    /// Paints the face of a file's block. `hollow` is for files that are not here.
    pub fn paint_block(&self, p: &Painter, rect: Rect, round: f32, of: Paint, alpha: f32, hollow: bool, hover: bool) {
        let face = self.paint(of);
        let roomy = rect.width() > 9.0 && rect.height() > 9.0;
        let lit = |c: Color32| if hover { mix(c, if self.dark { Color32::WHITE } else { INK }, 0.10) } else { c };
        match self.finish {
            Finish::Neon => {
                let glow = if hover {
                    0.30
                } else if hollow {
                    0.05
                } else {
                    0.15
                };
                p.rect_filled(rect, round, mix(self.canvas, face, glow).gamma_multiply(alpha));
                if roomy {
                    p.rect_stroke(rect, round, Stroke::new(3.0, face.gamma_multiply(0.22 * alpha)), StrokeKind::Inside);
                }
                let line = if hollow { 0.45 } else { 1.0 };
                p.rect_stroke(rect, round, Stroke::new(1.0, face.gamma_multiply(line * alpha)), StrokeKind::Inside);
            }
            Finish::Gradient => {
                let k = alpha * if hollow { 0.35 } else { 1.0 };
                p.rect_filled(rect, round, lit(face).gamma_multiply(k));
                if roomy {
                    let end = lit(self.end(of));
                    shade(p, rect, round, |t| end.gamma_multiply(k * (t.x + t.y) / 2.0));
                }
            }
            Finish::Glass => {
                let k = self.face * if hollow { 0.35 } else { 1.0 };
                p.rect_filled(rect, round, lit(face).gamma_multiply(k * alpha));
                if roomy {
                    let (shine, shadow) = if self.dark { (0.20, 0.20) } else { (0.34, 0.05) };
                    shade(p, rect, round, |t| {
                        if t.y < 0.5 {
                            Color32::WHITE.gamma_multiply(shine * (1.0 - t.y * 2.0) * alpha)
                        } else {
                            Color32::BLACK.gamma_multiply(shadow * (t.y * 2.0 - 1.0) * alpha)
                        }
                    });
                    let edge = if self.dark { 0.24 } else { 0.55 };
                    let edge = Color32::WHITE.gamma_multiply(edge * alpha);
                    p.rect_stroke(rect, round, Stroke::new(1.0, edge), StrokeKind::Inside);
                    p.hline((rect.left() + round)..=(rect.right() - round), rect.top() + 0.5, Stroke::new(1.0, edge));
                }
            }
            Finish::Flat => {
                let k = if hollow { 0.28 } else { self.face };
                let under = self.folder(1);
                p.rect_filled(rect, round, lit(mix(under, face, k)).gamma_multiply(alpha));
            }
        }
    }

    /// Whether folders need an outline to stand apart.
    pub fn outlines_folders(&self) -> bool {
        !self.dark || self.finish != Finish::Flat
    }
}

/// Fills a rounded rectangle with a colour that depends on the place, given as a
/// share of its size. In between, the colour changes evenly.
fn shade(p: &Painter, rect: Rect, round: f32, color: impl Fn(egui::Vec2) -> Color32) {
    let mut mesh = egui::Mesh::default();
    let mut add = |at: Pos2| mesh.colored_vertex(at, color((at - rect.min) / rect.size()));
    add(rect.center());
    let r = round.min(rect.width() / 2.0).min(rect.height() / 2.0);
    let mid = rect.center().y;
    let mut n = 0;
    for (corner, start) in [
        (rect.right_top() + vec2(-r, r), -0.25f32),
        (rect.right_bottom() + vec2(-r, -r), 0.0),
        (rect.left_bottom() + vec2(r, -r), 0.25),
        (rect.left_top() + vec2(r, r), 0.5),
    ] {
        for i in 0..=3 {
            let a = (start + i as f32 / 12.0) * std::f32::consts::TAU;
            add(corner + r * vec2(a.cos(), a.sin()));
            n += 1;
        }
        // A point half-way down each side, where the shine turns to shadow.
        if start == -0.25 {
            add(pos2(rect.right(), mid));
            n += 1;
        } else if start == 0.25 {
            add(pos2(rect.left(), mid));
            n += 1;
        }
    }
    for i in 1..=n {
        mesh.add_triangle(0, i, i % n + 1);
    }
    p.add(Shape::mesh(mesh));
}

const PLAIN: Choice = Choice { skin: Skin::Classic, tint: 0, clear: 0.5, distinct: false, behind: false };

impl Choice {
    fn build(&self, dark: bool) -> Colors {
        Colors::new(self, dark)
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

/// Typefaces to choose from.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Face {
    /// The one the system uses.
    #[default]
    System,
    Inter,
    Roboto,
    OpenSans,
    Poppins,
    Montserrat,
}

impl Face {
    pub const ALL: [Face; 6] =
        [Face::System, Face::Inter, Face::Roboto, Face::OpenSans, Face::Poppins, Face::Montserrat];
    pub fn label(self) -> &'static str {
        match self {
            Face::System => "System",
            Face::Inter => "Inter",
            Face::Roboto => "Roboto",
            Face::OpenSans => "Open Sans",
            Face::Poppins => "Poppins",
            Face::Montserrat => "Montserrat",
        }
    }
    /// Regular and semibold. The same data twice means it holds every weight.
    fn data(self) -> Option<[&'static [u8]; 2]> {
        macro_rules! font {
            ($n:literal) => {
                include_bytes!(concat!("../assets/fonts/", $n, ".ttf")) as &[u8]
            };
        }
        let one = |d| Some([d, d]);
        match self {
            Face::System => None,
            Face::Inter => one(font!("Inter")),
            Face::Roboto => one(font!("Roboto")),
            Face::OpenSans => one(font!("OpenSans")),
            Face::Poppins => Some([font!("Poppins-Regular"), font!("Poppins-SemiBold")]),
            Face::Montserrat => one(font!("Montserrat")),
        }
    }
}

/// The system's own fonts fill in for letters the chosen one lacks. `wide` adds the large Asian and Indic
/// fonts, which are only worth their memory once a file name needs them.
pub fn install_fonts(ctx: &egui::Context, face: Face, wide: bool) {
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
    if let Some([regular, strong]) = face.data() {
        for (name, file, weight) in [("own", regular, 400.0), ("own-semibold", strong, 600.0)] {
            let mut data = FontData::from_static(file);
            if std::ptr::eq(regular, strong) {
                data.tweak.coords = egui::epaint::text::VariationCoords::new([(b"wght", weight)]);
            }
            fonts.font_data.insert(name.into(), Arc::new(data));
        }
        text.push("own".to_owned());
        heavy.push("own-semibold".to_owned());
    }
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

/// Puts a look in place. `wish` is the person's light or dark preference, for
/// looks that come in both.
pub fn install_style(ctx: &egui::Context, choice: &Choice, wish: ThemePreference) {
    ctx.set_theme(match choice.skin.dark() {
        Some(true) => ThemePreference::Dark,
        Some(false) => ThemePreference::Light,
        None => wish,
    });
    let pair = [true, false].map(|dark| Arc::new(choice.build(dark)));
    ctx.data_mut(|d| d.insert_temp(Id::NULL, Arc::new(pair.clone())));
    for (theme, c) in [(Theme::Dark, &pair[0]), (Theme::Light, &pair[1])] {
        let mut v = if c.dark { Visuals::dark() } else { Visuals::light() };
        v.panel_fill = c.panel;
        v.window_fill = c.panel;
        v.window_stroke = Stroke::new(1.0, over(c.panel, c.line));
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(8);
        let shadow = Color32::from_black_alpha(if c.dark { 120 } else { 40 });
        v.window_shadow = Shadow { offset: [0, 12], blur: 36, spread: 0, color: shadow };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: shadow };
        v.extreme_bg_color = c.raised;
        v.faint_bg_color = c.raised;
        v.text_edit_bg_color = Some(c.raised);
        v.weak_text_color = Some(c.dim);
        v.selection.bg_fill = if c.dark { rgb(0x1b4a7d) } else { rgb(0xb6d5f8) };
        v.selection.stroke = Stroke::new(1.0, c.text);
        v.hyperlink_color = if c.dark { rgb(0x6db3ff) } else { rgb(0x1a63bd) };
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

#[cfg(test)]
mod tests {
    use super::*;
    use sauravscope::paint::AGES;

    fn looks() -> impl Iterator<Item = (String, Colors)> {
        Skin::ALL.into_iter().flat_map(|skin| {
            [true, false].into_iter().filter(move |d| skin.dark().is_none_or(|s| s == *d)).flat_map(move |dark| {
                [false, true].into_iter().flat_map(move |distinct| {
                    [0.0, 0.5, 1.0].into_iter().map(move |clear| {
                        let c = Choice { skin, tint: 0, clear, distinct, behind: false };
                        (format!("{} dark={dark} distinct={distinct} clear={clear}", skin.label()), c.build(dark))
                    })
                })
            })
        })
    }

    fn paints() -> impl Iterator<Item = Paint> {
        Category::ALL.into_iter().map(Paint::Type).chain((0..AGES as u8).map(Paint::Age))
    }

    #[test]
    fn names_are_readable() {
        for (name, c) in looks() {
            for p in paints() {
                let face = c.paint(p);
                let seen = match c.finish {
                    Finish::Neon => mix(c.canvas, face, 0.15),
                    Finish::Gradient => mix(face, c.end(p), 0.3),
                    Finish::Glass => over(c.behind_blocks(), face.gamma_multiply(c.face)),
                    Finish::Flat => mix(c.folder(1), face, c.face),
                };
                let k = contrast(seen, c.ink(p));
                assert!(k >= 3.0, "{name} {p:?}: {k:.1}");
            }
            for ink in [c.text, c.dim] {
                let k = contrast(over(over(c.base, c.bar), c.raised), ink);
                assert!(k >= 4.5 || c.finish == Finish::Glass && k >= 4.0, "{name} panel: {k:.1}");
                assert!(contrast(c.panel, ink) >= 4.5, "{name} menu");
            }
        }
    }

    /// Distance in OKLab, times 100.
    fn apart(a: Color32, b: Color32) -> f32 {
        let lab = |c: Color32| {
            let l = egui::Rgba::from(c);
            let (r, g, b) = (l.r(), l.g(), l.b());
            let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
            let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
            let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
            [
                0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
                1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
                0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
            ]
        };
        let (a, b) = (lab(a), lab(b));
        a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum::<f32>().sqrt() * 100.0
    }

    #[test]
    fn block_colours_can_be_told_apart() {
        for (name, c) in looks() {
            for (i, a) in c.cats.iter().enumerate() {
                for (j, b) in c.cats.iter().enumerate().skip(i + 1) {
                    let d = apart(*a, *b);
                    assert!(d >= 6.0, "{name}: {i} and {j} are {d:.1} apart");
                }
            }
        }
    }
}
