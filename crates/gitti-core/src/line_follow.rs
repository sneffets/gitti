//! "Open in Editor" from a commit: the shown line followed through the later history to
//! the working tree, so the editor opens the current file where that line is now.
//!
//! The line starts in the shown commit `C`'s version of its file. It is mapped through a
//! chain of commits from `C` to HEAD — every step the diff of a commit against its parent
//! on the chain — and then through HEAD → the working tree (index and working-tree
//! changes). Each step's changed blocks shift the lines after them; renames (`-M`) carry
//! the path along.
//!
//! **The chain.** `git rev-list --ancestry-path C..HEAD` lists the commits that are both
//! descendants of `C` and ancestors of HEAD; walking back from HEAD, each step takes the
//! first parent that is on that path (or `C` itself) — the mainline where it leads to `C`,
//! the merged side branch where `C` is on it ([`chain`]). Any such chain ends at the same
//! file; the first-parent preference only decides through which commits a line that was
//! changed on both sides is followed. When `C` is no ancestor of HEAD (another branch
//! checked out, a stash, HEAD unborn), `C`'s file is compared with the working tree
//! directly ([`Route::Direct`]): one diff, whose line alignment is the best guess there
//! is without a common line of history (a merge-base chain back and forth would mostly
//! give the same).
//!
//! **A line that no longer exists** ([`map_line`]): inside a replaced block it maps to
//! the replacement line at the same offset (clamped to the block's last line) — the
//! line's new form, "changed"; inside a block removed without replacement it maps to the
//! closest line that still exists: the line before the removed block or the one after
//! it, whichever was nearer in the old version (a tie — e.g. a single removed line — takes
//! the one after, which now stands where the line was) — "removed". Once moved, that
//! position is followed on. A row of a line the shown commit removed itself starts the
//! same way in `C`'s own diff ([`Request::for_row`]).
//!
//! **Git processes:** one `rev-list` for the chain, one `diff-tree --stdin -p -U0 -M`
//! fed all `child parent` pairs, limited to the file's names, and one `git diff -U0 -M`
//! against the working tree — independent of the chain's length. A rename costs one
//! more name lookup and one more `diff-tree` for the rest of the chain (the path limit
//! must name both names for `-M` to pair them).

use std::collections::HashMap;

use anyhow::Result;
use gix::ObjectId;

use crate::Repo;
use crate::diff::{FileChange, FileDiff, LineKind};
use crate::rows::DiffRow;

/// One changed block of a diff: old lines `old_start ..< old_start + old_count` became new
/// lines `new_start ..< new_start + new_count`. With `old_count == 0` the new lines were
/// inserted before old line `old_start`; with `new_count == 0` the old lines were removed
/// and `new_start` is the new number of the line after them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
}

/// What happened to a followed line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fate {
    /// It still exists (maybe at another number).
    Kept,
    /// It was replaced: the position is its replacement's line.
    Changed,
    /// It was removed: the position is the closest line that still exists.
    Removed,
}

/// A line's number after one step, and what happened to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mapped {
    pub line: u32,
    pub fate: Fate,
}

/// The changed blocks of `f`'s hunks, in order, read from the lines themselves (so a diff
/// with context or merged hunks gives the same blocks as `-U0`).
pub fn blocks(f: &FileDiff) -> Vec<Block> {
    let mut out = Vec::new();
    for h in &f.hunks {
        // The last old / new line before the next one: `-a,0` inserts after line `a`.
        let mut prev_old = if h.old_count == 0 { h.old_start } else { h.old_start.saturating_sub(1) };
        let mut prev_new = if h.new_count == 0 { h.new_start } else { h.new_start.saturating_sub(1) };
        let mut cur: Option<Block> = None;
        for l in &h.lines {
            match l.kind {
                LineKind::NoNewline => {}
                LineKind::Context => {
                    if let Some(b) = cur.take() {
                        out.push(b);
                    }
                    prev_old = l.old_no.unwrap_or(prev_old + 1);
                    prev_new = l.new_no.unwrap_or(prev_new + 1);
                }
                LineKind::Removed | LineKind::Added => {
                    let b = cur.get_or_insert(Block {
                        old_start: prev_old + 1,
                        old_count: 0,
                        new_start: prev_new + 1,
                        new_count: 0,
                    });
                    if l.kind == LineKind::Removed {
                        b.old_count += 1;
                        prev_old += 1;
                    } else {
                        b.new_count += 1;
                        prev_new += 1;
                    }
                }
            }
        }
        if let Some(b) = cur.take() {
            out.push(b);
        }
    }
    out
}

