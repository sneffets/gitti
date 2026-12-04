//! Context menus (commits, branches, tags, remotes, stashes) and the dialogs / confirmations
//! behind their entries. The actual git work lives in `gitti_core::ops`.

use gitti_core::ops::{CherryPickOptions, MergeOptions, RemoteInfo, ResetMode};
use gitti_core::ops::{StashRef, UnrelatedHistories, UnrelatedRetry};
use gitti_core::switch::{SwitchBlock, SwitchOutcome, SwitchTarget, SwitchWay};
use gitti_core::worktree::BranchDeletion;
use gitti_core::{RefInfo, RefKind};
use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;

use super::custom_commands::Given;
use super::{GittiApp, last_line};
use gitti_core::custom_command::Menu;
use super::modal::{ModalLive, ModalSpec};

type AppHandle = WeakEntity<GittiApp>;

thread_local! {
    /// Labels of the menu entries built since the last [`take_menu_labels`], each with
    /// whether it is enabled (only while the layout probes are on: tests, scripted runs).
    static BUILT: std::cell::RefCell<Vec<(String, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A context-menu entry being built: a `PopupMenuItem` that tests can read back (the
/// sidebar menus are checked against `gitti_core::sidebar_menus`; gpui-component keeps a
/// menu's items private). It becomes the item in `menu.item(…)`, which records its label,
/// whether it is greyed and what it does ([`menu_action`]) — so after every `.disabled`.
pub(crate) struct Entry {
    item: PopupMenuItem,
    action: Option<EntryAction>,
}

impl Entry {
    /// Greyed (with `disabled`): a click does nothing, nor does the `menu:LABEL` step.
    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.item = self.item.disabled(disabled);
        self
    }

    pub(crate) fn checked(mut self, checked: bool) -> Self {
        self.item = self.item.checked(checked);
        self
    }

    pub(crate) fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.item = self.item.on_click(f);
        self
    }
}

impl gpui_kit::prelude::FluentBuilder for Entry {}

impl From<Entry> for PopupMenuItem {
    fn from(e: Entry) -> Self {
        if crate::probe::enabled()
            && let PopupMenuItem::Item { label, disabled, .. } = &e.item
        {
            let (label, enabled) = (label.to_string(), !*disabled);
            BUILT.with(|b| b.borrow_mut().push((label.clone(), enabled)));
            if let Some(f) = e.action {
                ACTIONS.with(|a| {
                    let mut a = a.borrow_mut();
                    // Menus are built on every open: keep the recent ones.
                    if a.len() >= 512 {
                        a.drain(..256);
                    }
                    a.push((label, enabled, f));
                });
            }
        }
        e.item
    }
}

/// A context-menu entry ([`Entry`]).
pub(super) fn menu_entry(label: impl Into<SharedString>) -> Entry {
    Entry {
        item: PopupMenuItem::new(label),
        action: None,
    }
}

/// The labels of the menu entries built since the last call (see [`menu_entry`]).
pub fn take_menu_labels() -> Vec<String> {
    take_menu_entries().into_iter().map(|(l, _)| l).collect()
}

/// [`take_menu_labels`] with whether each entry is enabled (not greyed).
pub fn take_menu_entries() -> Vec<(String, bool)> {
    BUILT.with(|b| std::mem::take(&mut *b.borrow_mut()))
}

/// What a context-menu entry does when chosen.
type EntryAction = std::rc::Rc<dyn Fn(&mut Window, &mut App)>;

thread_local! {
    /// The entries of the menus built lately — label, enabled, what it does —, newest last
    /// (only while the layout probes are on): the `menu:LABEL` script step chooses one by
    /// its label.
    static ACTIONS: std::cell::RefCell<Vec<(String, bool, EntryAction)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A context-menu entry that runs `f` when chosen — by a click, or by the `menu:LABEL`
/// script step ([`run_menu_entry`]).
pub(super) fn menu_action(
    label: impl Into<SharedString>,
    f: impl Fn(&mut Window, &mut App) + 'static,
) -> Entry {
    let f: EntryAction = std::rc::Rc::new(f);
    let mut e = menu_entry(label);
    e.item = e.item.on_click({
        let f = f.clone();
        move |_, window, cx| f(window, cx)
    });
    e.action = Some(f);
    e
}

/// Runs the entry `label` (exactly as shown, a greyed one with its reason) of the menu
/// built last that has it — what clicking it does, without the menu's coordinates. The
/// caller closes the open menu first. An error when no such entry was built, or when it
/// is greyed (a click on it does nothing: a test must not choose it by accident).
pub fn run_menu_entry(label: &str, window: &mut Window, cx: &mut App) -> Result<(), String> {
    let found = ACTIONS.with(|a| {
        a.borrow()
            .iter()
            .rev()
            .find(|(l, ..)| l == label)
            .map(|(_, enabled, f)| (*enabled, f.clone()))
    });
    match found {
        Some((true, f)) => {
            f(window, cx);
            Ok(())
        }
        Some((false, _)) => Err(format!("menu entry {label:?} is greyed (disabled)")),
        None => {
            let known: Vec<String> =
                ACTIONS.with(|a| a.borrow().iter().rev().take(40).map(|(l, ..)| l.clone()).collect());
            Err(format!("no menu entry {label:?} (latest: {known:?})"))
        }
    }
}

/// A menu entry that runs `f` on the app.
fn item(
    label: impl Into<SharedString>,
    app: &AppHandle,
    f: impl Fn(&mut GittiApp, &mut Window, &mut Context<GittiApp>) + 'static,
) -> Entry {
    let app = app.clone();
    menu_action(label, move |window, cx| {
        app.update(cx, |this, cx| f(this, window, cx)).ok();
    })
}

pub(super) fn copy_item(label: impl Into<SharedString>, text: String) -> Entry {
    menu_entry(label)
        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())))
}

/// "Open in Browser" for a web page from `gitti_core::web_page`: greyed with the reason
/// when there is none (a local remote, an ssh server whose web address isn't known).
fn web_page_item(label: &str, page: Result<String, &'static str>, app: &AppHandle) -> Entry {
    match page {
        Ok(url) => item(label.to_string(), app, move |this, _, cx| this.open_link(&url, cx)),
        Err(why) => item(why_label(label, Some(why)), app, |_, _, _| {}).disabled(true),
    }
}

/// "Mark for Comparison" for the commit `target` points at (a ref's row).
fn compare_item(app: &AppHandle, target: gitti_core::ObjectId) -> Entry {
    item("Mark for Comparison", app, move |this, _, cx| {
        match this.history.row_of(&target) {
            Some(row) => this.mark_compare_row(row, cx),
            None => {
                this.set_info("Its commit is not in the loaded history");
                cx.notify();
            }
        }
    })
}

/// Remote to push to by default: `origin` if present, otherwise the first one.
fn default_remote(remotes: &[String]) -> Option<String> {
    remotes
        .iter()
        .find(|r| *r == "origin")
        .or(remotes.first())
        .cloned()
}

/// `label` with the reason it can't act now: "Pop Latest Stash (no stashes)"; the entry is
/// greyed with `.disabled(why.is_some())`.
fn why_label(label: impl Into<String>, why: Option<&str>) -> String {
    let label = label.into();
    match why {
        Some(why) => gitti_core::availability::with_reason(&label, why),
        None => label,
    }
}

/// A menu-bar command's entry in a context menu: greyed with the reason when it can't act
/// in the shown tab now (`crate::why_not_now`).
fn command_item(
    label: &str,
    command: &str,
    app: &AppHandle,
    f: impl Fn(&mut GittiApp, &mut Window, &mut Context<GittiApp>) + 'static,
) -> Entry {
    let why = crate::why_not_now(command);
    item(why_label(label, why), app, f).disabled(why.is_some())
}

// ---------------------------------------------------------------------- commits

pub(super) struct CommitCtx {
    pub rev: String,
    pub short: String,
    pub subject: String,
    pub is_merge: bool,
    pub is_head: bool,
    pub branch: Option<String>,
    pub head_branch: Option<String>,
}

