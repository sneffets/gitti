//! gitty's integration tests: one test binary (one link) instead of one per file.
//! `cargo test --workspace --test tui -- staging::` runs one module's tests (`--workspace`,
//! not `-p`: cargo would resolve dependency features differently and rebuild them).

mod common;
mod support;

mod branches;
mod cancel;
mod change_search;
mod commit_box;
mod config_safety;
mod custom_commands;
mod ext_tools;
mod faults;
mod file_tree;
mod fs_paths;
mod git_settings;
mod hunk_stays;
mod keybar;
mod lfs;
mod linux;
mod menus;
mod merge_editor;
mod navigation;
mod op_safety;
mod palette;
mod pasted;
mod progress;
mod reflog;
mod remote;
mod repo_cmds;
mod scroll;
mod settings;
mod sha256;
mod signing_keys;
mod speed;
mod staging;
mod stash;
mod submodules;
mod subtrees;
mod unicode;
mod views;
mod wf_branches;
mod wf_commit;
mod wf_discard;
mod wf_eol;
mod wf_history;
mod wf_merge;
mod wf_modules;
mod wf_pick;
mod wf_pilot;
mod wf_shapes;
mod wf_remotes;
mod wf_reset;
mod wf_staging;
mod wf_stash;
mod wf_tags;
