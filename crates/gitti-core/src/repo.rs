//! Repository model: reads via gix, writes via the git CLI.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Result, anyhow};
use gix::ObjectId;

use crate::diff::{FileChange, FileDiff, parse_unified_bytes};
use crate::git_cli::{CommandLog, Git};
use crate::history::History;
use crate::stamp_cache::StampCache;
use crate::patch::{PatchMode, Selection, build_patch};
use crate::status::{Status, StatusEntry, UntrackedFiles, parse_porcelain_v2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefKind {
    Head,
    LocalBranch,
    RemoteBranch,
    Tag,
    Stash,
    Other,
}

/// How diffs are computed for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DiffOptions {
    /// `git diff -w`. Diffs made this way must not be used to build staging patches.
    pub ignore_whitespace: bool,
    /// Lines of context around changes (`-U`).
    pub context_lines: u32,
}

impl Default for DiffOptions {
    fn default() -> Self {
        Self {
            ignore_whitespace: false,
            context_lines: 3,
        }
    }
}

impl DiffOptions {
    /// The most context lines either app shows (the shared setting `diff_context`). Past
    /// it a diff is mostly unchanged lines: "show more lines" reveals 20 more per gap
    /// (`context::STEP`) and "Show Whole File" all of them, where they are wanted, without
    /// making every hunk of every file that long.
    pub const MAX_CONTEXT: u32 = crate::context::STEP;

    /// `current` (a stored value, maybe from an older version without the limit) moved by
    /// `delta` context lines, kept within `0..=MAX_CONTEXT` — the More / Fewer Context Lines
    /// step of both apps.
    pub fn step_context(current: u32, delta: i32) -> u32 {
        (current.min(Self::MAX_CONTEXT) as i64 + delta as i64).clamp(0, Self::MAX_CONTEXT as i64) as u32
    }

    /// Extra `git diff` arguments. `min_context` keeps at least that much context (partial
    /// staging patches need context lines to apply without `--unidiff-zero`).
    ///
    /// Also pins what user config / attributes could change about the output the parser
    /// and the patch builder read: textconv drivers, prefixes (`diff.noprefix`,
    /// `diff.mnemonicPrefix`, `diff.srcPrefix` …), colour. See `git_cli::PINNED_READ_CONFIG`.
    pub(crate) fn args(&self, min_context: u32) -> Vec<String> {
        let mut a: Vec<String> = PINNED_DIFF_ARGS.iter().map(|s| s.to_string()).collect();
        a.push(format!(
            "-U{}",
            self.context_lines.min(Self::MAX_CONTEXT).max(min_context)
        ));
        if self.ignore_whitespace {
            a.push("-w".into());
        }
        a
    }
}

/// Diff arguments that make the output independent of user config (see
/// [`DiffOptions::args`]); valid for `diff`, `show`, `stash show`, `diff-tree`.
pub(crate) const PINNED_DIFF_ARGS: &[&str] = &[
    "--no-textconv",
    "--no-color",
    "--src-prefix=a/",
    "--dst-prefix=b/",
];

#[derive(Debug, Clone)]
pub struct RefInfo {
    pub full_name: String,
    pub short_name: String,
    pub kind: RefKind,
    pub target: ObjectId,
}

#[derive(Debug, Clone)]
pub struct CommitDetails {
    pub id: ObjectId,
    pub parents: Vec<ObjectId>,
    /// Author and committer as `git log` shows them: `.mailmap` applied.
    pub author: String,
    pub author_email: String,
    pub author_time: i64,
    pub committer: String,
    pub committer_email: String,
    pub commit_time: i64,
    pub message: String,
    /// `(name, email)` of the author as the commit records it, when the mailmap changed it.
    pub raw_author: Option<(String, String)>,
    /// The same for the committer.
    pub raw_committer: Option<(String, String)>,
}