/// Maps old line `line` (1-based) through `blocks` (in order) to the new version; see the
/// module docs for a line inside a block.
pub fn map_line(line: u32, blocks: &[Block]) -> Mapped {
    let mut delta: i64 = 0;
    for b in blocks {
        let end = b.old_start + b.old_count;
        if b.old_count == 0 {
            if line < b.old_start {
                break;
            }
            delta += i64::from(b.new_count);
            continue;
        }
        if line < b.old_start {
            break;
        }
        if line >= end {
            delta += i64::from(b.new_count) - i64::from(b.old_count);
            continue;
        }
        let k = line - b.old_start;
        if b.new_count > 0 {
            return Mapped {
                line: b.new_start + k.min(b.new_count - 1),
                fate: Fate::Changed,
            };
        }
        // Removed: the nearer neighbour in the old version (the one after on a tie).
        let before = b.new_start - 1;
        let (to_before, to_after) = (k + 1, b.old_count - k);
        let line = if before >= 1 && to_before < to_after { before } else { b.new_start };
        return Mapped {
            line: line.max(1),
            fate: Fate::Removed,
        };
    }
    Mapped {
        line: (i64::from(line) + delta).max(1) as u32,
        fate: Fate::Kept,
    }
}

/// Where along the way something happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    Commit(ObjectId),
    WorkingTree,
}

impl At {
    fn describe(&self) -> String {
        match self {
            At::Commit(id) => id.to_hex_with_len(7).to_string(),
            At::WorkingTree => "the working tree".into(),
        }
    }
}

/// How the line got from the shown commit to the working tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Through this many commits of HEAD's history (0: the commit is HEAD), then the
    /// working tree's changes.
    Chain(usize),
    /// The commit is not in HEAD's history: its file compared with the working tree.
    Direct(Why),
}

/// Why a [`Route::Direct`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Another branch is checked out (or the commit is a stash).
    NotAncestor,
    /// HEAD has no commit yet.
    Unborn,
}

/// What to follow: line `line` of `path` as it is in `commit`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub commit: ObjectId,
    /// `Some(n)`: `commit` is `stash@{n}` (named so in messages).
    pub stash: Option<usize>,
    pub path: String,
    /// 1-based, in `commit`'s version of `path`.
    pub line: u32,
    /// The row was a line `commit` changed / removed itself: `line` is where it went in
    /// `commit`'s version.
    pub start_fate: Fate,
}

impl Request {
    /// The request for diff row `row` of `f` (a file of `commit`'s diff): a line's new
    /// number; a line the commit removed starts at its replacement / closest surviving
    /// line ([`map_line`] over the commit's own diff). `Err`: why there is nothing to
    /// follow (the commit deletes the file).
    pub fn for_row(
        commit: ObjectId,
        stash: Option<usize>,
        row: &DiffRow,
        f: &FileDiff,
    ) -> std::result::Result<Self, String> {
        let label = label(commit, stash);
        if f.change == FileChange::Deleted {
            return Err(format!(
                "{} is deleted in {label}: Open Old Version in Editor shows it as it was before",
                f.path()
            ));
        }
        let path = f.new_path.clone().unwrap_or_else(|| f.path().to_string());
        let removed_line = match *row {
            DiffRow::Line { hunk, line, .. } => f
                .hunks
                .get(hunk)
                .and_then(|h| h.lines.get(line))
                .filter(|l| l.kind == LineKind::Removed)
                .and_then(|l| l.old_no),
            _ => None,
        };
        let (line, start_fate) = match removed_line {
            Some(old) => {
                let m = map_line(old, &blocks(f));
                (m.line, m.fate)
            }
            None => (row.editor_line(f), Fate::Kept),
        };
        Ok(Request {
            commit,
            stash,
            path,
            line,
            start_fate,
        })
    }

    /// `stash@{n}` or the short commit id.
    pub fn label(&self) -> String {
        label(self.commit, self.stash)
    }
}

