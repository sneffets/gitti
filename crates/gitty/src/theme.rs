//! The palette: the colour scheme's half (`gitti_core::scheme`, shared with gitti) as
//! 24-bit terminal colours.
//!
//! Terminals without 24-bit colour ([`ColorDepth`]) get every frame mapped after drawing
//! ([`reduce`]): to the nearest xterm-256 colour, or with 16 colours to a fixed colour per
//! palette role (selection blue, added green, removed red, …; [`Palette::ansi16`], the same
//! for every scheme: a 16-colour terminal shows its own colours) and by hue / lightness for
//! the rest (blends, syntax). `NO_COLOR` is honoured by crossterm (no colour at all).

use std::collections::HashMap;
use std::sync::Arc;

use gitti_core::scheme::{self, Colours, Syntax};
use gitti_core::syntax::Category;
pub use gitti_core::theme_choice::Appearance;
use ratatui::buffer::Buffer;
use ratatui::style::Color;

pub const fn hex(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub bg_toolbar: Color,
    pub bg_sidebar: Color,
    pub bg_list: Color,
    pub bg_list_selected: Color,
    pub bg_diff: Color,
    pub bg_section: Color,
    pub bg_file_header: Color,
    pub bg_hunk_header: Color,
    pub bg_gutter: Color,
    pub bg_added: Color,
    pub bg_removed: Color,
    pub bg_added_gutter: Color,
    pub bg_removed_gutter: Color,
    /// Intra-line diff: the changed characters inside a removed / added line.
    pub bg_line_selected: Color,
    pub bg_modal: Color,
    pub border: Color,
    pub text: Color,
    pub text_strong: Color,
    pub text_muted: Color,
    pub text_faint: Color,
    pub text_added: Color,
    pub text_removed: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub danger: Color,
    pub warning: Color,
    pub success: Color,
    pub tag: Color,
    pub remote: Color,
    /// Compare mode (banner, marked base row) — same as gitti.
    pub compare: Color,
    pub bg_compare: Color,
    pub lanes: [Color; 8],
    /// The scheme's syntax colours.
    pub syntax_colours: Syntax,
    /// What the terminal shows; frames are mapped down to it ([`reduce`]).
    pub depth: ColorDepth,
    /// Which half this is (intra-line marks follow it).
    pub appearance: Appearance,
    /// The colour scheme's id (`gitti_core::scheme`).
    pub scheme: &'static str,
    /// This palette's colours → their 16-colour role ([`Self::ansi16`] by field order).
    roles16: Arc<HashMap<Color, Color>>,
    /// Row backgrounds whose nearest xterm-256 colour another row background already has
    /// → the nearest free one ([`rows_256`]).
    rows256: Arc<HashMap<Color, u8>>,
}

impl Palette {
    /// Scheme `id`'s half for `a` (the default scheme for an unknown id), at `depth`.
    pub fn new(id: &str, a: Appearance, depth: ColorDepth) -> Self {
        let s = scheme::or_default(id);
        Self { depth, ..Self::from_colours(s.colours(a), &s.id) }
    }

    /// The palette of a scheme's resolved half (24-bit).
    pub fn from_colours(c: &Colours, id: &'static str) -> Self {
        let mut p = Self {
            bg_toolbar: hex(c.bg_toolbar),
            bg_sidebar: hex(c.bg_sidebar),
            bg_list: hex(c.bg_list),
            bg_list_selected: hex(c.bg_list_selected),
            bg_diff: hex(c.bg_diff),
            bg_section: hex(c.bg_section),
            bg_file_header: hex(c.bg_file_header),
            bg_hunk_header: hex(c.bg_hunk_header),
            bg_gutter: hex(c.bg_gutter),
            bg_added: hex(c.bg_added),
            bg_removed: hex(c.bg_removed),
            bg_added_gutter: hex(c.bg_added_gutter),
            bg_removed_gutter: hex(c.bg_removed_gutter),
            bg_line_selected: hex(c.bg_line_selected),
            bg_modal: hex(c.bg_modal),
            border: hex(c.border),
            text: hex(c.text),
            text_strong: hex(c.text_strong),
            text_muted: hex(c.text_muted),
            text_faint: hex(c.text_faint),
            text_added: hex(c.text_added),
            text_removed: hex(c.text_removed),
            accent: hex(c.accent),
            accent_text: hex(c.accent_text),
            danger: hex(c.danger),
            warning: hex(c.warning),
            success: hex(c.success),
            tag: hex(c.tag),
            remote: hex(c.remote),
            compare: hex(c.compare),
            bg_compare: hex(c.bg_compare),
            lanes: c.lanes.map(hex),
            syntax_colours: c.syntax,
            depth: ColorDepth::TrueColor,
            appearance: c.appearance,
            scheme: id,
            roles16: Arc::default(),
            rows256: Arc::default(),
        };
        // The first role wins for a colour several share (gitti's own dark half: the tag
        // and warning yellow, the same 16-colour role; schemes keep their roles apart).
        let mut m = HashMap::new();
        for (from, to) in p.colors().into_iter().zip(Self::ansi16(p.appearance)) {
            m.entry(from).or_insert(to);
        }
        p.roles16 = Arc::new(m);
        p.rows256 = Arc::new(rows_256(&p));
        p
    }

