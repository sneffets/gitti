//! The editor chooser (palette ▸ Choose Editor…): the shared setting `editor_command` of
//! "Open in Editor", as gitti's Settings ▸ Editor & Tools ▸ Editor sets it. The editors
//! found on this computer, "From the environment" (empty: `$VISUAL` / `$EDITOR`, else the
//! system's default app — `gitti_core::editor::effective`) and a typed command.

use gitti_core::editor::{Source, effective_now, installed_editors};

use super::App;
use crate::modal::{Modal, PickItem};

/// The Editor Command dialog's note: the command that opens a file at a line, how it is
/// written (one line each, `gitti_core::editor::COMMAND_HELP`, as gitti's chooser says
/// it), what a terminal editor does here.
fn command_note() -> String {
    let mut lines = vec!["The command that opens a file at a line.".to_string()];
    lines.extend(gitti_core::editor::COMMAND_HELP.iter().map(|l| format!("• {l}")));
    lines.push(
        "• A terminal editor gets gitty's terminal while it runs. Shared with gitti, which \
         needs a terminal around it (ghostty -e nvim +{line} {file})."
            .into(),
    );
    lines.join("\n")
}

impl App {
    /// The editor command in effect (setting, else `$VISUAL` / `$EDITOR`); empty: none
    /// (the system's default application opens files then).
    pub fn editor_template(&self) -> String {
        effective_now(&self.editor_command, true).command
    }

    /// Palette entry: Choose Editor…, naming the editor in effect.
    pub(super) fn editor_palette_item(&self) -> PickItem {
        let now = effective_now(&self.editor_command, true);
        PickItem::new(
            "Choose Editor…",
            format!("for Open in Editor (O) — now: {}", now.label()),
            |app: &mut App| app.editor_chooser(),
        )
    }

    /// "From the environment" first, the editors found on `PATH`, then "Custom Command…".
    pub fn editor_chooser(&mut self) {
        let current = self.editor_command.trim().to_string();
        let env = effective_now("", true);
        let mut items = Vec::new();
        let mut auto = PickItem::new(
            match env.source {
                Source::Env(var) => format!("From the Environment: {} (${var})", env.command),
                _ => "System Default".to_string(),
            },
            match env.source {
                Source::Env(_) => "empty setting: $VISUAL, else $EDITOR, as git uses them",
                _ => "no $VISUAL / $EDITOR set: the system's default app for the file",
            },
            |app: &mut App| app.set_editor_command(String::new()),
        );
        auto.strong = current.is_empty();
        items.push(auto);
        let path = std::env::var_os("PATH");
        let found = installed_editors(path.as_deref(), true);
        for &(name, command) in &found {
            let mut it = PickItem::new(name, command, move |app: &mut App| {
                app.set_editor_command(command.to_string())
            });
            it.strong = current == command;
            items.push(it);
        }
        let custom_now = !current.is_empty() && !found.iter().any(|(_, c)| *c == current);
        let mut custom = PickItem::new(
            "Custom Command…",
            if custom_now {
                format!("now: {current}")
            } else {
                "a command line, {file} and {line} replaced".to_string()
            },
            |app: &mut App| app.editor_command_dialog(),
        );
        custom.strong = custom_now;
        items.push(custom);
        self.modal = Some(Modal::picker("Choose Editor", items));
    }

    /// The editor command, typed.
    pub fn editor_command_dialog(&mut self) {
        let current = self.editor_command.clone();
        self.modal = Some(
            Modal::input("Editor Command", vec![("Command", current.as_str())], |app, values| {
                app.set_editor_command(values[0].trim().to_string())
            })
            .with_note(command_note())
            .with_live(|values, _| crate::modal::Live {
                text: effective_now(values.first().map(|v| v.trim()).unwrap_or(""), true).description(),
                ok_label: "Save".into(),
                ..Default::default()
            }),
        );
    }

    /// Stores the choice (shared with gitti) and says what Open in Editor runs now.
    fn set_editor_command(&mut self, command: String) {
        self.editor_command = command;
        let now = effective_now(&self.editor_command, true);
        self.set_info(format!("Open in Editor: {}", now.label()));
    }
}
