//! Colour schemes, shared by gitti and gitty: which colours the apps paint with. A scheme
//! has a dark and a light half; the theme setting (`theme_choice`: System / Light / Dark)
//! picks the half, the colour scheme setting (`color_scheme` in `gitti.db`, an id) the
//! scheme. Both frontends build their palette from [`Colours`] (plain `0xRRGGBB` values).
//!
//! - The default scheme, [`DEFAULT`] (`gitti`), is Rust constants ([`Colours::gitti`]); no
//!   file is parsed for it. `schemes/gitti.jsonc` lists its base colours to copy from.
//! - The other bundled schemes are data: `crates/gitti-core/schemes/<id>.jsonc`, compiled
//!   in and parsed once on first use ([`all`]).
//!
//! # The file format
//!
//! One scheme per file, JSON with `//` comments (and trailing commas) allowed, UTF-8:
//!
//! ```jsonc
//! {
//!   "id": "nord",              // lowercase ASCII letters, digits and '-'; stable once released
//!   "name": "Nord",            // menus, the palette, Settings
//!   "summary": "Arctic blue-grey with frost accents",   // one line
//!   "licence": "MIT",          // SPDX id of the colours' licence
//!   "source": "https://…",     // where the colours come from (third-party schemes)
//!   "copyright": "Copyright (c) …",   // the notice their licence asks to keep
//!   "base": "gitti",           // optional: where tokens left out come from
//!   "dark": { …tokens… },
//!   "light": { …tokens… }
//! }
//! ```
//!
//! Tokens of a half (`"#RRGGBB"`): `background` (the commit list and the diff), `chrome`
//! (toolbar), `raised` (file headers, idle buttons and chips), `text`, `muted`
//! (secondary text), `selection` (the list's selected row), `border`, `accent` and
//! `accent_text` (the text on it: primary buttons, chips), `added` and `removed` (the diff's
//! green and red hues; also success and danger), `warning`, `tag`, `compare`, and `syntax`
//! with `comment`, `string`, `keyword`, `function`, `type`, `number`, `property`, `tag`,
//! `attribute`. Optional: `lanes` (8 graph lane colours) and `ansi` (the 16 terminal
//! colours, 0–7 normal, 8–15 bright: the lanes come from them when `lanes` is left out).
//!
//! Every other colour is derived ([`derive`]): steps in OKLCH lightness between the given
//! grounds, the diff backgrounds from the `added` / `removed` hues, and then the contrast
//! fixes — a derived ground gives way to its text, a colour that doesn't reach its minimum
//! on its ground moves in lightness only ([`colour::readable_on`]). [`problems`] is the
//! contrast table every bundled scheme passes in both halves.
//!
//! Bundled files list every token of both halves (a test fails otherwise). Files of the
//! user (not read yet) may leave tokens or a whole half out: they come from `base`
//! (default `gitti`), see [`SchemeFile::complete`].

pub mod colour;

use std::sync::OnceLock;

use serde::Deserialize;

use crate::syntax::Category;
use crate::theme_choice::Appearance;
use colour::{Rgb, contrast, lch, mix, readable_on, shift, with_l};

/// The default scheme's id.
pub const DEFAULT: &str = "gitti";

/// The syntax colours of a half: one per highlighted category group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Syntax {
    pub comment: Rgb,
    pub string: Rgb,
    pub keyword: Rgb,
    pub function: Rgb,
    pub type_: Rgb,
    /// Numbers, constants and Markdown headings.
    pub number: Rgb,
    pub property: Rgb,
    pub tag: Rgb,
    pub attribute: Rgb,
}

impl Syntax {
    /// The colour of a category (`None`: the text colour — operators, punctuation).
    pub fn get(&self, c: Category) -> Option<Rgb> {
        Some(match c {
            Category::Comment => self.comment,
            Category::String => self.string,
            Category::Keyword => self.keyword,
            Category::Function => self.function,
            Category::Type => self.type_,
            Category::Number | Category::Constant | Category::Heading => self.number,
            Category::Property => self.property,
            Category::Tag => self.tag,
            Category::Attribute => self.attribute,
            Category::Operator | Category::Punctuation => return None,
        })
    }

    fn all_mut(&mut self) -> [&mut Rgb; 9] {
        [
            &mut self.comment,
            &mut self.string,
            &mut self.keyword,
            &mut self.function,
            &mut self.type_,
            &mut self.number,
            &mut self.property,
            &mut self.tag,
            &mut self.attribute,
        ]
    }

