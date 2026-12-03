//! What a path opens when it is dropped onto gitti's window or Dock icon, given to "Open
//! With", or pasted into gitty (a terminal "drop" is pasted text): the repository it
//! belongs to, the way git itself finds it from there.
//!
//! - a file or folder in a work tree → that work tree's repository; a file also names
//!   itself (`file`), so the app can show its changes;
//! - in a linked worktree → that worktree (its own tab: its own checkout and changes);
//! - in a submodule → the submodule's repository, not the superproject: git run there
//!   works on the submodule, the file's changes can only be staged and committed there
//!   (the superproject sees one pointer line), and `gitti <path>` / Open Repository do the
//!   same. The label names the superproject, so the choice is visible;
//! - a `.git` folder or anything inside it → the repository it belongs to (also
//!   `.git/worktrees/<name>` → that worktree, `.git/modules/<name>` → that submodule);
//! - a bare repository → [`OpenTarget::Bare`] (the apps work on a work tree and say how
//!   to get one);
//! - no repository → [`OpenTarget::NoRepo`] with the folder (a file's own folder), where
//!   the apps offer to initialize one.
//!
//! Resolving reads files only (gix discovery) — no git process — so a drag hovering the
//! window can show it.

use std::path::{Component, Path, PathBuf};

use crate::paths::canonical;

/// What a dropped / pasted path opens ([`resolve`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenTarget {
    /// A repository's work tree (canonical); `file`: the dropped file's path in it
    /// (`/`-separated) when a file outside `.git` was dropped.
    Repo { root: PathBuf, kind: RepoKind, file: Option<String> },
    /// A bare repository (canonical git dir): git's data without a work tree.
    Bare { git_dir: PathBuf },
    /// In no repository: the folder (a dropped file's folder), canonical.
    NoRepo { folder: PathBuf },
    /// A repository was found but can't be read (a broken config, no permission).
    Unreadable { folder: PathBuf, error: String },
    /// The path does not exist (any more).
    Missing { path: PathBuf },
}

/// Which kind of work tree [`OpenTarget::Repo`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepoKind {
    /// A repository's main work tree (also an old-style submodule with its own `.git`
    /// folder).
    Main,
    /// A linked worktree (`git worktree add`); `main`: the main work tree, or the bare
    /// repository it belongs to (canonical).
    Worktree { main: PathBuf },
    /// A submodule (its git dir in the superproject's `.git/modules`); `superproject`:
    /// the work tree it is checked out in, when found.
    Submodule { superproject: Option<PathBuf> },
}

/// The last component of `p` (or all of it, for a root).
fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

/// `path` below `base` as git writes it (`/`-separated), if it is below it.
fn relative(path: &Path, base: &Path) -> Option<String> {
    let rel = path.strip_prefix(base).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Option<_>>()?;
    Some(parts.join("/"))
}

impl OpenTarget {
    /// The folder the apps open for it: the work tree, the bare repository, the folder.
    pub fn open_path(&self) -> &Path {
        match self {
            OpenTarget::Repo { root, .. } => root,
            OpenTarget::Bare { git_dir } => git_dir,
            OpenTarget::NoRepo { folder } | OpenTarget::Unreadable { folder, .. } => folder,
            OpenTarget::Missing { path } => path,
        }
    }

    /// Whether it is a work tree the apps can show.
    pub fn is_repo(&self) -> bool {
        matches!(self, OpenTarget::Repo { .. })
    }

    /// What it is, in a few words: "repository app", "worktree app-fix of app",
    /// "submodule libs/lib of app", "bare repository app.git", "folder docs (no
    /// repository)", …
    pub fn label(&self) -> String {
        match self {
            OpenTarget::Repo { root, kind, .. } => match kind {
                RepoKind::Main => format!("repository {}", name(root)),
                RepoKind::Worktree { main } => {
                    format!("worktree {} of {}", name(root), name(main))
                }
                RepoKind::Submodule { superproject: Some(sup) } => format!(
                    "submodule {} of {}",
                    relative(root, sup).unwrap_or_else(|| name(root)),
                    name(sup)
                ),
                RepoKind::Submodule { superproject: None } => format!("submodule {}", name(root)),
            },
            OpenTarget::Bare { git_dir } => format!("bare repository {}", name(git_dir)),
            OpenTarget::NoRepo { folder } => format!("folder {} (no repository)", name(folder)),
            OpenTarget::Unreadable { folder, .. } => {
                format!("folder {} (repository can't be read)", name(folder))
            }
            OpenTarget::Missing { path } => format!("{} (not found)", name(path)),
        }
    }

    /// What opening it leads to when it is no work tree, in plain words (`None` for a
    /// work tree). `app`: "gitti" / "gitty".
    pub fn note(&self, app: &str) -> Option<String> {
        match self {
            OpenTarget::Repo { .. } => None,
            OpenTarget::Bare { .. } => Some(format!(
                "A bare repository holds git's data but no files to work on; {app} opens a \
                 clone or a worktree of it."
            )),
            OpenTarget::NoRepo { folder } => Some(format!(
                "{} is in no git repository. Initialize one there to track its files.",
                folder.display()
            )),
            OpenTarget::Unreadable { error, .. } => Some(error.clone()),
            OpenTarget::Missing { path } => Some(format!("{} does not exist.", path.display())),
        }
    }
}