    pub fn is_dark(&self) -> bool {
        self.appearance.is_dark()
    }

    /// The HSL lightness the intra-line marks add (dark) or take away (light) at `strength`
    /// percent, as gitti.
    pub fn intraline_lift(&self, strength: u32) -> f32 {
        let lift = gitti_core::intraline::lift(strength);
        if self.is_dark() { lift } else { -lift }
    }

    /// gitti's own dark palette (the default scheme).
    #[cfg(test)]
    pub fn dark() -> Self {
        Self::new(scheme::DEFAULT, Appearance::Dark, ColorDepth::TrueColor)
    }

    /// gitti's own light palette.
    #[cfg(test)]
    pub fn light() -> Self {
        Self::new(scheme::DEFAULT, Appearance::Light, ColorDepth::TrueColor)
    }

    /// `c` as this palette's terminal shows it (only RGB colours change): the nearest
    /// xterm-256 colour, or in 16 colours its role's colour (by hue / lightness when it
    /// is none of the palette's).
    pub fn shown(&self, c: Color) -> Color {
        let Color::Rgb(r, g, b) = c else {
            return c;
        };
        match self.depth {
            ColorDepth::TrueColor => c,
            ColorDepth::Ansi256 => {
                Color::Indexed(self.rows256.get(&c).copied().unwrap_or_else(|| to_256(r, g, b)))
            }
            ColorDepth::Ansi16 => self.roles16.get(&c).copied().unwrap_or_else(|| to_16(r, g, b)),
        }
    }

    /// Every colour of the palette, in field order (lanes last).
    pub fn colors(&self) -> Vec<Color> {
        let mut v = vec![
            self.bg_toolbar,
            self.bg_sidebar,
            self.bg_list,
            self.bg_list_selected,
            self.bg_diff,
            self.bg_section,
            self.bg_file_header,
            self.bg_hunk_header,
            self.bg_gutter,
            self.bg_added,
            self.bg_removed,
            self.bg_added_gutter,
            self.bg_removed_gutter,
            self.bg_line_selected,
            self.bg_modal,
            self.border,
            self.text,
            self.text_strong,
            self.text_muted,
            self.text_faint,
            self.text_added,
            self.text_removed,
            self.accent,
            self.accent_text,
            self.danger,
            self.warning,
            self.success,
            self.tag,
            self.remote,
            self.compare,
            self.bg_compare,
        ];
        v.extend(self.lanes);
        v
    }

    /// The palette's roles in 16 colours (same field order as [`Self::colors`]).
    pub fn ansi16(a: Appearance) -> Vec<Color> {
        match a {
            Appearance::Dark => Self::ansi16_dark(),
            Appearance::Light => Self::ansi16_light(),
        }
    }

    /// Light: backgrounds white / grey, text black, the marks in the bright colours.
    fn ansi16_light() -> Vec<Color> {
        use Color::*;
        vec![
            Gray,         // bg_toolbar
            White,        // bg_sidebar
            White,        // bg_list
            LightBlue,    // bg_list_selected
            White,        // bg_diff
            Gray,         // bg_section
            Gray,         // bg_file_header
            Gray,         // bg_hunk_header
            White,        // bg_gutter
            LightGreen,   // bg_added
            LightRed,     // bg_removed
            LightGreen,   // bg_added_gutter
            LightRed,     // bg_removed_gutter
            LightBlue,    // bg_line_selected
            White,        // bg_modal
            Gray,         // border
            Black,        // text
            Black,        // text_strong
            DarkGray,     // text_muted
            DarkGray,     // text_faint
            Black,        // text_added
            Black,        // text_removed
            Blue,         // accent
            White,        // accent_text
            Red,          // danger
            Yellow,       // warning
            Green,        // success
            Yellow,       // tag
            DarkGray,     // remote
            Magenta,      // compare
            LightMagenta, // bg_compare
            Blue,         // lanes
            Magenta,
            Green,
            Yellow,
            Magenta,
            Cyan,
            Yellow,
            Red,
        ]
    }