pub(super) fn commit_menu(
    menu: PopupMenu,
    app: &AppHandle,
    c: &CommitCtx,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let rev = c.rev.clone();
    let short = c.short.clone();
    let current = c.head_branch.clone().unwrap_or_else(|| "HEAD".into());
    // Merge / rebase by branch name when one points here (nicer messages), else by sha.
    let target = c.branch.clone().unwrap_or_else(|| rev.clone());
    let target_label = c.branch.clone().unwrap_or_else(|| short.clone());
    let is_merge = c.is_merge;
    // Why the entries that act on the commit can't (HEAD itself, an operation git
    // left half-done).
    let busy_op = app
        .upgrade()
        .and_then(|a| gitti_core::availability::in_progress(a.read(cx).repo_state));
    let head_or_busy = c
        .is_head
        .then_some(gitti_core::availability::IS_HEAD)
        .or(busy_op);

    let menu = menu
        .item({
            let rev = rev.clone();
            item(
                format!("Checkout {short} (detached)"),
                app,
                move |this, w, cx| {
                    let rev = rev.clone();
                    this.switch_to(SwitchTarget::Detached(rev), w, cx)
                },
            )
        })
        .item({
            let rev = rev.clone();
            let short = short.clone();
            item("Create Branch Here…", app, move |this, w, cx| {
                this.create_branch_dialog(rev.clone(), short.clone(), w, cx)
            })
        })
        .item({
            let rev = rev.clone();
            let short = short.clone();
            item("Create Tag Here…", app, move |this, w, cx| {
                this.create_tag_dialog(rev.clone(), short.clone(), w, cx)
            })
        })
        .item({
            let start = (rev.clone(), short.clone(), c.subject.clone());
            let branch = c.branch.clone();
            item("Add Worktree from Here…", app, move |this, w, cx| {
                // A free local branch pointing here: offer it; else a new branch.
                let free = branch.clone().filter(|b| {
                    this.head.branch.as_deref() != Some(b.as_str())
                        && this.other_worktree_of(b).is_none()
                        && this.refs.iter().any(|r| {
                            r.kind == RefKind::LocalBranch && &r.short_name == b
                        })
                });
                let name = free.unwrap_or_default();
                let start = super::worktrees::WorktreeStart {
                    rev: start.0.clone(),
                    short: start.1.clone(),
                    subject: start.2.clone(),
                };
                this.add_worktree_dialog(Some(start), name, w, cx)
            })
        })
        .separator()
        .item({
            let rev = rev.clone();
            item(why_label("Cherry-pick", head_or_busy), app, move |this, w, cx| {
                let rev = rev.clone();
                this.git_op("Cherry-pick", w, cx, move |r| r.cherry_pick(&rev, is_merge))
            })
            .disabled(head_or_busy.is_some())
        })
        .item({
            let rev = rev.clone();
            let short = short.clone();
            item(why_label("Cherry-pick with Options…", head_or_busy), app, move |this, w, cx| {
                this.cherry_pick_dialog(rev.clone(), short.clone(), is_merge, w, cx)
            })
            .disabled(head_or_busy.is_some())
        })
        .item({
            let rev = rev.clone();
            item(why_label("Revert Commit", busy_op), app, move |this, w, cx| {
                let rev = rev.clone();
                this.git_op("Revert", w, cx, move |r| r.revert(&rev, is_merge))
            })
            .disabled(busy_op.is_some())
        })
        .item({
            let target = target.clone();
            item(
                why_label(format!("Merge {target_label} into {current}"), head_or_busy),
                app,
                move |this, w, cx| {
                    let target = target.clone();
                    this.git_op("Merge", w, cx, move |r| r.merge(&target))
                },
            )
            .disabled(head_or_busy.is_some())
        })
        .item({
            let target = target.clone();
            let label = target_label.clone();
            item(
                why_label(format!("Merge {target_label} into {current}…"), head_or_busy),
                app,
                move |this, w, cx| this.merge_dialog(target.clone(), label.clone(), w, cx),
            )
            .disabled(head_or_busy.is_some())
        })
        .item({
            let target = target.clone();
            item(
                why_label(format!("Rebase {current} onto {target_label}"), head_or_busy),
                app,
                move |this, w, cx| {
                    let target = target.clone();
                    this.confirm(
                        format!(
                            "Rebase {} onto {target}?",
                            this.head.branch.clone().unwrap_or("HEAD".into())
                        ),
                        Some("Rewrites the commits of the current branch.".into()),
                        "Rebase",
                        w,
                        cx,
                        move |this, w, cx| {
                            let target = target.clone();
                            this.git_op("Rebase", w, cx, move |r| r.rebase(&target))
                        },
                    )
                },
            )
            .disabled(head_or_busy.is_some())
        });

    let reset_app = app.clone();
    let reset_rev = rev.clone();
    let reset_label = format!("Reset {current} to {short}");
    let subtree_rev = rev.clone();
    let menu = menu.submenu(reset_label, window, cx, move |m, _, _| {
        let mut m = m;
        for (label, mode) in [
            ("Soft — keep index and working tree", ResetMode::Soft),
            ("Mixed — keep working tree", ResetMode::Mixed),
            ("Hard — discard all changes", ResetMode::Hard),
        ] {
            let rev = reset_rev.clone();
            m = m.item(item(label, &reset_app, move |this, w, cx| {
                this.reset_to(rev.clone(), mode, w, cx)
            }));
        }
        m
    });
    let menu = remote_reset_items(menu, app, &rev, cx)
    .separator()
    .item({
        let rev = rev.clone();
        item("Edit Commit Message…", app, move |this, w, cx| {
            this.edit_commit_message(rev.clone(), w, cx)
        })
    });
    let menu = super::from_commit::commit_menu_items(menu.separator(), app, &rev);
    let commit_id = gitti_core::ObjectId::from_hex(subtree_rev.as_bytes()).ok();
    super::subtrees::ref_items(menu, app, &subtree_rev, commit_id, None, window, cx)
    .separator()
    .item(copy_item("Copy SHA", rev.clone()))
    .item(copy_item("Copy Short SHA", short.clone()))
    .item(copy_item("Copy Subject", c.subject.clone()))
}

/// A commit's "Reset <upstream> to Here…" (the current branch's upstream) and "Reset
/// Another / a Remote Branch to Here…" (a picker): a push with lease that moves the
/// remote branch, the local one stays.
fn remote_reset_items(menu: PopupMenu, app: &AppHandle, rev: &str, cx: &App) -> PopupMenu {
    let Some(a) = app.upgrade() else {
        return menu;
    };
    let a = a.read(cx);
    let upstream = a.head_upstream();
    let any = a.refs.iter().any(|r| r.kind == RefKind::RemoteBranch);
    let mut menu = menu;
    if let Some(u) = upstream.clone() {
        let rev = rev.to_string();
        menu = menu.item(item(format!("Reset {u} to Here…"), app, move |this, w, cx| {
            this.reset_remote_branch(u.clone(), rev.clone(), w, cx)
        }));
    }
    if any {
        let rev = rev.to_string();
        let label = if upstream.is_some() {
            "Reset Another Remote Branch to Here…"
        } else {
            "Reset a Remote Branch to Here…"
        };
        menu = menu.item(item(label, app, move |this, w, cx| {
            this.reset_remote_picker(rev.clone(), w, cx)
        }));
    }
    menu
}

/// "Resolve Conflicts" dropdown of a conflicted file: its kind's choices
/// ([`gitti_core::conflict::ConflictKind::choices`]) — merge editor / ours / theirs for a
/// content conflict, keep / delete for a file one side deleted.
pub(super) fn conflict_menu(
    menu: PopupMenu,
    app: &AppHandle,
    file: usize,
    choices: Vec<gitti_core::conflict::ConflictChoice>,
) -> PopupMenu {
    use gitti_core::conflict::ConflictAction as A;
    let mut menu = menu;
    let mut prev: Option<A> = None;
    for c in choices {
        // Merge editor | the sides | stage as is.
        let group = |a: A| match a {
            A::MergeEditor | A::MergeTool => 0,
            A::MarkResolved => 2,
            _ => 1,
        };
        if prev.is_some_and(|p| group(p) != group(c.action)) {
            menu = menu.separator();
        }
        prev = Some(c.action);
        let action = c.action;
        menu = menu.item(item(c.label, app, move |this, w, cx| {
            this.run_conflict_choice(file, action, w, cx)
        }));
    }
    menu
}

