//! What gitty offers of the settings and memories gitti shows in its Settings view:
//! Remembered for This Repository… and Known Servers… (forget them), Reset Pane Sizes,
//! Choose Editor…, and Settings… (every shared setting with its value, as gitti's view).

use crate::common;
use crate::support;

use common::*;
use support::*;

/// Palette ▸ Remembered for This Repository…: Sign off turned on is listed with what it
/// does; ⏎ turns it off and the list is empty after that (it says what that means).
/// Known Servers… without any says how one is learned. No git.
#[gitti_test::test]
fn remembered_choices_are_listed_and_forgotten() {
    let dir = fixture(&[("a.txt", "a\n")], &[]);
    let out = gitty(
        dir.path(),
        "press:ctrl-p;type:sign off commits;key:enter;cmds;\
         press:ctrl-p;type:remembered for;key:enter;items;key:enter;state;\
         press:ctrl-p;type:remembered for;key:enter;state;\
         press:ctrl-p;type:known servers;key:enter;state;cmds",
    );
    assert!(items(&out).contains(&"Sign off commits: On — Turn Off"), "{out}");
    let st = states(&out);
    assert!(st[0].contains("Sign off turned off"), "{out}");
    assert!(st[1].contains("Nothing is remembered for this repository"), "{out}");
    assert!(st[2].contains("No known servers yet"), "{out}");
    assert!(cmds(&out)[1].is_empty(), "no git: {out}");
}

/// Palette ▸ Reset Pane Sizes: a dragged sidebar edge is forgotten — now and at the next
/// start (shared with gitti's View ▸ Reset Pane Sizes).
#[gitti_test::test]
fn reset_pane_sizes_forgets_the_dragged_edges() {
    let dir = fixture(&[("a.txt", "a\n")], &[]);
    let config = tempfile::tempdir().unwrap();
    let commits_col = |screen: &str| col_of(screen.lines().nth(1).unwrap_or_default(), "Commits");
    let out = gitty_with(
        dir.path(),
        config.path(),
        "120x30",
        "dump;drag:26,5,30,5;dump;press:ctrl-p;type:reset pane sizes;key:enter;state;dump",
    );
    let s = screens(&out);
    assert_ne!(commits_col(s[1]), commits_col(s[0]), "dragged: {out}");
    assert_eq!(commits_col(s[2]), commits_col(s[0]), "reset: {out}");
    assert!(states(&out)[0].contains("Pane sizes reset"), "{out}");
    let out = gitty_with(dir.path(), config.path(), "120x30", "dump");
    assert_eq!(commits_col(screens(&out)[0]), commits_col(s[0]), "after a restart: {out}");
}

/// Palette ▸ Choose Editor…: the environment / system default first, Custom Command… last;
/// a typed command is saved (shared with gitti) and named by the palette entry.
#[gitti_test::test]
fn choose_editor_saves_the_command() {
    let dir = fixture(&[("a.txt", "a\n")], &[]);
    let out = gitty(
        dir.path(),
        "press:ctrl-p;type:choose editor;key:enter;items;type:custom;key:enter;\
         type:gitti-no-such-editor {file}:{line};key:enter;state;\
         press:ctrl-p;type:choose editor;items",
    );
    let lists = item_lists(&out);
    let first = lists[0].first().copied().unwrap_or_default();
    assert!(first == "System Default" || first.starts_with("From the Environment: "), "{out}");
    assert_eq!(lists[0].last().copied(), Some("Custom Command…"), "{out}");
    assert!(states(&out)[0].contains("Open in Editor: gitti-no-such-editor {file}:{line}"), "{out}");
    assert!(lists[1].contains(&"Choose Editor…"), "{out}");
}