fn label(commit: ObjectId, stash: Option<usize>) -> String {
    match stash {
        Some(n) => format!("stash@{{{n}}}"),
        None => commit.to_hex_with_len(7).to_string(),
    }
}

/// Where the line is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Followed {
    /// The file's path in the working tree (its name at the deletion when `gone`).
    pub path: String,
    /// 1-based line in the working-tree file.
    pub line: u32,
    /// The first time the line was changed or removed (a removal after a change wins).
    pub event: Option<(Fate, At)>,
    pub route: Route,
    /// The file was deleted there: nothing to open.
    pub gone: Option<At>,
}

impl Followed {
    /// The status line: what opened and how it got there, or (`gone`) why nothing did.
    pub fn message(&self, req: &Request) -> String {
        let shown = req.label();
        if let Some(at) = self.gone {
            let name = if self.path == req.path {
                self.path.clone()
            } else {
                format!("{} (renamed from {})", self.path, req.path)
            };
            let when = match at {
                At::WorkingTree => "is deleted in the working tree".to_string(),
                At::Commit(_) => format!("was deleted in {}", at.describe()),
            };
            return format!(
                "{name} {when}: Open This Version in Editor shows it as it was in {shown}"
            );
        }
        let origin = if self.path == req.path {
            format!("line {} in {shown}", req.line)
        } else {
            format!("line {} of {} in {shown}", req.line, req.path)
        };
        let route = match self.route {
            Route::Chain(_) => "followed to the working tree",
            Route::Direct(Why::NotAncestor) => {
                if req.stash.is_some() {
                    "compared with the working tree"
                } else {
                    "not in HEAD's history: compared with the working tree directly"
                }
            }
            Route::Direct(Why::Unborn) => "HEAD has no commit: compared with the working tree",
        };
        let event = match self.event {
            None | Some((Fate::Kept, _)) => String::new(),
            Some((fate, at)) => {
                let what = if fate == Fate::Changed { "changed" } else { "removed" };
                let place = match at {
                    At::Commit(id) if id == req.commit => format!("by {shown} itself"),
                    At::Commit(_) => format!("in {}", at.describe()),
                    At::WorkingTree => "in the working tree".into(),
                };
                let tail = if fate == Fate::Removed { ", opened at the closest line" } else { "" };
                format!("; the line was {what} {place}{tail}")
            }
        };
        format!("Opened {}:{} ({origin}, {route}{event})", self.path, self.line)
    }
}

/// What a diff row's line needs before the editor opens it in the working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Follow {
    /// A commit's (stash's, comparison side's) line: followed to the working tree.
    Commit(Request),
    /// A staged row's line (in the index version of `path`): through the unstaged
    /// changes.
    Staged { path: String, line: u32 },
}

/// Where to open the editor, and the status line once it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub path: String,
    pub line: u32,
    pub message: String,
}

/// The line being followed: its file's current name, number and first change.
#[derive(Debug, Clone)]
struct Track {
    path: String,
    line: u32,
    event: Option<(Fate, At)>,
}

impl Track {
    /// One step's diff of the file (`f.old_path` is the tracked name).
    fn apply(&mut self, f: &FileDiff, at: At) {
        let m = map_line(self.line, &blocks(f));
        self.line = m.line;
        if m.fate != Fate::Kept && self.event.is_none_or(|(fate, _)| fate < m.fate) {
            self.event = Some((m.fate, at));
        }
        if let Some(p) = &f.new_path {
            self.path = p.clone();
        }
    }
}

/// What one step's diff says about the tracked file.
enum StepResult {
    /// Changed (or untouched): followed.
    Followed,
    /// The file is gone from this step's new side: deleted, or renamed to a name the
    /// path limit left out.
    Deleted,
}

/// Applies the diff of the tracked file among `files` (one step's diffs) to `t`.
fn step(t: &mut Track, files: &[FileDiff], at: At) -> StepResult {
    let Some(f) = files.iter().find(|f| f.old_path.as_deref() == Some(t.path.as_str())) else {
        return StepResult::Followed;
    };
    if f.change == FileChange::Deleted {
        return StepResult::Deleted;
    }
    t.apply(f, at);
    StepResult::Followed
}

