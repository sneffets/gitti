//! "Open in Editor" from a commit follows the line to the working tree
//! (`gitti_core::line_follow`): through later commits (a merged side branch, a removal, a
//! rename) and the working tree's changes, with a few git processes.

use gitti_core::Repo;
use gitti_core::line_follow::{At, Fate, Request, Route, Why};

use crate::fx::{self, Import, Op, put};

fn text(lines: &[&str]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

/// `base` (`l1`…`l20`, `gone.txt`), `shown` (`l10` → `L10`), main: 3 lines on top and
/// `gone.txt` deleted; `side` (from `shown`): `l2`, `l3` removed; the merge of both; then
/// `a.txt` renamed to `b.txt` with `x` after the first line. The working tree has 2 more
/// lines on top (unstaged). `other` (from `base`, not checked out): `l1` removed.
/// Returns the repository folder and the ids (base, shown, top, side, merge, rename, other).
fn fixture() -> (tempfile::TempDir, std::path::PathBuf, Vec<gix::ObjectId>) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("follow");
    fx::init(&dir);
    let l: Vec<String> = (1..=20).map(|i| format!("l{i}")).collect();
    let l: Vec<&str> = l.iter().map(String::as_str).collect();
    let shown: Vec<&str> = l.iter().map(|s| if *s == "l10" { "L10" } else { s }).collect();
    let side: Vec<&str> = shown.iter().copied().filter(|s| !matches!(*s, "l2" | "l3")).collect();
    fn on_top<'a>(rest: &[&'a str]) -> Vec<&'a str> {
        [&["t1", "t2", "t3"][..], rest].concat()
    }
    let merged = on_top(&side);
    let renamed = [&merged[..1], &["x"], &merged[1..]].concat();
    let mut imp = Import::new();
    let base = imp.commit("main", None, &[], "base", &[put("a.txt", &text(&l)), put("gone.txt", "g\n")]);
    let c = imp.commit("main", None, &[], "shown", &[put("a.txt", &text(&shown))]);
    imp.commit("main", None, &[], "top", &[put("a.txt", &text(&on_top(&shown))), Op::Del("gone.txt")]);
    let s = imp.commit("side", Some(&c), &[], "side", &[put("a.txt", &text(&side))]);
    imp.commit("main", None, &[&s], "merge", &[put("a.txt", &text(&merged))]);
    imp.commit("main", None, &[], "rename", &[Op::Mv("a.txt", "b.txt"), put("b.txt", &text(&renamed))]);
    imp.commit("other", Some(&base), &[], "other", &[put("a.txt", &text(&l[1..]))]);
    let ids = imp.run(&dir).iter().map(|h| gix::ObjectId::from_hex(h.as_bytes()).unwrap()).collect();
    fx::checkout(&dir);
    let wt = [&["w1", "w2"][..], &renamed].concat();
    std::fs::write(dir.join("b.txt"), text(&wt)).unwrap();
    (tmp, dir, ids)
}

fn req(commit: gix::ObjectId, path: &str, line: u32) -> Request {
    Request { commit, stash: None, path: path.into(), line, start_fate: Fate::Kept }
}

/// The line followed through main (top, merge, rename) and the working tree; from the
/// merged side branch; a line removed on the way; a file deleted on the way; a commit
/// of another branch (compared directly); a staged rename in the working tree. A chain
/// costs the same few git processes however long it is.
#[gitti_test::test]
fn line_followed_to_the_working_tree() {
    let (_tmp, dir, ids) = fixture();
    let (shown, side, merge, other) = (ids[1], ids[3], ids[4], ids[6]);
    let repo = Repo::open(&dir).unwrap();
    // The worktree has w1, w2, t1, x, t2, t3, l1, l4 … l9, L10 (line 14).
    let before = fx::commands(&repo).len();
    let f = repo.follow_line(&req(shown, "a.txt", 10)).unwrap();
    assert_eq!((f.path.as_str(), f.line, f.event, f.gone), ("b.txt", 14, None, None));
    assert_eq!(f.route, Route::Chain(3));
    let ran = fx::ran_since(&repo, before);
    // rev-list, diff-tree, the rename's lookup and diff-tree again, the working tree's diff.
    assert_eq!(ran.len(), 5, "{ran:#?}");
    assert_eq!(ran.iter().filter(|c| c.starts_with("diff-tree --stdin")).count(), 2, "{ran:#?}");
    let msg = f.message(&req(shown, "a.txt", 10));
    assert!(msg.starts_with("Opened b.txt:14 (line 10 of a.txt in "), "{msg}");

    // From the side branch (L10 is its line 8): through the merge's second parent.
    let f = repo.follow_line(&req(side, "a.txt", 8)).unwrap();
    assert_eq!((f.path.as_str(), f.line, f.route), ("b.txt", 14, Route::Chain(2)));

    // l3 (line 3 in shown) is removed by the merge (against main's parent): the closest
    // line still there (l4, line 8 of the working tree).
    let f = repo.follow_line(&req(shown, "a.txt", 3)).unwrap();
    assert_eq!((f.line, f.event), (8, Some((Fate::Removed, At::Commit(merge)))));
    assert!(f.message(&req(shown, "a.txt", 3)).contains("opened at the closest line"));

    // gone.txt was deleted by `top`.
    let f = repo.follow_line(&req(shown, "gone.txt", 1)).unwrap();
    assert_eq!(f.gone, Some(At::Commit(ids[2])));
    assert!(f.message(&req(shown, "gone.txt", 1)).contains("Open This Version in Editor"));

    // Another branch's commit: its a.txt against the working tree (b.txt by rename);
    // l10 (its line 9) is L10 there.
    let f = repo.follow_line(&req(other, "a.txt", 9)).unwrap();
    assert_eq!(f.route, Route::Direct(Why::NotAncestor));
    assert_eq!((f.path.as_str(), f.line), ("b.txt", 14));
    assert_eq!(f.event, Some((Fate::Changed, At::WorkingTree)));

    // A staged row's line (index version) in the working tree: below the two new lines.
    let m = repo.follow_index_line("b.txt", 1).unwrap().unwrap();
    assert_eq!((m.line, m.fate), (3, Fate::Kept));

    // A rename staged in the working tree: the new name.
    fx::git(&dir, &["mv", "b.txt", "c.txt"]);
    let f = repo.follow_line(&req(shown, "a.txt", 10)).unwrap();
    assert_eq!((f.path.as_str(), f.line, f.gone), ("c.txt", 14, None));
    std::fs::remove_file(dir.join("c.txt")).unwrap();
    let f = repo.follow_line(&req(shown, "a.txt", 10)).unwrap();
    assert_eq!(f.gone, Some(At::WorkingTree));
}