impl CommitDetails {
    /// The committer's e-mail as the commit records it (what signature checks match).
    pub fn recorded_committer_email(&self) -> &str {
        self.raw_committer.as_ref().map_or(&self.committer_email, |(_, e)| e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogOrder {
    #[default]
    Topo,
    Date,
}

#[derive(Debug, Clone, Default)]
pub struct HeadInfo {
    /// Short branch name, `None` when detached or unborn.
    pub branch: Option<String>,
    pub id: Option<ObjectId>,
}

/// Staged / unstaged view of the working directory with parsed diffs.
#[derive(Debug, Clone, Default)]
pub struct WorkingState {
    pub status: Status,
    /// Unmerged files (merge / rebase / cherry-pick / stash apply conflicts). Their diff is
    /// against HEAD, so the conflict markers show up as added lines.
    pub conflicted: Vec<WorkFile>,
    pub unstaged: Vec<WorkFile>,
    pub staged: Vec<WorkFile>,
    /// The index paths this work tree's file system can't hold ([`crate::fs_paths`]); a
    /// full read gets them (cached while the index is unchanged), a path-limited one keeps
    /// the previous ones unless the index's paths changed there
    /// ([`Repo::working_state_after`]).
    pub fs_paths: Arc<crate::fs_paths::PathReport>,
    /// Untracked folder entries that are git repositories of their own
    /// ([`crate::discard::is_nested_repo`]), sorted; their diff pane says so.
    pub nested_repos: Vec<String>,
}

impl WorkingState {
    /// Whether `path` is an untracked folder that is a git repository of its own.
    pub fn is_nested_repo(&self, path: &str) -> bool {
        self.nested_repos.binary_search_by(|p| p.as_str().cmp(path)).is_ok()
    }
}

#[derive(Debug, Clone)]
pub struct WorkFile {
    pub entry: StatusEntry,
    /// Parsed diff; `None` if not previewed (e.g. huge untracked file).
    pub diff: Option<FileDiff>,
    /// The exact diff when `diff` hides whitespace changes (`git diff -w`); staging patches
    /// must be built from this one (see [`crate::patch::map_selection`]).
    pub patch_diff: Option<FileDiff>,
}

impl WorkFile {
    pub fn path(&self) -> &str {
        &self.entry.path
    }

    /// The diff patches are built from.
    pub fn patch_source(&self) -> Option<&FileDiff> {
        self.patch_diff.as_ref().or(self.diff.as_ref())
    }
}

/// Everything a refresh loads besides the history ([`Repo::snapshot`]).
#[derive(Debug, Clone)]
pub struct RepoSnapshot {
    pub working: WorkingState,
    pub head: HeadInfo,
    pub refs: Vec<RefInfo>,
    pub remotes: Vec<crate::ops::RemoteInfo>,
    pub stashes: Vec<crate::ops::StashInfo>,
    pub state: crate::ops::RepoState,
    pub tracking: Vec<crate::ops::Tracking>,
    /// The current branch's commits that are not pushed (the repository's hollow mark,
    /// [`crate::tab_marks`]).
    pub unpushed: Option<crate::tab_marks::Unpushed>,
    /// Effective user.name / user.email.
    pub identity: (Option<String>, Option<String>),
    /// Names of "ours" / "theirs" while there are conflicted files.
    pub conflict_sides: Option<crate::ops::ConflictSides>,
    /// The mailmap changed since the last refresh ([`crate::mailmap`]): a shown commit
    /// header is loaded again (the commit list re-reads its rows by itself).
    pub mailmap_changed: bool,
    /// The message git left for the next commit (`MERGE_MSG` / `SQUASH_MSG`, see
    /// [`Repo::prepared_message`]): after a merge, a cherry-pick / revert (also with
    /// `--no-commit`) or `merge --squash`.
    pub prepared_message: Option<String>,
    /// `commit.template` ([`Repo::commit_template`]): an empty box starts with it.
    pub commit_template: Option<crate::commit_message::CommitTemplate>,
    /// `i18n.commitEncoding` ([`Repo::commit_encoding`], in-process): the box says before
    /// committing what a legacy encoding lacks.
    pub commit_encoding: crate::commit_encoding::CommitEncoding,
    /// Every worktree, main first (cached, see [`Repo::worktrees`]); just the main one in
    /// a repository without linked worktrees.
    pub worktrees: Vec<crate::worktree::Worktree>,
    /// Every submodule with its state (empty without `.gitmodules`; in-process, see
    /// [`crate::submodule`]).
    pub submodules: Vec<crate::submodule::Submodule>,
    /// Whether the repository uses Git LFS and git-lfs is installed ([`crate::lfs`]).
    pub lfs: crate::lfs::RepoLfs,
    /// The branches checked out last in this worktree, newest first (HEAD's reflog,
    /// in-process; [`crate::branch_order::recent_checkouts`]).
    pub recent_checkouts: Vec<String>,
}

/// The result of a scoped thread; a panic there becomes an error.
fn joined<T>(h: std::thread::ScopedJoinHandle<'_, T>) -> Result<T> {
    h.join().map_err(|_| anyhow!("a git query thread panicked"))
}

/// Order of status entries and working-state files: git's (tracked files by path, then
/// untracked ones by path), so a partial update sorts like a full read.
fn entry_order(e: &StatusEntry) -> (bool, &str) {
    (e.untracked, e.path.as_str())
}

/// Paths re-read by [`Repo::working_state_after`]: a file, or a directory with
/// everything below it.
struct Touched<'a>(&'a HashSet<&'a str>);

impl Touched<'_> {
    fn contains(&self, path: &str) -> bool {
        // A directory may be given with its trailing slash (an untracked folder entry of
        // `status.showUntrackedFiles=normal`, `dir/`).
        self.0.contains(path)
            || path
                .char_indices()
                .filter(|(_, c)| *c == '/')
                .any(|(i, _)| self.0.contains(&path[..i]) || self.0.contains(&path[..=i]))
    }
}

/// The files of `prev` and `now` that `paths` cover (a directory: everything below it),
/// plus `paths` themselves: what a re-read of `paths` may have changed (e.g. the files
/// to highlight again).
pub fn touched_files(prev: &WorkingState, now: &WorkingState, paths: &[String]) -> Vec<String> {
    let set: HashSet<&str> = paths.iter().map(String::as_str).collect();
    let touched = Touched(&set);
    let mut out: Vec<String> = paths.to_vec();
    for w in [prev, now] {
        for f in w.conflicted.iter().chain(&w.unstaged).chain(&w.staged) {
            if touched.contains(f.path()) {
                out.push(f.path().to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// With `status.showUntrackedFiles=normal` a path-limited `git status` does not fold
/// untracked files into their folder the way a full one does (`dir/a` instead of `dir/`):
/// the re-read is not like a full read when it found an untracked file in a folder, or a
/// path inside an untracked folder entry of `prev` changed (the entry may be gone).
fn folds_untracked(part: &Status, prev: &Status, paths: &[String]) -> bool {
    if part.untracked_files != UntrackedFiles::Normal {
        return false;
    }
    let in_folder = |e: &StatusEntry| e.untracked && !e.path.ends_with('/') && e.path.contains('/');
    let inside = |dir: &str| paths.iter().any(|p| p.len() > dir.len() && p.starts_with(dir));
    part.entries.iter().any(in_folder)
        || prev
            .entries
            .iter()
            .any(|e| e.untracked && e.path.ends_with('/') && inside(&e.path))
}

/// More paths than this are re-read with a full status instead of a pathspec list.
const PATHSPEC_LIMIT: usize = 64;

/// What a re-read of the working state read ([`Repo::working_state_reread`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadScope {
    /// All of it.
    Whole,
    /// These paths (a folder: everything below it).
    Paths(Vec<String>),
}

const UNTRACKED_PREVIEW_LIMIT: usize = 200;
const UNTRACKED_PREVIEW_MAX_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Repo {
    workdir: PathBuf,
    git: Git,
    log: CommandLog,
    commits: crate::commit_cache::SharedCommitCache,
    git_dir: std::sync::OnceLock<Option<PathBuf>>,
    common_dir: std::sync::OnceLock<PathBuf>,
    statics: std::sync::Arc<Statics>,
    /// SHA-1 or SHA-256 (`extensions.objectFormat`, read once on open).
    object_hash: gix::hash::Kind,
}

/// Query results kept until the files they depend on change ([`StampCache`]).
#[derive(Debug, Default)]
struct Statics {
    /// `(config files, stash reflog files)`.
    files: std::sync::OnceLock<(Vec<PathBuf>, Vec<PathBuf>)>,
    remotes: StampCache<Vec<crate::ops::RemoteInfo>>,
    stashes: StampCache<Vec<StashEntry>>,
    worktrees: StampCache<Vec<crate::worktree::Worktree>>,
    /// `core.autocrlf` converts (`Repo::autocrlf`).
    autocrlf: StampCache<bool>,
    /// `status.showUntrackedFiles` (`Repo::untracked_files`).
    untracked_files: StampCache<UntrackedFiles>,
    /// Diffs between two commits (`compare.rs`; immutable, so never stale).
    compares: crate::compare::SharedCompareCache,
    /// The mailmap of the last refresh (`mailmap.rs`), shared with the histories.
    mailmap: std::sync::Arc<crate::mailmap::Shared>,
    /// The nested `.gitattributes` files of the index (`Repo::tracked_nested_attributes`).
    attribute_files: StampCache<Vec<String>>,
    /// The subtree scans of the last few HEADs (`Repo::subtrees`).
    subtrees: std::sync::Mutex<Vec<crate::subtree::detect::Scan>>,
    /// The work tree's file system ([`crate::fs_paths::probe`], once per open).
    fs_probe: std::sync::OnceLock<(Option<crate::fs_paths::FsProbe>, crate::fs_paths::Os)>,
    /// The index paths it can't hold (`Repo::fs_paths`).
    fs_paths: StampCache<Arc<crate::fs_paths::PathReport>>,
    /// The branches checked out last, in a reftable repository (`Repo::recent_checkouts`).
    recent_checkouts: StampCache<Vec<String>>,
}

/// One `stash list` line, for the sidebar and the history.
#[derive(Debug, Clone)]
pub(crate) struct StashEntry {
    pub info: crate::ops::StashInfo,
    pub id: ObjectId,
    pub parents: Vec<ObjectId>,
}

/// gix's default permissions minus the `GIT_*` environment overrides (`GIT_WORK_TREE`,
/// `GIT_INDEX_FILE`, … set by a git hook or alias gitti was started from): a [`Repo`] is
/// the repository at the path it was opened with. The git CLI side: `git_cli::LOCAL_REPO_ENV`.
pub(crate) fn gix_permissions() -> gix::open::Permissions {
    let mut p = gix::open::Permissions::default();
    p.env.git_prefix = gix::sec::Permission::Deny;
    p
}

/// The repository containing `path` as gix finds it upwards (the git dir, the work tree,
/// `core.worktree`), with the permissions every gix handle of the app has. Reads files
/// only — no git process.
pub(crate) fn discover(path: &Path) -> gix::Result<gix::Repository> {
    let trust = gix::sec::trust::Mapping::<gix::open::Options>::default();
    let trust = gix::sec::trust::Mapping {
        full: trust.full.permissions(gix_permissions()),
        reduced: trust.reduced.permissions(gix_permissions()),
    };
    Ok(gix::ThreadSafeRepository::discover_opts(path, Default::default(), trust)?.into())
}

/// Why `path` could not be opened. gix reads SHA-1 and SHA-256 repositories and fails on
/// any other object format with "configuration could not be loaded"; one git call (on
/// this error path only) tells that case apart.
fn open_error(path: &Path, e: impl std::fmt::Display) -> anyhow::Error {
    let format = Git::new(path)
        .run(&["rev-parse", "--show-object-format"])
        .map(|o| o.stdout_str().trim().to_string());
    match format {
        Ok(f) if !f.is_empty() && f != "sha1" && f != "sha256" => {
            anyhow!("repositories with object format {f} are not supported ({e})")
        }
        _ => anyhow!("{e}"),
    }
}

/// Why [`Repo::open`] refused, where the apps word it differently from a plain "not a
/// repository" (`anyhow::Error::downcast_ref::<OpenError>()`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// A bare repository (git's data without a working tree), at this git dir.
    Bare(PathBuf),
    /// git is not installed / not on `PATH` ([`crate::caps::GitCaps`]).
    GitMissing,
    /// A repository whose work tree (`core.worktree`) has no `.git` leading back to it:
    /// git, run in the work tree, would not find it ([`crate::open_check`]).
    WorkTreeElsewhere { git_dir: PathBuf, work_tree: PathBuf },
    /// Started with `GIT_DIR` (and maybe `GIT_WORK_TREE`) naming another repository than
    /// the folder opened ([`crate::open_check::LaunchEnv`]).
    GitDirEnv { git_dir: PathBuf, work_tree: Option<PathBuf>, path: PathBuf },
    /// The folder does not exist (now): deleted, renamed — or on a drive or network share
    /// that is not connected, so it may come back.
    FolderMissing(PathBuf),
}

impl OpenError {
    /// The heading the apps show above [`Self`]'s message.
    pub fn title(&self) -> &'static str {
        match self {
            OpenError::Bare(_) => "Bare repository",
            OpenError::GitMissing => "git not found",
            OpenError::WorkTreeElsewhere { .. } => "Work tree without .git",
            OpenError::GitDirEnv { .. } => "GIT_DIR not followed",
            OpenError::FolderMissing(_) => "Folder not found",
        }
    }
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::Bare(dir) => write!(
                f,
                "{} is a bare repository: it holds git's data but no working tree, and gitti \
                 / gitty work on a working tree. Clone it (git clone <this folder> <folder>) \
                 or add a worktree to it (git worktree add <folder> <branch>, run inside it) \
                 and open that.",
                dir.display()
            ),
            OpenError::GitMissing => f.write_str(&crate::caps::GitCaps::missing_message()),
            OpenError::FolderMissing(dir) => write!(
                f,
                "{} does not exist. If it is on a drive or network share that is not \
                 connected now, connect it and try again; if it was moved or deleted, open \
                 it where it is now.",
                dir.display()
            ),
            OpenError::WorkTreeElsewhere { git_dir, work_tree } => write!(
                f,
                "{} is a repository whose work tree is {} (core.worktree), but that folder \
                 has no .git leading back to it, so git run there does not find this \
                 repository — and gitti / gitty run git in the work tree. To open it, link the \
                 two: write a file {} containing the line \"gitdir: {}\" (from then on git \
                 commands anywhere in that folder use this repository), then open {}.",
                git_dir.display(),
                work_tree.display(),
                work_tree.join(".git").display(),
                git_dir.display(),
                work_tree.display()
            ),
            OpenError::GitDirEnv { git_dir, work_tree, path } => {
                let mut vars = Vec::new();
                if !git_dir.as_os_str().is_empty() {
                    vars.push(format!("GIT_DIR={}", git_dir.display()));
                }
                if let Some(w) = work_tree {
                    vars.push(format!("GIT_WORK_TREE={}", w.display()));
                }
                write!(
                    f,
                    "Started with {}, a repository other than what {} leads \
                     to. gitti / gitty don't follow GIT_DIR / GIT_WORK_TREE (git sets them for \
                     hooks and aliases, where they would point every command at the wrong \
                     repository); they open a work tree whose .git leads to its repository. \
                     For a repository kept apart from its work tree (e.g. dotfiles), write a \
                     file .git into the work tree containing the line \"gitdir: {}\" and open \
                     the work tree — or start without GIT_DIR in the folder you want.",
                    vars.join(" and "),
                    path.display(),
                    if git_dir.as_os_str().is_empty() {
                        "<the repository>".to_string()
                    } else {
                        git_dir.display().to_string()
                    }
                )
            }
        }
    }
}

impl std::error::Error for OpenError {}

pub(crate) fn gx<E: std::fmt::Display>(e: E) -> anyhow::Error {
    anyhow!("{e}")
}

impl Repo {
    /// Opens the repository containing `path` (discovering upwards).
    /// Refuses (typed, [`OpenError`]) a bare repository and a system without git.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let opened = Self::open_here(path.as_ref());
        crate::open_check::LaunchEnv::check_open(path.as_ref(), opened)
    }

    fn open_here(path: &Path) -> Result<Self> {
        // Not "not a repository": a drive that is not connected comes back.
        if std::fs::metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            return Err(OpenError::FolderMissing(path.to_path_buf()).into());
        }
        if crate::caps::GitCaps::get().missing {
            return Err(OpenError::GitMissing.into());
        }
        let repo = discover(path).map_err(|e| open_error(path, e))?;
        let workdir = repo
            .workdir()
            .ok_or_else(|| OpenError::Bare(crate::paths::canonical(repo.git_dir())))?
            .to_path_buf();
        let workdir = crate::paths::canonical(&workdir);
        let git_dir = crate::paths::canonical(repo.git_dir());
        if !crate::open_check::work_tree_leads_to(&workdir, &git_dir) {
            return Err(OpenError::WorkTreeElsewhere { git_dir, work_tree: workdir }.into());
        }
        let object_hash = repo.object_hash();
        if object_hash != gix::hash::Kind::Sha1
            && let Some(why) = crate::caps::GitCaps::get().sha256_refusal()
        {
            return Err(anyhow!(why));
        }
        if crate::reftable::in_use(&repo)
            && let Some(why) = crate::caps::GitCaps::get().reftable_refusal()
        {
            return Err(anyhow!(why));
        }
        // From this handle: the ones `gix()` opens name the ref snapshot in a reftable
        // repository (`crate::reftable`).
        let common_dir = crate::paths::canonical(repo.common_dir());
        let log = CommandLog::default();
        let mut git = Git::new(workdir.clone());
        git.set_log(log.clone());
        Ok(Self {
            git,
            workdir,
            log,
            commits: Default::default(),
            git_dir: std::sync::OnceLock::from(Some(git_dir)),
            common_dir: std::sync::OnceLock::from(common_dir),
            statics: Default::default(),
            object_hash,
        })
    }