    /// Every colour with its token name.
    pub fn named(&self) -> [(&'static str, Rgb); 9] {
        [
            ("comment", self.comment),
            ("string", self.string),
            ("keyword", self.keyword),
            ("function", self.function),
            ("type", self.type_),
            ("number", self.number),
            ("property", self.property),
            ("tag", self.tag),
            ("attribute", self.attribute),
        ]
    }
}

/// Calls `$m!` with the palette roles that are one colour each, in field order but the
/// translucent `text_selection` last (a role equal to an earlier one gives way, `keep_apart`).
macro_rules! roles {
    ($m:ident) => {
        $m!(
            bg_toolbar, bg_sidebar, bg_list, bg_list_hover, bg_list_selected, bg_diff,
            bg_section, bg_file_header, bg_hunk_header, bg_hunk_gap, bg_gutter, bg_added,
            bg_removed, bg_added_gutter, bg_removed_gutter, bg_line_selected,
            bg_modal, border, text, text_strong, text_muted, text_faint, text_added,
            text_removed, accent, accent_text, danger, warning, success, tag, remote, compare,
            bg_compare, button_hover, text_selection
        )
    };
}

/// A scheme's half resolved: every colour the apps paint with. Field meanings are those of
/// gitti's `Palette` (`gitti-app/src/theme.rs`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colours {
    pub bg_toolbar: Rgb,
    pub bg_sidebar: Rgb,
    pub bg_list: Rgb,
    pub bg_list_hover: Rgb,
    pub bg_list_selected: Rgb,
    pub bg_diff: Rgb,
    pub bg_section: Rgb,
    pub bg_file_header: Rgb,
    pub bg_hunk_header: Rgb,
    pub bg_hunk_gap: Rgb,
    pub bg_gutter: Rgb,
    pub bg_added: Rgb,
    pub bg_removed: Rgb,
    pub bg_added_gutter: Rgb,
    pub bg_removed_gutter: Rgb,
    pub bg_line_selected: Rgb,
    /// Character selection, drawn at [`Self::text_selection_alpha`] over the text's ground.
    pub text_selection: Rgb,
    pub text_selection_alpha: f32,
    pub bg_modal: Rgb,
    pub border: Rgb,
    pub text: Rgb,
    pub text_strong: Rgb,
    pub text_muted: Rgb,
    pub text_faint: Rgb,
    pub text_added: Rgb,
    pub text_removed: Rgb,
    pub accent: Rgb,
    pub accent_text: Rgb,
    pub danger: Rgb,
    pub warning: Rgb,
    pub success: Rgb,
    pub tag: Rgb,
    pub remote: Rgb,
    pub compare: Rgb,
    pub bg_compare: Rgb,
    pub lanes: [Rgb; 8],
    pub button_hover: Rgb,
    pub syntax: Syntax,
    pub appearance: Appearance,
}

impl Colours {
    /// The default scheme's half: gitti's own bluish greys.
    pub const fn gitti(a: Appearance) -> Self {
        match a {
            Appearance::Dark => GITTI_DARK,
            Appearance::Light => GITTI_LIGHT,
        }
    }

    /// Every one-colour role with its field name, in field order (lanes not included).
    pub fn roles(&self) -> Vec<(&'static str, Rgb)> {
        macro_rules! list {
            ($($f:ident),*) => { vec![$((stringify!($f), self.$f)),*] };
        }
        roles!(list)
    }

    /// The one-colour roles and then the lanes.
    fn colours_mut(&mut self) -> Vec<&mut Rgb> {
        macro_rules! list {
            ($($f:ident),*) => { vec![$(&mut self.$f),*] };
        }
        let mut v = roles!(list);
        v.extend(self.lanes.iter_mut());
        v
    }
}

const GITTI_DARK: Colours = Colours {
    bg_toolbar: 0x1e252c,
    bg_sidebar: 0x272f37,
    bg_list: 0x2f3741,
    bg_list_hover: 0x353e49,
    bg_list_selected: 0x414c5a,
    bg_diff: 0x33404e,
    bg_section: 0x28323d,
    bg_file_header: 0x4d5f70,
    bg_hunk_header: 0x3f4f5e,
    bg_hunk_gap: 0x28323d,
    bg_gutter: 0x3b4957,
    bg_added: 0x36757e,
    bg_removed: 0x7a4450,
    bg_added_gutter: 0x305d67,
    bg_removed_gutter: 0x5f3a43,
    bg_line_selected: 0x4a70a8,
    text_selection: 0x7fb0ff,
    text_selection_alpha: 0.45,
    bg_modal: 0x384452,
    border: 0x1b222a,
    text: 0xd4d9e1,
    text_strong: 0xf2f4f7,
    text_muted: 0x9aa3ae,
    text_faint: 0x76808b,
    text_added: 0xe3f4f2,
    text_removed: 0xf6e4e7,
    accent: 0x7aaee8,
    accent_text: 0x10141a,
    danger: 0xe5737f,
    warning: 0xe5c07b,
    success: 0x86c79a,
    tag: 0xe5c07b,
    remote: 0x9aa5b4,
    compare: 0xb18be8,
    bg_compare: 0x463d5e,
    lanes: [0x7aaee8, 0xe57fb1, 0x86c79a, 0xe5a45f, 0xb18be8, 0x5fc4cf, 0xe5d06f, 0xe5737f],
    button_hover: 0x6b8190,
    // gpui-component's default dark highlight theme, which gitti used before it shared
    // gitty's highlighting engine.
    syntax: Syntax {
        comment: 0x9d9d9d,
        string: 0xa3e09f,
        keyword: 0x87b1f6,
        function: 0xb3c5f3,
        type_: 0xcba6f7,
        number: 0xcc9e00,
        property: 0xbcc4e0,
        tag: 0x419cff,
        attribute: 0x7faef9,
    },
    appearance: Appearance::Dark,
};