/// Right-click in the diff panel: view options.
#[allow(clippy::too_many_arguments)]
pub(super) fn diff_menu(
    menu: PopupMenu,
    app: &AppHandle,
    s: &crate::theme::Settings,
    worktree: bool,
    can_copy: bool,
    // "Open This / Old Version" labels of a commit view (`GittiApp::version_menu_labels`).
    versions: &(Option<String>, Option<String>),
    cx: &App,
) -> PopupMenu {
    // Key hints from the live bindings of the diff (`shortcuts.rs`).
    let keys = |label: &str, action: &dyn Action| {
        crate::shortcuts::menu_label(label, action, "DiffView", cx)
    };
    // A folder row right-clicked, marked files: their actions first.
    let menu = match app.upgrade() {
        Some(a) => a.read(cx).marks_menu_items(menu, app),
        _ => menu,
    };
    let mut menu = menu
        .item(
            item(keys("Copy", &crate::CopySelection), app, |this, w, cx| {
                this.on_copy_selection(&super::CopySelection, w, cx)
            })
            .disabled(!can_copy),
        )
        .item(item(keys("Open in Editor", &crate::OpenInEditor), app, |this, w, cx| {
            let row = this.menu_row.take().unwrap_or(this.diff_cursor_row());
            this.open_in_editor(row, w, cx)
        }));
    // A commit's file as it is there (not the working-tree file): read-only temp copies.
    for (label, old) in [(&versions.0, false), (&versions.1, true)] {
        if let Some(label) = label {
            menu = menu.item(item(label.clone(), app, move |this, w, cx| {
                let row = this.menu_row.take().unwrap_or(this.diff_cursor_row());
                this.open_version(row, old, w, cx)
            }));
        }
    }
    let menu = super::ext_tools::diff_menu_item(menu, app, cx);
    // A commit's file into the working tree, as it is here or was before.
    let menu = super::from_commit::diff_menu_items(menu, app, cx);
    // A commit's lines, hunk or file reverted / applied in the working tree.
    let menu = super::commit_lines::diff_menu_items(menu, app, cx);
    let mut menu = menu
        .separator()
        .item(
            item("Ignore Whitespace", app, |this, w, cx| {
                this.toggle_whitespace(w, cx)
            })
            .checked(s.ignore_whitespace),
        )
        .item(item("Wrap Lines", app, |this, _, cx| this.toggle_wrap(cx)).checked(s.wrap_lines))
        .item(
            item("Syntax Highlighting", app, |this, _, cx| {
                this.toggle_syntax(cx)
            })
            .checked(s.syntax_highlight),
        )
        .separator()
        .item(item(keys("Show Whole File", &crate::ShowWholeFile), app, |this, _, cx| {
            // The file right-clicked on, else the one at the diff cursor.
            let row = this.menu_row.take().unwrap_or(this.diff_cursor_row());
            this.show_whole_file_at(row, cx)
        }));
    // The way back while unchanged lines of the file are shown (Esc: every file).
    let revealed = app.upgrade().and_then(|a| {
        let a = a.read(cx);
        a.revealed_file_at(a.menu_row.unwrap_or_else(|| a.diff_cursor_row()))
    });
    if let Some(file) = revealed {
        menu = menu.item(item("Show Changes Only", app, move |this, _, cx| {
            this.menu_row = None;
            this.show_changes_only(Some(file.clone()), cx);
        }));
    }
    let mut menu = menu
        .item(item("Expand All Files", app, |this, _, cx| {
            this.expansion.set_all(true);
            this.rebuild_rows();
            cx.notify();
        }))
        .item(item("Collapse All Files", app, |this, _, cx| {
            this.expansion.set_all(false);
            this.rebuild_rows();
            cx.notify();
        }));
    // Every diff: the changed files as a tree of folders, and how it is drawn.
    menu = menu
        .item(
            item("Show Changes as Tree", app, |this, _, cx| this.toggle_changes_tree(cx))
                .checked(s.changes_as_tree),
        )
        .item(
            item(gitti_core::rows::TREE_STYLE_LABEL, app, |this, _, cx| this.toggle_tree_style(cx))
                .checked(s.changes_as_tree && s.tree_style == gitti_core::rows::TreeStyle::PathHeaders),
        );
    if worktree {
        menu = menu
            .separator()
            .item(item("Add to .gitignore…", app, |this, w, cx| {
                // The file right-clicked on, else the one at the diff cursor.
                let row = this.menu_row.take().unwrap_or(this.diff_cursor_row());
                this.ignore_dialog_for_row(row, w, cx)
            }))
            .item(item("Track with Git LFS…", app, |this, w, cx| {
                let row = this.menu_row.take().unwrap_or(this.diff_cursor_row());
                this.lfs_track_dialog_for_row(row, w, cx)
            }));
        // A `.gitattributes` file: its rules applied to the tracked files.
        let attributes = app.upgrade().is_some_and(|a| {
            let a = a.read(cx);
            a.is_attributes_row(a.menu_row.unwrap_or_else(|| a.diff_cursor_row()))
        });
        if attributes {
            menu = menu.item(command_item(
                gitti_core::renormalize::MENU_LABEL,
                "RenormalizeLineEndings",
                app,
                |this, w, cx| this.renormalize_dialog(w, cx),
            ));
        }
        menu = menu
            .separator()
            .item(command_item("Stage All", "StageAll", app, |this, w, cx| {
                this.stage_everything(true, w, cx)
            }))
            .item(command_item("Unstage All", "UnstageAll", app, |this, w, cx| {
                this.stage_everything(false, w, cx)
            }))
            .item(command_item("Discard All Unstaged…", "DiscardAll", app, |this, w, cx| {
                this.discard_all(w, cx)
            }))
            .item(command_item("Stash…", "StashChanges", app, |this, w, cx| {
                this.stash_dialog(w, cx)
            }));
        menu = super::stash_ui::diff_menu_items(menu, app, cx);
    }
    menu
}

pub(super) fn worktree_menu(menu: PopupMenu, app: &AppHandle) -> PopupMenu {
    menu.item(command_item("Stash Changes…", "StashChanges", app, |this, w, cx| {
        this.stash_dialog(w, cx)
    }))
    .item(command_item("Stage All", "StageAll", app, |this, w, cx| {
        this.stage_everything(true, w, cx)
    }))
    .item(command_item("Unstage All", "UnstageAll", app, |this, w, cx| {
        this.stage_everything(false, w, cx)
    }))
    .item(command_item("Discard All Unstaged…", "DiscardAll", app, |this, w, cx| {
        this.discard_all(w, cx)
    }))
}

// ---------------------------------------------------------------------- refs

/// What a ref's menu needs to know besides the ref (from the last refresh, no git).
pub(super) struct RefMenuCtx<'a> {
    pub is_head: bool,
    /// The worktree a local branch is checked out in, other than this one.
    pub elsewhere: Option<&'a gitti_core::worktree::Worktree>,
    pub remotes: &'a [String],
    pub upstream: Option<String>,
    /// Why a local branch can't be fast-forwarded to its upstream now
    /// (`branch_update::why_not`; `None`: it can).
    pub ff_why: Option<String>,
    /// The checked-out branch (`None`: HEAD is detached).
    pub head: Option<String>,
}

/// A ref's whole context menu — its sidebar row, its badge in the commit list: [`ref_menu`]
/// with what it needs taken from the app's last refresh (no git runs on open), then the
/// custom commands of its kind (a branch's — a remote branch's by its name there, with
/// its remote —, a tag's).
pub(super) fn ref_context_menu(
    menu: PopupMenu,
    app: &AppHandle,
    r: &RefInfo,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(this) = app.upgrade() else {
        return menu;
    };
    let local = r.kind == RefKind::LocalBranch;
    let (is_head, elsewhere, remotes, upstream, head) = {
        let a = this.read(cx);
        let upstream = local
            .then(|| a.tracking.iter().find(|t| t.branch == r.short_name))
            .flatten()
            .and_then(|t| t.upstream.clone());
        (
            local && a.head.branch.as_deref() == Some(&r.short_name),
            local.then(|| a.other_worktree_of(&r.short_name).cloned()).flatten(),
            a.remotes.iter().map(|r| r.name.clone()).collect::<Vec<String>>(),
            upstream,
            a.head.branch.clone(),
        )
    };
    let ff_why = {
        use gitti_core::branch_update::{CheckedOut, why_not_in};
        let at = match (&elsewhere, is_head) {
            (_, true) => CheckedOut::Here,
            (Some(wt), _) => CheckedOut::Elsewhere(wt.path.display().to_string()),
            (None, _) => CheckedOut::No,
        };
        why_not_in(&this.read(cx).tracking, &r.short_name, &at)
    };
    let ctx = RefMenuCtx {
        is_head,
        elsewhere: elsewhere.as_ref(),
        remotes: &remotes,
        upstream,
        ff_why,
        head,
    };
    let menu = ref_menu(menu, app, r, &ctx, window, cx);
    let commit = Some(r.target.to_string());
    let (kind, given) = match r.kind {
        RefKind::LocalBranch => (Menu::Branch, Given {
            commit,
            branch: Some(r.short_name.clone()),
            ..Default::default()
        }),
        RefKind::RemoteBranch => {
            let (remote, branch) = gitti_core::custom_command::split_remote_branch(&r.short_name, &remotes);
            (Menu::Branch, Given {
                commit,
                branch: Some(branch),
                remote,
                ..Default::default()
            })
        }
        RefKind::Tag => (Menu::Tag, Given {
            commit,
            tag: Some(r.short_name.clone()),
            ..Default::default()
        }),
        _ => return menu,
    };
    super::custom_commands::menu_items(menu, app, kind, given, cx)
}

