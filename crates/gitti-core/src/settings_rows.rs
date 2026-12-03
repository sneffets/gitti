//! The rows of the settings both apps share — section, title, what it does, the value in
//! words — so gitti's Settings view and gitty's palette ▸ Settings… say the same thing.
//! gitti adds its own key hints and menu paths to a description (`settings_view.rs`);
//! gitty lists every row with its value and acts on ⏎ (toggles, steps, choosers).

use crate::branch_order::BranchSort;
use crate::list_layout::CommitListLayout;
use crate::store::SharedSettings;

/// The sections of gitti's Settings view, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Appearance,
    Lists,
    Diff,
    Tools,
    GitLog,
    Git,
    Shortcuts,
}

impl Section {
    pub const ALL: [Section; 7] = [
        Section::Appearance,
        Section::Lists,
        Section::Diff,
        Section::Tools,
        Section::GitLog,
        Section::Git,
        Section::Shortcuts,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::Appearance => "Appearance",
            Section::Lists => "History & Sidebar",
            Section::Diff => "Diff",
            Section::Tools => "Editor & Tools",
            Section::GitLog => "Git Command Log",
            Section::Git => "Git Config & Identity",
            Section::Shortcuts => "Keyboard Shortcuts",
        }
    }
}

/// How a row is changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// On / off.
    Switch,
    /// One of a few values (gitty: ⏎ takes the next one).
    Choice,
    /// A number stepped up / down.
    Stepper,
    /// A chooser or dialog of its own (editor, terminal, keyboard layout, …).
    Dialog,
    /// A button that does something once (Reset, Manage…).
    Action,
}

/// A shared setting's row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// Its id: the store key for a setting (`wrap_lines`), else a name of its own.
    pub id: &'static str,
    pub section: Section,
    pub title: &'static str,
    /// What it does, in plain words, without either app's keys or menu paths.
    pub description: &'static str,
    pub control: Control,
}

const fn row(
    id: &'static str,
    section: Section,
    title: &'static str,
    control: Control,
    description: &'static str,
) -> Row {
    Row {
        id,
        section,
        title,
        description,
        control,
    }
}

use Control::{Action, Choice, Dialog, Stepper, Switch};
use Section::{Appearance, Diff, GitLog, Lists, Shortcuts, Tools};