const GITTI_LIGHT: Colours = Colours {
    bg_toolbar: 0xdce3ea,
    bg_sidebar: 0xe8edf2,
    bg_list: 0xf3f6f9,
    bg_list_hover: 0xe4eaf0,
    bg_list_selected: 0xcfdae6,
    bg_diff: 0xfafbfc,
    bg_section: 0xe6ebf0,
    bg_file_header: 0xd2dce6,
    bg_hunk_header: 0xe1e8ef,
    bg_hunk_gap: 0xebeff3,
    bg_gutter: 0xedf1f5,
    bg_added: 0xd2eee8,
    bg_removed: 0xf6dce0,
    bg_added_gutter: 0xbde3da,
    bg_removed_gutter: 0xeec8ce,
    bg_line_selected: 0xaecaee,
    text_selection: 0x3d7fe0,
    text_selection_alpha: 0.30,
    bg_modal: 0xf6f8fa,
    border: 0xc2ccd6,
    text: 0x29323c,
    text_strong: 0x0f151c,
    text_muted: 0x56616d,
    text_faint: 0x818c99,
    text_added: 0x0f312b,
    text_removed: 0x3c1118,
    accent: 0x2d6cbc,
    accent_text: 0xffffff,
    danger: 0xbf3644,
    warning: 0x9c6400,
    success: 0x2a8047,
    tag: 0x946200,
    remote: 0x596677,
    compare: 0x7449c0,
    bg_compare: 0xe4daf5,
    lanes: [0x2d6cbc, 0xbf3f7c, 0x2a8047, 0xb8620f, 0x7449c0, 0x10808f, 0x8a7600, 0xbf3644],
    button_hover: 0xbccad8,
    // Darker tones of the dark half's hues.
    syntax: Syntax {
        comment: 0x6a737d,
        string: 0x1f7a33,
        keyword: 0x1d5bb8,
        function: 0x3a4fa8,
        type_: 0x8338bd,
        number: 0x925c00,
        property: 0x3b5578,
        tag: 0x1560c4,
        attribute: 0x2c66ab,
    },
    appearance: Appearance::Light,
};

// ---------------------------------------------------------------------- the file format

/// A `"#RRGGBB"` value of a scheme file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Hex(Rgb);

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        parse_hex(&s)
            .map(Hex)
            .ok_or_else(|| serde::de::Error::custom(format!("`{s}` is no colour (#RRGGBB)")))
    }
}

/// `#RRGGBB` (either case) as `0xRRGGBB`.
pub fn parse_hex(s: &str) -> Option<Rgb> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct SyntaxTokens {
    comment: Option<Hex>,
    string: Option<Hex>,
    keyword: Option<Hex>,
    function: Option<Hex>,
    #[serde(rename = "type")]
    type_: Option<Hex>,
    number: Option<Hex>,
    property: Option<Hex>,
    tag: Option<Hex>,
    attribute: Option<Hex>,
}

/// The tokens of one half as written (any may be missing until [`SchemeFile::complete`]).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct HalfTokens {
    background: Option<Hex>,
    chrome: Option<Hex>,
    raised: Option<Hex>,
    text: Option<Hex>,
    muted: Option<Hex>,
    selection: Option<Hex>,
    border: Option<Hex>,
    accent: Option<Hex>,
    accent_text: Option<Hex>,
    added: Option<Hex>,
    removed: Option<Hex>,
    warning: Option<Hex>,
    tag: Option<Hex>,
    compare: Option<Hex>,
    #[serde(default)]
    syntax: SyntaxTokens,
    lanes: Option<Vec<Hex>>,
    ansi: Option<Vec<Hex>>,
}

/// A scheme file as parsed ([`SchemeFile::parse`]).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchemeFile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    pub licence: String,
    pub source: Option<String>,
    pub copyright: Option<String>,
    /// Where tokens left out come from (user files; default [`DEFAULT`]).
    pub base: Option<String>,
    #[serde(default)]
    dark: HalfTokens,
    #[serde(default)]
    light: HalfTokens,
}

/// The base colours of one half, complete.
#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    pub background: Rgb,
    pub chrome: Rgb,
    pub raised: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub selection: Rgb,
    pub border: Rgb,
    pub accent: Rgb,
    pub accent_text: Rgb,
    pub added: Rgb,
    pub removed: Rgb,
    pub warning: Rgb,
    pub tag: Rgb,
    pub compare: Rgb,
    pub syntax: Syntax,
    pub lanes: Option<[Rgb; 8]>,
    pub ansi: Option<[Rgb; 16]>,
}