    /// Dark: backgrounds black, the bright background variants avoided where the
    /// difference matters (the linux console has only 8 background colours).
    fn ansi16_dark() -> Vec<Color> {
        use Color::*;
        vec![
            Black,        // bg_toolbar
            Black,        // bg_sidebar
            Black,        // bg_list
            Blue,         // bg_list_selected
            Black,        // bg_diff
            Black,        // bg_section
            DarkGray,     // bg_file_header
            DarkGray,     // bg_hunk_header
            Black,        // bg_gutter
            Green,        // bg_added
            Red,          // bg_removed
            Green,        // bg_added_gutter
            Red,          // bg_removed_gutter
            Blue,         // bg_line_selected
            Black,        // bg_modal
            DarkGray,     // border
            Gray,         // text
            White,        // text_strong
            Gray,         // text_muted
            DarkGray,     // text_faint
            White,        // text_added
            White,        // text_removed
            LightBlue,    // accent
            Black,        // accent_text
            LightRed,     // danger
            LightYellow,  // warning
            LightGreen,   // success
            LightYellow,  // tag
            Gray,         // remote
            LightMagenta, // compare
            Magenta,      // bg_compare
            LightBlue,    // lanes
            LightMagenta,
            LightGreen,
            Yellow,
            Magenta,
            LightCyan,
            LightYellow,
            LightRed,
        ]
    }

    pub fn lane(&self, color: u8) -> Color {
        self.lanes[color as usize % self.lanes.len()]
    }

    /// The scheme's syntax colour of a category (as gitti's `highlight::syntax_style`).
    pub fn syntax(&self, c: Category) -> Option<Color> {
        self.syntax_colours.get(c).map(hex)
    }
}

/// `fg` over `bg` with opacity `a` (terminals have no alpha).
pub fn blend(fg: Color, bg: Color, a: f32) -> Color {
    match (fg, bg) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let mix = |x: u8, y: u8| (x as f32 * a + y as f32 * (1.0 - a)).round() as u8;
            Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
        }
        _ => fg,
    }
}

/// How many colours the terminal can show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorDepth {
    /// 24-bit colour: the palette as is.
    #[default]
    TrueColor,
    /// xterm's 256 colours.
    Ansi256,
    /// The 16 system colours (linux console, `*-16color` terminals).
    Ansi16,
}

impl ColorDepth {
    /// The real terminal's depth (scripted runs stay 24-bit unless `GITTY_COLORS` says
    /// otherwise, so tests see the palette's values).
    pub fn detect(scripted: bool) -> Self {
        Self::from_env(|k| std::env::var(k).ok(), scripted)
    }

    /// `GITTY_COLORS` (`truecolor` / `256` / `16`) wins; then `COLORTERM=truecolor|24bit`
    /// → 24-bit; `TERM=linux` / `*-16color` / `*-8color` → 16; `TERM=*-direct`, Windows and
    /// a few terminals known for 24-bit (`TERM_PROGRAM`) → 24-bit; anything else → 256.
    pub fn from_env(var: impl Fn(&str) -> Option<String>, scripted: bool) -> Self {
        let lower = |k: &str| var(k).unwrap_or_default().trim().to_ascii_lowercase();
        match lower("GITTY_COLORS").as_str() {
            "truecolor" | "24bit" | "24" => return Self::TrueColor,
            "256" => return Self::Ansi256,
            "16" | "8" => return Self::Ansi16,
            _ if scripted => return Self::TrueColor,
            _ => {}
        }
        if matches!(lower("COLORTERM").as_str(), "truecolor" | "24bit") {
            return Self::TrueColor;
        }
        let term = lower("TERM");
        if matches!(term.as_str(), "linux" | "ansi" | "cons25")
            || term.ends_with("-16color")
            || term.ends_with("-8color")
        {
            return Self::Ansi16;
        }
        if term.ends_with("-direct") || cfg!(windows) {
            return Self::TrueColor;
        }
        match var("TERM_PROGRAM").as_deref() {
            Some("iTerm.app" | "WezTerm" | "vscode" | "ghostty") => Self::TrueColor,
            _ => Self::Ansi256,
        }
    }

}

