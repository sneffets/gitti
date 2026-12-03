//! What a dropped / pasted path opens (`gitti_core::open_target`): a file or folder of a
//! work tree, a linked worktree, a submodule, a `.git` folder, a bare repository, no
//! repository, several at once; and how terminals paste dragged-in files.
//!
//! One `git init` and two `git rev-parse` (checking the hand-made worktree and submodule
//! against git); the rest is laid out by hand.

use std::fs;
use std::path::{Path, PathBuf};

use gitti_core::open_target::{
    OpenTarget, RepoKind, path_from_file_url, pasted_paths, resolve, resolve_all, split_pasted,
};

use crate::fixture_kit::{init_files, sh, write_git_dir};

/// `<tmp>/app` (a repository with `src/main.rs`, a submodule `libs/lib`, a linked
/// worktree `<tmp>/app-fix`), `<tmp>/store.git` (bare), `<tmp>/docs` (no repository).
struct Fx {
    _tmp: tempfile::TempDir,
    base: PathBuf,
}

const GIT_DIR_CONFIG: &str = "[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n";

fn setup() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let base = gitti_core::paths::canonical(tmp.path());
    let app = base.join("app");
    init_files(&app);
    fs::create_dir_all(app.join("src")).unwrap();
    fs::write(app.join("src/main.rs"), "fn main() {}\n").unwrap();
    fs::write(app.join("README"), "app\n").unwrap();
    // A linked worktree, as `git worktree add ../app-fix` leaves it.
    let wt_git = app.join(".git/worktrees/app-fix");
    fs::create_dir_all(&wt_git).unwrap();
    fs::write(wt_git.join("HEAD"), "ref: refs/heads/fix\n").unwrap();
    fs::write(wt_git.join("commondir"), "../..\n").unwrap();
    let fix = base.join("app-fix");
    fs::create_dir_all(fix.join("src")).unwrap();
    fs::write(wt_git.join("gitdir"), format!("{}\n", fix.join(".git").display())).unwrap();
    fs::write(fix.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();
    fs::write(fix.join("src/x.rs"), "x\n").unwrap();
    // A submodule, as `git submodule add` leaves it.
    let lib = app.join("libs/lib");
    let config = format!("{GIT_DIR_CONFIG}\tbare = false\n\tworktree = ../../../../libs/lib\n");
    write_git_dir(&app.join(".git/modules/libs/lib"), &config, "ref: refs/heads/main", "", &[], None);
    fs::create_dir_all(&lib).unwrap();
    fs::write(lib.join(".git"), "gitdir: ../../.git/modules/libs/lib\n").unwrap();
    fs::write(lib.join("l.txt"), "l\n").unwrap();
    // A bare repository and a folder in none.
    let bare_config = format!("{GIT_DIR_CONFIG}\tbare = true\n");
    write_git_dir(&base.join("store.git"), &bare_config, "ref: refs/heads/main", "", &[], None);
    fs::create_dir_all(base.join("docs")).unwrap();
    fs::write(base.join("docs/notes.txt"), "n\n").unwrap();
    Fx { _tmp: tmp, base }
}

impl Fx {
    fn p(&self, rel: &str) -> PathBuf {
        self.base.join(rel)
    }
    fn repo(&self, root: &str, kind: RepoKind, file: Option<&str>) -> OpenTarget {
        OpenTarget::Repo { root: self.p(root), kind, file: file.map(str::to_string) }
    }
}

/// git finds the hand-made worktree and submodule where they are meant to be.
#[gitti_test::test]
fn the_fixture_is_what_git_sees() {
    let fx = setup();
    let out = sh(&fx.p("app-fix/src"), &["rev-parse", "--show-toplevel", "--git-common-dir"]);
    let lines: Vec<PathBuf> = out.lines().map(|l| gitti_core::paths::canonical(Path::new(l))).collect();
    assert_eq!(lines, [fx.p("app-fix"), fx.p("app/.git")]);
    let out = sh(&fx.p("app/libs/lib"), &["rev-parse", "--show-toplevel", "--absolute-git-dir"]);
    let lines: Vec<PathBuf> = out.lines().map(|l| gitti_core::paths::canonical(Path::new(l))).collect();
    assert_eq!(lines, [fx.p("app/libs/lib"), fx.p("app/.git/modules/libs/lib")]);
}