/// Replaces `//` comments (outside strings) by spaces, so lines and columns of errors stay
/// those of the file, and drops trailing commas.
fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.peek() == Some(&'/') {
            out.push(' ');
            while let Some(&n) = chars.peek() {
                if n == '\n' {
                    break;
                }
                out.push(if n == '\t' { '\t' } else { ' ' });
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    // Trailing commas: `,` followed by only whitespace and a closing bracket.
    let bytes: Vec<char> = out.chars().collect();
    let mut cleaned = String::with_capacity(out.len());
    for (i, &c) in bytes.iter().enumerate() {
        if c == ',' {
            let next = bytes[i + 1..].iter().find(|c| !c.is_whitespace());
            if matches!(next, Some('}') | Some(']')) {
                cleaned.push(' ');
                continue;
            }
        }
        cleaned.push(c);
    }
    cleaned
}

/// Whether `id` is a valid scheme id (lowercase ASCII letters, digits, '-').
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl SchemeFile {
    /// Parses a scheme file; errors name line and column.
    pub fn parse(text: &str) -> Result<Self, String> {
        let f: SchemeFile = serde_json::from_str(&strip_comments(text)).map_err(|e| e.to_string())?;
        if !valid_id(&f.id) {
            return Err(format!(
                "id `{}`: only lowercase letters, digits and '-'",
                f.id
            ));
        }
        Ok(f)
    }

    /// The scheme with every token: missing ones from `base` (the file `self.base`
    /// names — the caller looks it up; bundled files need none). Lists the tokens still
    /// missing, or a bad `lanes` / `ansi` length.
    pub fn complete(&self, base: Option<&SchemeFile>) -> Result<Scheme, String> {
        let mut missing = Vec::new();
        let mut halves = Vec::new();
        for (half, name, from) in [
            (&self.dark, "dark", base.map(|b| &b.dark)),
            (&self.light, "light", base.map(|b| &b.light)),
        ] {
            match complete_half(half, from, name, &mut missing) {
                Ok(b) => halves.push(b),
                Err(e) => return Err(format!("{}: {e}", self.id)),
            }
        }
        if !missing.is_empty() {
            return Err(format!("{}: missing {}", self.id, missing.join(", ")));
        }
        Ok(Scheme::from_bases(self, &halves[0], &halves[1]))
    }
}

fn complete_half(
    h: &HalfTokens,
    from: Option<&HalfTokens>,
    half: &str,
    missing: &mut Vec<String>,
) -> Result<Base, String> {
    let empty = HalfTokens::default();
    let from = from.unwrap_or(&empty);
    let mut get = |name: &str, own: Option<Hex>, base: Option<Hex>| match own.or(base) {
        Some(Hex(c)) => c,
        None => {
            missing.push(format!("{half}.{name}"));
            0
        }
    };
    let (s, fs) = (&h.syntax, &from.syntax);
    let syntax = Syntax {
        comment: get("syntax.comment", s.comment, fs.comment),
        string: get("syntax.string", s.string, fs.string),
        keyword: get("syntax.keyword", s.keyword, fs.keyword),
        function: get("syntax.function", s.function, fs.function),
        type_: get("syntax.type", s.type_, fs.type_),
        number: get("syntax.number", s.number, fs.number),
        property: get("syntax.property", s.property, fs.property),
        tag: get("syntax.tag", s.tag, fs.tag),
        attribute: get("syntax.attribute", s.attribute, fs.attribute),
    };
    let base = Base {
        background: get("background", h.background, from.background),
        chrome: get("chrome", h.chrome, from.chrome),
        raised: get("raised", h.raised, from.raised),
        text: get("text", h.text, from.text),
        muted: get("muted", h.muted, from.muted),
        selection: get("selection", h.selection, from.selection),
        border: get("border", h.border, from.border),
        accent: get("accent", h.accent, from.accent),
        accent_text: get("accent_text", h.accent_text, from.accent_text),
        added: get("added", h.added, from.added),
        removed: get("removed", h.removed, from.removed),
        warning: get("warning", h.warning, from.warning),
        tag: get("tag", h.tag, from.tag),
        compare: get("compare", h.compare, from.compare),
        syntax,
        lanes: fixed(h.lanes.as_ref().or(from.lanes.as_ref()), half, "lanes")?,
        ansi: fixed(h.ansi.as_ref().or(from.ansi.as_ref()), half, "ansi")?,
    };
    Ok(base)
}

fn fixed<const N: usize>(v: Option<&Vec<Hex>>, half: &str, what: &str) -> Result<Option<[Rgb; N]>, String> {
    let Some(v) = v else { return Ok(None) };
    let colours: Vec<Rgb> = v.iter().map(|h| h.0).collect();
    colours
        .try_into()
        .map(Some)
        .map_err(|v: Vec<Rgb>| format!("{half}.{what}: {} colours, {N} expected", v.len()))
}

// ---------------------------------------------------------------------- schemes

/// A colour scheme: its name and licence, and both halves resolved.
#[derive(Debug, Clone)]
pub struct Scheme {
    pub id: String,
    pub name: String,
    pub summary: String,
    /// SPDX id of the colours' licence.
    pub licence: String,
    /// Where the colours come from (third-party schemes).
    pub source: Option<String>,
    /// The notice the colours' licence asks to keep (third-party schemes).
    pub copyright: Option<String>,
    pub dark: Colours,
    pub light: Colours,
}

impl Scheme {
    fn from_bases(f: &SchemeFile, dark: &Base, light: &Base) -> Self {
        Self {
            id: f.id.clone(),
            name: f.name.clone(),
            summary: f.summary.clone(),
            licence: f.licence.clone(),
            source: f.source.clone(),
            copyright: f.copyright.clone(),
            dark: derive(dark, Appearance::Dark),
            light: derive(light, Appearance::Light),
        }
    }

    /// The half for `a`.
    pub fn colours(&self, a: Appearance) -> &Colours {
        match a {
            Appearance::Dark => &self.dark,
            Appearance::Light => &self.light,
        }
    }

    /// Third-party colours (listed with their licence in the third-party licences).
    pub fn third_party(&self) -> bool {
        self.source.is_some()
    }

    /// The menu / palette label: "Colour Scheme: Nord", the current one marked
    /// "(current)" (a state `palette::normalize` drops).
    pub fn palette_label(&self, current: &str) -> String {
        let mark = if self.id == current { " (current)" } else { "" };
        format!("{PALETTE_PREFIX}{}{mark}", self.name)
    }

    /// The status message after choosing it.
    pub fn chosen_message(&self) -> String {
        format!("Colour scheme: {}", self.name)
    }

    /// A strip of its colours for a chooser (`a`'s half): ground, text, accent, added,
    /// removed and three lanes.
    pub fn strip(&self, a: Appearance) -> [Rgb; 8] {
        let c = self.colours(a);
        [
            c.bg_list,
            c.text,
            c.accent,
            c.success,
            c.danger,
            c.lanes[1],
            c.lanes[3],
            c.lanes[5],
        ]
    }
}

/// The palette entries' prefix ("Colour Scheme: Nord").
pub const PALETTE_PREFIX: &str = "Colour Scheme: ";

/// The bundled scheme files, in menu order (the default first).
const BUNDLED: &[&str] = &[
    include_str!("../schemes/gitti.jsonc"),
    include_str!("../schemes/alm.jsonc"),
    include_str!("../schemes/alm-warm.jsonc"),
    include_str!("../schemes/alm-deep.jsonc"),
    include_str!("../schemes/catppuccin.jsonc"),
    include_str!("../schemes/gruvbox.jsonc"),
    include_str!("../schemes/solarized.jsonc"),
    include_str!("../schemes/tokyo-night.jsonc"),
    include_str!("../schemes/nord.jsonc"),
    include_str!("../schemes/dracula.jsonc"),
    include_str!("../schemes/rose-pine.jsonc"),
    include_str!("../schemes/kanagawa.jsonc"),
    include_str!("../schemes/everforest.jsonc"),
    include_str!("../schemes/ayu.jsonc"),
    include_str!("../schemes/flexoki.jsonc"),
    include_str!("../schemes/tomorrow.jsonc"),
    include_str!("../schemes/night-owl.jsonc"),
];

/// The bundled files as parsed (tests, the licence list's generator).
pub fn bundled_files() -> Vec<Result<SchemeFile, String>> {
    BUNDLED.iter().map(|t| SchemeFile::parse(t)).collect()
}

/// Every bundled scheme, the default first ([`DEFAULT`]: gitti's constants). Parsed and
/// derived once; a bundled file that doesn't parse is left out (a test keeps them all
/// parsing).
pub fn all() -> &'static [Scheme] {
    static ALL: OnceLock<Vec<Scheme>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = Vec::with_capacity(BUNDLED.len());
        for f in bundled_files().into_iter().flatten() {
            if f.id == DEFAULT {
                out.push(Scheme {
                    id: f.id,
                    name: f.name,
                    summary: f.summary,
                    licence: f.licence,
                    source: None,
                    copyright: None,
                    dark: Colours::gitti(Appearance::Dark),
                    light: Colours::gitti(Appearance::Light),
                });
            } else if let Ok(s) = f.complete(None) {
                out.push(s);
            }
        }
        out
    })
}