/// The chain from `c` to `tip` through `commits` (`rev-list --parents` rows: a commit
/// and its parents — the commits between `c` and `tip`, `tip` included): `(child,
/// parent)` pairs from `c` on. Each step back takes the first parent that is `c` or in
/// `commits`. `None`: no such chain.
pub fn chain(
    c: ObjectId,
    tip: ObjectId,
    commits: &[(ObjectId, Vec<ObjectId>)],
) -> Option<Vec<(ObjectId, ObjectId)>> {
    let parents: HashMap<ObjectId, &[ObjectId]> =
        commits.iter().map(|(id, p)| (*id, p.as_slice())).collect();
    let mut out = Vec::new();
    let mut cur = tip;
    while cur != c {
        let next = parents
            .get(&cur)?
            .iter()
            .copied()
            .find(|p| *p == c || parents.contains_key(p))?;
        out.push((cur, next));
        cur = next;
        if out.len() > commits.len() {
            return None;
        }
    }
    out.reverse();
    Some(out)
}

/// `rev-list --parents` output: a commit and its parents per line.
pub fn parse_parents(text: &str) -> Vec<(ObjectId, Vec<ObjectId>)> {
    text.lines()
        .filter_map(|l| {
            let mut ids = l.split(' ').filter_map(|h| ObjectId::from_hex(h.as_bytes()).ok());
            Some((ids.next()?, ids.collect()))
        })
        .collect()
}

/// Whether `line` is a commit id line of `diff-tree --stdin` (an id, maybe ` (from …)`).
fn commit_line(line: &[u8]) -> Option<ObjectId> {
    let hex = line.split(|b| *b == b' ').next()?;
    if !matches!(hex.len(), 40 | 64) || !hex.iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    ObjectId::from_hex(hex).ok()
}

/// `diff-tree --stdin -p` output split per commit: each commit's id and its file diffs.
pub fn split_commits(out: &[u8]) -> Vec<(ObjectId, Vec<FileDiff>)> {
    let mut parts: Vec<(ObjectId, usize, usize)> = Vec::new();
    let mut pos = 0;
    for line in out.split_inclusive(|b| *b == b'\n') {
        let text = line.strip_suffix(b"\n").unwrap_or(line);
        if let Some(id) = commit_line(text) {
            if let Some(last) = parts.last_mut() {
                last.2 = pos;
            }
            parts.push((id, pos + line.len(), out.len()));
        }
        pos += line.len();
    }
    parts
        .into_iter()
        .map(|(id, a, b)| (id, crate::diff::parse_unified_bytes(&out[a..b])))
        .collect()
}

/// The new name of `path` among `--name-status -z` output (`R<score>\0old\0new\0` …).
pub fn renamed_to(out: &[u8], path: &str) -> Option<String> {
    let mut tokens = out.split(|b| *b == 0).filter(|t| !t.is_empty());
    while let Some(status) = tokens.next() {
        let paired = matches!(status.first(), Some(b'R' | b'C'));
        let a = tokens.next()?;
        if paired {
            let b = tokens.next()?;
            if status[0] == b'R' && crate::raw_names::shown(a).0 == path {
                return Some(crate::raw_names::shown(b).0);
            }
        }
    }
    None
}

/// The path limit naming `paths` literally.
fn pathspecs(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|p| format!(":(literal){p}")).collect()
}

impl Repo {
    /// Follows `req`'s line to the working tree (see the module docs). Reads only; a few
    /// git processes however long the history between.
    pub fn follow_line(&self, req: &Request) -> Result<Followed> {
        let mut t = Track {
            path: req.path.clone(),
            line: req.line,
            event: (req.start_fate != Fate::Kept).then_some((req.start_fate, At::Commit(req.commit))),
        };
        let head = self.head()?.id;
        let (base, route) = match head {
            None => (req.commit, Route::Direct(Why::Unborn)),
            Some(h) if h == req.commit => (h, Route::Chain(0)),
            Some(h) => match self.chain_to(req.commit, h)? {
                Some(steps) => {
                    let n = steps.len();
                    if let Some(at) = self.follow_chain(&mut t, &steps)? {
                        return Ok(Followed { path: t.path, line: t.line, event: t.event, route: Route::Chain(n), gone: Some(at) });
                    }
                    (h, Route::Chain(n))
                }
                None => (req.commit, Route::Direct(Why::NotAncestor)),
            },
        };
        let gone = !self.follow_worktree(&mut t, base)?;
        if !gone && t.event.is_some_and(|(f, _)| f == Fate::Removed) {
            // A removal at the end may point one past the last line.
            if let Ok(bytes) = std::fs::read(self.fs_path(&t.path)) {
                let lines = bytes.iter().filter(|b| **b == b'\n').count()
                    + usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"));
                t.line = t.line.min(lines.max(1) as u32);
            }
        }
        Ok(Followed {
            path: t.path,
            line: t.line,
            event: t.event,
            route,
            gone: gone.then_some(At::WorkingTree),
        })
    }

