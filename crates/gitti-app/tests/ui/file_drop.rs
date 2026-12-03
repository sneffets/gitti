//! Headless tests of files dropped onto the window from outside (`workspace/file_drop.rs`):
//! the overlay while they hover (no git), a drop opening the repository in a new tab or
//! switching to its tab, a dropped changed file selected, several items at once (each
//! repository once, the first shown, a folder in no repository), a drop over an open
//! dialog, a drag that leaves the window.
//!
//! Own `main` like `layout.rs`: `cargo test --workspace --test ui -- file_drop[::FILTER]`.

use crate::common;

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use common::*;

thread_local! {
    static BASE: RefCell<PathBuf> = const { RefCell::new(PathBuf::new()) };
}

fn base() -> PathBuf {
    BASE.with(|b| b.borrow().clone())
}

pub fn main() {
    let tmp = common::setup();
    BASE.with(|b| *b.borrow_mut() = gitti_core::paths::canonical(tmp.path()));
    let tests: &[(&str, Scenario)] = &[
        ("hover_then_drop", hover_then_drop),
        ("changed_file_is_selected", changed_file_is_selected),
        ("several_at_once", several_at_once),
        ("drop_over_a_dialog", drop_over_a_dialog),
    ];
    common::run(tests, |name| make_repo(&base().join(name).join("app")));
}

/// A second repository next to the scenario's (`<scenario>/lib`, one git process) with an
/// untracked `x.txt`.
fn other_repo(ui: &Ui) -> PathBuf {
    let dir = ui.repo.parent().unwrap().join("lib");
    init_repo(&dir);
    std::fs::write(dir.join("x.txt"), "x\n").unwrap();
    gitti_core::paths::canonical(&dir)
}

/// The window becomes the active one (as a drop makes it) and what that runs is done.
/// The refresh that coming back runs may wait for its gap after the last one
/// (`gitti_core::watch::FOCUS_GAP`): the clock runs past it.
fn activate(ui: &mut Ui) {
    ui.cx.update_window(ui.window, |_, window, _| window.activate_window()).unwrap();
    ui.settle();
    ui.cx.executor().advance_clock(gitti_core::watch::FOCUS_GAP * 2);
    ui.settle();
}

fn drag_lines(ui: &mut Ui) -> Option<Vec<String>> {
    let ws = ui.ws.clone();
    ui.cx.update(|cx| testing::file_drag(&ws, cx))
}

fn overlay_shown(ui: &mut Ui) -> bool {
    let p = ui.check("drop overlay");
    find(&p, "drop-overlay").is_some() && find(&p, "drop-card").is_some_and(|c| c.visible() == Some(c.bounds))
}

fn arg(paths: &[&Path]) -> String {
    paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("|")
}

/// Hovering shows what the drop does and runs no git; leaving takes the overlay away; a
/// drop opens a new tab, a drop of the shown repository's file switches back to it.
fn hover_then_drop(ui: &mut Ui) {
    let lib = other_repo(ui);
    let app = ui.workdir();
    let n = ui.n_git();
    ui.step(&format!("dragfiles:{}", arg(&[&lib.join("x.txt")])));
    if !overlay_shown(ui) {
        ui.fail("no drop overlay while files hover".into());
    }
    let lines = drag_lines(ui);
    if lines.as_deref() != Some(&["repository lib — opens in a new tab".to_string()]) {
        ui.fail(format!("overlay lines {lines:?}"));
    }
    ui.no_git_since(n, "hovering files");
    ui.step("dragexit");
    if drag_lines(ui).is_some() || find(&ui.frame(), "drop-overlay").is_some() {
        ui.fail("the overlay stays after the drag left".into());
    }
    let tabs = ui.tabs();
    if tabs != (1, 0) {
        ui.fail(format!("a drag that left opened tabs: {tabs:?}"));
    }
    // Hover, then drop onto the overlay.
    ui.step(&format!("dragfiles:{}", arg(&[&lib])));
    ui.step("drop");
    let (tabs, shown) = (ui.tabs(), ui.workdir());
    if tabs != (2, 1) || shown != lib {
        ui.fail(format!("drop: tabs {tabs:?}, shown {}", shown.display()));
    }
    if drag_lines(ui).is_some() {
        ui.fail("the overlay stays after the drop".into());
    }
    // A file of the first tab's repository (dropped at once: the window root takes it).
    // The window is active already (a drop activates it, which refreshes as coming back
    // to the app always does) and the first tab has caught up with that (as switching to
    // it does): the drop itself runs no git there.
    activate(ui);
    ui.step("tab:0");
    let n = ui.n_git();
    ui.step("tab:1");
    ui.step(&format!("drop:{}", arg(&[&app.join("f0.txt")])));
    let (tabs, shown) = (ui.tabs(), ui.workdir());
    if tabs != (2, 0) || shown != app {
        ui.fail(format!("drop on an open repository: tabs {tabs:?}, shown {}", shown.display()));
    }
    ui.no_git_since(n, "dropping a file of an open repository");
    match ui.status() {
        Some((s, false)) if s == "f0.txt has no uncommitted changes" => {}
        s => ui.fail(format!("status after dropping an unchanged file: {s:?}")),
    }
}