/// The bundled scheme `id`.
pub fn find(id: &str) -> Option<&'static Scheme> {
    all().iter().find(|s| s.id == id)
}

/// The scheme to show for the setting `id`: it, or the default for an unknown id.
pub fn or_default(id: &str) -> &'static Scheme {
    find(id).unwrap_or_else(|| &all()[0])
}

/// The colours of setting `id` (the default scheme for an unknown one) in half `a`.
pub fn colours(id: &str, a: Appearance) -> &'static Colours {
    or_default(id).colours(a)
}

/// The scheme after `id` in menu order (wrapping; the first for an unknown id).
pub fn next(id: &str) -> &'static Scheme {
    let all = all();
    match all.iter().position(|s| s.id == id) {
        Some(i) => &all[(i + 1) % all.len()],
        None => &all[0],
    }
}

/// What the status line says when the stored scheme is unknown (a newer version's, or a
/// removed one).
pub fn unknown_message(id: &str) -> String {
    format!("Colour scheme `{id}` is unknown here: showing {DEFAULT}")
}

// ---------------------------------------------------------------------- derivation

/// A colour in OKLCH with lightness `l`, chroma at most `c` (the hue colour's own chroma
/// when lower) and the hue of `hue`.
fn tint(hue: Rgb, l: f32, c: f32) -> Rgb {
    let v = lch(hue);
    colour::from_lch(colour::Lch { l, c: v.c.min(c), h: v.h })
}

/// `c`'s lightness moved by the fraction `t` of the way to white (`up`) or black.
fn toward_end(c: Rgb, up: bool, t: f32) -> Rgb {
    let l = lch(c).l;
    with_l(c, if up { l + (1. - l) * t } else { l * (1. - t) })
}

