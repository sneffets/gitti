//! Our own palettes (dark and light bluish grey, [`Palette::for_appearance`]) and persisted
//! user settings.

use gpui_kit::*;
use serde::{Deserialize, Serialize};

fn rgb_hex(hex: u32) -> Hsla {
    rgb(hex).into()
}

#[derive(Clone)]
pub struct Palette {
    pub bg_toolbar: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_list: Hsla,
    pub bg_list_hover: Hsla,
    pub bg_list_selected: Hsla,
    pub bg_diff: Hsla,
    pub bg_section: Hsla,
    pub bg_file_header: Hsla,
    pub bg_hunk_header: Hsla,
    pub bg_hunk_gap: Hsla,
    pub bg_gutter: Hsla,
    pub bg_added: Hsla,
    pub bg_removed: Hsla,
    pub bg_added_gutter: Hsla,
    pub bg_removed_gutter: Hsla,
    pub bg_line_selected: Hsla,
    /// Character selection (copy) — translucent, so added/removed backgrounds show through.
    pub text_selection: Hsla,
    pub bg_modal: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_strong: Hsla,
    pub text_muted: Hsla,
    pub text_faint: Hsla,
    pub text_added: Hsla,
    pub text_removed: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    pub success: Hsla,
    pub tag: Hsla,
    pub remote: Hsla,
    /// Compare mode (banner, marked base row): purple, unlike any commit view colour.
    pub compare: Hsla,
    pub bg_compare: Hsla,
    pub lanes: [Hsla; 8],
    /// Secondary buttons under the mouse (gpui-component's `secondary_hover`; default
    /// buttons take a translucent tint, `apply_to_components`).
    pub button_hover: Hsla,
    /// Which one this is: syntax colours ([`crate::highlight::syntax_style`]), intra-line
    /// marks (lighter on dark, darker on light) and the component theme follow it.
    pub appearance: Appearance,
}

pub use gitti_core::theme_choice::{Appearance, ThemeChoice};

impl Palette {
    pub fn for_appearance(a: Appearance) -> Self {
        match a {
            Appearance::Dark => Self::dark(),
            Appearance::Light => Self::light(),
        }
    }

    pub fn is_dark(&self) -> bool {
        self.appearance.is_dark()
    }

    /// The HSL lightness the intra-line marks add (dark) or take away (light) at `strength`
    /// percent (`gitti_core::intraline::lift`).
    pub fn intraline_lift(&self, strength: u32) -> f32 {
        let lift = gitti_core::intraline::lift(strength);
        if self.is_dark() { lift } else { -lift }
    }

    pub fn dark() -> Self {
        Self {
            bg_toolbar: rgb_hex(0x1e252c),
            bg_sidebar: rgb_hex(0x272f37),
            bg_list: rgb_hex(0x2f3741),
            bg_list_hover: rgb_hex(0x353e49),
            bg_list_selected: rgb_hex(0x414c5a),
            bg_diff: rgb_hex(0x33404e),
            bg_section: rgb_hex(0x28323d),
            bg_file_header: rgb_hex(0x4d5f70),
            bg_hunk_header: rgb_hex(0x3f4f5e),
            bg_hunk_gap: rgb_hex(0x28323d),
            bg_gutter: rgb_hex(0x3b4957),
            bg_added: rgb_hex(0x36757e),
            bg_removed: rgb_hex(0x7a4450),
            bg_added_gutter: rgb_hex(0x305d67),
            bg_removed_gutter: rgb_hex(0x5f3a43),
            bg_line_selected: rgb_hex(0x4a70a8),
            text_selection: rgb_hex(0x7fb0ff).opacity(0.45),
            bg_modal: rgb_hex(0x384452),
            border: rgb_hex(0x1b222a),
            text: rgb_hex(0xd4d9e1),
            text_strong: rgb_hex(0xf2f4f7),
            text_muted: rgb_hex(0x9aa3ae),
            text_faint: rgb_hex(0x76808b),
            text_added: rgb_hex(0xe3f4f2),
            text_removed: rgb_hex(0xf6e4e7),
            accent: rgb_hex(0x7aaee8),
            accent_text: rgb_hex(0x10141a),
            danger: rgb_hex(0xe5737f),
            warning: rgb_hex(0xe5c07b),
            success: rgb_hex(0x86c79a),
            tag: rgb_hex(0xe5c07b),
            remote: rgb_hex(0x9aa5b4),
            compare: rgb_hex(0xb18be8),
            bg_compare: rgb_hex(0x463d5e),
            lanes: [
                rgb_hex(0x7aaee8),
                rgb_hex(0xe57fb1),
                rgb_hex(0x86c79a),
                rgb_hex(0xe5a45f),
                rgb_hex(0xb18be8),
                rgb_hex(0x5fc4cf),
                rgb_hex(0xe5d06f),
                rgb_hex(0xe5737f),
            ],
            button_hover: rgb_hex(0x6b8190),
            appearance: Appearance::Dark,
        }
    }