/// Every shared row, in the order of gitti's Settings view (gitti-only rows — font sizes,
/// text edge smoothing — are not here).
pub const ROWS: &[Row] = &[
    row(
        "theme",
        Appearance,
        "Theme",
        Choice,
        "Light or dark colours, or like the system (gitty: the terminal's background).",
    ),
    row(
        "color_scheme",
        Appearance,
        "Colour scheme",
        Choice,
        "The colours of every window, in its light and its dark half (Theme picks the half).",
    ),
    row(
        "topo_order",
        Lists,
        "Commit order",
        Choice,
        "Topological keeps branches together (like git log --graph); date sorts strictly by \
         commit time.",
    ),
    row(
        "commit_list_layout",
        Lists,
        "Commit list rows",
        Choice,
        "Subject, author and date in one row, or the subject on a line of its own with \
         badges, author and date below it. By width: two lines when the list is narrow (gitty \
         keeps one line and drops the author column).",
    ),
    row(
        "show_sidebar",
        Lists,
        "Sidebar",
        Switch,
        "Branches, remotes, tags and stashes on the left.",
    ),
    row(
        "branch_sort",
        Lists,
        "Branch order",
        Choice,
        "BRANCHES in the sidebar: by name, newest last commit first, or the ones you checked \
         out last first. Pinned branches stay on top.",
    ),
    row(
        "remote_branch_sort",
        Lists,
        "Remote branch order",
        Choice,
        "REMOTES in the sidebar: by name or newest last commit first.",
    ),
    row(
        "show_main_worktree_alone",
        Lists,
        "Show the main worktree when it is the only one",
        Switch,
        "The repository's folder under WORKTREES also without linked worktrees, for its menu: \
         Copy Path, Copy SHA, Open in Terminal, Reveal in {fm}.",
    ),
    row(
        "pane_sizes",
        Lists,
        "Pane sizes",
        Action,
        "The sidebar, commit list and git log panel as you dragged their edges — one \
         arrangement for every repository. Reset: back to the default sizes.",
    ),
    row(
        "ignore_whitespace",
        Diff,
        "Ignore whitespace changes",
        Switch,
        "git diff -w. Staging hunks / lines then stages only the visible changes.",
    ),
    row(
        "wrap_lines",
        Diff,
        "Wrap long lines",
        Switch,
        "Soft-wrap at word boundaries instead of cutting lines off.",
    ),
    row(
        "diff_context",
        Diff,
        "Context lines",
        Stepper,
        "Unchanged lines shown around each change, up to 20 (more: \"show more lines\" in the \
         diff, or Show Whole File). The working directory keeps at least 1 so line staging \
         works.",
    ),
    row(
        "syntax_highlight",
        Diff,
        "Syntax highlighting",
        Switch,
        "Tree-sitter highlighting of the complete old and new file versions.",
    ),
    row(
        "intraline_strength",
        Diff,
        "Highlight changed characters",
        Stepper,
        "How much the changed part of a similar - / + line pair is lightened (and its text \
         with it), in percent; 0 = off. With ignore whitespace on, whitespace changes are not \
         marked.",
    ),
    row(
        "merge_single_view",
        Diff,
        "Merge editor: show only the result",
        Switch,
        "The merge editor opens with the result alone; ours and theirs fold to a bar above it \
         that opens them again. The merge editor's Split / Single switch changes this too.",
    ),
    row(
        "changes_as_tree",
        Diff,
        "Changes as a tree of folders",
        Switch,
        "Every diff (working directory, commits, comparisons, stashes) lists its files under \
         folder rows that fold; the folder of the top row stays on top while scrolling.",
    ),
    row(
        "tree_style",
        Diff,
        "Tree with path headers (experiment)",
        Switch,
        "Folder rows drawn like file headers, each file by its name where it starts in the \
         whole path. Off: folders as bars, files indented.",
    ),
    row(
        "editor_command",
        Tools,
        "Editor",
        Dialog,
        "Command for \"Open in Editor\". {file} and {line} are replaced, e.g. subl \
         {file}:{line} · code -g {file}:{line}. Known editors (code, subl, zed, nvim, …) also \
         work without placeholders; empty = $VISUAL / $EDITOR as git uses them, else the \
         system's default app.",
    ),
    row(
        "terminal_command",
        Tools,
        "Terminal",
        Dialog,
        "\"Open in Terminal\" (repository, worktrees, submodules) opens it in that folder.",
    ),
    row(
        "spell_check",
        Tools,
        "Spell checking",
        Switch,
        "Underline misspelled words in commit, tag, merge and stash messages (gitti, with the \
         system's checker; gitty has none).",
    ),
    row(
        "custom_commands",
        Tools,
        "Custom commands",
        Action,
        "Your own commands for the menus and the palette, for every repository or only this \
         one.",
    ),
    row(
        "show_git_log",
        GitLog,
        "Show command log panel",
        Switch,
        "Every git command gitti and gitty run, with duration, exit code and output.",
    ),
    row(
        "log_show_reads",
        GitLog,
        "Also list read-only commands",
        Switch,
        "Queries such as status, diff and log next to the commands that change something.",
    ),
    row(
        "persist_git_log",
        GitLog,
        "Save log to disk",
        Switch,
        "One JSON-lines file per repository, written by gitti and gitty alike; the last \
         entries are shown again after a restart. Off: nothing more is written, the file \
         written so far stays.",
    ),
    row(
        "remembered",
        Section::Git,
        "Remembered for this repository",
        Action,
        "Choices gitti and gitty keep for this repository in their own settings (not in git's \
         config); each changes what an action does without asking.",
    ),
    row(
        "known_servers",
        Section::Git,
        "Known servers",
        Action,
        "Self-hosted servers whose kind was found out or asked for \"Get Signing Keys from \
         the Remote's Server…\", for every repository.",
    ),
    row(
        "keyboard_layout",
        Shortcuts,
        "Keyboard layout",
        Dialog,
        "Shortcuts are written for a US keyboard. Pick yours and the ones it can't type \
         without AltGr / Option (the brackets: next / previous file, tab) move to keys it has; \
         everything else stays, and menus, palette and this list show the new keys.",
    ),
];

impl Row {
    /// The description with `{fm}` as this platform's file manager ("Finder").
    pub fn text(&self) -> String {
        self.description
            .replace("{fm}", crate::desktop::file_manager_name())
    }
}

