# WIP: light theme (working notes, delete before merge)

Branch: `ccr-fa73bc7e-p0tz5d`. Notes so another session / model can continue.

## User's decisions (asked 2026-11-30)
- gitti: setting **System / Light / Dark**; System follows the OS appearance live.
  Also reachable from menu bar and palette.
- Default for new installs: **System**.
- Light look: **light bluish grey**, the same hue family as the current dark palette.
- gitty: **Auto / Light / Dark**; Auto asks the terminal's background (OSC 11), falls back
  to Dark when it gets no answer. Same stored setting as gitti (shared).

## Plan
1. gitti-core: `theme_choice.rs` enum `ThemeChoice { System, Light, Dark }`, `SharedSettings.theme`.
2. gitti: `Palette::light()`, syntax colours on the palette (`highlight.rs`), intra-line
   marks darken instead of lighten on light (`intraline` lift sign), `apply_to_components`
   with `Theme::change(ThemeMode::Light)`, observe window appearance, Settings ▸ Appearance,
   View menu, palette actions.
3. gitty: mirror palette (`gitty/src/theme.rs`), light 16-colour roles, OSC 11 query.
4. Tests (`tests/ui`, `tests/tui`, core store roundtrip), clippy, commit.

## Progress (code written, not yet compiled/tested at this point)
- core: `theme_choice.rs` (ThemeChoice/Appearance/Frontend labels), `terminal_bg.rs`
  (OSC 11 + DA1 query on /dev/tty, COLORFGBG fallback), `SharedSettings.theme`,
  palette catalog `ThemeSystem/ThemeLight/ThemeDark`, `intraline::lighten_rgb` accepts
  negative lift.
- gitti: `theme.rs` Palette::light()/for_appearance/intraline_lift/button_hover/appearance,
  `ThemeState` global, `apply_theme`, `on_system_appearance_changed` (observer in
  `workspace.rs`), applied at start in `lib.rs::run`; `highlight.rs` syntax colours per
  appearance; `app/theme_ui.rs` (actions, palette items, Settings ▸ Appearance chips);
  View menu entries in `lib.rs::menu_bar`; `testing::theme`; UI test `keys::theme_choice`;
  unit test `both_palettes_keep_text_readable`.
- gitty: `theme.rs` Palette::light(), ansi16 light roles, syntax per appearance;
  `App.theme/term_bg/apply_theme/set_theme`, palette entries; `main.rs` detects the
  terminal bg (scripted: `GITTY_TERMINAL_BG=light|dark`); test
  `views::theme_from_the_palette_and_the_terminal`.
- Builds. New tests pass (core, gitti lib contrast test, gitty theme tests, UI
  `keys::theme_choice` / `keys::theme_menu`, TUI `views::theme_from_the_palette_and_the_terminal`).
- Container notes: needed `apt-get install libxkbcommon-dev libxkbcommon-x11-dev …` to link.
  UI scenarios here run ~1 s/frame, so many (also existing ones like `text_antialiasing`,
  4.6 s) exceed the 2 s limit — environmental. `subtrees::add_a_subtree_from_the_palette`
  fails because the container's git signs commits (`--gpg-sign`) — environmental.
- README: "Light or dark" paragraph added.
- Full suite run here was killed by the 30 min limit inside `--test ui`: every UI scenario
  (also untouched ones: merge_sync_scroll 6.2 s, square_corners 3.4 s, …) exceeds 2 s in
  this container. So: clippy + `--lib --test core --test tui` run separately.
- Done 2026-11-30: clippy --workspace --all-targets clean. `--lib --test core --test tui`
  (with GIT_CONFIG_GLOBAL=/dev/null) compared with the base commit 63f77f7: the same
  failures there (signing / ssh-keygen missing / root / sha256 / watcher double re-read in
  speed tests) — none from this branch. `faults::a_signature_check_without_output_is_an_error`
  was a one-off, passes alone.
- Visual check done: gitty via `GITTY_TERMINAL_BG=light` + cells + term2svg; gitti under
  `xvfb-run` (needs `apt-get install mesa-vulkan-drivers`), script step
  `action:gitti::ThemeLight` (namespaced!), `GITTI_SCRIPT_PLACEMENT=1`, `import -window root`.
- Commits: a regrouped history (gitti-core: …, gitti, gitty: a light theme, WIP notes) exists
  only as local branch `light-theme-regrouped`; force-pushing it was refused, waiting for the
  user. Otherwise squash at merge.
- TODO: gitti UI suite on a normal machine (2 s limits), remove this file before merge.
