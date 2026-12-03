//! gitti's headless UI tests: one test binary (one link) with one suite per module. Own
//! `main` (no libtest): the platform text system must be created on the main thread.
//!
//! Each suite runs in a child process of this binary (`GITTI_UI_SUITE`), one after the
//! other: suites set environment variables and process-wide state of their own.
//!
//! `cargo test --workspace --test ui [-- FILTER]`, FILTER = a suite (`keys`), a suite and
//! scenarios (`keys::palette`) or a scenario substring in every suite (`palette`).
//! `LAYOUT_DUMP=1` prints the probes of every checked frame, `GITTI_TEST_FULL=1` runs the
//! sweeps' whole matrix. Time limits: see `common`.

mod common;

mod branches;
mod commit;
mod config_safety;
mod custom_commands;
mod ext_tools;
mod faults;
mod file_drop;
mod fs_paths;
mod hunk_stays;
mod keys;
mod layout;
mod lfs;
mod menus;
mod op_safety;
mod reflog;
mod render_linux;
mod scroll;
mod selection;
mod signature;
mod speed;
mod submodules;
mod subtrees;
mod toolbar;
mod tooltips;
mod wf_branches;
mod wf_commit;
mod wf_discard;
mod wf_eol;
mod wf_history;
mod wf_merge;
mod wf_modules;
mod wf_pick;
mod wf_pilot;
mod wf_remotes;
mod wf_reset;
mod wf_shapes;
mod wf_staging;
mod wf_stash;
mod wf_tags;
mod worktrees;

use std::process::Command;
use std::time::Instant;

const SUITES: &[(&str, fn())] = &[
    ("layout", layout::main),
    ("scroll", scroll::main),
    ("hunk_stays", hunk_stays::main),
    ("keys", keys::main),
    ("commit", commit::main),
    ("menus", menus::main),
    ("render_linux", render_linux::main),
    ("speed", speed::main),
    ("submodules", submodules::main),
    ("subtrees", subtrees::main),
    ("custom_commands", custom_commands::main),
    ("ext_tools", ext_tools::main),
    ("faults", faults::main),
    ("toolbar", toolbar::main),
    ("tooltips", tooltips::main),
    ("worktrees", worktrees::main),
    ("file_drop", file_drop::main),
    ("config_safety", config_safety::main),
    ("lfs", lfs::main),
    ("fs_paths", fs_paths::main),
    ("signature", signature::main),
    ("selection", selection::main),
    ("reflog", reflog::main),
    ("branches", branches::main),
    ("op_safety", op_safety::main),
    ("wf_pilot", wf_pilot::main),
    ("wf_commit", wf_commit::main),
    ("wf_branches", wf_branches::main),
    ("wf_merge", wf_merge::main),
    ("wf_reset", wf_reset::main),
    ("wf_stash", wf_stash::main),
    ("wf_tags", wf_tags::main),
    ("wf_remotes", wf_remotes::main),
    ("wf_modules", wf_modules::main),
    ("wf_staging", wf_staging::main),
    ("wf_eol", wf_eol::main),
    ("wf_discard", wf_discard::main),
    ("wf_pick", wf_pick::main),
    ("wf_history", wf_history::main),
    ("wf_shapes", wf_shapes::main),
];

fn main() {
    if let Ok(suite) = std::env::var("GITTI_UI_SUITE") {
        let (_, run) = SUITES
            .iter()
            .find(|(name, _)| *name == suite)
            .unwrap_or_else(|| panic!("no UI test suite {suite}"));
        run();
        return;
    }
    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let (suites, scenarios): (Vec<&str>, String) = match filter.as_deref() {
        None => (SUITES.iter().map(|s| s.0).collect(), String::new()),
        Some(f) => match f.split_once("::") {
            Some((suite, scenario)) => (vec![suite], scenario.to_string()),
            None if SUITES.iter().any(|s| s.0 == f) => (vec![f], String::new()),
            None => (SUITES.iter().map(|s| s.0).collect(), f.to_string()),
        },
    };
    let exe = std::env::current_exe().expect("own executable");
    let start = Instant::now();
    let mut failed = Vec::new();
    for suite in suites {
        println!("===== {suite}");
        let t = Instant::now();
        let ok = Command::new(&exe)
            .env("GITTI_UI_SUITE", suite)
            .env("GITTI_UI_FILTER", &scenarios)
            .status()
            .is_ok_and(|s| s.success());
        println!("----- {suite}: {} in {:.1}s", if ok { "ok" } else { "FAILED" }, t.elapsed().as_secs_f64());
        if !ok {
            failed.push(suite);
        }
    }
    println!("\nUI tests: {:.0}s total", start.elapsed().as_secs_f64());
    if !failed.is_empty() {
        println!("FAILED suites: {}", failed.join(", "));
        std::process::exit(1);
    }
}