/// A ref's menu (sidebar row, commit list badge): every entry of
/// `gitti_core::sidebar_menus` for its kind, plus gitti's extras (merge with options, a
/// worktree for the branch, the branch's worktree).
pub(super) fn ref_menu(
    menu: PopupMenu,
    app: &AppHandle,
    r: &RefInfo,
    c: &RefMenuCtx<'_>,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let name = r.short_name.clone();
    let (is_head, elsewhere, remotes, upstream) = (c.is_head, c.elsewhere, c.remotes, &c.upstream);
    let head = c.head.clone().unwrap_or_else(|| "HEAD".to_string());
    let target = r.target;
    // No merge / rebase while git has one half-done; not of the branch into itself.
    let busy_op = app
        .upgrade()
        .and_then(|a| gitti_core::availability::in_progress(a.read(cx).repo_state));
    let own = (is_head && r.kind == RefKind::LocalBranch).then_some("checked out here");
    let off = own.or(busy_op);
    // Merge / rebase / checkout entries of branches, remote branches and tags.
    let merge = |name: &str| {
        let n = name.to_string();
        item(why_label(format!("Merge {name} into {head}"), off), app, move |this, w, cx| {
            let n = n.clone();
            this.git_op("Merge", w, cx, move |r| r.merge(&n))
        })
        .disabled(off.is_some())
    };
    let merge_dialog = |name: &str| {
        let n = name.to_string();
        item(why_label(format!("Merge {name} into {head}…"), off), app, move |this, w, cx| {
            this.merge_dialog(n.clone(), n.clone(), w, cx)
        })
        .disabled(off.is_some())
    };
    let rebase = |name: &str| {
        let n = name.to_string();
        item(why_label(format!("Rebase {head} onto {name}"), off), app, move |this, w, cx| {
            let n = n.clone();
            this.git_op("Rebase", w, cx, move |r| r.rebase(&n))
        })
        .disabled(off.is_some())
    };
    // What the branch changed since it split off from the current one, in compare mode.
    let compare_head = |name: &str| {
        let n = name.to_string();
        item(format!("Compare {name} with {head}"), app, move |this, _, cx| {
            this.compare_with_head(&n, target, cx)
        })
    };
    let create_branch = |name: &str| {
        let n = name.to_string();
        item("Create Branch From…", app, move |this, w, cx| {
            this.create_branch_dialog(n.clone(), n.clone(), w, cx)
        })
    };
    let create_tag = |name: &str| {
        let n = name.to_string();
        item("Create Tag…", app, move |this, w, cx| {
            this.create_tag_dialog(n.clone(), n.clone(), w, cx)
        })
    };
    match r.kind {
        RefKind::LocalBranch => {
            let mut menu = match elsewhere {
                // Checked out in another worktree: git can't check it out here too.
                Some(wt) => {
                    let path = wt.path.clone();
                    let app2 = app.clone();
                    let wt = wt.clone();
                    menu.item(item(
                        format!("Open Worktree {} in New Tab", wt.name()),
                        app,
                        move |this, _, cx| this.open_worktree(path.clone(), cx),
                    ))
                    .item(super::worktrees::remove_item_named(app, &wt, true))
                    .submenu(format!("Worktree {}", wt.name()), window, cx, move |m, _, _| {
                        super::worktrees::worktree_menu(m, &app2, &wt)
                    })
                    .separator()
                }
                None => menu,
            };
            // Why git won't check it out / delete it here.
            let busy_reason = match elsewhere {
                Some(wt) => Some(format!(" (checked out in worktree {})", wt.name())),
                None if is_head => Some(" (checked out here)".to_string()),
                None => None,
            };
            let why = |label: String| match &busy_reason {
                Some(r) => format!("{label}{r}"),
                None => label,
            };
            if is_head {
                menu = menu
                    .item(command_item("Pull", "Pull", app, |this, w, cx| this.pull_main(w, cx)))
                    // The main Push: to the upstream, else "Push to…".
                    .item(command_item("Push", "Push", app, |this, w, cx| this.push_main(w, cx)));
            }
            menu = menu
                .item({
                    let name = name.clone();
                    item(why(format!("Checkout {name}")), app, move |this, w, cx| {
                        this.checkout_ref(RefKind::LocalBranch, name.clone(), w, cx)
                    })
                    .disabled(is_head || elsewhere.is_some())
                })
                .item(merge(&name))
                .item(merge_dialog(&name))
                .item(rebase(&name));
            if !is_head {
                // Moves the branch to its upstream as last fetched, without checking it out.
                let label = gitti_core::branch_update::label(&name, upstream.as_deref());
                let why = c.ff_why.as_deref().map(gitti_core::branch_update::menu_reason);
                let n = name.clone();
                menu = menu.item(
                    item(why_label(label, why), app, move |this, w, cx| {
                        this.fast_forward_branch(n.clone(), w, cx)
                    })
                    .disabled(why.is_some()),
                );
            }
            menu = menu.separator();
            if let Some(remote) = default_remote(remotes) {
                let n = name.clone();
                let rm = remote.clone();
                menu = menu
                    .item(item(
                        format!("Push {name} to {remote}"),
                        app,
                        move |this, w, cx| {
                            let (n, rm) = (n.clone(), rm.clone());
                            this.git_push_op("Push", false, w, cx, move |r| {
                                r.push_branch(&rm, &n, true, false)
                            })
                        },
                    ))
                    .item({
                        let n = name.clone();
                        item(
                            format!("Force Push {name} to {remote} (with lease)…"),
                            app,
                            move |this, w, cx| {
                                // What the remote loses (with authors), the lease pinned
                                // to the remote branch as shown now.
                                let (n, rm) = (n.clone(), remote.clone());
                                this.plan_overwrite(
                                    rm,
                                    n.clone(),
                                    gitti_core::overwrite::Source::Branch(n),
                                    w,
                                    cx,
                                )
                            },
                        )
                    });
                if remotes.len() > 1 {
                    let app2 = app.clone();
                    let n = name.clone();
                    let remotes = remotes.to_vec();
                    menu = menu.submenu("Push to", window, cx, move |mut m, _, _| {
                        for rm in &remotes {
                            let (n, rm) = (n.clone(), rm.clone());
                            m = m.item(item(rm.clone(), &app2, move |this, w, cx| {
                                let (n, rm) = (n.clone(), rm.clone());
                                this.git_push_op("Push", false, w, cx, move |r| {
                                    r.push_branch(&rm, &n, true, false)
                                })
                            }));
                        }
                        m
                    });
                }
                // Remotes, name on the remote, upstream, force, tags, hooks.
                let n = name.clone();
                menu = menu.item(item("Push Options…", app, move |this, w, cx| {
                    this.push_dialog(Some(n.clone()), w, cx)
                }));
                menu = menu.separator();
            }
            menu = menu.item({
                let name = name.clone();
                let label = match upstream {
                    Some(u) => format!("Set Upstream… (now {u})"),
                    None => "Set Upstream…".to_string(),
                };
                item(label, app, move |this, w, cx| {
                    this.open_upstream_picker(name.clone(), w, cx)
                })
            });
            if upstream.is_some() {
                let n = name.clone();
                menu = menu.item(item("Unset Upstream", app, move |this, w, cx| {
                    let n = n.clone();
                    this.git_op("Unset upstream", w, cx, move |r| r.unset_upstream(&n))
                }));
            }
            let menu = menu.separator()
                .item(create_branch(&name))
                .item(create_tag(&name))
                .item({
                    let name = name.clone();
                    item(why("Add Worktree for This Branch…".into()), app, move |this, w, cx| {
                        let start = super::worktrees::WorktreeStart {
                            rev: name.clone(),
                            short: target.to_hex_with_len(7).to_string(),
                            subject: String::new(),
                        };
                        this.add_worktree_dialog(Some(start), name.clone(), w, cx)
                    })
                    .disabled(is_head || elsewhere.is_some())
                })
                .item(compare_item(app, target));
            let menu = match is_head {
                true => menu,
                false => menu.item(compare_head(&name)),
            }
            .item(super::reflog::reflog_item(app, &name));
            let menu = match is_head {
                // The checked-out branch can't be added into itself.
                true => menu,
                false => super::subtrees::ref_items(menu, app, &name, Some(target), None, window, cx),
            };
            menu.separator()
                .item({
                    let name = name.clone();
                    item("Rename…", app, move |this, w, cx| {
                        this.rename_branch_dialog(name.clone(), w, cx)
                    })
                })
                .item({
                    let name = name.clone();
                    item(why("Delete…".into()), app, move |this, w, cx| {
                        this.delete_branch(name.clone(), false, w, cx)
                    })
                    .disabled(is_head || elsewhere.is_some())
                })
                .item({
                    let name = name.clone();
                    item(why("Force Delete (unmerged)…".into()), app, move |this, w, cx| {
                        this.delete_branch(name.clone(), true, w, cx)
                    })
                    .disabled(is_head || elsewhere.is_some())
                })
                .separator()
                .item(copy_item("Copy Name", name))
        }
        RefKind::RemoteBranch => {
            let (remote, branch) = name
                .split_once('/')
                .map(|(a, b)| (a.to_string(), b.to_string()))
                .unwrap_or((String::new(), name.clone()));
            let upstream_of_head = {
                let (head, full) = (c.head.clone(), name.clone());
                let label = match &head {
                    Some(h) => format!("Set as Upstream of {h}"),
                    None => "Set as Upstream (HEAD is detached)".to_string(),
                };
                item(label, app, move |this, w, cx| {
                    if let Some(h) = head.clone() {
                        let full = full.clone();
                        this.git_op("Set upstream", w, cx, move |r| r.set_upstream(&h, &full))
                    }
                })
                .disabled(c.head.is_none())
            };
            let subtree_src = Some((remote.clone(), branch.clone()));
            let menu = menu.item({
                let name = name.clone();
                item(
                    format!("Checkout as local {branch}"),
                    app,
                    move |this, w, cx| {
                        this.checkout_ref(RefKind::RemoteBranch, name.clone(), w, cx)
                    },
                )
            })
            .item(merge(&name))
            .item(merge_dialog(&name))
            .item(rebase(&name))
            .separator()
            .item(create_branch(&name))
            .item(create_tag(&name))
            .item(upstream_of_head)
            .item(compare_item(app, target))
            .item(compare_head(&name))
            .item({
                // Moves the remote branch (push with lease); no local branch changes.
                let name = name.clone();
                item(format!("Reset {name} to Selected Commit…"), app, move |this, w, cx| {
                    this.reset_remote_to_selected(name.clone(), w, cx)
                })
            });
            // Its page on the server (from the last refresh's remotes, no git).
            let page = app
                .upgrade()
                .map(|a| gitti_core::web_page::remote_branch_page(&a.read(cx).remotes, &name))
                .unwrap_or(Err(gitti_core::web_page::NO_REMOTE));
            super::subtrees::ref_items(menu, app, &name, Some(target), subtree_src, window, cx)
            .item(web_page_item("Open Branch in Browser", page, app))
            .separator()
            .item(item(
                format!("Delete {branch} on {remote}…"),
                app,
                move |this, w, cx| {
                    let (remote, branch) = (remote.clone(), branch.clone());
                    this.confirm(
                        format!("Delete branch {branch} on remote {remote}?"),
                        Some("Runs git push --delete on the remote.".into()),
                        "Delete",
                        w,
                        cx,
                        move |this, w, cx| {
                            let (remote, branch) = (remote.clone(), branch.clone());
                            this.git_op("Delete remote branch", w, cx, move |r| {
                                r.delete_remote_branch(&remote, &branch)
                            })
                        },
                    )
                },
            ))
            .separator()
            .item(copy_item("Copy Name", name))
        }
        RefKind::Tag => {
            let menu = menu
                .item({
                    let name = name.clone();
                    item("Show Tag…", app, move |this, w, cx| this.show_tag(name.clone(), w, cx))
                })
                .separator()
                .item({
                    let name = name.clone();
                    item(
                        format!("Checkout {name} (detached)"),
                        app,
                        move |this, w, cx| {
                            this.switch_to(SwitchTarget::Detached(name.clone()), w, cx)
                        },
                    )
                })
                .item(merge(&name))
                .item(create_branch(&name))
                .item(compare_item(app, target));
            let mut menu = super::subtrees::ref_items(menu, app, &name, Some(target), None, window, cx).separator();
            for remote in remotes {
                let (n, rm) = (name.clone(), remote.clone());
                menu = menu.item(item(
                    format!("Push Tag to {remote}"),
                    app,
                    move |this, w, cx| {
                        let (n, rm) = (n.clone(), rm.clone());
                        this.git_push_op("Push tag", false, w, cx, move |r| r.push_tag(&rm, &n))
                    },
                ));
            }
            menu = menu.separator().item({
                let name = name.clone();
                let remotes = remotes.to_vec();
                item("Delete Tag…", app, move |this, w, cx| {
                    let name = name.clone();
                    this.confirm(
                        format!("Delete tag {name}?"),
                        Some(gitti_core::tag::delete_note(&name, &remotes)),
                        "Delete",
                        w,
                        cx,
                        move |this, w, cx| {
                            let name = name.clone();
                            this.git_op("Delete tag", w, cx, move |r| r.delete_tag(&name))
                        },
                    )
                })
            });
            for remote in remotes {
                let (n, rm) = (name.clone(), remote.clone());
                menu = menu.item(item(
                    format!("Delete Tag on {remote}…"),
                    app,
                    move |this, w, cx| {
                        let (n, rm) = (n.clone(), rm.clone());
                        this.confirm(
                            format!("Delete tag {n} on remote {rm}?"),
                            None,
                            "Delete",
                            w,
                            cx,
                            move |this, w, cx| {
                                let (n, rm) = (n.clone(), rm.clone());
                                this.git_op("Delete remote tag", w, cx, move |r| {
                                    r.delete_remote_tag(&rm, &n)
                                })
                            },
                        )
                    },
                ));
            }
            menu.separator().item(copy_item("Copy Name", name))
        }
        _ => menu,
    }
}