#[gitti_test::test]
fn a_file_or_folder_of_a_work_tree_opens_its_repository() {
    let fx = setup();
    let main = || RepoKind::Main;
    assert_eq!(resolve(&fx.p("app/src/main.rs")), fx.repo("app", main(), Some("src/main.rs")));
    assert_eq!(resolve(&fx.p("app/README")), fx.repo("app", main(), Some("README")));
    // Folders name no file.
    assert_eq!(resolve(&fx.p("app/src")), fx.repo("app", main(), None));
    assert_eq!(resolve(&fx.p("app")), fx.repo("app", main(), None));
    assert_eq!(resolve(&fx.p("app")).label(), "repository app");
    // `.git` and what is in it: the repository, no file.
    assert_eq!(resolve(&fx.p("app/.git")), fx.repo("app", main(), None));
    assert_eq!(resolve(&fx.p("app/.git/config")), fx.repo("app", main(), None));
    assert_eq!(resolve(&fx.p("app/.git/refs/heads")), fx.repo("app", main(), None));
}

#[gitti_test::test]
fn a_linked_worktree_opens_itself() {
    let fx = setup();
    let wt = || RepoKind::Worktree { main: fx.p("app") };
    assert_eq!(resolve(&fx.p("app-fix/src/x.rs")), fx.repo("app-fix", wt(), Some("src/x.rs")));
    assert_eq!(resolve(&fx.p("app-fix")), fx.repo("app-fix", wt(), None));
    // Its `.git` file names no file.
    assert_eq!(resolve(&fx.p("app-fix/.git")), fx.repo("app-fix", wt(), None));
    // Its git dir in the main repository's `.git/worktrees`.
    assert_eq!(resolve(&fx.p("app/.git/worktrees/app-fix")), fx.repo("app-fix", wt(), None));
    assert_eq!(resolve(&fx.p("app-fix")).label(), "worktree app-fix of app");
}

#[gitti_test::test]
fn a_submodule_opens_the_submodule() {
    let fx = setup();
    let sub = || RepoKind::Submodule { superproject: Some(fx.p("app")) };
    assert_eq!(resolve(&fx.p("app/libs/lib/l.txt")), fx.repo("app/libs/lib", sub(), Some("l.txt")));
    assert_eq!(resolve(&fx.p("app/libs/lib")), fx.repo("app/libs/lib", sub(), None));
    assert_eq!(resolve(&fx.p("app/libs/lib")).label(), "submodule libs/lib of app");
    // Its git dir in the superproject's `.git/modules`.
    assert_eq!(resolve(&fx.p("app/.git/modules/libs/lib")), fx.repo("app/libs/lib", sub(), None));
    // The folder holding it is the superproject's.
    assert_eq!(resolve(&fx.p("app/libs")), fx.repo("app", RepoKind::Main, None));
}

#[gitti_test::test]
fn bare_none_and_missing() {
    let fx = setup();
    let bare = OpenTarget::Bare { git_dir: fx.p("store.git") };
    assert_eq!(resolve(&fx.p("store.git")), bare);
    assert_eq!(resolve(&fx.p("store.git/refs/heads")), bare);
    assert_eq!(bare.label(), "bare repository store.git");
    assert!(bare.note("gitti").unwrap().contains("clone or a worktree"));
    // A file in no repository: its folder.
    let none = OpenTarget::NoRepo { folder: fx.p("docs") };
    assert_eq!(resolve(&fx.p("docs/notes.txt")), none);
    assert_eq!(resolve(&fx.p("docs")), none);
    assert_eq!(none.label(), "folder docs (no repository)");
    assert!(none.note("gitti").unwrap().contains("Initialize"));
    let gone = fx.p("app/gone.txt");
    assert_eq!(resolve(&gone), OpenTarget::Missing { path: gone.clone() });
    assert!(!resolve(&gone).is_repo());
}

