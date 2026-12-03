//! What gitty offers of the settings and memories gitti shows in its Settings view:
//! Remembered for This Repository… and Known Servers… (forget them), Reset Pane Sizes,
//! Choose Editor….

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