/// Every colour of half `a` from its base colours: the derived roles (lightness steps
/// measured from gitti's own palettes), then the contrast fixes ([`problems`] lists what
/// they guarantee), then [`keep_apart`].
pub fn derive(b: &Base, a: Appearance) -> Colours {
    let dark = a.is_dark();
    let bg = b.background;
    let bg_l = lch(bg).l;
    // Diff lines: the scheme's green / red at low chroma, a step off the ground.
    let (added_dl, removed_dl, line_c) = if dark { (0.15, 0.12, 0.07) } else { (-0.05, -0.055, 0.035) };
    let bg_added = tint(b.added, bg_l + added_dl, line_c);
    let bg_removed = tint(b.removed, bg_l + removed_dl, line_c);
    let gutter = |line: Rgb| {
        let v = lch(line);
        let (dl, k) = if dark { (-0.075, 0.8) } else { (-0.04, 1.4) };
        colour::from_lch(colour::Lch { l: v.l + dl, c: v.c * k, h: v.h })
    };
    let text_strong = toward_end(b.text, dark, 0.5);
    let diff_text = |hue: Rgb| {
        let l = (lch(b.text).l + lch(text_strong).l) / 2.;
        tint(hue, l, if dark { 0.02 } else { 0.04 })
    };
    let lanes = b.lanes.unwrap_or_else(|| match b.ansi {
        Some(x) => [b.accent, x[5], x[2], x[3], x[4], x[6], x[1], x[13]],
        None => [
            b.accent,
            b.syntax.keyword,
            b.added,
            b.syntax.number,
            b.compare,
            b.syntax.attribute,
            b.tag,
            b.removed,
        ],
    });
    let section = mix(b.chrome, bg, 0.6);
    let mut c = Colours {
        bg_toolbar: b.chrome,
        bg_sidebar: mix(b.chrome, bg, 0.55),
        bg_list: bg,
        bg_list_hover: shift(bg, if dark { 0.03 } else { -0.035 }),
        bg_list_selected: b.selection,
        bg_diff: bg,
        bg_section: section,
        bg_file_header: b.raised,
        bg_hunk_header: mix(bg, b.raised, 0.6),
        bg_hunk_gap: section,
        bg_gutter: mix(bg, b.raised, 0.35),
        bg_added,
        bg_removed,
        bg_added_gutter: gutter(bg_added),
        bg_removed_gutter: gutter(bg_removed),
        bg_line_selected: tint(b.accent, bg_l + if dark { 0.21 } else { -0.14 }, if dark { 0.1 } else { 0.06 }),
        text_selection: b.accent,
        text_selection_alpha: if dark { 0.45 } else { 0.30 },
        bg_modal: if dark { mix(bg, b.raised, 0.33) } else { shift(bg, 0.006) },
        border: b.border,
        text: b.text,
        text_strong,
        text_muted: b.muted,
        text_faint: mix(b.muted, bg, 0.35),
        text_added: diff_text(b.added),
        text_removed: diff_text(b.removed),
        accent: b.accent,
        accent_text: b.accent_text,
        danger: b.removed,
        warning: b.warning,
        success: b.added,
        tag: b.tag,
        remote: b.muted,
        compare: b.compare,
        bg_compare: tint(b.compare, bg_l + if dark { 0.05 } else { -0.067 }, if dark { 0.056 } else { 0.038 }),
        lanes,
        button_hover: shift(b.raised, if dark { 0.11 } else { -0.06 }),
        syntax: b.syntax,
        appearance: a,
    };
    fix_contrast(&mut c);
    keep_apart(&mut c);
    c
}

/// Text readable on every ground it is drawn on.
const TEXT: f32 = 4.5;
/// Secondary text, marks and graph lanes.
const MARK: f32 = 3.0;

/// The contrast fixes of [`derive`], in an order where a later one never undoes an
/// earlier one: grounds give way to text first, then marks move on their grounds.
fn fix_contrast(c: &mut Colours) {
    let text = c.text;
    for g in [
        &mut c.bg_list,
        &mut c.bg_diff,
        &mut c.bg_toolbar,
        &mut c.bg_sidebar,
        &mut c.bg_list_selected,
        &mut c.bg_modal,
        &mut c.bg_file_header,
        &mut c.bg_hunk_header,
    ] {
        *g = readable_on(*g, text, TEXT);
    }
    for g in [c.bg_list, c.bg_sidebar, c.bg_diff, c.bg_list_selected, c.bg_modal, c.bg_toolbar] {
        c.text_muted = readable_on(c.text_muted, g, MARK);
    }
    c.bg_added = readable_on(c.bg_added, c.text_added, TEXT);
    c.bg_removed = readable_on(c.bg_removed, c.text_removed, TEXT);
    c.bg_line_selected = readable_on(c.bg_line_selected, c.text_strong, TEXT);
    c.accent_text = readable_on(c.accent_text, c.accent, TEXT);
    c.danger = readable_on(c.danger, c.accent_text, TEXT);
    let list = c.bg_list;
    for m in [
        &mut c.accent,
        &mut c.danger,
        &mut c.warning,
        &mut c.success,
        &mut c.tag,
        &mut c.compare,
        &mut c.remote,
    ] {
        *m = readable_on(*m, list, MARK);
    }
    // The accent may have moved: its text again (it moves away from the accent, never
    // towards the list's side).
    c.accent_text = readable_on(c.accent_text, c.accent, TEXT);
    for lane in &mut c.lanes {
        *lane = readable_on(*lane, list, MARK);
    }
    let grounds = syntax_grounds(c);
    for s in c.syntax.all_mut() {
        for &(g, min, _) in &grounds {
            *s = readable_on(*s, g, min);
        }
    }
}

/// The grounds syntax colours are drawn on, with their minimum: 3 : 1 on the diff and, in
/// the light half, on the added / removed lines; the dark half tints those lines more
/// strongly (gitti's own syntax colours read at a little under 2 : 1 there).
fn syntax_grounds(c: &Colours) -> Vec<(Rgb, f32, &'static str)> {
    let mut g = vec![(c.bg_diff, MARK, "diff")];
    if c.appearance.is_dark() {
        g.extend([(c.bg_added, 1.8, "added line"), (c.bg_removed, 1.8, "removed line")]);
    } else {
        g.extend([(c.bg_added, MARK, "added line"), (c.bg_removed, MARK, "removed line")]);
    }
    g
}