    /// The repository's object format: SHA-1 (40 hex digits) or SHA-256 (64).
    pub fn object_hash(&self) -> gix::hash::Kind {
        self.object_hash
    }

    /// Every git command run through this repo.
    pub fn command_log(&self) -> &CommandLog {
        &self.log
    }

    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    pub fn name(&self) -> String {
        self.workdir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.workdir.display().to_string())
    }

    /// Extra environment for all git calls (askpass setup).
    pub fn set_env(&mut self, env: Vec<(String, String)>) {
        self.git.set_env(env);
    }

    pub fn git(&self) -> &Git {
        &self.git
    }

    pub(crate) fn commit_cache(&self) -> &crate::commit_cache::SharedCommitCache {
        &self.commits
    }

    /// Forgets every loaded commit (their headers show the names of an old mailmap).
    pub(crate) fn clear_commit_cache(&self) {
        if let Ok(mut cache) = self.commits.lock() {
            *cache = Default::default();
        }
    }

    pub(crate) fn mailmap_shared(&self) -> &std::sync::Arc<crate::mailmap::Shared> {
        &self.statics.mailmap
    }

    pub(crate) fn statics_worktrees(&self) -> &StampCache<Vec<crate::worktree::Worktree>> {
        &self.statics.worktrees
    }

    pub(crate) fn statics_attribute_files(&self) -> &StampCache<Vec<String>> {
        &self.statics.attribute_files
    }

    /// The file system probe and the cached report of [`crate::fs_paths`].
    #[allow(clippy::type_complexity)]
    pub(crate) fn statics_fs_paths(
        &self,
    ) -> (
        &std::sync::OnceLock<(Option<crate::fs_paths::FsProbe>, crate::fs_paths::Os)>,
        &StampCache<Arc<crate::fs_paths::PathReport>>,
    ) {
        (&self.statics.fs_probe, &self.statics.fs_paths)
    }

    /// The config files (the repository's and the user's) cached results depend on.
    pub(crate) fn config_files(&self) -> &[PathBuf] {
        &self.static_files().0
    }

    pub(crate) fn statics_recent_checkouts(&self) -> &StampCache<Vec<String>> {
        &self.statics.recent_checkouts
    }

    pub(crate) fn statics_subtrees(&self) -> &std::sync::Mutex<Vec<crate::subtree::detect::Scan>> {
        &self.statics.subtrees
    }

    pub(crate) fn compare_cache(&self) -> &crate::compare::SharedCompareCache {
        &self.statics.compares
    }

    /// A gix handle on the repository. In a reftable repository its refs are a snapshot
    /// gix can read, and its `git_dir()` / `common_dir()` name that snapshot
    /// ([`crate::reftable`]): use [`Self::git_dir`] / [`Self::common_dir`].
    pub(crate) fn gix(&self) -> Result<gix::Repository> {
        let mut repo = self.gix_plain()?;
        if crate::reftable::in_use(&repo) {
            crate::reftable::attach(&mut repo, &self.git)?;
        }
        Ok(repo)
    }

    /// [`Self::gix`] without the ref snapshot: refs unreadable in a reftable repository.
    pub(crate) fn gix_plain(&self) -> Result<gix::Repository> {
        let opts = gix::open::Options::default().permissions(gix_permissions());
        let mut repo = gix::open_opts(&self.workdir, opts).map_err(gx)?;
        repo.object_cache_size_if_unset(64 * 1024 * 1024);
        Ok(repo)
    }

    /// Whether the repository keeps its refs in a reftable ([`crate::reftable`]): gix
    /// can't read its reflogs. (A stat first: only such a repository has `reftable/`.)
    pub fn uses_reftable(&self) -> bool {
        self.common_dir().join("reftable").is_dir()
            && self.gix_plain().is_ok_and(|r| crate::reftable::in_use(&r))
    }

    /// Whether pseudo ref `name` (`CHERRY_PICK_HEAD`, `REVERT_HEAD`, `REBASE_HEAD`, …)
    /// exists: a file in the git dir, or a ref in the reftable of a reftable repository —
    /// only `MERGE_HEAD` and `FETCH_HEAD` stay files there.
    pub fn pseudo_ref_exists(&self, name: &str) -> bool {
        let Some(dir) = self.git_dir() else {
            return false;
        };
        dir.join(name).exists()
            || (self.uses_reftable()
                && self
                    .gix()
                    .is_ok_and(|r| r.try_find_reference(name).ok().flatten().is_some()))
    }

    // ---------------------------------------------------------------- reads (gix)

    pub fn head(&self) -> Result<HeadInfo> {
        let repo = self.gix()?;
        let branch = repo
            .head_name()
            .map_err(gx)?
            .map(|n| n.shorten().to_string());
        let id = repo.head_id().ok().map(|id| id.detach());
        Ok(HeadInfo { branch, id })
    }

    pub fn refs(&self) -> Result<Vec<RefInfo>> {
        let repo = self.gix()?;
        let platform = repo.references().map_err(gx)?;
        let mut out = Vec::new();
        for r in platform.all().map_err(gx)? {
            let Ok(mut r) = r else { continue };
            let full = r.name().as_bstr().to_string();
            let (kind, short) = if let Some(s) = full.strip_prefix("refs/heads/") {
                (RefKind::LocalBranch, s.to_string())
            } else if let Some(s) = full.strip_prefix("refs/remotes/") {
                if s.ends_with("/HEAD") {
                    continue;
                }
                (RefKind::RemoteBranch, s.to_string())
            } else if let Some(s) = full.strip_prefix("refs/tags/") {
                (RefKind::Tag, s.to_string())
            } else {
                (RefKind::Other, full.clone())
            };
            let Ok(id) = r.peel_to_id() else { continue };
            out.push(RefInfo {
                full_name: full,
                short_name: short,
                kind,
                target: id.detach(),
            });
        }
        out.sort_by(|a, b| (a.kind, &a.short_name).cmp(&(b.kind, &b.short_name)));
        Ok(out)
    }

    /// Loads the structure of all commits reachable from refs and HEAD, ordered and laid
    /// out; subjects/authors are read lazily ([`History::meta`]).
    pub fn history(&self, order: LogOrder) -> Result<History> {
        self.load_history(order, None)
    }

    /// Only the newest `limit` commits (by commit time), for a quick first screen while
    /// [`Repo::history`] runs; [`History::partial`] is set.
    pub fn history_newest(&self, order: LogOrder, limit: usize) -> Result<History> {
        self.load_history(order, Some(limit))
    }

    /// The history after refs may have moved, given that `prev` is shown: `None`
    /// when `prev` still is it — no ref, HEAD or stash moved (the usual full refresh after
    /// an operation that didn't commit); else a new one that reuses `prev`'s rows when the
    /// loaded commits stay (new branch / tag, checkout: [`crate::HistoryLoad::SameCommits`])
    /// or new commits only came on top (a commit, a fast-forward:
    /// [`crate::HistoryLoad::Prepended`]); otherwise loaded in full like [`Repo::history`].
    pub fn history_update(&self, prev: &History, order: LogOrder) -> Result<Option<History>> {
        let (repo, input) = self.history_input(order, None)?;
        crate::history::update(repo, prev, input)
    }

    fn load_history(&self, order: LogOrder, limit: Option<usize>) -> Result<History> {
        let (repo, input) = self.history_input(order, limit)?;
        crate::history::load(repo, input)
    }

    fn history_input(
        &self,
        order: LogOrder,
        limit: Option<usize>,
    ) -> Result<(gix::Repository, crate::history::LoadInput)> {
        let repo = self.gix()?;
        // Read once if no refresh did yet (the refresh reads it, `Repo::snapshot`).
        self.mailmap();
        let input = crate::history::LoadInput {
            mailmap: self.mailmap_shared().clone(),
            refs: self.refs()?,
            head: repo.head_id().ok().map(|i| i.detach()),
            stashes: if limit.is_some() {
                Vec::new()
            } else {
                self.stash_commits().unwrap_or_default()
            },
            merge_heads: self
                .git_dir()
                .map(|d| crate::history::read_merge_heads(&d))
                .unwrap_or_default(),
            order,
            limit,
        };
        Ok((repo, input))
    }

    /// Writes git's commit-graph file, which makes loading the history much faster.
    pub fn write_commit_graph(&self) -> Result<String> {
        // Changed-path Bloom filters: path-limited walks (path search, file history) skip
        // the tree diff of most commits. Git before 2.27 doesn't know the flag.
        let args = ["commit-graph", "write", "--reachable", "--changed-paths"];
        let out = match self.git.run(&args) {
            Err(crate::git_cli::GitError::Failed { code: 129, .. }) => self.git.run(&args[..3])?,
            out => out?,
        };
        Ok(out.stderr)
    }

    pub fn commit_details(&self, id: ObjectId) -> Result<CommitDetails> {
        let repo = self.gix()?;
        let commit = repo.find_commit(id).map_err(gx)?;
        let d = commit.decode().map_err(gx)?;
        let a = d.author().map_err(gx)?;
        let c = d.committer().map_err(gx)?;
        let enc = d.encoding.map(|e| e.as_ref());
        let text = |b: &gix::bstr::BStr| crate::history::decode_text(b, enc);
        let mailmap = self.mailmap();
        let author = mailmap.map(&text(a.name), &text(a.email));
        let committer = mailmap.map(&text(c.name), &text(c.email));
        Ok(CommitDetails {
            id,
            parents: d.parents().collect(),
            author: author.name,
            author_email: author.email,
            author_time: a.time().map(|t| t.seconds).unwrap_or(0),
            committer: committer.name,
            committer_email: committer.email,
            commit_time: c.time().map(|t| t.seconds).unwrap_or(0),
            message: text(d.message),
            raw_author: author.raw,
            raw_committer: committer.raw,
        })
    }

    /// Diff of a commit against its first parent (root commits against the empty tree).
    pub fn commit_diff(&self, id: ObjectId) -> Result<Vec<FileDiff>> {
        self.commit_diff_with(id, &DiffOptions::default())
    }

    pub fn commit_diff_with(&self, id: ObjectId, opts: &DiffOptions) -> Result<Vec<FileDiff>> {
        // Never an empty diff for a commit git didn't report: that would be shown (and
        // cached) as a commit without changes.
        let mut diffs = self.commit_diffs_with(&[id], opts)?;
        diffs
            .pop()
            .map(|(_, files)| files)
            .ok_or_else(|| anyhow::anyhow!("git show reported nothing for commit {id}"))
    }

    /// Diffs of several commits in one `git show` (a process costs ~5–10 ms; prefetching
    /// the neighbours of the selection asked for up to four), in the order given. Size
    /// guard ([`crate::commit_files`]): a commit with huge files gets a `git show`
    /// of its own that leaves them out, and git's output is read up to
    /// [`crate::commit_files::OUTPUT_CAP`] — files not loaded are placeholders
    /// ([`FileDiff::too_large`]); a batch cut there returns the commits it read.
    pub fn commit_diffs_with(
        &self,
        ids: &[ObjectId],
        opts: &DiffOptions,
    ) -> Result<Vec<(ObjectId, Vec<FileDiff>)>> {
        use crate::commit_files::{changed_files, exclusions, with_placeholders};
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // The changed files of each commit, in-process (a broken object: no guard).
        let repo = self.gix().ok();
        let changed: Vec<Vec<crate::commit_files::Changed>> = ids
            .iter()
            .map(|&id| {
                repo.as_ref()
                    .and_then(|r| changed_files(r, id).ok())
                    .unwrap_or_default()
            })
            .collect();
        // Names that are not UTF-8: their bytes for the pathspecs below and whatever acts
        // on the shown files later.
        for c in &changed {
            self.learn_changed(c);
        }
        let mut loaded: HashMap<ObjectId, (Vec<FileDiff>, bool)> = HashMap::new();
        let plain: Vec<ObjectId> = ids
            .iter()
            .zip(&changed)
            .filter(|(_, c)| !c.iter().any(|f| f.too_large()))
            .map(|(id, _)| *id)
            .collect();
        if !plain.is_empty() {
            loaded.extend(self.show_patches(&plain, opts, &[])?);
        }
        for (&id, c) in ids.iter().zip(&changed) {
            if plain.contains(&id) {
                continue;
            }
            match exclusions(c) {
                Some(specs) => {
                    loaded.extend(self.show_patches(&[id], opts, &specs)?);
                    // git shows nothing of a commit whose files are all left out.
                    loaded.entry(id).or_insert((Vec::new(), true));
                }
                // More huge files than fit on a command line: the file list only.
                None => {
                    loaded.insert(id, (Vec::new(), true));
                }
            }
        }
        Ok(ids
            .iter()
            .zip(&changed)
            .filter_map(|(id, c)| {
                let (files, guarded) = loaded.remove(id)?;
                self.learn_names(&files);
                if !guarded {
                    return Some((*id, files));
                }
                let mut files = with_placeholders(files, c);
                self.mark_binary_placeholders(&mut files);
                Some((*id, files))
            })
            .collect())
    }

    /// `git show -p` of `ids` (with `pathspec`), read up to the output cap: per commit its
    /// files, and whether some may be missing (left out by `pathspec`, or the output was
    /// cut — then its last file, maybe incomplete, is dropped and later commits are
    /// missing).
    fn show_patches(
        &self,
        ids: &[ObjectId],
        opts: &DiffOptions,
        pathspec: &[String],
    ) -> Result<crate::commit_files::ShowDiffs> {
        let hexes: Vec<String> = ids.iter().map(ToString::to_string).collect();
        // Each commit starts with a marker line; diff lines never start with \x01.
        let mut args = vec![
            "show",
            "--format=%x01%H",
            "--no-ext-diff",
            "-M",
            "--diff-merges=first-parent",
            "-p",
            // The parser needs `Subproject commit` lines, whatever `diff.submodule` says.
            "--submodule=short",
        ];
        let extra = opts.args(0);
        args.extend(extra.iter().map(String::as_str));
        args.extend(hexes.iter().map(String::as_str));
        if !pathspec.is_empty() {
            args.extend(["--", "."]);
            args.extend(pathspec.iter().map(String::as_str));
        }
        let mut raw = Vec::new();
        let complete = self.git.run_cancellable(
            &args,
            &std::sync::atomic::AtomicBool::new(false),
            &mut |chunk| {
                raw.extend_from_slice(chunk);
                raw.len() < crate::commit_files::OUTPUT_CAP
            },
        )?;
        let mut diffs = crate::commit_files::split_show(&raw, complete, !pathspec.is_empty());
        for (_, (files, _)) in &mut diffs {
            crate::submodule::fill_logs(&self.workdir, files);
            self.lfs_annotate(files, opts.context_lines, false);
        }
        Ok(diffs)
    }

    /// Changes stored in `stash@{n}` (tracked + untracked) against its base commit. Size
    /// guard as for commits ([`Self::stash_diff_guarded`]).
    pub fn stash_diff(&self, n: usize, opts: &DiffOptions) -> Result<Vec<FileDiff>> {
        if let Some(files) = self.stash_diff_guarded(n, opts)? {
            return Ok(files);
        }
        let name = format!("stash@{{{n}}}");
        let mut args = vec![
            "stash",
            "show",
            "-p",
            "--include-untracked",
            "--no-ext-diff",
            "--submodule=short",
        ];
        let extra = opts.args(0);
        // `stash show` garbles `--src-prefix` / `--dst-prefix` (git 2.53: `a/` came out as
        // `a`, the pair as `butes…`); its prefixes are pinned by `-c diff.noprefix=false`
        // etc. (`git_cli::PINNED_READ_CONFIG`) instead.
        args.extend(
            extra
                .iter()
                .map(String::as_str)
                .filter(|a| !a.starts_with("--src-prefix") && !a.starts_with("--dst-prefix")),
        );
        args.push(&name);
        let out = self.git.run(&args)?;
        let mut files = parse_unified_bytes(&out.stdout);
        self.learn_names(&files);
        crate::submodule::fill_logs(&self.workdir, &mut files);
        self.lfs_annotate(&mut files, opts.context_lines, false);
        Ok(files)
    }

    /// `(stash commit, parents)` for every stash entry, newest first.
    fn stash_commits(&self) -> Result<Vec<(ObjectId, Vec<ObjectId>)>> {
        Ok(self
            .stash_list()?
            .into_iter()
            .map(|s| (s.id, s.parents))
            .collect())
    }

    /// Every stash entry, newest first; one `git stash list` per change of the stash
    /// reflog (a full refresh asked twice every time).
    pub(crate) fn stash_list(&self) -> Result<Vec<StashEntry>> {
        let files = &self.static_files().1;
        self.statics.stashes.get(files, || {
            let out = self
                .git
                .run(&["stash", "list", "--format=%H %P%x00%gd%x00%gs"])?
                .stdout_str();
            Ok(out
                .lines()
                .enumerate()
                .filter_map(|(index, l)| {
                    let mut parts = l.splitn(3, '\0');
                    let mut ids = parts
                        .next()?
                        .split_whitespace()
                        .filter_map(|h| ObjectId::from_hex(h.as_bytes()).ok());
                    let id = ids.next()?;
                    let parents = ids.collect();
                    let name = parts.next()?.to_string();
                    let message = parts.next()?.to_string();
                    Some(StashEntry {
                        info: crate::ops::StashInfo {
                            name,
                            index,
                            message,
                            id,
                        },
                        id,
                        parents,
                    })
                })
                .collect())
        })
    }

    /// `git remote -v`, read again only when a config file changed.
    pub(crate) fn cached_remotes(
        &self,
        read: impl FnOnce() -> Result<Vec<crate::ops::RemoteInfo>>,
    ) -> Result<Vec<crate::ops::RemoteInfo>> {
        self.statics.remotes.get(&self.static_files().0, read)
    }

    /// The files [`Statics`] depend on: the repository's and the user's config files
    /// (remotes; url rewrites), the stash ref and its reflog. Config pulled in by
    /// `include.path` isn't watched.
    fn static_files(&self) -> &(Vec<PathBuf>, Vec<PathBuf>) {
        self.statics.files.get_or_init(|| {
            let git_dir = self.git_dir().unwrap_or_else(|| self.workdir.join(".git"));
            let common = self.common_dir();
            let mut config = vec![common.join("config"), git_dir.join("config.worktree")];
            config.extend(crate::stamp_cache::global_config_files());
            // A reftable repository (`extensions.refStorage=reftable`) has neither file:
            // its table list changes with every ref update, the stash's too.
            let stash = vec![
                common.join("refs").join("stash"),
                common.join("logs").join("refs").join("stash"),
                common.join("reftable").join("tables.list"),
            ];
            (config, stash)
        })
    }

    // ---------------------------------------------------------------- working dir

    pub fn status(&self) -> Result<Status> {
        self.status_of(&[])
    }

    pub fn working_state(&self) -> Result<WorkingState> {
        self.working_state_with(&DiffOptions::default())
    }

    pub fn working_state_with(&self, opts: &DiffOptions) -> Result<WorkingState> {
        self.read_working(opts, None)
    }

    /// The working state after an operation that only touched `paths` (stage, unstage,
    /// discard) or an outside change the file watcher saw there: status and diffs are
    /// re-read for those paths only — in parallel, ~10 ms each instead of a
    /// whole-repository `git status` — and every other file is taken from `prev`. A
    /// directory stands for everything below it (a new, removed or moved-away one). Falls
    /// back to a full read when a rename is involved (its two paths only show up
    /// together) or for very many paths.
    pub fn working_state_after(
        &self,
        opts: &DiffOptions,
        prev: &WorkingState,
        paths: &[String],
    ) -> Result<WorkingState> {
        self.working_after_noting(opts, prev, paths, &mut false)
    }

    /// [`Self::working_state_after`]; `whole` set when it read the whole working state.
    fn working_after_noting(
        &self,
        opts: &DiffOptions,
        prev: &WorkingState,
        paths: &[String],
        whole: &mut bool,
    ) -> Result<WorkingState> {
        let set: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let touched = Touched(&set);
        let renamed = |e: &StatusEntry| {
            e.orig_path.as_deref().is_some_and(|o| touched.contains(o))
                || (e.orig_path.is_some() && touched.contains(e.path.as_str()))
        };
        if paths.len() > PATHSPEC_LIMIT || prev.status.entries.iter().any(renamed) {
            *whole = true;
            return self.read_working(opts, None);
        }
        let part = self.read_working(opts, Some(paths))?;
        if part.status.entries.iter().any(|e| e.orig_path.is_some())
            || folds_untracked(&part.status, &prev.status, paths)
        {
            *whole = true;
            return self.read_working(opts, None);
        }
        let keep = |f: &WorkFile| !touched.contains(f.path());
        let merge = |old: &[WorkFile], new: Vec<WorkFile>| {
            let mut v: Vec<WorkFile> = old.iter().filter(|f| keep(f)).cloned().collect();
            v.extend(new);
            v.sort_by(|a, b| entry_order(&a.entry).cmp(&entry_order(&b.entry)));
            v
        };
        // The index paths' file-system check (`fs_paths`) is kept from `prev` — unless the
        // index gained or lost a path `prev` didn't list at all (a staged restore brings a
        // file back or drops a clean one; a stage acts on listed paths only), or a touched
        // path had an issue: then it is read again (in-process, cached per index).
        let fs_paths = {
            let listed: HashSet<&str> = prev.status.entries.iter().map(|e| e.path.as_str()).collect();
            let new_path = part
                .status
                .entries
                .iter()
                .any(|e| matches!(e.index, Some('A' | 'D')) && !listed.contains(e.path.as_str()));
            let had_issue = prev.fs_paths.issues.iter().any(|i| touched.contains(&i.path));
            if new_path || had_issue { self.fs_paths() } else { prev.fs_paths.clone() }
        };
        let mut entries: Vec<StatusEntry> = prev
            .status
            .entries
            .iter()
            .filter(|e| !touched.contains(e.path.as_str()))
            .cloned()
            .collect();
        entries.extend(part.status.entries);
        entries.sort_by(|a, b| entry_order(a).cmp(&entry_order(b)));
        Ok(WorkingState {
            status: Status {
                branch: part.status.branch,
                entries,
                untracked_files: part.status.untracked_files,
            },
            conflicted: merge(&prev.conflicted, part.conflicted),
            unstaged: merge(&prev.unstaged, part.unstaged),
            staged: merge(&prev.staged, part.staged),
            fs_paths,
            nested_repos: {
                let mut v: Vec<String> =
                    prev.nested_repos.iter().filter(|p| !touched.contains(p.as_str())).cloned().collect();
                v.extend(part.nested_repos);
                v.sort();
                v.dedup();
                v
            },
        })
    }

    /// [`Self::working_state_after`] for the file watcher's filter
    /// ([`crate::watch::WatchFilter::reread`]): also re-reads the folders of `paths` that
    /// are gone now (an operation deleted the last files in them; the watcher reports
    /// the folders too, after the files), and says what it read — those paths, or the
    /// whole working state where it fell back to that.
    pub fn working_state_reread(
        &self,
        opts: &DiffOptions,
        prev: &WorkingState,
        paths: &[String],
    ) -> Result<(WorkingState, ReadScope)> {
        let mut all: Vec<String> = paths.to_vec();
        let mut seen: HashSet<String> = paths.iter().map(|p| p.trim_end_matches('/').to_string()).collect();
        for p in paths {
            let mut rel = p.trim_end_matches('/');
            while let Some((dir, _)) = rel.rsplit_once('/') {
                if seen.contains(dir)
                    || crate::paths::join_repo_path(&self.workdir, dir).symlink_metadata().is_ok()
                {
                    break;
                }
                seen.insert(dir.to_string());
                all.push(dir.to_string());
                rel = dir;
            }
        }
        let mut whole = false;
        let working = self.working_after_noting(opts, prev, &all, &mut whole)?;
        let scope = if whole { ReadScope::Whole } else { ReadScope::Paths(all) };
        Ok((working, scope))
    }

    /// Status + diffs (all of them, or limited to `paths`), the git calls in parallel.
    fn read_working(&self, opts: &DiffOptions, paths: Option<&[String]>) -> Result<WorkingState> {
        let pathspec: Vec<String> = paths
            .map(|ps| ps.iter().map(|p| format!(":(literal){p}")).collect())
            .unwrap_or_default();
        // `skip`: paths left out (unreadable files, see below).
        let diff_args = |opts: &DiffOptions, cached: bool, skip: &[String]| -> Vec<String> {
            let mut a: Vec<String> = ["diff", "--no-ext-diff", "--no-renames", "--submodule=short"]
                .map(String::from)
                .to_vec();
            a.extend(opts.args(1));
            if cached {
                a.push("--cached".into());
            }
            if paths.is_some() || !skip.is_empty() {
                a.push("--".into());
                a.extend(pathspec.iter().cloned());
                a.extend(skip.iter().map(|p| format!(":(exclude,literal){p}")));
            }
            a
        };
        // LFS pointer changes get their sizes / content diff (the new side of an unstaged
        // diff is the working tree).
        let diff = |args: Vec<String>| -> Result<Vec<FileDiff>> {
            let cached = args.iter().any(|a| a == "--cached");
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let mut files = parse_unified_bytes(&self.git.run(&args)?.stdout);
            self.lfs_annotate(&mut files, opts.context_lines, !cached);
            Ok(files)
        };
        // With `-w` the shown diffs cannot be applied; keep the exact ones for staging.
        let exact = DiffOptions {
            ignore_whitespace: false,
            ..*opts
        };
        // The shown diffs get their intra-line ranges here, off the UI thread.
        // Submodule pointer changes get their commit lists (in-process, only if there are any).
        let shown = |cached, skip: &[String]| {
            diff(diff_args(opts, cached, skip)).map(|mut f| {
                crate::submodule::fill_logs(&self.workdir, &mut f);
                crate::intraline::warm(&f, opts.ignore_whitespace);
                f
            })
        };
        let (status, mut unstaged_diff, staged_diff, mut exact_diffs, fs_paths) = std::thread::scope(|s| {
            let unstaged = s.spawn(|| shown(false, &[]));
            let staged = s.spawn(|| shown(true, &[]));
            let exact = opts.ignore_whitespace.then(|| {
                (
                    s.spawn(|| diff(diff_args(&exact, false, &[]))),
                    s.spawn(|| diff(diff_args(&exact, true, &[]))),
                )
            });
            // In-process (the index), cached while it is unchanged.
            let fs_paths = paths.is_none().then(|| s.spawn(|| self.fs_paths()));
            let status = self.status_of(&pathspec);
            let join = |h| joined(h).and_then(|r| r);
            let exact = exact.map(|(u, c)| (join(u), join(c)));
            let fs_paths = fs_paths.and_then(|h| joined(h).ok()).unwrap_or_default();
            (status, join(unstaged), join(staged), exact, fs_paths)
        });
        let status = status?;
        // A modified tracked file that cannot be read (`chmod 000`, another user's file)
        // makes `git diff` die ("cannot hash"): diff the rest again without it; it is
        // listed without a diff.
        if unstaged_diff.is_err() || exact_diffs.as_ref().is_some_and(|(u, _)| u.is_err()) {
            let skip: Vec<String> = status
                .entries
                .iter()
                .filter(|e| !e.untracked && !e.conflicted && e.worktree.is_some_and(|c| c != 'D'))
                .filter(|e| unreadable(&self.fs_path(&e.path)))
                .map(|e| e.path.clone())
                .collect();
            if !skip.is_empty() {
                unstaged_diff = shown(false, &skip);
                if let Some((u, _)) = exact_diffs.as_mut() {
                    *u = diff(diff_args(&exact, false, &skip));
                }
            }
        }

        // A type change (file ↔ symlink) is a deletion and an addition of the same path:
        // the addition is kept and learns the deleted side's mode (`FileDiff::link_change`).
        let by_path = |diffs: Vec<FileDiff>| -> HashMap<String, FileDiff> {
            let mut map: HashMap<String, FileDiff> = HashMap::with_capacity(diffs.len());
            for mut d in diffs {
                if let Some(gone) = map.get(d.path()).filter(|g| g.change == FileChange::Deleted)
                    && d.change == FileChange::Added
                    && let Some(mode) = gone.header.iter().find(|h| h.starts_with("deleted file mode "))
                {
                    d.header.push(mode.clone());
                }
                map.insert(d.path().to_string(), d);
            }
            map
        };
        let mut unstaged_map = by_path(unstaged_diff?);
        let mut staged_map = by_path(staged_diff?);
        let (mut real_unstaged, mut real_staged) = match exact_diffs {
            Some((u, c)) => (by_path(u?), by_path(c?)),
            None => (HashMap::new(), HashMap::new()),
        };

        let mut state = WorkingState::default();
        // Untracked files' diffs (the first ones), in one go: one `git check-attr` for all
        // whose text is not UTF-8.
        let untracked: Vec<&str> = status
            .entries
            .iter()
            .filter(|e| !e.conflicted && e.is_unstaged() && e.untracked)
            .take(UNTRACKED_PREVIEW_LIMIT)
            .map(|e| e.path.as_str())
            .collect();
        let mut previews: HashMap<&str, Option<FileDiff>> = untracked
            .iter()
            .copied()
            .zip(self.untracked_file_diffs(&untracked, false))
            .map(|(p, d)| (p, d.ok().flatten()))
            .collect();
        for e in &status.entries {
            if e.conflicted {
                state.conflicted.push(WorkFile {
                    entry: e.clone(),
                    diff: self.conflict_diff(&e.path, opts).ok().flatten(),
                    patch_diff: None,
                });
                continue;
            }
            if e.is_unstaged() {
                let diff = if e.untracked {
                    previews.remove(e.path.as_str()).flatten()
                } else {
                    unstaged_map.remove(&e.path).map(|d| type_change(d, e.worktree))
                };
                state.unstaged.push(WorkFile {
                    entry: e.clone(),
                    diff,
                    patch_diff: real_unstaged.remove(&e.path).map(|d| type_change(d, e.worktree)),
                });
            }
            if e.is_staged() {
                // With --no-renames a staged rename shows up as delete + add.
                let diff = staged_map.remove(&e.path).map(|d| type_change(d, e.index));
                state.staged.push(WorkFile {
                    entry: e.clone(),
                    diff,
                    patch_diff: real_staged.remove(&e.path).map(|d| type_change(d, e.index)),
                });
                if let Some(orig) = &e.orig_path
                    && let Some(d) = staged_map.remove(orig)
                {
                    let mut entry = e.clone();
                    entry.path = orig.clone();
                    entry.orig_path = None;
                    entry.index = Some('D');
                    state.staged.push(WorkFile {
                        entry,
                        diff: Some(d),
                        patch_diff: real_staged.remove(orig),
                    });
                }
            }
        }
        self.add_conflict_placeholders(&mut state.conflicted);
        // Untracked folders with a `.git`: one stat each (only folder entries).
        state.nested_repos = crate::discard::nested_repos(
            self,
            status.entries.iter().filter(|e| e.untracked && e.path.ends_with('/')),
        );
        state.nested_repos.sort();
        state.status = status;
        state.fs_paths = fs_paths;
        // Files under an LFS path that aren't pointer changes (untracked ones): whole file.
        self.lfs_mark_paths(&mut state);
        Ok(state)
    }

    /// `git status` of everything (`pathspec` empty) or of the given pathspecs, entries in
    /// [`entry_order`] (git's own: tracked by path, then untracked by path).
    fn status_of(&self, pathspec: &[String]) -> Result<Status> {
        let untracked = self.untracked_files();
        let mut args = crate::status::STATUS_ARGS.to_vec();
        args.extend(["--branch", untracked.arg()]);
        if !pathspec.is_empty() {
            args.push("--");
            args.extend(pathspec.iter().map(String::as_str));
        }
        let out = self.git.run(&args)?.stdout;
        // Names that are not UTF-8 get their bytes back wherever they go to git.
        self.git.raw_names().learn_status(&out);
        let mut status = parse_porcelain_v2(&out);
        status
            .entries
            .sort_by(|a, b| entry_order(a).cmp(&entry_order(b)));
        status.untracked_files = untracked;
        Ok(status)
    }

    /// How `git status` lists untracked files: the user's `status.showUntrackedFiles`,
    /// unset `all`. In-process (gix), cached while the config files are unchanged:
    /// no git process per refresh.
    pub fn untracked_files(&self) -> UntrackedFiles {
        self.statics
            .untracked_files
            .get(&self.static_files().0, || {
                let repo = self.gix()?;
                let value = repo.config_snapshot().string("status.showUntrackedFiles");
                Ok(UntrackedFiles::from_config(
                    value.map(|v| v.to_string()).as_deref(),
                ))
            })
            .unwrap_or_default()
    }

    /// Everything a refresh shows besides the history, the independent git calls in
    /// parallel (the slowest, `git status`, sets the pace).
    pub fn snapshot(&self, opts: &DiffOptions) -> Result<RepoSnapshot> {
        std::thread::scope(|s| {
            let remotes = s.spawn(|| self.remotes().unwrap_or_default());
            let stashes = s.spawn(|| self.stashes().unwrap_or_default());
            let state = s.spawn(|| self.state());
            // Without an upstream, what is not pushed is counted in-process (no git process).
            let tracking = s.spawn(|| {
                let tracking = self.tracking().unwrap_or_default();
                let unpushed = crate::tab_marks::unpushed(self, &tracking);
                (tracking, unpushed)
            });
            let identity = s.spawn(|| self.identity());
            // In-process: `.mailmap` (or its blob) and the config.
            let mailmap_changed = s.spawn(|| self.reload_mailmap());
            let worktrees = s.spawn(|| self.worktrees().unwrap_or_default());
            // In-process: index + the submodules' HEADs, only with `.gitmodules`.
            let submodules = self
                .has_gitmodules()
                .then(|| s.spawn(|| crate::submodule::list(&self.workdir)));
            let working = self.working_state_with(opts)?;
            let lfs = self.lfs_state_with(&crate::lfs::untracked_attributes(&working));
            let mut submodules = match submodules {
                Some(h) => joined(h)?,
                None => Vec::new(),
            };
            crate::submodule::apply_status(&mut submodules, &working.status);
            // Nested ones: a `git status` only in a dirty parent that has some.
            self.nested_submodule_status(&mut submodules);
            let conflict_sides = (!working.conflicted.is_empty()).then(|| self.conflict_sides());
            let state = joined(state)?;
            let (tracking, unpushed) = joined(tracking)?;
            // Two small files in the git dir, read whatever the state: `cherry-pick -n`
            // and `merge --squash` leave a message without any *_HEAD.
            let prepared_message = self.prepared_message();
            // In-process: the config and one small file.
            let commit_template = self.commit_template();
            let commit_encoding = self.commit_encoding_shown();
            Ok(RepoSnapshot {
                working,
                conflict_sides,
                mailmap_changed: joined(mailmap_changed)?,
                prepared_message,
                commit_template,
                commit_encoding,
                head: self.head()?,
                refs: self.refs()?,
                remotes: joined(remotes)?,
                stashes: joined(stashes)?,
                state,
                tracking,
                unpushed,
                identity: joined(identity)?,
                worktrees: joined(worktrees)?,
                submodules,
                lfs,
                recent_checkouts: self.recent_checkouts(),
            })
        })
    }

    /// Worktree vs HEAD of an unmerged file (`git diff` itself gives a combined diff).
    fn conflict_diff(&self, path: &str, opts: &DiffOptions) -> Result<Option<FileDiff>> {
        let mut args = vec!["diff", "--no-ext-diff", "--no-renames", "--submodule=short"];
        let extra = opts.args(1);
        args.extend(extra.iter().map(String::as_str));
        args.extend(["HEAD", "--", path]);
        Ok(parse_unified_bytes(&self.git.run(&args)?.stdout)
            .into_iter()
            .next())
    }

    /// Untracked files as added files — or, `deleted`, as removed (the working tree as
    /// the old side of a comparison), one result per path. Built in-process: one git process
    /// per untracked file made every refresh (and so every stage/unstage) take seconds
    /// with thousands of untracked files. Text that is not UTF-8 (and UTF-16 with a byte
    /// order mark) depends on the file's attributes — `working-tree-encoding` makes git
    /// convert it to UTF-8, which is what the index must get; `diff` shows UTF-16 as
    /// text — asked in one `git check-attr` for all of them; those with one go through
    /// git.
    pub(crate) fn untracked_file_diffs(
        &self,
        paths: &[&str],
        deleted: bool,
    ) -> Vec<Result<Option<FileDiff>>> {
        let mut out = Vec::with_capacity(paths.len());
        let mut ask = Vec::new();
        for (i, path) in paths.iter().enumerate() {
            out.push(match self.untracked_in_process(path, deleted) {
                Ok(InProcess::Done(d)) => Ok(d),
                Ok(InProcess::AskAttributes(d)) => {
                    ask.push(i);
                    Ok(d)
                }
                Ok(InProcess::Git) => self.untracked_by_git(path, deleted),
                Err(e) => Err(e),
            });
        }
        if !ask.is_empty() {
            let asked: Vec<&str> = ask.iter().map(|&i| paths[i]).collect();
            let with_attributes = self.encoding_attributes(&asked);
            for i in ask {
                if with_attributes.contains(paths[i]) {
                    out[i] = self.untracked_by_git(paths[i], deleted);
                }
            }
        }
        out
    }

    fn untracked_in_process(&self, path: &str, deleted: bool) -> Result<InProcess> {
        let full = self.fs_path(path);
        let meta = std::fs::symlink_metadata(&full)?;
        let link = meta.file_type().is_symlink();
        if !link && (!meta.is_file() || meta.len() > UNTRACKED_PREVIEW_MAX_BYTES) {
            return Ok(InProcess::Done(None));
        }
        // Not for CRLF text with `core.autocrlf` (Git for Windows' default): git stores it
        // with LF, and `diff --no-index` converts like `add` — otherwise the lines showed a
        // trailing CR and a partial stage put CRLF into the index.
        if needs_quoting(path) {
            return Ok(InProcess::Git);
        }
        // A symlink: what `git add` records — the link (mode 120000) with its target as
        // content, never what it points at (a folder, or nothing).
        if link {
            let target = link_target_bytes(&std::fs::read_link(&full)?);
            let bytes = file_diff_bytes_mode(path, &target, "120000", deleted, self.object_hash);
            return Ok(InProcess::Done(parse_unified_bytes(&bytes).into_iter().next()));
        }
        let data = std::fs::read(&full)?;
        if data.windows(2).any(|w| w == b"\r\n") && self.autocrlf() {
            return Ok(InProcess::Git);
        }
        let bytes = file_diff_bytes(path, &data, is_executable(&meta), deleted, self.object_hash);
        let diff = parse_unified_bytes(&bytes).into_iter().next();
        let head = &data[..data.len().min(8000)];
        let utf16_bom = data.starts_with(&[0xFF, 0xFE]) || data.starts_with(&[0xFE, 0xFF]);
        Ok(if utf16_bom || (!head.contains(&0) && std::str::from_utf8(&data).is_err()) {
            InProcess::AskAttributes(diff)
        } else {
            InProcess::Done(diff)
        })
    }

    /// `git diff --no-index` of an untracked file (exit code 1 means "differences found").
    fn untracked_by_git(&self, path: &str, deleted: bool) -> Result<Option<FileDiff>> {
        let (a, b) = if deleted { (path, "/dev/null") } else { ("/dev/null", path) };
        let mut args = vec!["diff", "--no-ext-diff", "--no-index"];
        args.extend(PINNED_DIFF_ARGS);
        args.extend(["--", a, b]);
        let out = self.git.run_raw(&args, None)?;
        if out.code > 1 {
            return Err(anyhow!(out.stderr));
        }
        Ok(parse_unified_bytes(&out.stdout).into_iter().next())
    }

    /// Those of `paths` with a `working-tree-encoding` or `diff` attribute (set, unset or
    /// a value): git then diffs them differently from their raw bytes. One `git
    /// check-attr`; a failure counts as "none".
    fn encoding_attributes(&self, paths: &[&str]) -> HashSet<String> {
        let input = self.query_list(paths);
        let args = ["check-attr", "-z", "--stdin", "working-tree-encoding", "diff"];
        let Ok(out) = self.git.run_raw(&args, Some(&input)) else {
            return HashSet::new();
        };
        // `<path> NUL <attribute> NUL <info> NUL` per path and attribute.
        let fields: Vec<&[u8]> = out.stdout.split(|b| *b == 0).collect();
        fields
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|c| c[2] != b"unspecified")
            .map(|c| String::from_utf8_lossy(c[0]).into_owned())
            .collect()
    }

    /// `core.autocrlf` is `true` or `input`: git stores CRLF text files with LF. In-process
    /// (gix), cached while the config files are unchanged.
    fn autocrlf(&self) -> bool {
        self.statics
            .autocrlf
            .get(&self.static_files().0, || {
                let value = self.gix()?.config_snapshot().string("core.autocrlf");
                let value = value.map(|v| v.to_string().to_ascii_lowercase());
                Ok(matches!(value.as_deref(), Some("true" | "input" | "yes" | "on" | "1")))
            })
            .unwrap_or(false)
    }

    /// In-process (gix): a git call costs ~5–10 ms, and unstaging asks this every time.
    fn has_head(&self) -> bool {
        self.gix().is_ok_and(|r| r.head_id().is_ok())
    }

    /// The repository's git dir (`.git`, or the worktree's dir under it), in-process.
    pub fn git_dir(&self) -> Option<PathBuf> {
        self.git_dir
            .get_or_init(|| Some(crate::paths::canonical(self.gix_plain().ok()?.git_dir())))
            .clone()
    }

    /// The directory shared by all worktrees (refs, objects, config, `worktrees/`): the
    /// git dir itself in the main worktree, in-process.
    pub fn common_dir(&self) -> PathBuf {
        self.common_dir
            .get_or_init(|| match self.gix_plain() {
                Ok(r) => crate::paths::canonical(r.common_dir()),
                Err(_) => self.git_dir().unwrap_or_else(|| self.workdir.join(".git")),
            })
            .clone()
    }

    /// Size + mtime of the index file (see [`crate::watch::WatchFilter`]).
    pub fn index_stamp(&self) -> Option<crate::watch::IndexStamp> {
        let meta = std::fs::metadata(self.git_dir()?.join("index")).ok()?;
        Some((meta.len(), meta.modified().ok()?))
    }

    // ---------------------------------------------------------------- writes (CLI)

    /// git with every pathspec taken literally: a path is just that file, no glob (`[x]
    /// y.txt` must not also match `x y.txt`) and no magic (a file called `:x` is not the
    /// pathspec `:x`).
    pub(crate) fn git_literal(&self) -> Git {
        self.git.with_env(&[("GIT_LITERAL_PATHSPECS", "1")])
    }

    /// The bytes git must get for the shown path `path` (a name that is not UTF-8 shows
    /// with U+FFFD, [`crate::raw_names`]) — for pathspec lists on stdin; arguments get
    /// theirs from the runner. Refused in plain words when more than one name shows like
    /// it.
    pub fn path_bytes<'a>(&self, path: &'a str) -> Result<std::borrow::Cow<'a, [u8]>> {
        self.git.raw_names().bytes(path).map_err(|e| anyhow!(e))
    }

    /// `raw` — a path a tree, the index or git's output holds — as shown (U+FFFD where it
    /// is not UTF-8), learned so that acting on it reaches git by its bytes
    /// ([`crate::raw_names`]).
    pub fn show_path(&self, raw: &[u8]) -> String {
        self.git.raw_names().show(raw)
    }

    /// `git status --porcelain=v2 -z` output parsed, its names that are not UTF-8 learned
    /// ([`crate::raw_names`]).
    pub fn parse_status(&self, out: &[u8]) -> crate::status::Status {
        self.git.raw_names().learn_status(out);
        crate::status::parse_porcelain_v2(out)
    }

    /// Learns the names of `files` that don't read as themselves ([`FileDiff::raw_paths`]:
    /// a commit's, stash's or comparison's diff), so what acts on them — restore, open a
    /// version, the diff tool, path search — reaches git by their bytes.
    pub fn learn_names(&self, files: &[FileDiff]) {
        for r in files.iter().flat_map(|f| &f.raw_paths) {
            self.git.raw_names().learn(r);
        }
    }

    /// `<rev>:<path>` (`git cat-file`, `git show`): the path by its bytes. Refused in plain
    /// words when more than one name shows like it.
    pub fn rev_path(&self, rev: &str, path: &str) -> Result<Vec<u8>> {
        Ok([rev.as_bytes(), b":", &self.path_bytes(path)?].concat())
    }

    /// The entry of `tree` at the shown path `path` (`a/b`), looked up by its bytes.
    pub fn tree_entry<'r>(&self, tree: &gix::Tree<'r>, path: &str) -> Result<Option<gix::object::tree::Entry<'r>>> {
        let raw = self.path_bytes(path)?;
        let parts = raw.split(|b| *b == b'/').filter(|c| !c.is_empty());
        tree.lookup_entry(parts).map_err(gx)
    }

    /// `paths` NUL-separated for a read-only query on stdin (`git check-attr --stdin`),
    /// each in its bytes ([`Self::path_bytes`]) — a name more than one file shows as goes
    /// as shown (its attributes by pattern, never a refusal of the whole query).
    pub fn query_list<S: AsRef<str>>(&self, paths: &[S]) -> Vec<u8> {
        let mut list = Vec::new();
        for p in paths {
            let p = p.as_ref();
            list.extend_from_slice(&self.git.raw_names().bytes(p).unwrap_or(std::borrow::Cow::Borrowed(p.as_bytes())));
            list.push(0);
        }
        list
    }

    /// `paths` NUL-separated for `--pathspec-from-file=- --pathspec-file-nul`, each in its
    /// bytes ([`Self::path_bytes`]).
    pub fn pathspec_list<S: AsRef<str>>(&self, paths: &[S]) -> Result<Vec<u8>> {
        let mut list = Vec::new();
        for p in paths {
            list.extend_from_slice(&self.path_bytes(p.as_ref())?);
            list.push(0);
        }
        Ok(list)
    }

    /// Where the shown repository path `path` is on disk: a name that is not UTF-8 by its
    /// bytes (unix; [`crate::raw_names`]), every other one as
    /// [`crate::paths::join_repo_path`].
    pub fn fs_path(&self, path: &str) -> PathBuf {
        #[cfg(unix)]
        if let crate::raw_names::Resolved::Bytes(raw) = self.git.raw_names().resolve(path) {
            use std::os::unix::ffi::OsStrExt as _;
            let mut out = self.workdir.clone();
            out.extend(
                raw.split(|b| *b == b'/')
                    .filter(|c| !c.is_empty())
                    .map(std::ffi::OsStr::from_bytes),
            );
            return out;
        }
        crate::paths::join_repo_path(&self.workdir, path)
    }

    /// `patch` (built from `file`) with the file's names in its header put back into
    /// their bytes when they are not UTF-8. Refused ([`crate::patch::NotUtf8`]) when one
    /// can't be: then the patch would name another file.
    pub fn raw_patch_names(&self, file: &FileDiff, patch: Vec<u8>, mode: PatchMode) -> Result<Vec<u8>> {
        let names = self.raw_names_of(file, mode)?;
        if names.is_empty() {
            return Ok(patch);
        }
        Ok(crate::patch::with_raw_names(&patch, &names))
    }

    /// Whether hunks / lines of `file` can be applied with `mode`: its names are UTF-8, or
    /// their bytes are known ([`Self::raw_patch_names`]). In-process.
    pub fn check_names(&self, file: &FileDiff, mode: PatchMode) -> std::result::Result<(), crate::patch::NotUtf8> {
        self.raw_names_of(file, mode).map(|_| ())
    }

    /// The shown names of `file` that are not their own bytes, with their bytes.
    fn raw_names_of<'a>(
        &self,
        file: &'a FileDiff,
        mode: PatchMode,
    ) -> std::result::Result<Vec<(&'a str, Vec<u8>)>, crate::patch::NotUtf8> {
        use crate::raw_names::Resolved;
        let mut names: Vec<(&str, Vec<u8>)> = Vec::new();
        for path in [file.old_path.as_deref(), file.new_path.as_deref()].into_iter().flatten() {
            match self.git.raw_names().resolve(path) {
                Resolved::Plain => {}
                Resolved::Bytes(raw) => {
                    if raw != path.as_bytes() && !names.iter().any(|(p, _)| *p == path) {
                        names.push((path, raw));
                    }
                }
                Resolved::Ambiguous | Resolved::Unknown => {
                    return Err(crate::patch::NotUtf8 { path: path.to_string(), mode });
                }
            }
        }
        Ok(names)
    }

    pub fn stage_paths(&self, paths: &[&str]) -> Result<()> {
        let mut args = vec!["add", "-A", "--"];
        args.extend_from_slice(paths);
        self.git_literal().run(&args)?;
        Ok(())
    }

    /// [`Self::stage_paths`] for a list of any length (a group of the unstaged section):
    /// one `git add` per 200 paths, command lines are limited (Windows: 32k characters).
    pub fn stage_path_list(&self, paths: &[String]) -> Result<()> {
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        for chunk in paths.chunks(200) {
            self.stage_paths(chunk)?;
        }
        Ok(())
    }

    pub fn unstage_paths(&self, paths: &[&str]) -> Result<()> {
        let mut args = if self.has_head() {
            vec!["restore", "--staged", "--"]
        } else {
            vec!["rm", "--cached", "-r", "-q", "--"]
        };
        args.extend_from_slice(paths);
        self.git_literal().run(&args)?;
        Ok(())
    }

    /// [`Self::unstage_paths`] for a list of any length (marked files, a folder): one git
    /// call per 200 paths.
    pub fn unstage_path_list(&self, paths: &[String]) -> Result<()> {
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        for chunk in paths.chunks(200) {
            self.unstage_paths(chunk)?;
        }
        Ok(())
    }

    pub fn stage_all(&self) -> Result<()> {
        self.git.run(&["add", "-A"])?;
        Ok(())
    }

    /// Unstages everything and nothing else: a path-limited reset (`git reset -- :/`),
    /// which — unlike a plain `git reset` — keeps a merge / cherry-pick / revert in progress
    /// (`MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD` stay, the next commit still
    /// concludes it). Conflicted paths are left out: a reset would put HEAD's version in
    /// their place and so mark them resolved.
    pub fn unstage_all(&self) -> Result<()> {
        if !self.has_head() {
            self.git.run(&["rm", "--cached", "-r", "-q", "."])?;
            return Ok(());
        }
        let mut specs = b":/\0".to_vec();
        for path in self.unmerged_index_paths()? {
            specs.extend_from_slice(b":(top,exclude,literal)");
            specs.extend_from_slice(&path);
            specs.push(0);
        }
        self.git.run_stdin(
            &["reset", "-q", "--pathspec-from-file=-", "--pathspec-file-nul"],
            Some(&specs),
        )?;
        Ok(())
    }

    /// The conflicted paths of the index (in-process, no git), each once.
    pub(crate) fn unmerged_index_paths(&self) -> Result<Vec<Vec<u8>>> {
        let repo = self.gix()?;
        let index = repo.index_or_empty().map_err(gx)?;
        let mut paths: Vec<Vec<u8>> = Vec::new();
        for e in index.entries() {
            if e.stage_raw() == 0 {
                continue;
            }
            let path = e.path(&index).to_vec();
            if paths.last() != Some(&path) {
                paths.push(path);
            }
        }
        Ok(paths)
    }

    /// Applies the selected part of `file` (a diff produced by [`Repo::working_state`]),
    /// byte-exact in any encoding. A name that is not valid UTF-8 goes into the patch as
    /// its bytes; one whose bytes aren't known for sure is refused with
    /// [`crate::patch::NotUtf8`] ([`Self::raw_patch_names`]).
    pub fn apply_selection(&self, file: &FileDiff, sel: &Selection, mode: PatchMode) -> Result<()> {
        // A type change (file ↔ symlink) is two diffs in git's patch format and has no
        // line-level meaning: any selection is the whole file.
        if file.change == FileChange::TypeChanged && !sel.hunks.is_empty() {
            let path = file.path();
            return match mode {
                PatchMode::Stage => self.stage_paths(&[path]),
                PatchMode::Unstage => self.unstage_paths(&[path]),
                PatchMode::Discard => {
                    self.git_literal().run(&["restore", "--worktree", "--", path])?;
                    Ok(())
                }
            };
        }
        // Never a patch naming a lossily decoded file name.
        self.check_names(file, mode)?;
        // An LFS file's index entry is its pointer: never a partial patch.
        crate::lfs::check_partial(file, mode)?;
        let patch = build_patch(file, sel, mode).ok_or_else(|| anyhow!("nothing selected"))?;
        let patch = self.raw_patch_names(file, patch, mode)?;
        // A stale view: refused, nothing applied (`apply_check`).
        self.check_shown(file, mode)?;
        // `git apply` writes the file anew with the index's mode: a read-only file would
        // come back writable. Discarding lines is an edit of the file: it stays read-only.
        let full = crate::paths::join_repo_path(&self.workdir, file.path());
        let read_only = mode == PatchMode::Discard
            && std::fs::symlink_metadata(&full).is_ok_and(|m| m.is_file() && m.permissions().readonly());
        self.apply_patch_to(&patch, mode, Some(file.path()))?;
        if read_only
            && let Ok(m) = std::fs::symlink_metadata(&full)
            && m.is_file()
            && !m.permissions().readonly()
        {
            let mut perm = m.permissions();
            perm.set_readonly(true);
            std::fs::set_permissions(&full, perm)?;
        }
        Ok(())
    }

    pub fn apply_patch(&self, patch: &[u8], mode: PatchMode) -> Result<()> {
        self.apply_patch_to(patch, mode, None)
    }

    /// [`Self::apply_patch`]; a refusal says in plain words what could not be done to
    /// `path` (git's reason and the patch follow for the details,
    /// [`crate::apply_check::patch_failed`]).
    fn apply_patch_to(&self, patch: &[u8], mode: PatchMode, path: Option<&str>) -> Result<()> {
        let mut args = vec!["apply", "--recount", "--whitespace=nowarn"];
        match mode {
            PatchMode::Stage => args.push("--cached"),
            PatchMode::Unstage => args.extend(["--cached", "-R"]),
            PatchMode::Discard => args.push("-R"),
        }
        args.push("-");
        match self.git.run_stdin(&args, Some(patch)) {
            Ok(_) => Ok(()),
            Err(crate::git_cli::GitError::Failed { stderr, .. }) => {
                Err(crate::apply_check::patch_failed(path, mode, &stderr, patch))
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn commit(&self, message: &str, amend: bool) -> Result<String> {
        let kind = if amend {
            crate::ops::CommitKind::Amend
        } else {
            crate::ops::CommitKind::Staged
        };
        self.commit_as(message, kind)
    }

    /// Commits as `kind` says: the staged changes, an amend, everything after `add -A`
    /// (Stage All and Commit), or an empty commit. Without Sign Off; the commit
    /// template's checks and cleanup apply ([`Repo::commit_with`]).
    pub fn commit_as(&self, message: &str, kind: crate::ops::CommitKind) -> Result<String> {
        self.commit_with(message, kind, crate::commit_message::CommitOptions::default())
    }

    /// [`Repo::commit_as`] with the message cleaned up as `cleanup` says — `whitespace`
    /// unless it is the commit template being edited
    /// ([`crate::commit_message::CommitTemplate::cleanup_for`]), not git's default `strip`
    /// (or a configured `commit.cleanup`): the message is what the user typed, a line like
    /// `#123 fix` is not a comment.
    pub(crate) fn commit_cleaned(
        &self,
        message: &str,
        kind: crate::ops::CommitKind,
        cleanup: crate::commit_message::Cleanup,
        opts: crate::commit_message::CommitOptions,
    ) -> Result<String> {
        use crate::ops::CommitKind;
        // In `i18n.commitEncoding`; a name gitti can't write is refused before git runs.
        let encoding = self.commit_encoding();
        let encoded = encoding.encode(message)?;
        let cleanup = format!("--cleanup={}", cleanup.flag());
        let mut args = vec!["commit", cleanup.as_str(), "-F", "-"];
        if opts.sign_off {
            args.push("--signoff");
        }
        match kind {
            CommitKind::Staged => {}
            CommitKind::Amend => {
                if let Some(why) = crate::ops::amend_blocker(self.state()) {
                    anyhow::bail!(why);
                }
                args.push("--amend");
            }
            CommitKind::StageAll => self.stage_all()?,
            // The whole tree (`:/`), as `git commit -a`: untracked files stay out.
            CommitKind::StageTracked => {
                self.git.run(&["add", "-u", "--", ":/"])?;
            }
            CommitKind::Empty => args.push("--allow-empty"),
        }
        let out = self.git.run_stdin(&args, Some(&encoded.bytes))?;
        Ok(noted_first(out.stdout_str(), &encoding.written_note(&encoded)))
    }

    /// Message of HEAD (for amending).
    /// The full message of HEAD, in-process (it is read on the UI thread for amend).
    pub fn head_message(&self) -> Result<String> {
        let repo = self.gix()?;
        let commit = repo.head_commit().map_err(gx)?;
        Ok(crate::commit_encoding::message_of(&commit))
    }

    pub fn fetch(&self) -> Result<String> {
        let out = self.git.run(&["fetch", "--all", "--prune"])?;
        Ok(out.stderr)
    }

    pub fn push(&self) -> Result<String> {
        let out = self.git.run(&["push"])?;
        Ok(out.stderr)
    }
}

/// `out` with `note` as its first line (the status line shows an output's first line):
/// `out` as it is when `note` is empty.
pub(crate) fn noted_first(out: String, note: &str) -> String {
    if note.is_empty() {
        out
    } else if out.trim().is_empty() {
        note.to_string()
    } else {
        format!("{note}\n{out}")
    }
}

/// git diffs a type change (status `T`: file ↔ symlink) as a deletion plus an addition of
/// the same path; the addition (the new content) is kept, marked as a type change, which
/// [`Repo::apply_selection`] applies as a whole.
fn type_change(d: FileDiff, letter: Option<char>) -> FileDiff {
    if letter == Some('T') {
        FileDiff {
            change: FileChange::TypeChanged,
            ..d
        }
    } else {
        d
    }
}

/// A file that exists but cannot be opened for reading (not a symlink: git reads only
/// the link).
fn unreadable(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
        && std::fs::File::open(path)
            .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

/// Paths git would C-quote in diff headers (even with `core.quotepath=false`).
fn needs_quoting(path: &str) -> bool {
    path.chars().any(|c| c == '"' || c == '\\' || c.is_control())
}

#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_meta: &std::fs::Metadata) -> bool {
    false
}

/// How [`Repo::untracked_file_diffs`] got on with a file in-process.
enum InProcess {
    Done(Option<FileDiff>),
    /// This diff, unless the file has attributes that make git diff it otherwise.
    AskAttributes(Option<FileDiff>),
    /// Only git can tell (quoted names, CRLF with `core.autocrlf`).
    Git,
}

/// What `git diff --no-index -- /dev/null <path>` prints for an untracked file in a
/// repository of object format `hash` (lossily decoded: see [`file_diff_bytes`] for the
/// exact bytes).
pub fn new_file_diff_text(path: &str, data: &[u8], executable: bool, hash: gix::hash::Kind) -> String {
    file_diff_text(path, data, executable, false, hash)
}

/// [`new_file_diff_text`], or with `deleted` what `git diff --no-index -- <path>
/// /dev/null` prints.
pub fn file_diff_text(
    path: &str,
    data: &[u8],
    executable: bool,
    deleted: bool,
    hash: gix::hash::Kind,
) -> String {
    String::from_utf8_lossy(&file_diff_bytes(path, data, executable, deleted, hash)).into_owned()
}

/// [`file_diff_text`] as the exact bytes git prints (the file's lines in any encoding).
pub fn file_diff_bytes(
    path: &str,
    data: &[u8],
    executable: bool,
    deleted: bool,
    hash: gix::hash::Kind,
) -> Vec<u8> {
    let mode = if executable { "100755" } else { "100644" };
    file_diff_bytes_mode(path, data, mode, deleted, hash)
}

/// A symlink's target as git stores it: its bytes (unix), `/`-separated (Windows).
fn link_target_bytes(target: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt as _;
        target.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        target.to_string_lossy().replace('\\', "/").into_bytes()
    }
}

/// [`file_diff_bytes`] of an entry of mode `mode` (`100644`, `100755`, `120000`: a
/// symlink whose `data` is its target).
fn file_diff_bytes_mode(path: &str, data: &[u8], mode: &str, deleted: bool, hash: gix::hash::Kind) -> Vec<u8> {
    let blob = gix::objs::compute_hash(hash, gix::objs::Kind::Blob, data)
        .map(|id| id.to_hex_with_len(7).to_string())
        .unwrap_or_else(|_| "0000000".into());
    let mut out = if deleted {
        format!("diff --git a/{path} b/{path}\ndeleted file mode {mode}\nindex {blob}..0000000\n")
    } else {
        format!("diff --git a/{path} b/{path}\nnew file mode {mode}\nindex 0000000..{blob}\n")
    };
    if data.is_empty() {
        return out.into_bytes();
    }
    // git's binary heuristic: a NUL byte in the first 8000 bytes.
    if data[..data.len().min(8000)].contains(&0) {
        out.push_str(&if deleted {
            format!("Binary files a/{path} and /dev/null differ\n")
        } else {
            format!("Binary files /dev/null and b/{path} differ\n")
        });
        return out.into_bytes();
    }
    let lines: Vec<&[u8]> = data.split_inclusive(|b| *b == b'\n').collect();
    // Like GNU diff, git ends file names containing spaces with a tab.
    let tab = if path.contains(' ') { "\t" } else { "" };
    let n = if lines.len() == 1 { String::from("1") } else { format!("1,{}", lines.len()) };
    if deleted {
        out.push_str(&format!("--- a/{path}{tab}\n+++ /dev/null\n@@ -{n} +0,0 @@\n"));
    } else {
        out.push_str(&format!("--- /dev/null\n+++ b/{path}{tab}\n@@ -0,0 +{n} @@\n"));
    }
    let mut out = out.into_bytes();
    let sign = if deleted { b'-' } else { b'+' };
    for l in &lines {
        out.push(sign);
        out.extend_from_slice(l);
    }
    if !data.ends_with(b"\n") {
        out.extend_from_slice(b"\n\\ No newline at end of file\n");
    }
    out
}

#[cfg(test)]
mod context_limit_tests {
    use super::DiffOptions;

    /// Both apps step the shared `diff_context` through this one limit.
    #[gitti_test::test]
    fn context_steps_stay_within_the_limit() {
        assert_eq!(DiffOptions::step_context(3, 1), 4);
        assert_eq!(DiffOptions::step_context(0, -1), 0);
        assert_eq!(DiffOptions::step_context(DiffOptions::MAX_CONTEXT, 1), DiffOptions::MAX_CONTEXT);
        // A value stored by an older version (gitty allowed 50) steps from the limit.
        assert_eq!(DiffOptions::step_context(40, -1), DiffOptions::MAX_CONTEXT - 1);
        // And is shown with at most the limit.
        let o = DiffOptions {
            ignore_whitespace: false,
            context_lines: 40,
        };
        assert!(o.args(1).contains(&format!("-U{}", DiffOptions::MAX_CONTEXT)));
        let o = DiffOptions {
            ignore_whitespace: false,
            context_lines: 0,
        };
        assert!(o.args(1).contains(&"-U1".to_string()));
    }
}