// ---------------------------------------------------------------------- remotes & sections

/// A remote's menu; `head` = the checked-out branch (`None`: detached).
pub(super) fn remote_menu(
    menu: PopupMenu,
    app: &AppHandle,
    remote: &RemoteInfo,
    head: Option<String>,
) -> PopupMenu {
    let name = remote.name.clone();
    let url = remote.fetch_url.clone();
    let push_label = match &head {
        Some(h) => format!("Push {h} to {name}"),
        None => format!("Push to {name} (HEAD is detached)"),
    };
    menu.item({
        let name = name.clone();
        item(format!("Fetch {name}"), app, move |this, w, cx| {
            let name = name.clone();
            this.git_op("Fetch", w, cx, move |r| r.fetch_remote(&name))
        })
    })
    .item({
        let name = name.clone();
        let why = head.is_none().then_some(gitti_core::availability::DETACHED);
        item(why_label(format!("Pull from {name}"), why), app, move |this, w, cx| {
            let name = name.clone();
            this.git_op("Pull", w, cx, move |r| r.pull_from_saved(&name))
        })
        .disabled(why.is_some())
    })
    .item({
        let name = name.clone();
        item(push_label, app, move |this, w, cx| {
            this.push_current_to(name.clone(), w, cx)
        })
        .disabled(head.is_none())
    })
    .item({
        let name = name.clone();
        item(format!("Prune Stale Branches of {name}"), app, move |this, w, cx| {
            let name = name.clone();
            this.git_op("Prune", w, cx, move |r| r.prune_remote(&name))
        })
    })
    .separator()
    .item(web_page_item("Open in Browser", gitti_core::web_page::of_remote(remote), app))
    .item(copy_item("Copy URL", url.clone()))
    .item({
        let (name, url) = (name.clone(), url.clone());
        item("Edit URL…", app, move |this, w, cx| {
            let name = name.clone();
            let spec = ModalSpec::new(format!("Edit URL of {name}"))
                .field("URL", url.clone())
                .ok("Save");
            this.open_modal(spec, w, cx, move |this, res, w, cx| {
                let url = res.values[0].trim().to_string();
                let name = name.clone();
                if !url.is_empty() {
                    this.git_op("Set URL", w, cx, move |r| r.set_remote_url(&name, &url))
                }
            })
        })
    })
    .item({
        let name = name.clone();
        item("Rename…", app, move |this, w, cx| {
            let old = name.clone();
            let spec = ModalSpec::new(format!("Rename remote {old}"))
                .field("New name", old.clone())
                .ok("Rename");
            this.open_modal(spec, w, cx, move |this, res, w, cx| {
                let new = res.values[0].trim().to_string();
                let old = old.clone();
                if !new.is_empty() && new != old {
                    this.git_op("Rename remote", w, cx, move |r| r.rename_remote(&old, &new))
                }
            })
        })
    })
    .item({
        let name = name.clone();
        item("Remove…", app, move |this, w, cx| {
            let name = name.clone();
            this.confirm(
                format!("Remove remote {name}?"),
                Some(
                    "Removes the remote and its remote-tracking branches (nothing on the server)."
                        .into(),
                ),
                "Remove",
                w,
                cx,
                move |this, w, cx| {
                    let name = name.clone();
                    this.git_op("Remove remote", w, cx, move |r| r.remove_remote(&name))
                },
            )
        })
    })
    .separator()
    .item(item("Add Remote…", app, |this, w, cx| {
        this.add_remote_dialog(w, cx)
    }))
}