/// A symbolic link is a file of the repository it is in, wherever it points.
#[cfg(unix)]
#[gitti_test::test]
fn a_symbolic_link_belongs_to_its_own_folder() {
    let fx = setup();
    std::os::unix::fs::symlink(fx.p("docs"), fx.p("app/docs-link")).unwrap();
    assert_eq!(resolve(&fx.p("app/docs-link")), fx.repo("app", RepoKind::Main, Some("docs-link")));
}

#[gitti_test::test]
fn several_paths_open_each_repository_once() {
    let fx = setup();
    let paths = [
        fx.p("app/src/main.rs"),
        fx.p("app/README"),
        fx.p("docs/notes.txt"),
        fx.p("app-fix"),
        fx.p("docs"),
        fx.p("app/.git"),
    ];
    let targets = resolve_all(paths.iter().map(PathBuf::as_path));
    assert_eq!(
        targets,
        [
            fx.repo("app", RepoKind::Main, Some("src/main.rs")),
            OpenTarget::NoRepo { folder: fx.p("docs") },
            fx.repo("app-fix", RepoKind::Worktree { main: fx.p("app") }, None),
        ]
    );
}

#[gitti_test::test]
fn pasted_text_splits_like_a_terminal_writes_it() {
    let w = |t: &str| split_pasted(t, true).unwrap();
    // macOS Terminal / iTerm: backslash escapes, a trailing space.
    assert_eq!(w("/a/My\\ File.txt /b/c "), ["/a/My File.txt", "/b/c"]);
    // GNOME Terminal: single quotes.
    assert_eq!(w("'/a/my file' '/b/it'\\''s' "), ["/a/my file", "/b/it's"]);
    // Double quotes, newlines between.
    assert_eq!(w("\"/a/x y\"\n/b\n"), ["/a/x y", "/b"]);
    assert_eq!(split_pasted("'/a/open", true), None);
    // Windows Terminal: `\` separates folders.
    let win = split_pasted("\"C:\\Users\\me\\my file.txt\" C:\\b", false).unwrap();
    assert_eq!(win, ["C:\\Users\\me\\my file.txt", "C:\\b"]);
}

#[gitti_test::test]
fn file_urls_become_paths() {
    #[cfg(not(windows))]
    {
        assert_eq!(path_from_file_url("file:///Users/me/my%20app/"), Some(PathBuf::from("/Users/me/my app/")));
        assert_eq!(path_from_file_url("file://localhost/srv/a%C3%A4"), Some(PathBuf::from("/srv/aä")));
        assert_eq!(path_from_file_url("file://gitbox.example.com/srv/a"), None);
    }
    #[cfg(windows)]
    {
        assert_eq!(path_from_file_url("file:///C:/Users/me/my%20app"), Some(PathBuf::from("C:\\Users\\me\\my app")));
        assert_eq!(path_from_file_url("file://gitbox/share/a"), Some(PathBuf::from("\\\\gitbox\\share\\a")));
    }
    assert_eq!(path_from_file_url("https://example.com/a"), None);
    assert_eq!(path_from_file_url("file:///a%2"), None);
}

/// Only text that is nothing but existing absolute paths counts as dropped files.
#[gitti_test::test]
fn pasted_paths_only_when_every_word_is_one() {
    let fx = setup();
    let spaced = fx.p("docs/my notes.txt");
    fs::write(&spaced, "n\n").unwrap();
    let readme = fx.p("app/README");
    let text = if cfg!(windows) {
        format!("\"{}\" {}", spaced.display(), readme.display())
    } else {
        format!("{} {} ", spaced.display().to_string().replace(' ', "\\ "), readme.display())
    };
    assert_eq!(pasted_paths(&text), Some(vec![spaced.clone(), readme.clone()]));
    // Prose, a relative path, a missing one, nothing.
    assert_eq!(pasted_paths("fix the build"), None);
    assert_eq!(pasted_paths("src/main.rs"), None);
    assert_eq!(pasted_paths(&format!("{} {}", readme.display(), fx.p("gone").display())), None);
    assert_eq!(pasted_paths("  \n"), None);
}
