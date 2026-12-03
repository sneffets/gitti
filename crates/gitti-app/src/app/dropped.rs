//! A file dropped onto the window (`workspace/file_drop.rs`): once its tab has read the
//! working state, a file with uncommitted changes is shown — the working directory, its
//! file tab — and one without says so. Runs no git.

use gpui_kit::*;

use super::{Detail, GittiApp};

impl GittiApp {
    /// Shows the changes of `path` (repository-relative, `/`-separated) once the working
    /// state is read — now, if it is.
    pub fn reveal_dropped_file(&mut self, path: String, cx: &mut Context<Self>) {
        self.dropped_file = Some(path);
        if self.loaded_once {
            self.apply_dropped_file(cx);
        }
    }

    /// The dropped file, if any, after a read of the working state.
    pub(super) fn apply_dropped_file(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.dropped_file.take() else {
            return;
        };
        if !self.has_changes(&path) {
            self.set_info(format!("{path} has no uncommitted changes"));
            cx.notify();
            return;
        }
        // The working directory is row 0 (a commit or a comparison may be shown).
        if !matches!(self.detail, Detail::Worktree) && self.history.is_worktree_row(0) {
            self.show_row(0, cx);
        }
        if matches!(self.detail, Detail::Worktree) {
            self.set_worktree_tab(Some(path), cx);
        } else {
            self.set_info(format!("{path} has uncommitted changes: select the working directory (the first row) to see them"));
        }
        cx.notify();
    }

    /// What a drop opened besides the shown tab (or what it could not find), in the
    /// status bar.
    pub fn drop_note(&mut self, text: String, error: bool, cx: &mut Context<Self>) {
        if error {
            self.set_error(text);
        } else {
            self.set_info(text);
        }
        cx.notify();
    }
}