    /// The chain from `c` to `head` (`None`: `c` is not in `head`'s history). One
    /// `rev-list`.
    fn chain_to(&self, c: ObjectId, head: ObjectId) -> Result<Option<Vec<(ObjectId, ObjectId)>>> {
        let range = format!("{c}..{head}");
        let out = self
            .git()
            .run(&["rev-list", "--ancestry-path", "--parents", "--topo-order", &range, "--"])?;
        let rows = parse_parents(&String::from_utf8_lossy(&out.stdout));
        if rows.is_empty() {
            return Ok(None);
        }
        Ok(chain(c, head, &rows))
    }

    /// Maps `t` through every step of `steps`; `Some(at)`: the file was deleted at that
    /// commit. One `diff-tree --stdin` limited to the file's name, plus a name lookup and
    /// one more `diff-tree` (from that step on, limited to both names) per rename.
    fn follow_chain(&self, t: &mut Track, steps: &[(ObjectId, ObjectId)]) -> Result<Option<At>> {
        let index: HashMap<ObjectId, usize> = steps.iter().enumerate().map(|(i, (c, _))| (*c, i)).collect();
        let mut from = 0;
        let mut names = vec![t.path.clone()];
        'pass: loop {
            let input: String = steps[from..].iter().map(|(c, p)| format!("{c} {p}\n")).collect();
            let mut args = vec![
                "diff-tree", "--stdin", "-r", "-p", "-U0", "--inter-hunk-context=0", "-M", "--no-ext-diff",
            ];
            args.extend_from_slice(crate::repo::PINNED_DIFF_ARGS);
            args.push("--");
            let specs = pathspecs(&names.iter().map(String::as_str).collect::<Vec<_>>());
            args.extend(specs.iter().map(String::as_str));
            let out = self.git().run_stdin(&args, Some(input.as_bytes()))?;
            for (child, files) in split_commits(&out.stdout) {
                let Some(&i) = index.get(&child).filter(|i| **i >= from) else {
                    continue;
                };
                if let StepResult::Deleted = step(t, &files, At::Commit(child)) {
                    let (_, parent) = steps[i];
                    let (p, c) = (parent.to_string(), child.to_string());
                    let found = self.git().run(&[
                        "diff-tree", "-r", "-M", "--name-status", "-z", "--diff-filter=R", &p, &c,
                    ])?;
                    match renamed_to(&found.stdout, &t.path) {
                        Some(new) if !names.contains(&new) => {
                            names = vec![t.path.clone(), new];
                            from = i;
                            continue 'pass;
                        }
                        _ => return Ok(Some(At::Commit(child))),
                    }
                }
            }
            return Ok(None);
        }
    }

    /// Maps `t` through `base` → the working tree; `false`: the file is not in the
    /// working tree any more. One `git diff`; a deletion looks for a staged rename (one
    /// name lookup and one more diff).
    fn follow_worktree(&self, t: &mut Track, base: ObjectId) -> Result<bool> {
        let b = base.to_string();
        let diff = |names: &[&str]| -> Result<Vec<FileDiff>> {
            let mut args = vec!["diff", "-U0", "--inter-hunk-context=0", "-M", "--no-ext-diff"];
            args.extend_from_slice(crate::repo::PINNED_DIFF_ARGS);
            args.extend([b.as_str(), "--"]);
            let specs = pathspecs(names);
            args.extend(specs.iter().map(String::as_str));
            let out = self.git().run(&args)?;
            Ok(crate::diff::parse_unified_bytes(&out.stdout))
        };
        let files = diff(&[&t.path])?;
        if let StepResult::Followed = step(t, &files, At::WorkingTree) {
            return Ok(self.fs_path(&t.path).exists());
        }
        let found = self.git().run(&["diff", "-M", "--name-status", "-z", "--diff-filter=R", &b, "--"])?;
        let Some(new) = renamed_to(&found.stdout, &t.path) else {
            return Ok(false);
        };
        let files = diff(&[&t.path, &new])?;
        if let StepResult::Deleted = step(t, &files, At::WorkingTree) {
            return Ok(false);
        }
        Ok(self.fs_path(&t.path).exists())
    }

    /// Follows `f` (in the background: a few git processes) to the working-tree file and
    /// line to open; the inner `Err` says why there is none (the file was deleted).
    pub fn follow_to_open(&self, f: &Follow) -> Result<std::result::Result<Target, String>> {
        Ok(match f {
            Follow::Commit(req) => {
                let done = self.follow_line(req)?;
                let message = done.message(req);
                match done.gone {
                    Some(_) => Err(message),
                    None => Ok(Target { path: done.path, line: done.line, message }),
                }
            }
            Follow::Staged { path, line } => match self.follow_index_line(path, *line)? {
                Some(m) => {
                    let message = if m.line == *line {
                        format!("Opened {path}:{line}")
                    } else {
                        format!("Opened {path}:{} (staged line {line}, below the unstaged changes)", m.line)
                    };
                    Ok(Target { path: path.clone(), line: m.line, message })
                }
                None => Err(format!("{path} does not exist in the working tree")),
            },
        })
    }

    /// A staged row's line (in the index version of `path`) in the working-tree file:
    /// mapped through the unstaged changes (one `git diff`). `None`: the file is not in
    /// the working tree.
    pub fn follow_index_line(&self, path: &str, line: u32) -> Result<Option<Mapped>> {
        let mut args = vec!["diff", "-U0", "--inter-hunk-context=0", "--no-ext-diff"];
        args.extend_from_slice(crate::repo::PINNED_DIFF_ARGS);
        args.push("--");
        let specs = pathspecs(&[path]);
        args.extend(specs.iter().map(String::as_str));
        let out = self.git().run(&args)?;
        let files = crate::diff::parse_unified_bytes(&out.stdout);
        let f = files.iter().find(|f| f.old_path.as_deref() == Some(path));
        if f.is_some_and(|f| f.change == FileChange::Deleted) || !self.fs_path(path).exists() {
            return Ok(None);
        }
        Ok(Some(f.map_or(Mapped { line, fate: Fate::Kept }, |f| map_line(line, &blocks(f)))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b(old_start: u32, old_count: u32, new_start: u32, new_count: u32) -> Block {
        Block { old_start, old_count, new_start, new_count }
    }

    fn at(line: u32, blocks: &[Block]) -> (u32, Fate) {
        let m = map_line(line, blocks);
        (m.line, m.fate)
    }

    fn id(n: u8) -> ObjectId {
        ObjectId::from_hex(format!("{n:02x}").repeat(20).as_bytes()).unwrap()
    }

    #[gitti_test::test]
    fn inserted_lines_above_shift_down_below_not() {
        // 3 lines inserted before old line 5 (`@@ -4,0 +5,3 @@`).
        let bl = [b(5, 0, 5, 3)];
        assert_eq!(at(4, &bl), (4, Fate::Kept));
        assert_eq!(at(5, &bl), (8, Fate::Kept));
        assert_eq!(at(20, &bl), (23, Fate::Kept));
        // At the top (`@@ -0,0 +1,2 @@`).
        assert_eq!(at(1, &[b(1, 0, 1, 2)]), (3, Fate::Kept));
    }

    #[gitti_test::test]
    fn removed_lines_above_shift_up() {
        // Old lines 2..=4 removed (`@@ -2,3 +1,0 @@`): new line 2 is old line 5.
        let bl = [b(2, 3, 2, 0)];
        assert_eq!(at(1, &bl), (1, Fate::Kept));
        assert_eq!(at(5, &bl), (2, Fate::Kept));
        assert_eq!(at(10, &bl), (7, Fate::Kept));
    }

    #[gitti_test::test]
    fn removed_line_goes_to_the_closest_surviving_line() {
        // Old lines 10..=14 removed; new line 9 is old 9, new line 10 is old 15.
        let bl = [b(10, 5, 10, 0)];
        assert_eq!(at(10, &bl), (9, Fate::Removed), "next to the line before");
        assert_eq!(at(11, &bl), (9, Fate::Removed));
        assert_eq!(at(12, &bl), (10, Fate::Removed), "a tie: the line after");
        assert_eq!(at(14, &bl), (10, Fate::Removed), "next to the line after");
        // A single removed line: the line now in its place.
        assert_eq!(at(7, &[b(7, 1, 7, 0)]), (7, Fate::Removed));
        // Removed at the top: only a line after.
        assert_eq!(at(1, &[b(1, 2, 1, 0)]), (1, Fate::Removed));
    }

    #[gitti_test::test]
    fn line_in_a_replaced_block_goes_to_its_replacement() {
        // Old 5..=7 replaced by new 5..=6.
        let bl = [b(5, 3, 5, 2)];
        assert_eq!(at(5, &bl), (5, Fate::Changed));
        assert_eq!(at(6, &bl), (6, Fate::Changed));
        assert_eq!(at(7, &bl), (6, Fate::Changed), "clamped to the block's last line");
        assert_eq!(at(8, &bl), (7, Fate::Kept));
    }

    #[gitti_test::test]
    fn several_blocks_add_up() {
        // +2 before old 3, -1 at old 6, replace old 9 by 3 lines.
        let bl = [b(3, 0, 3, 2), b(6, 1, 8, 0), b(9, 1, 10, 3)];
        assert_eq!(at(2, &bl), (2, Fate::Kept));
        assert_eq!(at(4, &bl), (6, Fate::Kept));
        assert_eq!(at(7, &bl), (8, Fate::Kept));
        assert_eq!(at(9, &bl), (10, Fate::Changed));
        assert_eq!(at(12, &bl), (15, Fate::Kept));
    }

    #[gitti_test::test]
    fn several_steps_and_a_removal_followed_on() {
        let steps = [vec![b(1, 0, 1, 4)], vec![b(5, 2, 5, 0)], vec![b(2, 0, 2, 10)]];
        let mut line = 2;
        let mut fates = Vec::new();
        for s in &steps {
            let m = map_line(line, s);
            line = m.line;
            fates.push(m.fate);
        }
        // 2 → 6 → removed (old 5..=6: 6 is nearer the line after, new 5) → 15.
        assert_eq!(line, 15);
        assert_eq!(fates, [Fate::Kept, Fate::Removed, Fate::Kept]);
    }

    #[gitti_test::test]
    fn blocks_from_hunks_with_context_and_zero_context() {
        let d = "diff --git a/f b/f\n--- a/f\n+++ b/f\n\
                 @@ -3,6 +3,7 @@\n c3\n c4\n-o5\n+n5\n+n6\n c6\n c7\n+n9\n c8\n\
                 @@ -20 +21,0 @@\n-o20\n\
                 @@ -30,0 +32,2 @@\n+a\n+b\n";
        let f = &crate::diff::parse_unified(d)[0];
        assert_eq!(
            blocks(f),
            [b(5, 1, 5, 2), b(8, 0, 9, 1), b(20, 1, 22, 0), b(31, 0, 32, 2)]
        );
    }

    #[gitti_test::test]
    fn removed_row_starts_at_its_place_in_the_commit() {
        let d = "diff --git a/f b/f\n--- a/f\n+++ b/f\n\
                 @@ -1,5 +1,3 @@\n c1\n-o2\n-o3\n+n2\n c4\n-o5\n";
        let f = &crate::diff::parse_unified(d)[0];
        let row = |line| DiffRow::Line { src: crate::rows::Src::Commit, file: 0, hunk: 0, line, part: 0 };
        let req = |line| Request::for_row(id(1), None, &row(line), f).unwrap();
        // `-o3` (old 3): the replaced block's last line, new 2.
        assert_eq!((req(2).line, req(2).start_fate), (2, Fate::Changed));
        // `+n2`: its own number, kept.
        assert_eq!((req(3).line, req(3).start_fate), (2, Fate::Kept));
        // `-o5` removed at the end: a tie, the line after — one past the end, which
        // `follow_line` clamps to the working-tree file's last line.
        assert_eq!((req(5).line, req(5).start_fate), (4, Fate::Removed));
        let del = "diff --git a/f b/f\ndeleted file mode 100644\n--- a/f\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
        let f = &crate::diff::parse_unified(del)[0];
        let err = Request::for_row(id(1), None, &row(0), f).unwrap_err();
        assert!(err.contains("deleted in 0101010") && err.contains("Open Old Version"), "{err}");
    }

    #[gitti_test::test]
    fn chain_prefers_first_parents_and_enters_the_merged_side() {
        // c ← s1 ← s2 (side), m1 (main, not after c), merge mm = (m1, s2), tip t ← mm.
        let (c, s1, s2, m1, mm, t) = (id(1), id(2), id(3), id(4), id(6), id(7));
        let rows = vec![
            (t, vec![mm]),
            (mm, vec![m1, s2]),
            (s2, vec![s1]),
            (s1, vec![c]),
        ];
        assert_eq!(chain(c, t, &rows), Some(vec![(s1, c), (s2, s1), (mm, s2), (t, mm)]));
        // Both sides descend from c: the first parent's.
        let rows = vec![(t, vec![m1, s1]), (m1, vec![c]), (s1, vec![c])];
        assert_eq!(chain(c, t, &rows), Some(vec![(m1, c), (t, m1)]));
        assert_eq!(chain(c, t, &[]), None);
        let text = format!("{t} {m1} {s1}\n{m1} {c}\n");
        assert_eq!(parse_parents(&text), [(t, vec![m1, s1]), (m1, vec![c])]);
    }

    #[gitti_test::test]
    fn diff_tree_output_splits_per_commit() {
        let (a, c) = (id(0xaa), id(0xcc));
        let out = format!(
            "{a}\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-1\n+2\n\
             {c}\ndiff --git a/x b/y\nsimilarity index 90%\nrename from x\nrename to y\n\
             --- a/x\n+++ b/y\n@@ -3,0 +4 @@\n+z\n"
        );
        let parts = split_commits(out.as_bytes());
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].0, a);
        assert_eq!(blocks(&parts[0].1[0]), [b(1, 1, 1, 1)]);
        assert_eq!(parts[1].0, c);
        assert_eq!(parts[1].1[0].new_path.as_deref(), Some("y"));
        assert_eq!(parts[1].1[0].old_path.as_deref(), Some("x"));
        let mut t = Track { path: "x".into(), line: 5, event: None };
        assert!(matches!(step(&mut t, &parts[1].1, At::Commit(c)), StepResult::Followed));
        assert_eq!((t.path.as_str(), t.line), ("y", 6));
    }

    #[gitti_test::test]
    fn renames_found_in_name_status() {
        let out = b"M\0a\0R087\0old/x.rs\0new/x.rs\0D\0gone\0";
        assert_eq!(renamed_to(out, "old/x.rs").as_deref(), Some("new/x.rs"));
        assert_eq!(renamed_to(out, "a"), None);
        assert_eq!(renamed_to(b"", "a"), None);
    }

    #[gitti_test::test]
    fn messages_say_where_the_line_came_from() {
        let req = Request { commit: id(0x12), stash: None, path: "a.rs".into(), line: 120, start_fate: Fate::Kept };
        let mut f = Followed { path: "a.rs".into(), line: 142, event: None, route: Route::Chain(3), gone: None };
        assert_eq!(f.message(&req), "Opened a.rs:142 (line 120 in 1212121, followed to the working tree)");
        f.path = "b.rs".into();
        f.event = Some((Fate::Removed, At::Commit(id(0x34))));
        assert_eq!(
            f.message(&req),
            "Opened b.rs:142 (line 120 of a.rs in 1212121, followed to the working tree; \
             the line was removed in 3434343, opened at the closest line)"
        );
        f.route = Route::Direct(Why::NotAncestor);
        f.event = Some((Fate::Changed, At::WorkingTree));
        assert!(f.message(&req).contains("not in HEAD's history: compared with the working tree directly; the line was changed in the working tree)"));
        f.gone = Some(At::Commit(id(0x56)));
        assert_eq!(
            f.message(&req),
            "b.rs (renamed from a.rs) was deleted in 5656565: Open This Version in Editor shows it as it was in 1212121"
        );
        let stash = Request { stash: Some(2), ..req };
        f.gone = Some(At::WorkingTree);
        f.path = "a.rs".into();
        assert!(f.message(&stash).starts_with("a.rs is deleted in the working tree: Open This Version in Editor shows it as it was in stash@{2}"));
    }
}
