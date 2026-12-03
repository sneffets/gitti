//! Files or folders dragged into the terminal: the terminal pastes their paths (bracketed
//! paste), the terminal sibling of a drop onto gitti's window
//! (`gitti-app/src/workspace/file_drop.rs`). Outside a text field, pasted text that is
//! nothing but existing paths (`gitti_core::open_target::pasted_paths`) is taken as such:
//! - a file of the shown repository with uncommitted changes: the diff cursor goes to it;
//! - another repository (also a linked worktree or a submodule): gitty shows one
//!   repository at a time, so it asks, then restarts in that one (as after a clone);
//! - a folder in no repository: the Init Repository dialog for it;
//! - a bare repository / one that can't be read: says why.
//!
//! Several paths: the first repository is offered and the dialog names the others (gitti
//! opens each in a tab). Any other pasted text is ignored there, as before.

use gitti_core::open_target::{OpenTarget, pasted_paths, resolve_all};

use super::{App, Detail};
use crate::modal::Modal;

impl App {
    pub(crate) fn on_pasted_paths(&mut self, text: &str) {
        let Some(paths) = pasted_paths(text) else {
            return;
        };
        let targets = resolve_all(paths.iter().map(|p| p.as_path()));
        let Some(first) = targets.iter().find(|t| t.is_repo()).or_else(|| targets.first()) else {
            return;
        };
        let others: Vec<String> = targets.iter().filter(|t| *t != first).map(OpenTarget::label).collect();
        match first {
            OpenTarget::Repo { root, file, .. } if root.as_path() == self.repo.workdir() => {
                self.pasted_here(file.as_deref());
            }
            OpenTarget::Repo { root, .. } => {
                let mut body = format!(
                    "{}\n\ngitty shows one repository at a time: it restarts in this one.",
                    root.display()
                );
                if !others.is_empty() {
                    body.push_str(&format!(
                        "\n\nAlso pasted, not opened: {}. Open those with gitty <path> (gitti opens \
                         each in a tab of its own).",
                        others.join(", ")
                    ));
                }
                let root = root.clone();
                self.modal = Some(Modal::confirm(
                    format!("Open {}?", first.label()),
                    body,
                    "Open",
                    move |app: &mut App| app.reopen = Some(root),
                ));
            }
            OpenTarget::NoRepo { folder } => {
                let mut dir = folder.display().to_string();
                if !dir.ends_with(std::path::MAIN_SEPARATOR) {
                    dir.push(std::path::MAIN_SEPARATOR);
                }
                self.init_dialog_in(dir);
                self.set_info(format!(
                    "{} is in no git repository: Init creates one there",
                    folder.display()
                ));
            }
            other => {
                let note = other.note("gitty").unwrap_or_default();
                self.set_error(format!("{}: {note}", other.label()));
            }
        }
    }

    /// A path of the shown repository was pasted: its changes, if it has any.
    fn pasted_here(&mut self, file: Option<&str>) {
        let Some(path) = file else {
            self.set_info("That is the repository shown");
            return;
        };
        let w = &self.working;
        let changed = [&w.conflicted, &w.unstaged, &w.staged]
            .iter()
            .any(|files| files.iter().any(|f| f.path() == path));
        if !changed {
            self.set_info(format!("{path} has no uncommitted changes"));
        } else if matches!(self.detail, Detail::Worktree) {
            self.goto_file_row(path);
        } else {
            self.set_info(format!(
                "{path} has uncommitted changes: select the working directory (the first row) to see them"
            ));
        }
    }
}