/// Maps a drawn frame down to the palette's depth (after drawing, so blends and syntax
/// colours are covered as well).
pub fn reduce(buf: &mut Buffer, p: &Palette) {
    if p.depth == ColorDepth::TrueColor {
        return;
    }
    for cell in &mut buf.content {
        let (fg, bg) = (p.shown(cell.fg), p.shown(cell.bg));
        // Two nearby shades can fall on one colour: the text gets a readable one instead.
        cell.fg = if fg == bg && !cell.symbol().trim().is_empty() {
            contrast(bg)
        } else {
            fg
        };
        cell.bg = bg;
    }
}

/// A text colour readable on `bg` (a mapped colour): grey on dark grey, white on the other
/// dark colours, black on light ones.
fn contrast(bg: Color) -> Color {
    use Color::*;
    let light = match bg {
        Indexed(i) => indexed_lightness(i) >= 128,
        _ => matches!(
            bg,
            Gray | White | LightRed | LightGreen | LightYellow | LightBlue | LightMagenta
                | LightCyan | Yellow | Cyan
        ),
    };
    match bg {
        _ if light => match bg {
            Indexed(_) => Indexed(235),
            _ => Black,
        },
        DarkGray => Gray,
        Indexed(_) => Indexed(252),
        _ => White,
    }
}

/// Rough lightness (0–255) of an xterm-256 colour.
fn indexed_lightness(i: u8) -> u8 {
    const LEVELS: [u16; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        0 | 1 | 2 | 4 | 5 | 8 => 64,
        0..16 => 192,
        16..232 => {
            let n = usize::from(i - 16);
            let (r, g, b) = (LEVELS[n / 36], LEVELS[n / 6 % 6], LEVELS[n % 6]);
            ((r.max(g).max(b) + r.min(g).min(b)) / 2) as u8
        }
        _ => 8 + 10 * (i - 232),
    }
}

/// The backgrounds that tell rows apart, in 256 colours: each keeps its nearest xterm
/// colour ([`to_256`]) unless an earlier one has it; then it takes the nearest free one by
/// OKLab distance (close grounds of a scheme can fall on one index). Only the moved ones
/// are listed — gitti's own palettes have none.
fn rows_256(p: &Palette) -> HashMap<Color, u8> {
    let rgb = |c: Color| match c {
        Color::Rgb(r, g, b) => Some((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)),
        _ => None,
    };
    let mut taken: Vec<u8> = Vec::new();
    let mut moved = HashMap::new();
    for c in [p.bg_list, p.bg_list_selected, p.bg_added, p.bg_removed, p.bg_line_selected] {
        let Some(v) = rgb(c) else { continue };
        let nearest = to_256((v >> 16) as u8, (v >> 8) as u8, v as u8);
        if !taken.contains(&nearest) {
            taken.push(nearest);
            continue;
        }
        let free = (16..=255u8)
            .filter(|i| !taken.contains(i))
            .min_by(|a, b| {
                let d = |i: u8| gitti_core::scheme::colour::distance(v, xterm_rgb(i));
                d(*a).total_cmp(&d(*b))
            })
            .unwrap_or(nearest);
        taken.push(free);
        moved.insert(c, free);
    }
    moved
}

/// The RGB of xterm-256 colour `i` (16–255: the cube and the grey ramp).
fn xterm_rgb(i: u8) -> u32 {
    const LEVELS: [u32; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        16..232 => {
            let n = usize::from(i - 16);
            (LEVELS[n / 36] << 16) | (LEVELS[n / 6 % 6] << 8) | LEVELS[n % 6]
        }
        232.. => {
            let g = 8 + 10 * u32::from(i - 232);
            (g << 16) | (g << 8) | g
        }
        _ => 0,
    }
}