/// A section header's menu (`key` = `branches`, `remotes`, …); `remotes` = the remote
/// names, `stashes` = how many there are.
pub(super) fn section_menu(
    menu: PopupMenu,
    app: &AppHandle,
    key: &str,
    remotes: &[String],
    stashes: usize,
    sorts: (gitti_core::branch_order::BranchSort, gitti_core::branch_order::BranchSort),
) -> PopupMenu {
    match key {
        "remotes" => {
            let menu = menu
                .item(item("Add Remote…", app, |this, w, cx| {
                    this.add_remote_dialog(w, cx)
                }))
                .item(item("Fetch All", app, |this, w, cx| {
                    this.git_op("Fetch", w, cx, |r| r.fetch())
                }));
            super::branch_list::sort_items(menu, app, true, sorts.1)
        }
        "stashes" => {
            let none = (stashes == 0).then_some(gitti_core::availability::NO_STASHES);
            menu.item(command_item("Stash Changes…", "StashChanges", app, |this, w, cx| {
                this.stash_dialog(w, cx)
            }))
            .item(command_item(
                "Stash Including Untracked",
                "StashIncludingUntracked",
                app,
                |this, w, cx| {
                    let flags = gitti_core::ops::StashFlags {
                        include_untracked: true,
                        ..Default::default()
                    };
                    this.git_op("Stash", w, cx, move |r| r.stash_save_with("", flags))
                },
            ))
            .separator()
            .item(
                item(why_label("Apply Latest Stash", none), app, |this, w, cx| {
                    this.latest_stash(false, w, cx)
                })
                .disabled(none.is_some()),
            )
            .item(
                item(why_label("Pop Latest Stash", none), app, |this, w, cx| {
                    this.latest_stash(true, w, cx)
                })
                .disabled(none.is_some()),
            )
            .item(
                item(why_label(gitti_core::stash::APPLY_LATEST_INDEX_LABEL, none), app, |this, w, cx| {
                    this.latest_stash_index(false, w, cx)
                })
                .disabled(none.is_some()),
            )
            .item(
                item(why_label(gitti_core::stash::POP_LATEST_INDEX_LABEL, none), app, |this, w, cx| {
                    this.latest_stash_index(true, w, cx)
                })
                .disabled(none.is_some()),
            )
        }
        "branches" => {
            let menu = menu
                .item(command_item("Create Branch at HEAD…", "CreateBranch", app, |this, w, cx| {
                    this.create_branch_dialog("HEAD".into(), "HEAD".into(), w, cx)
                }))
                .item(item("Switch Branch…", app, |this, w, cx| {
                    this.open_branch_switcher(w, cx)
                }));
            let menu = super::branch_list::delete_items(menu, app);
            let menu = super::branch_list::fast_forward_all_item(menu, app);
            super::branch_list::sort_items(menu, app, false, sorts.0)
        }
        "tags" => {
            let mut menu = menu.item(command_item("Create Tag at HEAD…", "CreateTag", app, |this, w, cx| {
                this.create_tag_dialog("HEAD".into(), "HEAD".into(), w, cx)
            }));
            for remote in remotes {
                let rm = remote.clone();
                menu = menu.item(item(
                    format!("Push All Tags to {remote}"),
                    app,
                    move |this, w, cx| {
                        let rm = rm.clone();
                        this.git_op("Push tags", w, cx, move |r| r.push_all_tags(&rm))
                    },
                ));
            }
            menu
        }
        "worktrees" => menu
            .item(command_item("Add Worktree…", "AddWorktree", app, |this, w, cx| {
                this.add_worktree_dialog(None, String::new(), w, cx)
            }))
            .item(command_item("Prune Worktrees", "PruneWorktrees", app, |this, w, cx| {
                this.prune_worktrees(w, cx)
            }))
            .item(command_item("Repair Worktrees…", "RepairWorktrees", app, |this, w, cx| {
                this.repair_worktrees_dialog(None, w, cx)
            })),
        "submodules" => super::submodules::section_menu(menu, app),
        "subtrees" => super::subtrees::section_menu(menu, app),
        _ => menu,
    }
}

/// A stash's menu (sidebar row, commit list row).
pub(super) fn stash_menu(menu: PopupMenu, app: &AppHandle, stash: StashRef) -> PopupMenu {
    let index = stash.index;
    menu.item(item("Apply", app, move |this, w, cx| {
        this.git_op("Stash apply", w, cx, move |r| r.stash_apply(stash, false))
    }))
    .item(item("Pop", app, move |this, w, cx| {
        this.git_op("Stash pop", w, cx, move |r| r.stash_apply(stash, true))
    }))
    .item(item(gitti_core::stash::APPLY_INDEX_LABEL, app, move |this, w, cx| {
        this.stash_index_dialog(stash, false, w, cx)
    }))
    .item(item(gitti_core::stash::POP_INDEX_LABEL, app, move |this, w, cx| {
        this.stash_index_dialog(stash, true, w, cx)
    }))
    .item(item("Create Branch from Stash…", app, move |this, w, cx| {
        this.stash_branch_dialog(stash, w, cx)
    }))
    .item(item("Rename…", app, move |this, w, cx| {
        this.rename_stash_dialog(stash, w, cx)
    }))
    .item(item("Copy Message", app, move |this, _, cx| {
        if let Some(s) = this.stashes.iter().find(|s| s.index == index) {
            cx.write_to_clipboard(ClipboardItem::new_string(s.message.clone()));
        }
    }))
    .separator()
    .item(item("Drop…", app, move |this, w, cx| {
        this.confirm(
            format!("Drop stash@{{{index}}}?"),
            Some("This cannot be undone.".into()),
            "Drop",
            w,
            cx,
            move |this, w, cx| this.git_op("Stash drop", w, cx, move |r| r.stash_drop(stash)),
        )
    }))
}

// ---------------------------------------------------------------------- dialogs & flows

