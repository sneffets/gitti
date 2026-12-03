//! Files dragged into the terminal arrive as pasted paths (`app/pasted.rs`): a changed
//! file of the shown repository gets the diff cursor, an unchanged one says so, another
//! repository is offered (gitty restarts in it), a folder in no repository opens the Init
//! dialog for it, other pasted text does nothing outside a text field.

use crate::common;
use crate::support;

use common::*;
use support::*;

/// A changed file: the diff cursor on it; an unchanged one: said; a terminal's escaped
/// path (`\ `) too. Another repository: asked, then gitty restarts there (`reopen`).
#[gitti_test::test]
fn pasted_paths_of_this_and_another_repository() {
    let dir = fixture(
        &[("a.txt", "a\n"), ("my notes.txt", "n\n"), ("c.txt", "c\n")],
        &[("a.txt", "a2\n"), ("c.txt", "c2\n")],
    );
    let d = gitti_core::paths::canonical(dir.path());
    let other = tempfile::tempdir().unwrap();
    let o = gitti_core::paths::canonical(other.path());
    init(&o);
    let escaped = d.join("my notes.txt").display().to_string().replace(' ', "\\ ");
    let out = gitty(
        &d,
        &format!(
            "paste:{escaped} ;state;paste:{a};state;paste:{c};state;paste:fix the build;state;paste:{o};dump;press:enter",
            a = d.join("a.txt").display(),
            c = d.join("c.txt").display(),
            o = o.display(),
        ),
    );
    let st = states(&out);
    assert!(st[0].contains("my notes.txt has no uncommitted changes"), "{out}");
    assert!(st[1].contains("focus=Detail") && st[2].contains("focus=Detail"), "{out}");
    assert_ne!(num(st[1], "cursor"), num(st[2], "cursor"), "{out}");
    // Ordinary text: nothing happens.
    assert_eq!(num(st[3], "cursor"), num(st[2], "cursor"), "{out}");
    let s = screens(&out);
    let name = o.file_name().unwrap().to_string_lossy();
    assert!(s[0].contains(&format!("Open repository {name}?")) && s[0].contains("restarts"), "{out}");
    assert!(out.contains(&format!("(reopen {})", o.display())), "{out}");
}

/// A folder in no repository: the Init dialog with that folder filled in.
#[gitti_test::test]
fn a_pasted_folder_without_repository_offers_init() {
    let dir = fixture(&[("a.txt", "a\n")], &[]);
    let plain = tempfile::tempdir().unwrap();
    let p = gitti_core::paths::canonical(plain.path());
    std::fs::write(p.join("notes.txt"), "n\n").unwrap();
    let out = gitty(dir.path(), &format!("paste:{};dump;state", p.join("notes.txt").display()));
    let s = screens(&out);
    assert!(s[0].contains("Init Repository") && s[0].contains(&p.display().to_string()), "{out}");
    assert!(states(&out)[0].contains("is in no git repository"), "{out}");
}
