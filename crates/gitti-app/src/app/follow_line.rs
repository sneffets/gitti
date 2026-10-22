//! "Open in Editor" on a line of a commit, a stash or a comparison's commit side: the line
//! is followed through the later history to the working tree
//! ([`gitti_core::line_follow`]) and the working-tree file opens where that line is now;
//! a staged line goes through the unstaged changes. Both run in the background; the
//! working directory's unstaged lines open directly (`GittiApp::open_in_editor`).

use gitti_core::line_follow::{Follow, Request};
use gitti_core::rows::Src;
use gpui_kit::*;

use super::{Detail, GittiApp};

impl GittiApp {
    /// What row `row` needs followed (`None`: its line is a working-tree line already).
    /// `Err`: why there is nothing to open.
    fn follow_of(&self, row: usize) -> Option<Result<Follow, String>> {
        let r = *self.rows.get(row)?;
        let (src, file) = r.file_ref()?;
        let f = self.file_diff(src, file)?;
        match src {
            Src::Staged => Some(Ok(Follow::Staged {
                path: self.file_path(src, file)?,
                line: r.editor_line(f),
            })),
            Src::Commit => {
                let Detail::Commit(cv) = &self.detail else {
                    return None;
                };
                let commit = match &cv.compare {
                    // The comparison's new side is the working tree: its lines are.
                    Some(c) => c.new.commit()?,
                    None => cv.details.id,
                };
                let stash = cv.stash.filter(|_| cv.compare.is_none());
                Some(Request::for_row(commit, stash, &r, f).map(Follow::Commit))
            }
            _ => None,
        }
    }

    /// Opens row `row`'s line followed to the working tree; `false`: the row needs no
    /// following (the caller opens it as it is).
    pub(super) fn open_followed(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(repo) = self.repo.clone() else {
            return false;
        };
        let follow = match self.follow_of(row) {
            None => return false,
            Some(Ok(f)) => f,
            Some(Err(why)) => {
                self.set_error(why);
                cx.notify();
                return true;
            }
        };
        let job = {
            let repo = repo.clone();
            cx.background_executor().spawn(async move { repo.follow_to_open(&follow) })
        };
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(t)) => {
                        let full = repo.fs_path(&t.path);
                        match super::open_editor(&this.settings.editor_command, &full, t.line, repo.workdir()) {
                            Ok(()) => this.set_info(t.message),
                            Err(e) => this.set_error(format!("{e:#}")),
                        }
                    }
                    Ok(Err(why)) => this.set_error(why),
                    Err(e) => this.set_error(format!("{e:#}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        true
    }
}