impl GittiApp {
    /// Loads the message (and whether it may be rewritten), then edits it in a dialog.
    pub(super) fn edit_commit_message(
        &mut self,
        rev: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let task = cx.background_executor().spawn(async move {
            let id = gitti_core::ObjectId::from_hex(rev.as_bytes())
                .map_err(|e| anyhow::anyhow!("{rev}: {e}"))?;
            let message = repo.commit_details(id)?.message;
            anyhow::Ok((id, message, repo.reword_blocker(id)?))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| match result {
                Ok((_, _, Some(why))) => {
                    this.set_error(format!("Can't edit this commit message: {why}"));
                    cx.notify();
                }
                Ok((id, message, None)) => {
                    let short = id.to_hex_with_len(7).to_string();
                    let note = this.with_encoding_line(Some(
                        "Rewrites the commit (and the ones after it); it is not pushed yet.".into(),
                    ));
                    this.show_edit_modal(
                        &format!("Edit message of {short}"),
                        note,
                        message.trim_end().to_string(),
                        window,
                        cx,
                        move |this, text, w, cx| {
                            if text.trim().is_empty() {
                                this.set_error("The message must not be empty".into());
                                return;
                            }
                            this.git_op("Edit commit message", w, cx, move |r| {
                                r.reword(id, &text)
                            })
                        },
                    );
                    this.spell_check_modal_text(cx);
                }
                Err(e) => {
                    this.set_error(format!("{e:#}"));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn checkout_ref(
        &mut self,
        kind: RefKind,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if kind == RefKind::LocalBranch
            && let Some(wt) = self.other_worktree_of(&name)
        {
            let path = wt.path.clone();
            self.in_other_worktree_dialog(name, path, window, cx);
            return;
        }
        let target = match kind {
            RefKind::LocalBranch => SwitchTarget::Local(name),
            RefKind::RemoteBranch => SwitchTarget::Remote(name),
            RefKind::Tag => SwitchTarget::Detached(name),
            _ => return,
        };
        self.switch_to(target, window, cx);
    }

    /// Switches branch / detaches; if git refuses because of untracked files or local
    /// changes, asks whether to move them aside with stashes instead of failing.
    pub(super) fn switch_to(
        &mut self,
        target: SwitchTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = target.clone();
        self.run_op(
            "Checkout",
            true,
            window,
            cx,
            move |r| r.switch(&t),
            move |this, outcome, w, cx| match outcome {
                SwitchOutcome::Done(done) => this.set_info(done.status_line()),
                SwitchOutcome::Blocked(block) => this.switch_blocked_dialog(target, block, w, cx),
                SwitchOutcome::InOtherWorktree(path) => {
                    let name = target.name().to_string();
                    this.in_other_worktree_dialog(name, path, w, cx)
                }
            },
        );
    }

    /// git refused the switch: says what blocks it and offers the ways out
    /// ([`SwitchWay`]: stash, delete / discard, force), each explained.
    fn switch_blocked_dialog(
        &mut self,
        target: SwitchTarget,
        block: SwitchBlock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = target.name().to_string();
        let labels: Vec<&str> = SwitchWay::ALL.iter().map(|w| w.label(&block)).collect();
        let live_block = block.clone();
        let live_name = name.clone();
        let spec = ModalSpec::new(format!("Switch to {name}?"))
            .message(block.describe(&name))
            .options(&labels, 0)
            .live(move |res| {
                let way = SwitchWay::ALL[res.option.min(SwitchWay::ALL.len() - 1)];
                ModalLive {
                    text: way.explain(&live_block, &live_name),
                    ok_label: Some(way.label(&live_block).to_string()),
                    ..Default::default()
                }
            })
            .ok(SwitchWay::Stash.label(&block));
        self.open_modal(spec, window, cx, move |this, res, w, cx| {
            let way = SwitchWay::ALL[res.option.min(SwitchWay::ALL.len() - 1)];
            let (target, block) = (target.clone(), block.clone());
            this.git_op("Checkout", w, cx, move |r| r.switch_resolving(&target, &block, way))
        });
    }

    pub(super) fn create_branch_dialog(
        &mut self,
        start: String,
        start_label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let suggestion = start_label
            .split_once('/')
            .map(|(_, b)| b.to_string())
            .filter(|_| start_label != start || start_label.contains('/'))
            .unwrap_or_default();
        let spec = ModalSpec::new(format!("Create branch at {start_label}"))
            .field("Branch name", suggestion)
            .check("Check out after creating", true)
            .ok("Create");
        self.open_modal(spec, window, cx, move |this, res, w, cx| {
            let name = res.values[0].trim().to_string();
            let checkout = res.checks[0];
            let start = start.clone();
            if name.is_empty() {
                return;
            }
            this.git_op("Create branch", w, cx, move |r| {
                r.create_branch(&name, &start, checkout)?;
                Ok(format!("Created branch {name}"))
            })
        });
    }

    pub(super) fn rename_branch_dialog(
        &mut self,
        old: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let spec = ModalSpec::new(format!("Rename branch {old}"))
            .field("New name", old.clone())
            .ok("Rename");
        self.open_modal(spec, window, cx, move |this, res, w, cx| {
            let new = res.values[0].trim().to_string();
            let old = old.clone();
            if !new.is_empty() && new != old {
                this.git_op("Rename branch", w, cx, move |r| r.rename_branch(&old, &new))
            }
        });
    }

    pub(super) fn delete_branch(
        &mut self,
        name: String,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let detail = if force {
            "The branch may contain commits that are not merged anywhere — they will be lost."
        } else {
            "Only deletes the branch if it is fully merged."
        };
        self.confirm(
            format!("Delete branch {name}?"),
            Some(detail.into()),
            "Delete",
            window,
            cx,
            move |this, w, cx| {
                if force {
                    let name = name.clone();
                    this.git_op("Delete branch", w, cx, move |r| r.delete_branch(&name, true));
                    return;
                }
                let n = name.clone();
                this.run_op(
                    "Delete branch",
                    true,
                    w,
                    cx,
                    move |r| Ok(r.delete_branch_checked(&n)),
                    move |this, out, w, cx| match out {
                        BranchDeletion::Deleted(out) => {
                            this.set_info(last_line(&out, "Delete branch done"))
                        }
                        BranchDeletion::Failed(e) => this.set_error(e),
                        // Names the commits only this branch has.
                        BranchDeletion::NotMerged { branch, lost, more } => {
                            this.unmerged_branch_dialog(branch, lost, more, w, cx)
                        }
                    },
                );
            },
        );
    }

    /// A failed operation: git's refusal to merge unrelated histories (merge, pull) offers
    /// to merge anyway (the error itself is reported by `op_failed`).
    pub(super) fn offer_unrelated_merge(
        &mut self,
        e: &anyhow::Error,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(u) = e.downcast_ref::<UnrelatedHistories>() {
            let u = u.clone();
            let label = match u.retry {
                UnrelatedRetry::Merge { .. } => "Merge",
                UnrelatedRetry::Pull { .. } => "Pull",
            };
            let spec = ModalSpec::new("Unrelated histories")
                .message(u.describe())
                .ok("Merge anyway (allow unrelated histories)");
            self.open_modal(spec, window, cx, move |this, _, w, cx| {
                let u = u.clone();
                this.git_op(label, w, cx, move |r| u.retry(r))
            });
        }
    }

    /// Create Tag: whether git signs every new tag (`tag.gpgSign`, read in the background,
    /// no git) decides what the dialog says and offers ([`Self::open_create_tag_dialog`]).
    pub(super) fn create_tag_dialog(
        &mut self,
        rev: String,
        label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let job = cx.background_executor().spawn(async move { repo.tag_sign_config() });
        cx.spawn_in(window, async move |this, cx| {
            let config = job.await;
            this.update_in(cx, |this, window, cx| {
                this.open_create_tag_dialog(rev, label, config, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Create Tag dialog: the name, the message (a box of several lines; with one an
    /// annotated tag, without one a lightweight tag). With `signs` (`tag.gpgSign`) git signs
    /// every new tag, which needs a message: the dialog says so, Create is unavailable
    /// without one — git would ask an editor for it — unless "Don't sign this tag" is
    /// ticked (`--no-sign`). A git older than 2.23 ignores `tag.gpgSign`: the dialog says
    /// so and asks nothing more ([`gitti_core::tag::TagSignConfig::note`]).
    fn open_create_tag_dialog(
        &mut self,
        rev: String,
        label: String,
        config: gitti_core::tag::TagSignConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use gitti_core::tag::{self, TagSigning};
        let signs = config.signs();
        let mut spec = ModalSpec::new(format!("Create tag at {label}"))
            .message(config.note().unwrap_or_else(|| {
                "With a message (the box below, several lines welcome) it is an annotated tag \
                 (git tag -a: message, tagger and date of its own); without one a lightweight \
                 tag, only a name for the commit."
                    .to_string()
            }))
            .field("Tag name", "")
            .ok("Create");
        if signs {
            spec = spec.check(tag::NO_SIGN, false);
        }
        // A name git would refuse (an existing tag, an invalid name) is refused here first;
        // a signed tag without a message too.
        let refs = self.refs.clone();
        let spec = spec.live(move |res| {
            let blocked = tag::new_tag_problem(res.values.first().map_or("", |v| v.as_str()), &refs);
            if !signs {
                return ModalLive { blocked, ..Default::default() };
            }
            let message = res.text.as_deref().is_some_and(|t| !t.trim().is_empty());
            let unsigned = res.checks.first().copied().unwrap_or(false);
            match tag::signed_tag_plan(message, unsigned) {
                Some(plan) => ModalLive { text: plan.into(), blocked, ..Default::default() },
                None => ModalLive {
                    blocked: blocked.or_else(|| {
                        Some(format!(
                            "{} Write one in the box below, or tick “{}”.",
                            tag::NEEDS_MESSAGE,
                            tag::NO_SIGN
                        ))
                    }),
                    ..Default::default()
                },
            }
        });
        self.open_modal(spec, window, cx, move |this, res, w, cx| {
            let name = res.values[0].trim().to_string();
            let message = res.text.unwrap_or_default();
            let signing = if res.checks.first().copied().unwrap_or(false) {
                TagSigning::Unsigned
            } else {
                TagSigning::AsConfigured
            };
            let rev = rev.clone();
            if name.is_empty() {
                return;
            }
            this.git_op("Create tag", w, cx, move |r| {
                r.create_tag_with(&name, &rev, Some(&message), signing)?;
                Ok(format!("Created tag {name}"))
            })
        });
        // The message: multi-line (Enter in it starts a new line).
        self.add_modal_text_area(String::new(), window, cx);
    }

    pub(super) fn add_remote_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let default = if self.remotes.is_empty() {
            "origin"
        } else {
            ""
        };
        let spec = ModalSpec::new("Add remote")
            .field("Name", default)
            .field("URL", "")
            .check("Fetch after adding", true)
            .ok("Add");
        self.open_modal(spec, window, cx, |this, res, w, cx| {
            let name = res.values[0].trim().to_string();
            let url = res.values[1].trim().to_string();
            let fetch = res.checks[0];
            if name.is_empty() || url.is_empty() {
                return;
            }
            this.git_op("Add remote", w, cx, move |r| {
                r.add_remote(&name, &url)?;
                if fetch {
                    r.fetch_remote(&name)
                } else {
                    Ok(format!("Added remote {name}"))
                }
            })
        });
    }

    /// "Stash Changes…": all changes ([`Self::stash_paths_dialog`]).
    pub(super) fn stash_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stash_paths_dialog(Vec::new(), window, cx);
    }

    /// "Create Branch from Stash…": `git stash branch` — a new branch at the commit the
    /// stash was made on, checked out, the stash applied (and dropped when that worked);
    /// refused before anything changes when git would stop half-way
    /// (`Repo::stash_branch_refusal`).
    pub(super) fn stash_branch_dialog(
        &mut self,
        stash: StashRef,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let index = stash.index;
        let spec = ModalSpec::new(format!("Create branch from stash@{{{index}}}"))
            .message(gitti_core::stash::BRANCH_DIALOG_TEXT)
            .field("Branch name", "")
            .ok("Create Branch");
        self.open_modal(spec, window, cx, move |this, res, w, cx| {
            let name = res.values[0].trim().to_string();
            if name.is_empty() {
                return;
            }
            this.git_op("Create branch from stash", w, cx, move |r| {
                r.stash_branch(&name, stash)
            })
        });
    }

    /// Merge `target` into the current branch with options (fast-forward mode, squash, …).
    pub(super) fn merge_dialog(
        &mut self,
        target: String,
        label: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.head.branch.clone().unwrap_or("HEAD".into());
        let last = self.last_merge.clone();
        let mut spec = ModalSpec::new(format!("Merge {label} into {current}"))
            .field(gitti_core::ops::MERGE_MESSAGE_LABEL, "")
            .spell(0);
        for (label, on) in gitti_core::ops::MERGE_OPTION_LABELS.into_iter().zip(last.checks()) {
            spec = spec.check(label, on);
        }
        if let Some(line) = self.with_encoding_line(None) {
            spec = spec.message(line);
        }
        let spec = spec.ok("Merge");
        self.open_modal(spec, window, cx, move |this, res, w, cx| {
            let opts = MergeOptions::from_dialog(&res.checks, &res.values[0]);
            this.last_merge = MergeOptions {
                message: None,
                ..opts.clone()
            };
            let target = target.clone();
            this.git_op("Merge", w, cx, move |r| r.merge_with(&target, &opts))
        });
    }

    pub(super) fn cherry_pick_dialog(
        &mut self,
        rev: String,
        short: String,
        is_merge: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let last = self.last_cherry_pick;
        let mut spec = ModalSpec::new(format!("Cherry-pick {short}"))
            .check(
                "-x — append \"(cherry picked from commit …)\" to the message",
                last.record_origin,
            )
            .check(
                "--no-commit — apply the changes only; the message waits in the commit box",
                last.no_commit,
            )
            .ok("Cherry-pick");
        if is_merge {
            spec = spec.message("Merge commit: changes relative to its first parent are applied.");
        }
        self.open_modal(spec, window, cx, move |this, res, w, cx| {
            let opts = CherryPickOptions {
                record_origin: res.checks[0],
                no_commit: res.checks[1],
            };
            this.last_cherry_pick = opts;
            let rev = rev.clone();
            this.git_op("Cherry-pick", w, cx, move |r| {
                r.cherry_pick_with(&rev, is_merge, opts)
            })
        });
    }

    /// "Reset <branch> to …" with `mode`: soft and mixed lose nothing and run at once (the
    /// status says what happened); a hard reset first reads what it would lose (in the
    /// background) and asks with that ([`gitti_core::reset::ResetPlan`]).
    pub(super) fn reset_to(
        &mut self,
        rev: String,
        mode: ResetMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if mode != ResetMode::Hard {
            return self.git_op("Reset", window, cx, move |r| r.reset(&rev, mode));
        }
        let Some(repo) = self.repo.clone() else {
            return;
        };
        let job = cx.background_executor().spawn({
            let rev = rev.clone();
            async move { repo.reset_plan(&rev, mode) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(plan) => this.hard_reset_dialog(rev, plan, window, cx),
                    Err(e) => this.set_error(format!("{e:#}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The hard reset's dialog: what moves, which uncommitted changes are lost, which
    /// untracked files stay, where the commits that leave the branch are found again.
    fn hard_reset_dialog(
        &mut self,
        rev: String,
        plan: gitti_core::reset::ResetPlan,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut spec = ModalSpec::new(plan.title()).message(plan.describe()).ok(plan.ok_label());
        if !plan.lost().is_empty() {
            spec = spec.danger();
        }
        self.open_modal(spec, window, cx, move |this, _, w, cx| {
            this.git_op("Reset", w, cx, move |r| r.reset(&rev, ResetMode::Hard))
        });
    }
}

/// The repository name's menu (a right click on it in the toolbar): the statistics, the
/// folder in the file manager / a terminal, its path.
pub(super) fn repo_name_menu(menu: PopupMenu, app: &AppHandle, path: Option<String>) -> PopupMenu {
    let fm = gitti_core::desktop::file_manager_name();
    let menu = menu.item(command_item(
        gitti_core::repo_stats::MENU_LABEL,
        "RepositoryStatistics",
        app,
        |this, w, cx| this.show_repo_stats(w, cx),
    ));
    let Some(path) = path else {
        return menu;
    };
    menu.separator()
    .item(item(format!("Open in {fm}"), app, |_, w, cx| {
        w.dispatch_action(Box::new(crate::OpenInFileManager), cx)
    }))
    .item(item("Open in Terminal", app, |_, w, cx| {
        w.dispatch_action(Box::new(crate::OpenTerminal), cx)
    }))
    .item(copy_item("Copy Path", path))
}