/// A dropped file with uncommitted changes shows them: the working directory, its file
/// tab — also when a commit was shown.
fn changed_file_is_selected(ui: &mut Ui) {
    let app = ui.workdir();
    ui.step("select:1");
    activate(ui);
    let n = ui.n_git();
    ui.step(&format!("drop:{}", arg(&[&app.join("big.txt")])));
    // Only what showing its diff reads (the highlighter's blobs).
    let ran = ui.git_since(n);
    if ran.iter().any(|c| !c.starts_with("cat-file --batch")) {
        ui.fail(format!("dropping a changed file ran {ran:?}"));
    }
    let ws = ui.ws.clone();
    let (_, active) = ui.cx.update(|cx| testing::worktree_tabs(&ws, cx));
    if active.as_deref() != Some("big.txt") {
        ui.fail(format!("file tab after dropping big.txt: {active:?}"));
    }
    let detail = ui.ui_state().detail;
    if detail != "worktree" {
        ui.fail(format!("detail after the drop: {detail}"));
    }
}

/// Several items: each repository once, the first one shown, the others in tabs that read
/// their repository after it; a folder in no repository gets the "not a repository" page.
fn several_at_once(ui: &mut Ui) {
    let lib = other_repo(ui);
    let app = ui.workdir();
    let docs = ui.repo.parent().unwrap().parent().unwrap().join("several-docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("notes.txt"), "n\n").unwrap();
    let docs = gitti_core::paths::canonical(&docs);
    let paths = [lib.join("x.txt"), lib.clone(), docs.join("notes.txt"), app.join("big.txt")];
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    ui.step(&format!("dragfiles:{}", arg(&paths)));
    let want = [
        "repository lib — opens in a new tab".to_string(),
        "folder several-docs (no repository) — opens in a new tab, behind the first, where you can initialize a repository".to_string(),
        "repository app — is already open in a tab".to_string(),
    ];
    let lines = drag_lines(ui);
    if lines.as_deref() != Some(&want[..]) {
        ui.fail(format!("overlay lines {lines:?}"));
    }
    if !overlay_shown(ui) {
        ui.fail("no drop overlay".into());
    }
    ui.step("drop");
    let ws = ui.ws.clone();
    let tab_paths = ui.cx.update(|cx| testing::tab_paths(&ws, cx));
    let active = ui.tabs().1;
    if tab_paths != [app.clone(), lib.clone(), docs.clone()] || active != 1 {
        ui.fail(format!("tabs {tab_paths:?}, active {active}"));
    }
    match ui.status() {
        Some((s, false))
            if s == "Also opened in new tabs: folder several-docs (no repository). Already open: repository app." => {}
        s => ui.fail(format!("status after the drop: {s:?}")),
    }
    ui.step("tab:2");
    let problem = ui.cx.update(|cx| gitti_app::testing_menus::open_problem(&ws, cx));
    if problem.as_ref().map(|p| p.0.as_str()) != Some("Not a git repository") {
        ui.fail(format!("the folder's tab: {problem:?}"));
    }
}

/// The overlay lies over an open dialog and takes the drop there.
fn drop_over_a_dialog(ui: &mut Ui) {
    let lib = other_repo(ui);
    ui.step("action:gitti::InitRepository");
    if ui.modal().is_none() {
        ui.fail("no Init dialog".into());
        return;
    }
    ui.step(&format!("dragfiles:{}", arg(&[&lib])));
    if !overlay_shown(ui) {
        ui.fail("no drop overlay over the dialog".into());
    }
    ui.step("drop");
    let (tabs, shown) = (ui.tabs(), ui.workdir());
    if tabs != (2, 1) || shown != lib {
        ui.fail(format!("drop over a dialog: tabs {tabs:?}, shown {}", shown.display()));
    }
}