    /// The light palette: the dark one's bluish greys, light. Keep in sync with gitty's
    /// `Palette::light` (`gitty/src/theme.rs`).
    pub fn light() -> Self {
        Self {
            bg_toolbar: rgb_hex(0xdce3ea),
            bg_sidebar: rgb_hex(0xe8edf2),
            bg_list: rgb_hex(0xf3f6f9),
            bg_list_hover: rgb_hex(0xe4eaf0),
            bg_list_selected: rgb_hex(0xcfdae6),
            bg_diff: rgb_hex(0xfafbfc),
            bg_section: rgb_hex(0xe6ebf0),
            bg_file_header: rgb_hex(0xd2dce6),
            bg_hunk_header: rgb_hex(0xe1e8ef),
            bg_hunk_gap: rgb_hex(0xebeff3),
            bg_gutter: rgb_hex(0xedf1f5),
            bg_added: rgb_hex(0xd2eee8),
            bg_removed: rgb_hex(0xf6dce0),
            bg_added_gutter: rgb_hex(0xbde3da),
            bg_removed_gutter: rgb_hex(0xeec8ce),
            bg_line_selected: rgb_hex(0xaecaee),
            text_selection: rgb_hex(0x3d7fe0).opacity(0.30),
            bg_modal: rgb_hex(0xf6f8fa),
            border: rgb_hex(0xc2ccd6),
            text: rgb_hex(0x29323c),
            text_strong: rgb_hex(0x0f151c),
            text_muted: rgb_hex(0x56616d),
            text_faint: rgb_hex(0x818c99),
            text_added: rgb_hex(0x0f312b),
            text_removed: rgb_hex(0x3c1118),
            accent: rgb_hex(0x2d6cbc),
            accent_text: rgb_hex(0xffffff),
            danger: rgb_hex(0xbf3644),
            warning: rgb_hex(0x9c6400),
            success: rgb_hex(0x2a8047),
            tag: rgb_hex(0x946200),
            remote: rgb_hex(0x596677),
            compare: rgb_hex(0x7449c0),
            bg_compare: rgb_hex(0xe4daf5),
            lanes: [
                rgb_hex(0x2d6cbc),
                rgb_hex(0xbf3f7c),
                rgb_hex(0x2a8047),
                rgb_hex(0xb8620f),
                rgb_hex(0x7449c0),
                rgb_hex(0x10808f),
                rgb_hex(0x8a7600),
                rgb_hex(0xbf3644),
            ],
            button_hover: rgb_hex(0xbccad8),
            appearance: Appearance::Light,
        }
    }
}

impl Global for Palette {}