/// What `path` opens (see the module doc). Reads files only.
pub fn resolve(path: &Path) -> OpenTarget {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(_) => return OpenTarget::Missing { path: path.to_path_buf() },
    };
    // A file (also a symbolic link: git tracks the link itself) opens from its folder.
    let is_dir = meta.is_dir();
    let start = if is_dir {
        path.to_path_buf()
    } else {
        path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(path).to_path_buf()
    };
    let start = canonical(&start);
    if let Err(e) = gix::discover::upwards(&start) {
        use gix::discover::upwards::Error as E;
        return match e.downcast_any_ref::<E>() {
            Some(
                E::NoGitRepository { .. }
                | E::NoGitRepositoryWithinCeiling { .. }
                | E::NoGitRepositoryWithinFs { .. },
            ) => OpenTarget::NoRepo { folder: start },
            _ => OpenTarget::Unreadable { folder: start, error: e.to_string() },
        };
    }
    let repo = match crate::repo::discover(&start) {
        Ok(r) => r,
        Err(e) => return OpenTarget::Unreadable { folder: start, error: e.to_string() },
    };
    let Some(workdir) = repo.workdir() else {
        return OpenTarget::Bare { git_dir: canonical(repo.git_dir()) };
    };
    let root = canonical(workdir);
    let kind = match repo.kind() {
        gix::repository::Kind::LinkedWorkTree => {
            let common = canonical(repo.common_dir());
            let main = match common.file_name() {
                Some(n) if n == ".git" => common.parent().map(Path::to_path_buf).unwrap_or(common),
                _ => common,
            };
            RepoKind::Worktree { main }
        }
        gix::repository::Kind::Submodule => RepoKind::Submodule {
            superproject: root.parent().and_then(|p| {
                let (found, _) = gix::discover::upwards(p).ok()?;
                let (_, work) = found.into_repository_and_work_tree_directories();
                Some(canonical(&work?))
            }),
        },
        gix::repository::Kind::Common => RepoKind::Main,
    };
    let file = (!is_dir)
        .then(|| path.file_name().map(|n| start.join(n)))
        .flatten()
        .and_then(|p| relative(&p, &root))
        .filter(|rel| !rel.is_empty() && rel.split('/').next() != Some(".git"));
    OpenTarget::Repo { root, kind, file }
}

/// [`resolve`] for each path, each target once (in the order of the paths; the first
/// path into a repository names its `file`).
pub fn resolve_all<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<OpenTarget> {
    let mut out: Vec<OpenTarget> = Vec::new();
    for p in paths {
        let t = resolve(p);
        if !out.iter().any(|o| o.open_path() == t.open_path()) {
            out.push(t);
        }
    }
    out
}

/// A `file://` URL (the Dock / "Open With" hand them over; some terminals paste them) as
/// a path: percent-escapes decoded, only local ones (no host, or `localhost`).
pub fn path_from_file_url(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    let bytes = percent_decode(path)?;
    #[cfg(windows)]
    {
        let text = String::from_utf8(bytes).ok()?;
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            // A share: file://server/share/x → \\server\share\x.
            return Some(PathBuf::from(format!(r"\\{host}{}", text.replace('/', "\\"))));
        }
        // file:///C:/x → C:\x
        let text = text.strip_prefix('/').filter(|t| t.as_bytes().get(1) == Some(&b':')).unwrap_or(&text);
        Some(PathBuf::from(text.replace('/', "\\")))
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::ffi::OsStrExt as _;
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        Some(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes)))
    }
}

/// `%XX` escapes decoded (`None` for a broken one).
fn percent_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let hex = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    Some(out)
}

/// Splits pasted text into words the way terminals write dragged-in files: separated by
/// white space, `'…'` / `"…"` quoted, and — with `backslash_escapes` (unix shells; not on
/// Windows, where `\` separates folders) — `\ ` escaped. `None` for an unclosed quote.
pub fn split_pasted(text: &str, backslash_escapes: bool) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if backslash_escapes => {
                cur.push(chars.next()?);
                in_word = true;
            }
            '\'' => {
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => cur.push(c),
                    }
                }
                in_word = true;
            }
            '"' => {
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' if backslash_escapes => cur.push(chars.next()?),
                        c => cur.push(c),
                    }
                }
                in_word = true;
            }
            c if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    Some(words)
}

/// Longer pasted text is no list of dropped files.
const MAX_PASTE: usize = 64 * 1024;

/// The paths a terminal pasted for files dragged into it ([`split_pasted`], `file://`
/// URLs too) — only when the whole text is one or more absolute paths that exist; any
/// other text gives `None` (checked word by word: ordinary text stops at its first word).
pub fn pasted_paths(text: &str) -> Option<Vec<PathBuf>> {
    if text.len() > MAX_PASTE {
        return None;
    }
    let words = split_pasted(text, !cfg!(windows))?;
    if words.is_empty() {
        return None;
    }
    let mut paths = Vec::with_capacity(words.len());
    for w in words {
        let p = if w.starts_with("file://") {
            path_from_file_url(&w)?
        } else {
            PathBuf::from(w)
        };
        if !p.is_absolute() || std::fs::symlink_metadata(&p).is_err() {
            return None;
        }
        paths.push(p);
    }
    Some(paths)
}