/// The nearest xterm-256 colour among the 6×6×6 cube (16–231) and the grey ramp
/// (232–255); the 16 system colours are left out (terminal themes change them).
pub fn to_256(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| match v {
        0..48 => 0,
        48..115 => 1,
        _ => (usize::from(v) - 35) / 40,
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let dist = |(x, y, z): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(x, r) + d(y, g) + d(z, b)
    };
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let avg = (u16::from(r) + u16::from(g) + u16::from(b)) / 3;
    let k = (avg.saturating_sub(3) / 10).min(23) as u8;
    let grey = 8 + 10 * k;
    if dist((grey, grey, grey)) < dist(cube) {
        232 + k
    } else {
        (16 + 36 * ri + 6 * gi + bi) as u8
    }
}

/// A colour that is no palette role, in 16 colours: greys by lightness, the rest by hue
/// (bright variants for light colours).
pub fn to_16(r: u8, g: u8, b: u8) -> Color {
    use Color::*;
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let light = (max + min) / 2;
    let chroma = max - min;
    if chroma < 40 {
        return match light {
            ..60 => Black,
            60..140 => DarkGray,
            140..210 => Gray,
            _ => White,
        };
    }
    let hue = if max == r {
        60 * (g - b) / chroma
    } else if max == g {
        120 + 60 * (b - r) / chroma
    } else {
        240 + 60 * (r - g) / chroma
    }
    .rem_euclid(360);
    let bright = light >= 128;
    let pick = |dark, light| if bright { light } else { dark };
    match hue {
        0..30 | 330.. => pick(Red, LightRed),
        30..90 => pick(Yellow, LightYellow),
        90..150 => pick(Green, LightGreen),
        150..200 => pick(Cyan, LightCyan),
        200..260 => pick(Blue, LightBlue),
        _ => pick(Magenta, LightMagenta),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `p` at colour depth `d`.
    fn at(p: &Palette, d: ColorDepth) -> Palette {
        Palette { depth: d, ..p.clone() }
    }

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[gitti_test::test]
    fn depth_from_the_environment() {
        use ColorDepth::*;
        let d = |pairs: &[(&str, &str)]| ColorDepth::from_env(env(pairs), false);
        assert_eq!(d(&[("COLORTERM", "truecolor"), ("TERM", "xterm-256color")]), TrueColor);
        assert_eq!(d(&[("COLORTERM", "24bit")]), TrueColor);
        assert_eq!(d(&[("TERM", "xterm-direct")]), TrueColor);
        assert_eq!(d(&[("TERM", "linux")]), Ansi16);
        assert_eq!(d(&[("TERM", "xterm-16color")]), Ansi16);
        assert_eq!(d(&[("TERM", "rxvt-8color")]), Ansi16);
        assert_eq!(d(&[("TERM", "xterm-16color"), ("GITTY_COLORS", "256")]), Ansi256);
        assert_eq!(d(&[("COLORTERM", "truecolor"), ("GITTY_COLORS", "16")]), Ansi16);
        if !cfg!(windows) {
            assert_eq!(d(&[("TERM", "xterm-256color")]), Ansi256);
            assert_eq!(d(&[("TERM", "screen-256color")]), Ansi256);
            assert_eq!(d(&[]), Ansi256);
            assert_eq!(d(&[("TERM_PROGRAM", "iTerm.app")]), TrueColor);
        }
        // Scripted runs: 24-bit unless asked.
        let s = |pairs: &[(&str, &str)]| ColorDepth::from_env(env(pairs), true);
        assert_eq!(s(&[("TERM", "linux")]), TrueColor);
        assert_eq!(s(&[("GITTY_COLORS", "16")]), Ansi16);
    }

    #[gitti_test::test]
    fn xterm_256() {
        assert_eq!(to_256(0, 0, 0), 16);
        assert_eq!(to_256(255, 255, 255), 231);
        assert_eq!(to_256(255, 0, 0), 196);
        assert_eq!(to_256(0x87, 0xaf, 0xff), 111);
        assert_eq!(to_256(128, 128, 128), 244);
        assert_eq!(to_256(8, 8, 8), 232);
        assert_eq!(to_256(238, 238, 238), 255);
        assert_eq!((xterm_rgb(16), xterm_rgb(231), xterm_rgb(232)), (0, 0xffffff, 0x080808));
        assert_eq!(xterm_rgb(111), 0x87afff);
    }

    /// The backgrounds that tell rows apart stay apart in 256 colours.
    #[gitti_test::test]
    fn palette_in_256_keeps_its_distinctions() {
        let p = Palette::dark();
        let p256 = at(&p, ColorDepth::Ansi256);
        let m = |c| p256.shown(c);
        let rows = [p.bg_list, p.bg_list_selected, p.bg_added, p.bg_removed, p.bg_line_selected];
        for (i, a) in rows.iter().enumerate() {
            for b in &rows[i + 1..] {
                assert_ne!(m(*a), m(*b), "{a:?} / {b:?}");
            }
        }
        assert_ne!(m(p.bg_diff), m(p.bg_list_selected));
        assert_ne!(m(p.text), m(p.bg_list));
    }

    #[gitti_test::test]
    fn palette_in_16_colours() {
        let p = Palette::dark();
        let p16 = at(&p, ColorDepth::Ansi16);
        let m = |c| p16.shown(c);
        assert_eq!(m(p.bg_list), Color::Black);
        assert_eq!(m(p.bg_list_selected), Color::Blue);
        assert_eq!(m(p.bg_added), Color::Green);
        assert_eq!(m(p.bg_removed), Color::Red);
        assert_eq!(m(p.accent), Color::LightBlue);
        assert_eq!(m(p.tag), Color::LightYellow);
        // Blends: the diff cursor's tint and an inactive selection are visible on black.
        assert_eq!(m(blend(p.text_strong, p.bg_diff, 0.14)), Color::DarkGray);
        assert_eq!(m(blend(p.bg_list_selected, p.bg_list, 0.55)), Color::DarkGray);
        // A ref badge: its text stays readable on its tinted background.
        let badge = m(blend(p.accent, p.bg_list, 0.2));
        assert_ne!(badge, m(p.accent));
        // Syntax colours by hue.
        assert_eq!(m(p.syntax(Category::String).unwrap()), Color::LightGreen);
        assert_eq!(m(p.syntax(Category::Keyword).unwrap()), Color::LightBlue);
        assert_eq!(m(p.syntax(Category::Comment).unwrap()), Color::Gray);
        // Non-RGB colours pass through.
        assert_eq!(m(Color::Reset), Color::Reset);
        assert_eq!(Palette::dark().colors().len(), Palette::ansi16(Appearance::Dark).len());
        assert_eq!(Palette::light().colors().len(), Palette::ansi16(Appearance::Light).len());
    }

    /// Light in 16 colours: white backgrounds, black text, the marks bright.
    #[gitti_test::test]
    fn light_palette_in_16_colours() {
        let p = Palette::light();
        let p16 = at(&p, ColorDepth::Ansi16);
        let m = |c| p16.shown(c);
        assert_eq!(m(p.bg_list), Color::White);
        assert_eq!(m(p.text), Color::Black);
        assert_eq!(m(p.bg_added), Color::LightGreen);
        assert_eq!(m(p.bg_removed), Color::LightRed);
        assert_eq!(m(p.bg_list_selected), Color::LightBlue);
    }

    /// The palettes share no colour (the 16-colour roles are looked up by colour), and the
    /// light one keeps its row backgrounds apart in 256 colours too.
    #[gitti_test::test]
    fn light_palette_is_its_own() {
        let dark = Palette::dark().colors();
        let light = Palette::light();
        assert!(light.colors().iter().all(|c| !dark.contains(c)));
        let l256 = at(&light, ColorDepth::Ansi256);
        let m = |c| l256.shown(c);
        let rows = [light.bg_list, light.bg_list_selected, light.bg_added, light.bg_removed, light.bg_line_selected];
        for (i, a) in rows.iter().enumerate() {
            for b in &rows[i + 1..] {
                assert_ne!(m(*a), m(*b), "{a:?} / {b:?}");
            }
        }
        assert_ne!(m(light.text), m(light.bg_list));
    }

    #[gitti_test::test]
    fn reduce_maps_every_cell() {
        use ratatui::layout::Rect;
        use ratatui::style::Style;
        let p = Palette::dark();
        let mut buf = Buffer::empty(Rect::new(0, 0, 3, 1));
        buf.set_style(buf.area, Style::new().fg(p.text).bg(p.bg_added));
        let mut b16 = buf.clone();
        reduce(&mut buf, &p);
        assert_eq!(buf[(1, 0)].bg, p.bg_added);
        reduce(&mut b16, &at(&p, ColorDepth::Ansi16));
        assert!(b16.content.iter().all(|c| c.fg == Color::Gray && c.bg == Color::Green));
        // Faint text on a slightly lifted background: both dark grey in 16 colours, the
        // text gets grey; blank cells keep theirs.
        let mut buf = Buffer::empty(Rect::new(0, 0, 2, 1));
        let faint_on_lift = Style::new().fg(p.text_faint).bg(blend(p.text_strong, p.bg_diff, 0.2));
        buf.set_style(buf.area, faint_on_lift);
        buf[(0, 0)].set_symbol("x");
        let mut b256 = buf.clone();
        reduce(&mut buf, &at(&p, ColorDepth::Ansi16));
        assert_eq!((buf[(0, 0)].fg, buf[(0, 0)].bg), (Color::Gray, Color::DarkGray));
        assert_eq!(buf[(1, 0)].fg, Color::DarkGray);
        reduce(&mut b256, &at(&p, ColorDepth::Ansi256));
        assert_ne!(b256[(0, 0)].fg, b256[(0, 0)].bg);
        assert_eq!(contrast(Color::Indexed(250)), Color::Indexed(235));
        assert_eq!(contrast(Color::Indexed(236)), Color::Indexed(252));
        assert_eq!(contrast(Color::LightYellow), Color::Black);
        assert_eq!(contrast(Color::Red), Color::White);
    }

    /// Every scheme in 256 colours: the backgrounds that tell rows apart stay apart, text
    /// stays off its grounds. In 16 colours every scheme gets the roles' colours of gitti's
    /// own palette (the terminal's colours), so its look there is today's.
    #[gitti_test::test]
    fn every_scheme_in_256_and_16_colours() {
        let mut bad = Vec::new();
        for s in gitti_core::scheme::all() {
            for a in [Appearance::Dark, Appearance::Light] {
                let p = Palette::new(&s.id, a, ColorDepth::Ansi256);
                let m = |c| p.shown(c);
                let rows = [
                    ("list", p.bg_list),
                    ("selected row", p.bg_list_selected),
                    ("added", p.bg_added),
                    ("removed", p.bg_removed),
                    ("selected line", p.bg_line_selected),
                ];
                for (i, (x, a1)) in rows.iter().enumerate() {
                    for (y, b1) in &rows[i + 1..] {
                        if m(*a1) == m(*b1) {
                            bad.push(format!("{} {a:?} 256: {x} = {y}", s.id));
                        }
                    }
                }
                for (fg, bg, what) in [
                    (p.text, p.bg_list, "text / list"),
                    (p.text, p.bg_diff, "text / diff"),
                    (p.text_added, p.bg_added, "text / added"),
                    (p.text_removed, p.bg_removed, "text / removed"),
                    (p.bg_diff, p.bg_list_selected, "diff / selected row"),
                ] {
                    if m(fg) == m(bg) {
                        bad.push(format!("{} {a:?} 256: {what} the same", s.id));
                    }
                }
                // 16 colours: by role, exactly gitti's mapping.
                let p16 = at(&p, ColorDepth::Ansi16);
                let mapped: Vec<Color> = p16.colors().into_iter().map(|c| p16.shown(c)).collect();
                let want = Palette::ansi16(a);
                if s.id != gitti_core::scheme::DEFAULT && mapped != want {
                    bad.push(format!("{} {a:?} 16: roles {mapped:?}", s.id));
                }
                if p16.shown(p.text) == p16.shown(p.bg_list) {
                    bad.push(format!("{} {a:?} 16: text on its ground", s.id));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// The default scheme is gitti's palette as it was (spot checks), syntax colours
    /// included.
    #[gitti_test::test]
    fn default_scheme_is_gittis_palette() {
        let d = Palette::dark();
        assert_eq!((d.bg_list, d.accent, d.bg_added), (hex(0x2f3741), hex(0x7aaee8), hex(0x36757e)));
        assert_eq!(d.syntax(Category::String), Some(hex(0xa3e09f)));
        let l = Palette::light();
        assert_eq!((l.bg_list, l.text, l.tag), (hex(0xf3f6f9), hex(0x29323c), hex(0x946200)));
        assert_eq!(l.syntax(Category::Keyword), Some(hex(0x1d5bb8)));
        assert_eq!(Palette::new("no-such", Appearance::Dark, ColorDepth::TrueColor).scheme, "gitti");
        // In 256 colours gitti's rows need no moved index.
        assert!(d.rows256.is_empty() && l.rows256.is_empty());
        let nord = Palette::new("nord", Appearance::Light, ColorDepth::Ansi256);
        assert_eq!((nord.scheme, nord.depth), ("nord", ColorDepth::Ansi256));
    }
}