/// Corner radius of the label boxes — ref badges (branches, tags, worktrees, the merge /
/// compare marks) and the count / stat pills of the diff. Buttons, check boxes and switches
/// are rounded too (`button_look`); everything else — menus, inputs, tooltips, dialogs,
/// pickers, panels — is square, through the component theme's radius
/// ([`apply_to_components`]) and no `rounded_*` on our own elements. Same as gpui's
/// `rounded_sm` (scales with the UI font).
pub const BADGE_RADIUS: Rems = Rems(0.125);

/// The component theme's corner radius: square to the eye, but not zero (see
/// [`apply_to_components`]).
pub const SQUARE: Pixels = px(0.01);

/// Aligns gpui-component's theme (buttons, menus, popovers) with our palette. Its dark
/// theme uses near-black hover / pressed colours, which are invisible on our blue-grey
/// panels — buttons felt dead.
pub fn apply_to_components(p: &Palette, cx: &mut App) {
    use gpui_kit::component::{Theme, ThemeMode};
    // The kit's own light / dark theme first (inputs, scrollbars, the editor's highlight
    // theme), then our colours over it.
    let mode = if p.is_dark() { ThemeMode::Dark } else { ThemeMode::Light };
    if Theme::global(cx).mode != mode {
        Theme::change(mode, None, cx);
    }
    Theme::update(cx, |t| {
        // Square corners on the kit's surfaces: inputs, popup / context / menu-bar menus,
        // tooltips, kbd chips (buttons get their own, `button_look::BUTTON_RADIUS`). A
        // hundredth of a pixel instead of zero: it draws square, but the kit squares its
        // round shapes too (`radius_full`: scrollbar thumbs, the divider's grip, dots) only
        // when the radius is exactly zero.
        t.radius = SQUARE;
        t.radius_lg = SQUARE;
        let c = &mut t.colors;
        let dark = p.is_dark();
        // Buttons need a clear edge and a fill that differs from every surface they
        // stand on (file / hunk headers, dialogs, settings, toolbar). A
        // translucent tint does that on all of them alike: white over the dark panels, our
        // ink over the light ones, a dark line (dark) / a grey one (light) around it.
        let ink = if dark { white() } else { p.text_strong };
        c.button = ink.opacity(if dark { 0.10 } else { 0.06 });
        c.button_hover = ink.opacity(if dark { 0.18 } else { 0.11 });
        c.button_foreground = p.text_strong;
        // The default button's border (and the text fields').
        c.input = if dark { black().opacity(0.45) } else { p.text_strong.opacity(0.22) };
        // Pressed default / ghost buttons, and a chosen option (`button_look::chip`).
        c.button_active = p.accent.opacity(0.45);
        // Ghost buttons hover with `accent` at 50 % (dark) / 100 % (light), menus highlight
        // items with it.
        c.accent = ink.opacity(if dark { 0.36 } else { 0.11 });
        c.accent_foreground = p.text_strong;
        // The dialog's action (Commit, OK, Stash, …) in our accent, a destructive one in
        // our danger red — the kit's own were near white / near black and its red.
        let shift = |c: Hsla, d: f32| Hsla { l: (c.l + d).clamp(0., 1.), ..c };
        let (hover, active) = if dark { (0.06, -0.08) } else { (-0.06, -0.12) };
        c.button_primary = p.accent;
        c.button_primary_hover = shift(p.accent, hover);
        c.button_primary_active = shift(p.accent, active);
        c.button_primary_foreground = p.accent_text;
        c.button_danger = p.danger;
        c.button_danger_hover = shift(p.danger, hover);
        c.button_danger_active = shift(p.danger, active);
        c.button_danger_foreground = p.accent_text;
        c.secondary = p.bg_file_header;
        c.secondary_hover = p.button_hover;
        c.secondary_active = p.accent.opacity(0.55);
        c.secondary_foreground = p.text_strong;
        c.popover = p.bg_modal;
        c.popover_foreground = p.text;
        c.border = p.border;
        // Code editor (merge result): gutter and current line in our colours, not black.
        let mut ht = (*t.highlight_theme).clone();
        ht.style.editor_gutter_background = Some(p.bg_gutter);
        ht.style.editor_active_line = Some(p.bg_list_hover);
        ht.style.editor_line_number = Some(p.text_faint);
        ht.style.editor_active_line_number = Some(p.text_strong);
        t.highlight_theme = std::sync::Arc::new(ht);
    });
}