/// The row of `id`.
pub fn row_of(id: &str) -> &'static Row {
    ROWS.iter()
        .find(|r| r.id == id)
        .unwrap_or_else(|| panic!("no settings row {id}"))
}

/// "On" / "Off".
pub fn on_off(on: bool) -> &'static str {
    if on { "On" } else { "Off" }
}

/// The commit order's choice names.
pub fn commit_order_name(topo: bool) -> &'static str {
    if topo { "Topological" } else { "Date" }
}

/// The commit list layout's choice names in a settings row.
pub fn list_layout_name(l: CommitListLayout) -> &'static str {
    match l {
        CommitListLayout::Auto => "By width",
        CommitListLayout::OneLine => "One line",
        CommitListLayout::TwoLines => "Two lines",
    }
}

/// A branch order's choice name in a settings row.
pub fn branch_sort_name(b: BranchSort) -> &'static str {
    match b {
        BranchSort::Name => "Name",
        BranchSort::Date => "Last commit date",
        BranchSort::Recent => "Recently checked out",
    }
}

/// The value of row `id` in words from the shared settings (`None`: not one of them —
/// the frontend says it, e.g. the editor in effect, the keyboard layout).
pub fn value(id: &str, s: &SharedSettings, f: crate::theme_choice::Frontend) -> Option<String> {
    Some(match id {
        "theme" => s.theme.short_name(f).to_string(),
        "color_scheme" => crate::scheme::or_default(&s.color_scheme).name.clone(),
        "topo_order" => commit_order_name(s.topo_order).into(),
        "commit_list_layout" => list_layout_name(s.commit_list_layout).into(),
        "show_sidebar" => on_off(s.show_sidebar).into(),
        "branch_sort" => branch_sort_name(s.branch_sort).into(),
        "remote_branch_sort" => branch_sort_name(s.remote_branch_sort).into(),
        "show_main_worktree_alone" => on_off(s.show_main_worktree_alone).into(),
        "ignore_whitespace" => on_off(s.ignore_whitespace).into(),
        "wrap_lines" => on_off(s.wrap_lines).into(),
        "diff_context" => s.diff_context.min(crate::repo::DiffOptions::MAX_CONTEXT).to_string(),
        "syntax_highlight" => on_off(s.syntax_highlight).into(),
        "intraline_strength" => format!("{} %", s.intraline_strength),
        "merge_single_view" => on_off(s.merge_single_view).into(),
        "changes_as_tree" => on_off(s.changes_as_tree).into(),
        "tree_style" => on_off(s.tree_style == crate::rows::TreeStyle::PathHeaders).into(),
        "spell_check" => on_off(s.spell_check).into(),
        "show_git_log" => on_off(s.show_git_log).into(),
        "log_show_reads" => on_off(s.log_show_reads).into(),
        "persist_git_log" => on_off(s.persist_git_log).into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row has an id of its own and texts; the rows of a section are together, in
    /// the sections' order; every shared setting has a row.
    #[gitti_test::test]
    fn rows_are_complete_and_ordered() {
        let mut seen = std::collections::HashSet::new();
        let mut last = 0;
        for r in ROWS {
            assert!(seen.insert(r.id), "twice: {}", r.id);
            assert!(!r.title.is_empty() && r.description.ends_with('.'), "{r:?}");
            let at = Section::ALL.iter().position(|s| *s == r.section).unwrap();
            assert!(at >= last, "{} out of its section's order", r.id);
            last = at;
        }
        let json = serde_json::to_value(SharedSettings::default()).unwrap();
        for key in json.as_object().unwrap().keys() {
            assert!(seen.contains(key.as_str()), "shared setting {key} has no row");
        }
    }

    #[gitti_test::test]
    fn values_in_words() {
        use crate::theme_choice::Frontend::{Gitti, Gitty};
        let s = SharedSettings::default();
        assert_eq!(value("theme", &s, Gitti).as_deref(), Some("System"));
        assert_eq!(value("theme", &s, Gitty).as_deref(), Some("Auto"));
        assert_eq!(value("wrap_lines", &s, Gitty).as_deref(), Some("Off"));
        assert_eq!(value("diff_context", &s, Gitty).as_deref(), Some("3"));
        assert_eq!(value("commit_list_layout", &s, Gitty).as_deref(), Some("By width"));
        assert_eq!(value("editor_command", &s, Gitty), None);
        assert_eq!(value("color_scheme", &s, Gitty).as_deref(), Some("gitti"));
    }
}
