//! Palette ▸ Settings…: every setting gitty shares with gitti, in the order and with the
//! titles and texts of gitti's Settings view (`gitti_core::settings_rows`): "Title: value"
//! per row, what the row under the cursor does above the list. ⏎ changes it — a switch
//! flips, a choice takes the next value, a number is typed — and the list comes back with
//! the cursor on that row; the editor, terminal, keyboard layout, remembered choices,
//! known servers and custom commands open their own chooser.

use gitti_core::branch_order::BranchSort;
use gitti_core::list_layout::CommitListLayout;
use gitti_core::settings_rows::{self, Control, ROWS, Row};
use gitti_core::theme_choice::{Frontend, ThemeChoice};

use super::App;
use crate::modal::{Modal, PickItem};

/// The title of the list.
pub const TITLE: &str = "Settings (shared with gitti)";

impl App {
    pub(super) fn settings_palette_item(&self) -> PickItem {
        PickItem::new(
            "Settings…",
            "every setting shared with gitti, with its value",
            |app: &mut App| app.settings_list(None),
        )
    }

    /// The list, the cursor on row `at` (the one just changed).
    pub fn settings_list(&mut self, at: Option<&str>) {
        let items = ROWS
            .iter()
            .map(|row| {
                let id = row.id;
                PickItem::new(
                    format!("{}: {}", row.title, self.settings_row_value(row)),
                    format!("{} — {}", row.section.title(), self.settings_row_text(row)),
                    move |app: &mut App| app.settings_row_act(id),
                )
            })
            .collect();
        let mut modal = Modal::described(TITLE, items);
        if let Modal::Picker { cursor, .. } = &mut modal
            && let Some(at) = at
        {
            *cursor = ROWS.iter().position(|r| r.id == at).unwrap_or(0);
        }
        self.modal = Some(modal);
    }

    /// A row's value in words: the shared value, else what gitty knows of it.
    fn settings_row_value(&self, row: &Row) -> String {
        let now = self.current_settings();
        if let Some(v) = settings_rows::value(row.id, &now, Frontend::Gitty) {
            return v;
        }
        match row.id {
            "editor_command" => gitti_core::editor::effective_now(&self.editor_command, true).label(),
            "terminal_command" => gitti_core::terminal::cached().describe(self.terminal_command.trim()).0,
            "keyboard_layout" => crate::kb::layout().name().to_string(),
            "remembered" => match gitti_core::remembered::Stored::load(&self.repo).list().len() {
                0 => "nothing".into(),
                1 => "1 choice — Forget…".into(),
                n => format!("{n} choices — Forget…"),
            },
            "known_servers" => match gitti_core::forge::known_hosts().len() {
                0 => "none".into(),
                1 => "1 — Forget…".into(),
                n => format!("{n} — Forget…"),
            },
            "pane_sizes" => "Reset".into(),
            "custom_commands" => "Manage…".into(),
            _ => String::new(),
        }
    }

    /// A row's description, with what is gitty's own about it; the editor's and the
    /// terminal's add on lines of their own what runs now and where it comes from (the
    /// value is cut off in the row), the terminal's also why it can't start here.
    fn settings_row_text(&self, row: &Row) -> String {
        let mut text = row.text();
        let extra = match row.id {
            "spell_check" => " gitty keeps the value for gitti.",
            "editor_command" => " A terminal editor gets the terminal while it runs.",
            "terminal_command" => " From the palette (Open in Terminal) and the worktree / submodule menus.",
            _ => "",
        };
        text.push_str(extra);
        if row.id == "editor_command" {
            text.push('\n');
            text.push_str(&gitti_core::editor::effective_now(&self.editor_command, true).description());
        }
        if row.id == "terminal_command" {
            use gitti_core::terminal::{SystemHost, cached, problem};
            let det = cached();
            let command = self.terminal_command.trim();
            let env = std::env::var("GITTI_TERMINAL").ok().filter(|t| !t.trim().is_empty());
            text.push('\n');
            text.push_str(&det.now(command, env.as_deref()).now_line());
            let warning = match &env {
                Some(env) => problem(env, &SystemHost),
                None => det.problem(command, &SystemHost),
            };
            if let Some(w) = warning {
                text.push_str(&format!("\n⚠ {w}"));
            }
        }
        if row.control == Control::Stepper {
            text.push_str(" ⏎ asks for the number.");
        }
        text
    }