/// The theme setting the app shows (a global; [`apply_theme`] keeps it and the palette in
/// step).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThemeState {
    pub choice: ThemeChoice,
}

impl Global for ThemeState {}

/// The OS appearance as a palette choice (vibrant variants are plain light / dark).
pub fn appearance_of(a: WindowAppearance) -> Appearance {
    match a {
        WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
        WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
    }
}

/// Shows `choice`: the palette for it (with System the OS appearance, `window`'s when given
/// — on Linux the window knows it better than the app), the component theme over it, and
/// on macOS the window frames forced to match (System: they follow the OS again). Every
/// window is redrawn when the palette changed. Called at start, when the setting changes
/// and when the OS appearance changes ([`on_system_appearance_changed`]).
pub fn apply_theme(choice: ThemeChoice, window: Option<&Window>, cx: &mut App) {
    let system = appearance_of(window.map_or_else(|| cx.window_appearance(), |w| w.appearance()));
    let shown = choice.resolve(Some(system));
    let before = cx.try_global::<ThemeState>().copied();
    if before.map(|s| s.choice) != Some(choice) {
        cx.set_window_appearance(match choice {
            ThemeChoice::System => None,
            ThemeChoice::Light => Some(WindowAppearance::Light),
            ThemeChoice::Dark => Some(WindowAppearance::Dark),
        });
        cx.set_global(ThemeState { choice });
    }
    if cx.try_global::<Palette>().map(|p| p.appearance) != Some(shown) {
        let p = Palette::for_appearance(shown);
        apply_to_components(&p, cx);
        cx.set_global(p);
        cx.refresh_windows();
    }
}

/// The OS switched between light and dark: followed when the theme is System.
pub fn on_system_appearance_changed(window: &Window, cx: &mut App) {
    // Before the first `apply_theme` (headless tests) nothing was chosen yet.
    let Some(choice) = cx.try_global::<ThemeState>().map(|s| s.choice) else {
        return;
    };
    if choice == ThemeChoice::System {
        apply_theme(choice, Some(window), cx);
    }
}

pub trait PaletteExt {
    fn palette(&self) -> &Palette;
}

impl PaletteExt for App {
    fn palette(&self) -> &Palette {
        self.global::<Palette>()
    }
}

/// Text edge smoothing (Settings ▸ Appearance), applied app-wide through gpui's
/// `TextRenderingMode` ([`apply_text_antialiasing`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAntialiasing {
    /// The system's choice: ClearType when Windows' font smoothing is ClearType, subpixel
    /// on Linux where the GPU can blend it, grayscale on macOS.
    #[default]
    System,
    /// Subpixel (ClearType-style, coloured edges); ignored where gpui can't draw it (macOS).
    Subpixel,
    /// Grayscale: no colour fringes.
    Grayscale,
}

impl TextAntialiasing {
    pub const ALL: [TextAntialiasing; 3] = [Self::System, Self::Subpixel, Self::Grayscale];

    pub fn id(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Subpixel => "subpixel",
            Self::Grayscale => "grayscale",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Subpixel if cfg!(windows) => "ClearType",
            Self::Subpixel => "Subpixel",
            Self::Grayscale => "Grayscale",
        }
    }

    fn mode(self) -> TextRenderingMode {
        match self {
            Self::System => TextRenderingMode::PlatformDefault,
            Self::Subpixel => TextRenderingMode::Subpixel,
            Self::Grayscale => TextRenderingMode::Grayscale,
        }
    }
}

