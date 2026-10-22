//! "Open in Editor" (`O`) on a line of a commit, a stash or a comparison's commit side, as
//! in gitti (`gitti-app/src/app/follow_line.rs`): the line is followed through the later
//! history to the working tree ([`gitti_core::line_follow`]) on a job, and the
//! working-tree file opens where that line is now; a staged line goes through the
//! unstaged changes. The working directory's unstaged lines open directly.

use gitti_core::line_follow::{Follow, Request, Target};
use gitti_core::rows::{DiffRow, Src};

use super::{App, Detail, Msg};

impl App {
    /// What `row` (of file `file` in `src`) needs followed (`None`: its line is a
    /// working-tree line already). `Err`: why there is nothing to open.
    fn follow_of(&self, row: DiffRow, src: Src, file: usize) -> Option<Result<Follow, String>> {
        let f = self.file_diff(src, file)?;
        match src {
            Src::Staged => Some(Ok(Follow::Staged {
                path: f.path().to_string(),
                line: row.editor_line(f),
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
                Some(Request::for_row(commit, stash, &row, f).map(Follow::Commit))
            }
            _ => None,
        }
    }

    /// Starts following `row`'s line to the working tree ([`Self::line_followed`] opens
    /// the editor); `false`: the row needs no following.
    pub(super) fn open_followed(&mut self, row: DiffRow, src: Src, file: usize) -> bool {
        let follow = match self.follow_of(row, src, file) {
            None => return false,
            Some(Ok(f)) => f,
            Some(Err(why)) => {
                self.set_error(why);
                return true;
            }
        };
        let repo = self.repo.clone();
        self.start_load(
            move || repo.follow_to_open(&follow).map_err(|e| format!("{e:#}")),
            |r| Msg::LineFollowed(Box::new(r)),
        );
        true
    }

    /// The line of [`Self::open_followed`] is followed: open the editor there.
    pub(super) fn line_followed(&mut self, result: Result<Result<Target, String>, String>) {
        match result {
            Ok(Ok(t)) => {
                let full = self.repo.fs_path(&t.path);
                self.open_file_in_editor(&full, t.line, t.message);
            }
            Ok(Err(why)) | Err(why) => self.set_error(why),
        }
    }
}