    /// ⏎ on row `id`.
    fn settings_row_act(&mut self, id: &'static str) {
        let back = |app: &mut App| app.settings_list(Some(id));
        match id {
            "theme" => {
                let next = next_of(&ThemeChoice::ALL, self.theme);
                self.set_theme(next);
            }
            "color_scheme" => {
                let next = gitti_core::scheme::next(&self.color_scheme).id.clone();
                self.set_color_scheme(&next);
            }
            "topo_order" => self.toggle_order(),
            "commit_list_layout" => self.set_list_layout(next_of(&CommitListLayout::ALL, self.opts.list_layout)),
            "show_sidebar" => self.toggle_sidebar(),
            "branch_sort" => self.set_branch_sort(false, next_of(&BranchSort::LOCAL, self.branches.sort)),
            "remote_branch_sort" => {
                self.set_branch_sort(true, next_of(&BranchSort::REMOTE, self.branches.remote_sort))
            }
            "show_main_worktree_alone" => self.toggle_main_worktree_alone(),
            "pane_sizes" => self.reset_pane_sizes(),
            "ignore_whitespace" => self.toggle_whitespace(),
            "wrap_lines" => self.toggle_wrap(),
            "diff_context" | "intraline_strength" => return self.settings_number(id),
            "syntax_highlight" => self.toggle_syntax(),
            "merge_single_view" => {
                self.merge_single = !self.merge_single;
                self.set_info(if self.merge_single {
                    "Merge view: only the result (ours and theirs folded)"
                } else {
                    "Merge view: ours, theirs and the result"
                });
            }
            "changes_as_tree" => self.toggle_changes_tree(),
            "tree_style" => self.toggle_tree_style(),
            "spell_check" => {
                self.set_info("Spell checking is gitti's (gitty has none): change it in gitti's Settings ▸ Editor & Tools");
                return;
            }
            "show_git_log" => self.toggle_log(),
            "log_show_reads" => {
                self.log_reads = !self.log_reads;
                self.set_info(if self.log_reads {
                    "Git log: read-only commands listed too"
                } else {
                    "Git log: only the commands that change something"
                });
            }
            "persist_git_log" => self.toggle_persist_log(),
            "editor_command" => return self.editor_chooser(),
            "terminal_command" => return self.terminal_chooser(),
            "custom_commands" => return self.custom_commands_manager(),
            "remembered" => return self.remembered_picker(),
            "known_servers" => return self.known_servers_picker(),
            "keyboard_layout" => return self.keyboard_layout_picker(),
            _ => return,
        }
        back(self);
    }

    /// Context lines / changed character strength, typed; back to the list after.
    fn settings_number(&mut self, id: &'static str) {
        let row = settings_rows::row_of(id);
        let (now, max) = match id {
            "diff_context" => (self.opts.context, gitti_core::repo::DiffOptions::MAX_CONTEXT),
            _ => (self.opts.intraline_strength, 100),
        };
        let current = now.to_string();
        self.modal = Some(
            Modal::input(row.title, vec![(row.title, current.as_str())], move |app: &mut App, values| {
                match values.first().and_then(|v| v.trim().trim_end_matches('%').trim().parse::<u32>().ok()) {
                    Some(n) => {
                        let n = n.min(max);
                        if id == "diff_context" {
                            app.change_context(n as i32 - app.opts.context as i32);
                        } else {
                            app.opts.intraline_strength = n;
                            app.step_intraline_strength(0);
                        }
                    }
                    None => app.set_info(format!("{}: a number from 0 to {max}", row.title)),
                }
                app.settings_list(Some(id));
            })
            .with_note(format!("{} From 0 to {max}.", row.text())),
        );
    }
}

/// The choice after `now` in `all` (the first after the last).
fn next_of<T: Copy + PartialEq>(all: &[T], now: T) -> T {
    let at = all.iter().position(|x| *x == now).map_or(0, |i| (i + 1) % all.len());
    all[at]
}