/// Sets gpui's text rendering mode for every window and redraws them when it changed. The
/// glyph atlas is keyed by the mode, so the next frame rasterizes with the new one.
pub fn apply_text_antialiasing(aa: TextAntialiasing, cx: &mut App) {
    if cx.text_rendering_mode() != aa.mode() {
        cx.set_text_rendering_mode(aa.mode());
        cx.refresh_windows();
    }
}

pub const DEFAULT_UI_FONT: f32 = 13.0;
pub const DEFAULT_DIFF_FONT: f32 = 13.0;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ui_font_size: f32,
    pub diff_font_size: f32,
    /// Text edge smoothing: system / subpixel (ClearType) / grayscale.
    pub text_antialiasing: TextAntialiasing,
    /// Light or dark colours, or like the OS (shared with gitty, whose System is its
    /// terminal's background).
    pub theme: ThemeChoice,
    pub topo_order: bool,
    /// Soft-wrap long lines in the diff view.
    pub wrap_lines: bool,
    /// Tree-sitter syntax highlighting in diffs.
    pub syntax_highlight: bool,
    /// `git diff -w` for display (staging maps selections onto the exact diff).
    pub ignore_whitespace: bool,
    /// Bottom panel with executed git commands.
    pub show_git_log: bool,
    /// Also list read-only queries (status, diff, …) in the git log.
    pub log_show_reads: bool,
    /// Mirror the git command log to a file per repository.
    pub persist_git_log: bool,
    /// Context lines around changes in diffs (`-U`).
    pub diff_context: u32,
    /// "Open in Editor" command (`gitti_core::editor`); empty = system default app.
    /// Merge editor: only the result (ours / theirs folded to a bar on top).
    pub merge_single_view: bool,
    pub editor_command: String,
    /// "Open in Terminal" command (`gitti_core::desktop`); empty = platform default.
    pub terminal_command: String,
    /// Sidebar shown (View ▸ Toggle Sidebar).
    pub show_sidebar: bool,
    /// Spell checking in the message editors (`spell`, `app/spell_ui.rs`).
    pub spell_check: bool,
    /// Intra-line diff marks: lightening in percent (`gitti_core::intraline::lift`), 0 = off.
    pub intraline_strength: u32,
    /// Commit list rows: by width, one line or two lines (shared with gitty).
    pub commit_list_layout: gitti_core::list_layout::CommitListLayout,
    /// The sidebar's WORKTREES section with the main worktree alone (shared with gitty,
    /// `gitti_core::worktree::section_shown`).
    pub show_main_worktree_alone: bool,
    /// The sidebar's branch order (shared with gitty, `gitti_core::branch_order`).
    pub branch_sort: gitti_core::branch_order::BranchSort,
    pub remote_branch_sort: gitti_core::branch_order::BranchSort,
    /// Every diff's changed files as a tree of folders (shared with gitty,
    /// `gitti_core::rows::build_worktree_view`, `CommitRows`).
    pub changes_as_tree: bool,
    /// How the tree is drawn (shared with gitty, `gitti_core::rows::TreeStyle`).
    pub tree_style: gitti_core::rows::TreeStyle,
    /// Pane sizes as fractions, shared with gitty (`gitti_core::store::PaneLayout`).
    pub pane_sidebar: f32,
    pub pane_list: f32,
    pub pane_log: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            ui_font_size: DEFAULT_UI_FONT,
            diff_font_size: DEFAULT_DIFF_FONT,
            text_antialiasing: TextAntialiasing::System,
            theme: ThemeChoice::System,
            topo_order: true,
            wrap_lines: false,
            syntax_highlight: true,
            ignore_whitespace: false,
            show_git_log: false,
            log_show_reads: false,
            persist_git_log: true,
            diff_context: 3,
            merge_single_view: false,
            editor_command: String::new(),
            terminal_command: String::new(),
            show_sidebar: true,
            spell_check: true,
            intraline_strength: gitti_core::intraline::DEFAULT_STRENGTH,
            commit_list_layout: gitti_core::list_layout::CommitListLayout::Auto,
            show_main_worktree_alone: true,
            branch_sort: gitti_core::branch_order::BranchSort::Name,
            remote_branch_sort: gitti_core::branch_order::BranchSort::Name,
            changes_as_tree: false,
            tree_style: gitti_core::rows::TreeStyle::Indented,
            pane_sidebar: 0.,
            pane_list: 0.,
            pane_log: 0.,
        }
    }
}