/// No two roles share a colour: a role equal to an earlier one moves by one unit of its
/// blue channel (invisible). gitty finds a colour's 16-colour role by its value, which
/// needs this.
pub fn keep_apart(c: &mut Colours) {
    let mut seen: Vec<Rgb> = Vec::new();
    for r in c.colours_mut() {
        let mut v = *r;
        let mut step = 1i32;
        while seen.contains(&v) {
            let blue = (*r & 0xff) as i32;
            let nb = if blue + step <= 0xff { blue + step } else { blue - step };
            v = (*r & 0xffff00) | nb.clamp(0, 0xff) as u32;
            step += 1;
        }
        *r = v;
        seen.push(v);
    }
}

/// The contrast table: every pair below its minimum, as "what: ratio < minimum". Every
/// bundled scheme passes it in both halves, gitti's own palettes included.
pub fn problems(c: &Colours) -> Vec<String> {
    let mut out = Vec::new();
    let mut need = |fg: Rgb, bg: Rgb, min: f32, what: String| {
        let r = contrast(fg, bg);
        if r < min {
            out.push(format!("{what}: {r:.2} < {min}"));
        }
    };
    for (bg, what) in [
        (c.bg_list, "list"),
        (c.bg_sidebar, "sidebar"),
        (c.bg_diff, "diff"),
        (c.bg_list_selected, "selected row"),
        (c.bg_modal, "dialog"),
        (c.bg_toolbar, "toolbar"),
        (c.bg_file_header, "file header"),
        (c.bg_hunk_header, "hunk header"),
    ] {
        need(c.text, bg, TEXT, format!("text on {what}"));
    }
    for (bg, what) in [
        (c.bg_list, "list"),
        (c.bg_sidebar, "sidebar"),
        (c.bg_diff, "diff"),
        (c.bg_list_selected, "selected row"),
        (c.bg_modal, "dialog"),
        (c.bg_toolbar, "toolbar"),
    ] {
        need(c.text_muted, bg, MARK, format!("muted text on {what}"));
    }
    for (fg, bg, what) in [
        (c.text_added, c.bg_added, "text on an added line"),
        (c.text_removed, c.bg_removed, "text on a removed line"),
        (c.text_strong, c.bg_line_selected, "text on a selected line"),
        (c.accent_text, c.accent, "accent text on the accent"),
        (c.accent_text, c.danger, "accent text on a danger button"),
    ] {
        need(fg, bg, TEXT, what.to_string());
    }
    for (fg, what) in [
        (c.accent, "accent"),
        (c.danger, "danger"),
        (c.warning, "warning"),
        (c.success, "success"),
        (c.tag, "tag"),
        (c.compare, "compare"),
        (c.remote, "remote"),
    ] {
        need(fg, c.bg_list, MARK, format!("{what} on the list"));
    }
    for (i, lane) in c.lanes.iter().enumerate() {
        need(*lane, c.bg_list, MARK, format!("lane {i} on the list"));
    }
    for (name, s) in c.syntax.named() {
        for (g, min, what) in syntax_grounds(c) {
            need(s, g, min, format!("syntax {name} on the {what}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gitti_test::test]
    fn comments_and_trailing_commas() {
        let f = SchemeFile::parse(
            "// head\n{ \"id\": \"x-1\", // the id\n \"name\": \"X // not a comment\",\n \
             \"licence\": \"MIT\", \"dark\": { \"text\": \"#AbCdEf\", }, }\n",
        )
        .unwrap();
        assert_eq!(f.name, "X // not a comment");
        assert_eq!(f.dark.text, Some(Hex(0xabcdef)));
        // Errors name the line.
        let e = SchemeFile::parse("{\n \"id\": \"x\",\n \"name\": \"X\", \"licence\": \"MIT\",\n \"dark\": { \"text\": \"#12345\" }\n}")
            .unwrap_err();
        assert!(e.contains("line 4"), "{e}");
        assert!(SchemeFile::parse("{ \"id\": \"X\", \"name\": \"X\", \"licence\": \"MIT\" }").is_err());
        assert!(
            SchemeFile::parse("{ \"id\": \"x\", \"name\": \"X\", \"licence\": \"MIT\", \"colour\": 1 }").is_err(),
            "unknown keys are errors"
        );
    }

    /// Every bundled file parses, lists every token of both halves, has a unique valid id
    /// and its licence data: third-party colours name their source and copyright; gitti
    /// and the Alm schemes are the project's own (no person named).
    #[gitti_test::test]
    fn every_bundled_scheme_is_complete() {
        let files = bundled_files();
        assert_eq!(files.len(), all().len(), "a bundled file failed to parse or complete");
        let mut ids = Vec::new();
        for f in files {
            let f = f.unwrap();
            assert!(!ids.contains(&f.id), "{} twice", f.id);
            assert!(f.base.is_none(), "{}: bundled files list every token", f.id);
            f.complete(None).unwrap();
            assert!(!f.name.is_empty() && !f.summary.is_empty(), "{}", f.id);
            match &f.source {
                Some(source) => {
                    assert!(source.starts_with("https://"), "{}", f.id);
                    assert!(["MIT", "Apache-2.0"].contains(&f.licence.as_str()), "{}", f.id);
                    // MIT asks to keep the copyright notice (Apache-2.0 a NOTICE file, which
                    // the source of the one Apache-2.0 scheme doesn't have).
                    if f.licence == "MIT" {
                        assert!(f.copyright.as_deref().is_some_and(|c| c.starts_with("Copyright")), "{}", f.id);
                    }
                }
                None => {
                    assert_eq!(f.licence, "MIT OR Apache-2.0", "{}", f.id);
                    assert!(f.copyright.is_none(), "{}", f.id);
                }
            }
            ids.push(f.id);
        }
        assert_eq!(all()[0].id, DEFAULT);
        assert_eq!(or_default("no-such-scheme").id, DEFAULT);
        assert_eq!(next(DEFAULT).id, all()[1].id);
        assert_eq!(next(&all().last().unwrap().id).id, DEFAULT);
    }

    /// The default scheme is gitti's constants; its file (to copy from) lists exactly their
    /// base colours.
    #[gitti_test::test]
    fn gitti_file_matches_the_constants() {
        let f = bundled_files().remove(0).unwrap();
        assert_eq!(f.id, DEFAULT);
        for a in [Appearance::Dark, Appearance::Light] {
            let c = Colours::gitti(a);
            assert_eq!(*colours(DEFAULT, a), c);
            let h = if a.is_dark() { &f.dark } else { &f.light };
            let got = |t: Option<Hex>| t.unwrap().0;
            let pairs = [
                (got(h.background), c.bg_list, "background"),
                (got(h.chrome), c.bg_toolbar, "chrome"),
                (got(h.raised), c.bg_file_header, "raised"),
                (got(h.text), c.text, "text"),
                (got(h.muted), c.text_muted, "muted"),
                (got(h.selection), c.bg_list_selected, "selection"),
                (got(h.border), c.border, "border"),
                (got(h.accent), c.accent, "accent"),
                (got(h.accent_text), c.accent_text, "accent_text"),
                (got(h.added), c.success, "added"),
                (got(h.removed), c.danger, "removed"),
                (got(h.warning), c.warning, "warning"),
                (got(h.tag), c.tag, "tag"),
                (got(h.compare), c.compare, "compare"),
            ];
            for (file, constant, what) in pairs {
                assert_eq!(file, constant, "{a:?} {what}");
            }
            let lanes: Vec<Rgb> = h.lanes.as_ref().unwrap().iter().map(|h| h.0).collect();
            assert_eq!(lanes, c.lanes);
            let complete = f.complete(None).unwrap();
            assert_eq!(complete.colours(a).syntax, c.syntax, "{a:?} syntax");
        }
    }

    /// The contrast table holds for every scheme in both halves (gitti's constants too).
    #[gitti_test::test]
    fn every_scheme_keeps_text_readable() {
        let mut bad = Vec::new();
        for s in all() {
            for a in [Appearance::Dark, Appearance::Light] {
                for p in problems(s.colours(a)) {
                    bad.push(format!("{} {a:?}: {p}", s.id));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// Derived schemes keep their roles apart (gitty's 16-colour roles are found by
    /// value) and their grounds visibly apart.
    #[gitti_test::test]
    fn derived_roles_stay_apart() {
        for s in &all()[1..] {
            for a in [Appearance::Dark, Appearance::Light] {
                let c = s.colours(a);
                let mut all: Vec<Rgb> = c.roles().into_iter().map(|(_, v)| v).collect();
                all.extend(c.lanes);
                let n = all.len();
                all.sort_unstable();
                all.dedup();
                assert_eq!(all.len(), n, "{} {a:?}: two roles share a colour", s.id);
                for (x, y, what) in [
                    (c.bg_list, c.bg_list_selected, "selected row"),
                    (c.bg_diff, c.bg_added, "added line"),
                    (c.bg_diff, c.bg_removed, "removed line"),
                    (c.bg_added, c.bg_removed, "added / removed"),
                    (c.bg_diff, c.bg_line_selected, "selected line"),
                ] {
                    let d = colour::distance(x, y);
                    assert!(d >= 0.03, "{} {a:?}: {what} too close to its ground ({d:.3})", s.id);
                }
            }
        }
    }

    #[gitti_test::test]
    fn labels() {
        let nord = find("nord").unwrap();
        assert_eq!(nord.palette_label("nord"), "Colour Scheme: Nord (current)");
        assert_eq!(nord.palette_label(DEFAULT), "Colour Scheme: Nord");
        assert_eq!(nord.chosen_message(), "Colour scheme: Nord");
        assert!(nord.third_party() && !find("alm").unwrap().third_party());
    }

    #[gitti_test::test]
    fn missing_tokens_come_from_the_base() {
        let gitti = bundled_files().remove(0).unwrap();
        let mine = SchemeFile::parse(
            "{ \"id\": \"mine\", \"name\": \"Mine\", \"licence\": \"MIT\", \
             \"dark\": { \"accent\": \"#FF8800\" } }",
        )
        .unwrap();
        let e = mine.complete(None).unwrap_err();
        assert!(e.contains("dark.background") && e.contains("light.text"), "{e}");
        let s = mine.complete(Some(&gitti)).unwrap();
        assert_eq!(s.dark.bg_list, 0x2f3741);
        assert_eq!(s.dark.accent, 0xff8800);
        // (Lanes equal to a role move by one unit, `keep_apart`.)
        assert_eq!(s.dark.lanes[1], Colours::gitti(Appearance::Dark).lanes[1]);
        assert!(problems(&s.dark).is_empty() && problems(&s.light).is_empty());
    }
}