/// Palette ▸ Settings…: every shared row, in gitti's order and with its titles
/// (`gitti_core::settings_rows::ROWS`), "Title: value"; above the list what the row under
/// the cursor does. Opening it runs no git. ⏎ flips a switch, takes the next choice, asks
/// for a number — the list comes back with the new value, saved for gitti too (the next
/// start shows it).
#[gitti_test::test]
fn settings_list_shows_and_changes_the_shared_settings() {
    use gitti_core::settings_rows::ROWS;
    let dir = fixture(&[("a.txt", "a\n")], &[]);
    let config = tempfile::tempdir().unwrap();
    let out = gitty_with(
        dir.path(),
        config.path(),
        "100x40",
        "cmds;press:ctrl-p;type:settings…;key:enter;cmds;items;dump;\
         type:wrap long;key:enter;type:branch order;key:enter;\
         type:context lines;key:enter;press:ctrl-u;type:7;key:enter;items",
    );
    let lists = item_lists(&out);
    let first = &lists[lists.len() - 2];
    assert_eq!(first.len(), ROWS.len(), "{out}");
    for (item, row) in first.iter().zip(ROWS) {
        assert!(item.starts_with(&format!("{}: ", row.title)), "{item} for {}: {out}", row.id);
    }
    assert!(first.contains(&"Wrap long lines: Off") && first.contains(&"Context lines: 3"), "{out}");
    assert!(cmds(&out)[1].is_empty(), "no git to list them: {out}");
    assert!(screens(&out)[0].contains("Appearance — Light or dark colours"), "the first row's text: {out}");
    let changed = lists.last().unwrap();
    for want in ["Wrap long lines: On", "Branch order: Last commit date", "Context lines: 7"] {
        assert!(changed.contains(&want), "{want}: {out}");
    }
    let out = gitty_with(dir.path(), config.path(), "100x40", "press:ctrl-p;type:settings…;key:enter;items");
    for want in ["Wrap long lines: On", "Branch order: Last commit date", "Context lines: 7"] {
        assert!(items(&out).contains(&want), "after a restart, {want}: {out}");
    }
}

/// Settings… ▸ Editor with a long command (a path with spaces, quoted): the row's value is
/// cut off, the text above the list says what runs now on a line of its own — the whole
/// command — and where it comes from; the Editor Command dialog lists how it is written,
/// one line each, and says live what would run.
#[gitti_test::test]
fn settings_editor_row_shows_the_whole_command_on_its_own_line() {
    let dir = fixture(&[("a.txt", "a\n")], &[]);
    let config = tempfile::tempdir().unwrap();
    let long = r#""/opt/My Editor.app/Contents/SharedSupport/bin/edit" "{file}:{line}""#;
    let out = gitty_with(
        dir.path(),
        config.path(),
        "120x30",
        &format!(
            "press:ctrl-p;type:choose editor;key:enter;type:custom;key:enter;type:{long};key:enter;\
             press:ctrl-p;type:settings…;key:enter;type:editor;dump;\
             key:enter;type:custom;key:enter;dump"
        ),
    );
    let s = screens(&out);
    // The hint's lines, as drawn (without the frame).
    let text: Vec<String> = s[0]
        .lines()
        .filter_map(|l| l.split('│').nth(1))
        .map(|l| l.trim().to_string())
        .collect();
    let runs = text.iter().position(|l| l.starts_with("Runs now: `\"/opt/My Editor.app")).unwrap_or_else(|| panic!("{out}"));
    let rest = text[runs..].join(" ");
    assert!(rest.contains("\"{file}:{line}\"` — from this setting."), "{out}");
    assert!(text.iter().any(|l| l.starts_with("Editor: \"/opt/My Editor.app") && l.ends_with('…')), "{out}");
    for want in ["• {file} and {line} are replaced", "• Known editors", "• Empty: $VISUAL / $EDITOR", "• A terminal editor"] {
        assert!(s[1].contains(want), "{want}: {out}");
    }
    assert!(s[1].contains("⏎ Save"), "{out}");
}

/// Settings… ▸ Terminal with a long command (a path with spaces, quoted), as the Editor
/// row: the row's value stays short, the text above the list says on lines of its own what
/// runs now — the whole command — where it comes from, and that its program is missing.
#[gitti_test::test]
fn settings_terminal_row_shows_the_whole_command_on_its_own_line() {
    let dir = fixture(&[("a.txt", "a\n")], &[]);
    let config = tempfile::tempdir().unwrap();
    let long = r#""/opt/Some Terminal/bin/some-terminal" --working-directory "{dir}""#;
    let out = gitty_with(
        dir.path(),
        config.path(),
        "120x30",
        &format!(
            "press:ctrl-p;type:choose terminal;key:enter;type:custom;key:enter;type:{long};key:enter;\
             press:ctrl-p;type:settings…;key:enter;type:terminal;dump"
        ),
    );
    let s = screens(&out);
    let text: Vec<String> = s[0]
        .lines()
        .filter_map(|l| l.split('│').nth(1))
        .map(|l| l.trim().to_string())
        .collect();
    let runs = text
        .iter()
        .position(|l| l.starts_with("Runs now: `\"/opt/Some Terminal/bin/some-terminal\""))
        .unwrap_or_else(|| panic!("{out}"));
    let rest = text[runs..].join(" ");
    assert!(rest.contains("\"{dir}\"` — from this setting."), "{out}");
    assert!(rest.contains("⚠ "), "the missing program: {out}");
    assert!(text.iter().any(|l| l.starts_with("Terminal: Custom (some-terminal)")), "{out}");
}