impl Settings {
    /// From the settings database (`store`), field by field over the defaults.
    pub fn load() -> Self {
        crate::store::load_settings()
    }

    /// Height of a commit list / sidebar row.
    pub fn row_h(&self) -> Pixels {
        px((self.ui_font_size * 1.85).round())
    }

    /// Height of a diff row.
    pub fn diff_row_h(&self) -> Pixels {
        px((self.diff_font_size * 1.6).round())
    }

    /// Line height of commit messages (view and editor): tighter than a diff row, prose
    /// reads better that way.
    pub fn message_line_h(&self) -> Pixels {
        px((self.diff_font_size * 1.35).round())
    }

    pub fn ui(&self) -> Pixels {
        px(self.ui_font_size)
    }

    pub fn ui_small(&self) -> Pixels {
        px((self.ui_font_size - 2.0).max(8.0))
    }

    pub fn diff(&self) -> Pixels {
        px(self.diff_font_size)
    }

    /// Small text inside diff rows (headers, notes): rows are diff-font tall.
    pub fn diff_small(&self) -> Pixels {
        px((self.diff_font_size - 2.0).max(8.0))
    }

    /// The window's rem size: gpui's 16 px at the default UI font, scaled with it.
    pub fn rem(&self) -> Pixels {
        px((16.0 * self.ui_font_size / DEFAULT_UI_FONT).round())
    }

    /// The rem size inside diff rows (`rem_scope`), scaled with the diff font.
    pub fn diff_rem(&self) -> Pixels {
        px((16.0 * self.diff_font_size / DEFAULT_DIFF_FONT).round())
    }

    pub fn zoom(&mut self, delta: f32) {
        self.ui_font_size = (self.ui_font_size + delta).clamp(9.0, 28.0);
        self.diff_font_size = (self.diff_font_size + delta).clamp(9.0, 32.0);
    }

    pub fn zoom_diff(&mut self, delta: f32) {
        self.diff_font_size = (self.diff_font_size + delta).clamp(9.0, 32.0);
    }

    pub fn reset_zoom(&mut self) {
        self.ui_font_size = DEFAULT_UI_FONT;
        self.diff_font_size = DEFAULT_DIFF_FONT;
    }
}

/// gpui-component sizes its widgets in rems (buttons, the in-window menu bar and its
/// menus, context menus, checkboxes, popovers), and its root sets the window's rem size
/// from `Theme::font_size` every frame — so they ignored the UI font size. Called
/// by each window root's render, which runs after that and before layout: this frame uses
/// the new size, the theme keeps it for the next ones (and the other windows).
pub fn sync_rem_size(s: &Settings, window: &mut Window, cx: &mut App) {
    let rem = s.rem();
    if gpui_kit::component::Theme::global(cx).font_size != rem {
        gpui_kit::component::Theme::global_mut(cx).font_size = rem;
    }
    window.set_rem_size(rem);
}

impl Settings {
    pub fn diff_options(&self) -> gitti_core::DiffOptions {
        gitti_core::DiffOptions {
            ignore_whitespace: self.ignore_whitespace,
            context_lines: self.diff_context,
        }
    }
}

pub use gitti_core::paths::log_file_for;

/// How the `secondary` modifier is written in hints.
pub const MOD_KEY: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl+"
};

/// Key hints are written with macOS symbols; spelled out elsewhere.
/// Diff font size keys as shown (macOS: ⌃⌘, since ⌥⌘± is the system zoom when that's on).
pub const DIFF_ZOOM_KEYS: &str = if cfg!(target_os = "macos") {
    "⌃⌘+ / ⌃⌘−"
} else {
    "⌘⌥+ / ⌘⌥−"
};

pub fn keys_hint(mac: &str) -> String {
    if cfg!(target_os = "macos") {
        return mac.to_string();
    }
    mac.replace(['⌘', '⌃'], "Ctrl+")
        .replace('⌥', "Alt+")
        .replace('⇧', "Shift+")
        .replace('↩', "Enter")
}

pub fn mono_font() -> &'static str {
    if cfg!(target_os = "macos") {
        "Menlo"
    } else if cfg!(target_os = "windows") {
        "Consolas"
    } else {
        "DejaVu Sans Mono"
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Palette, Settings};
    use gpui_kit::Hsla;
    use gitti_core::store::{PaneLayout, SharedSettings};

    #[gitti_test::test]
    fn both_palettes_keep_text_readable() {
        // WCAG contrast ratio of two colours.
        fn lum(c: Hsla) -> f32 {
            let c = c.to_rgb();
            let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
        }
        fn ratio(a: Hsla, b: Hsla) -> f32 {
            let (x, y) = (lum(a), lum(b));
            (x.max(y) + 0.05) / (x.min(y) + 0.05)
        }
        for p in [Palette::dark(), Palette::light()] {
            let name = if p.is_dark() { "dark" } else { "light" };
            for (bg, what) in [
                (p.bg_list, "list"),
                (p.bg_sidebar, "sidebar"),
                (p.bg_diff, "diff"),
                (p.bg_list_selected, "selected row"),
                (p.bg_modal, "dialog"),
                (p.bg_toolbar, "toolbar"),
            ] {
                let r = ratio(p.text, bg);
                assert!(r >= 4.5, "{name}: text on {what}: {r:.2}");
                let r = ratio(p.text_muted, bg);
                assert!(r >= 3., "{name}: muted text on {what}: {r:.2}");
            }
            for (fg, bg, what) in [
                (p.text_added, p.bg_added, "added"),
                (p.text_removed, p.bg_removed, "removed"),
                (p.text_strong, p.bg_line_selected, "selected line"),
                (p.accent_text, p.accent, "accent"),
                // Primary / destructive buttons (`apply_to_components`).
                (p.accent_text, p.danger, "danger button"),
            ] {
                let r = ratio(fg, bg);
                assert!(r >= 4.5, "{name}: {what}: {r:.2}");
            }
            if !p.is_dark() {
                for c in [p.accent, p.danger, p.warning, p.success, p.tag, p.compare] {
                    let r = ratio(c, p.bg_list);
                    assert!(r >= 3., "light: {c:?} on the list: {r:.2}");
                }
                use gitti_core::syntax::Category as C;
                for c in [C::Comment, C::String, C::Keyword, C::Function, C::Type, C::Number, C::Property, C::Tag, C::Attribute] {
                    if let Some(hex) = crate::highlight::syntax_hex(c, Appearance::Light) {
                        let r = ratio(gpui_kit::rgb(hex).into(), p.bg_added);
                        assert!(r >= 3., "light: syntax {c:?} on an added line: {r:.2}");
                    }
                }
            }
        }
    }

    #[gitti_test::test]
    fn shared_settings_match_gitti_settings() {
        // gitty stores these under the same keys; names and defaults must agree.
        let ours = serde_json::to_value(Settings::default()).unwrap();
        for shared in [
            serde_json::to_value(SharedSettings::default()).unwrap(),
            serde_json::to_value(PaneLayout::default()).unwrap(),
        ] {
            for (key, value) in shared.as_object().unwrap() {
                assert_eq!(ours.get(key), Some(value), "{key}");
            }
        }
    }
}
