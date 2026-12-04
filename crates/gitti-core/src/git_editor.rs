//! The text editor of a git command the user starts — a typed command (`Git command…`), a
//! custom command, a shell command line — as opposed to gitti's own calls, which always pass
//! their message and keep [`crate::git_cli::NO_EDITOR`].
//!
//! git runs detached from any terminal ([`crate::git_cli`]), so an editor that needs one
//! (`vim`, `nano`, git's default `vi`) would wait for input forever. An editor with a window
//! that waits until it is closed (`code --wait`, `subl -w`, `notepad`) works without one:
//! such an editor is let through. Everything else gets the guard, which fails at once and
//! says on stderr why and what to do — only if git actually asks for an editor.
//!
//! The editor is found the way git finds it (`git var GIT_EDITOR`), without starting git:
//! `$GIT_EDITOR`, `core.editor`, `$VISUAL` (not when `$TERM` is unset or `dumb`), `$EDITOR`,
//! else `vi`; the to-do list of `rebase -i`: `$GIT_SEQUENCE_EDITOR`, `sequence.editor`, else
//! the editor.

use std::path::Path;

use crate::ops::split_command_line;

/// Where the editor command comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// An environment variable (`GIT_EDITOR`, `VISUAL`, `EDITOR`, `GIT_SEQUENCE_EDITOR`).
    Env(&'static str),
    /// A git config key (`core.editor`, `sequence.editor`).
    Config(&'static str),
    /// None set: git's built-in `vi`.
    Default,
}

impl Origin {
    /// "from $EDITOR", "from core.editor", "git's default: none of … is set".
    pub fn text(self) -> String {
        match self {
            Origin::Env(var) => format!("from ${var}"),
            Origin::Config(key) => format!("from {key}"),
            Origin::Default => {
                "git's default: none of $GIT_EDITOR, core.editor, $VISUAL, $EDITOR is set".into()
            }
        }
    }
}

/// The editor git would start, and where that comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub command: String,
    pub origin: Origin,
}

/// What an editor command does when git starts it without a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Class {
    /// A window that git waits for until it is closed: works.
    Waits,
    /// A window, but the command returns at once (its wait flag is missing): git would read
    /// the file before anything was written. `fix` says what to change (`add --wait`).
    ReturnsAtOnce { fix: String },
    /// Runs in a terminal: would wait forever.
    Terminal,
    /// Doesn't edit at all (`true`, `:`): git takes the text as it is — harmless.
    NoOp,
    /// Not known to have a window and to wait.
    Unknown,
}

/// How a known editor with a window waits until its file is closed.
enum Wait {
    /// Always (a new process per file).
    Always,
    /// With one of `long` or the short flag `short` (also combined: `subl -nw`); `suggest` is
    /// what to add.
    Flag { long: &'static [&'static str], short: Option<char>, suggest: &'static str },
    /// Unless one of `long` or `short` is given (`emacsclient -n`).
    Unless { long: &'static [&'static str], short: Option<char> },
}

/// Known editors with a window, by program name (lower case, without `.exe` / `.cmd`).
fn window_editor(program: &str) -> Option<Wait> {
    const WAIT: &[&str] = &["--wait"];
    Some(match program {
        // `code --wait` / `-w` (VS Code and its forks).
        "code" | "code-insiders" | "codium" | "vscodium" | "cursor" | "windsurf" => {
            Wait::Flag { long: WAIT, short: Some('w'), suggest: "--wait" }
        }
        "subl" | "mate" | "bbedit" => Wait::Flag { long: WAIT, short: Some('w'), suggest: "-w" },
        "zed" | "zeditor" | "atom" => Wait::Flag { long: WAIT, short: Some('w'), suggest: "--wait" },
        // `-s` / `--standalone`: a process of its own that ends with its window.
        "gedit" => Wait::Flag { long: &["--wait", "--standalone"], short: Some('w'), suggest: "--wait" },
        "kate" => Wait::Flag { long: &["--block"], short: Some('b'), suggest: "--block" },
        // gvim / MacVim fork into the background unless told not to.
        "gvim" | "mvim" => Wait::Flag { long: &["--nofork"], short: Some('f'), suggest: "-f" },
        "idea" | "idea64" | "clion" | "rustrover" | "pycharm" | "webstorm" | "goland" | "phpstorm" | "rider" => {
            Wait::Flag { long: WAIT, short: None, suggest: "--wait" }
        }
        // Without it the file goes to the running Notepad++ and the command returns.
        "notepad++" => Wait::Flag {
            long: &["-multiinst"],
            short: None,
            suggest: "-multiInst -notabbar -nosession -noPlugin",
        },
        // macOS `open -W -n -e` (TextEdit): `-W` waits for the app to quit.
        "open" => Wait::Flag { long: &["--wait-apps"], short: Some('W'), suggest: "-W -n" },
        "notepad" | "wordpad" => Wait::Always,
        // Waits for the server to finish the buffer (C-x #) unless -n.
        "emacsclient" => Wait::Unless { long: &["--no-wait"], short: Some('n') },
        _ => return None,
    })
}

/// Terminal editors besides [`crate::editor::is_terminal_editor`]'s.
const TERMINAL_EDITORS: &[&str] = &[
    "ed", "ex", "view", "pico", "joe", "jed", "ne", "mg", "mcedit", "jove", "vis", "zile", "nvi", "elvis",
];

/// `-w` / `--wait` (exactly) or a combined short flag holding `short` (`-nw`).
fn has_flag(args: &[String], long: &[&str], short: Option<char>) -> bool {
    args.iter().any(|a| {
        let lower = a.to_lowercase();
        long.contains(&lower.as_str())
            || short.is_some_and(|c| {
                a.strip_prefix('-')
                    .is_some_and(|f| !f.starts_with('-') && !f.is_empty() && f.chars().all(|x| x.is_ascii_alphabetic()) && f.contains(c))
            })
    })
}

/// What `command` (as git runs it: the shell, the file appended) does without a terminal.
pub fn classify(command: &str) -> Class {
    let mut argv = split_command_line(command);
    // Leading `VAR=value` words (the shell sets them for the program).
    while argv.first().is_some_and(|w| w.contains('=') && !w.starts_with('-') && !w.contains('/')) {
        argv.remove(0);
    }
    let Some(first) = argv.first() else {
        return Class::Unknown;
    };
    let program = Path::new(first)
        .file_name()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let program = ["exe", "cmd", "bat"]
        .iter()
        .find_map(|ext| program.strip_suffix(&format!(".{ext}")))
        .unwrap_or(&program)
        .to_string();
    let args = &argv[1..];
    if matches!(program.as_str(), "true" | ":") {
        return Class::NoOp;
    }
    if crate::editor::is_terminal_editor(&argv) || TERMINAL_EDITORS.contains(&program.as_str()) {
        return Class::Terminal;
    }
    match window_editor(&program) {
        Some(Wait::Always) => Class::Waits,
        Some(Wait::Flag { long, short, suggest }) => {
            if has_flag(args, long, short) {
                Class::Waits
            } else {
                Class::ReturnsAtOnce { fix: format!("add {suggest}") }
            }
        }
        Some(Wait::Unless { long, short }) => {
            if has_flag(args, long, short) {
                Class::ReturnsAtOnce { fix: format!("drop {}", short.map_or(long[0].to_string(), |c| format!("-{c}"))) }
            } else {
                Class::Waits
            }
        }
        None => Class::Unknown,
    }
}

/// `env` value of `name` when set and not blank.
fn var(env: &dyn Fn(&str) -> Option<String>, name: &'static str) -> Option<Resolved> {
    env(name)
        .filter(|v| !v.trim().is_empty())
        .map(|command| Resolved { command, origin: Origin::Env(name) })
}

/// The editor git would start for a message (git's `git_editor()`): `$GIT_EDITOR`,
/// `core.editor`, `$VISUAL` unless the terminal is dumb (`$TERM` unset or `dumb`, as from a
/// desktop launcher), `$EDITOR`, else `vi`.
pub fn resolve_editor(env: &dyn Fn(&str) -> Option<String>, core_editor: Option<&str>) -> Resolved {
    let dumb = env("TERM").is_none_or(|t| t == "dumb");
    var(env, "GIT_EDITOR")
        .or_else(|| {
            core_editor
                .filter(|v| !v.trim().is_empty())
                .map(|c| Resolved { command: c.to_string(), origin: Origin::Config("core.editor") })
        })
        .or_else(|| if dumb { None } else { var(env, "VISUAL") })
        .or_else(|| var(env, "EDITOR"))
        .unwrap_or(Resolved { command: "vi".into(), origin: Origin::Default })
}

/// The to-do list's own editor (`$GIT_SEQUENCE_EDITOR`, `sequence.editor`); `None`: git
/// takes [`resolve_editor`]'s.
pub fn resolve_sequence_editor(env: &dyn Fn(&str) -> Option<String>, sequence_editor: Option<&str>) -> Option<Resolved> {
    var(env, "GIT_SEQUENCE_EDITOR").or_else(|| {
        sequence_editor
            .filter(|v| !v.trim().is_empty())
            .map(|c| Resolved { command: c.to_string(), origin: Origin::Config("sequence.editor") })
    })
}

/// What git wants the editor for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// A message (commit, tag, merge, …).
    Message,
    /// The to-do list of `rebase -i`.
    TodoList,
}

/// Let git start the editor, or the guard with this message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// git starts this command (an editor with a window that waits, or one that doesn't edit).
    Use(String),
    /// The guard: git fails at once, saying this.
    Guard(String),
}

/// Examples of editors with a window and their wait flag, for the messages.
pub const WAITING_EXAMPLES: &str =
    "code --wait, subl -w, zed --wait, mate -w, bbedit -w, kate --block, gvim -f, notepad";

/// Where to change the editor that `r` came from: its variable, its config key, else
/// `core.editor` (beats `$VISUAL` / `$EDITOR`) — the to-do list's `sequence.editor` when it
/// has its own.
fn where_to_set(r: &Resolved) -> String {
    match r.origin {
        Origin::Env(v @ ("GIT_EDITOR" | "GIT_SEQUENCE_EDITOR")) => format!("${v}"),
        Origin::Config(key) => key.to_string(),
        _ => "core.editor".into(),
    }
}

/// Whether git may start `r` for `purpose`, or the guard's message: what happened and what to
/// do in plain words.
pub fn decide(r: &Resolved, purpose: Purpose) -> Decision {
    let class = classify(&r.command);
    if matches!(class, Class::Waits | Class::NoOp) {
        return Decision::Use(r.command.clone());
    }
    let (what, instead, empty) = match purpose {
        Purpose::Message => (
            "a text editor for a message",
            "give the message on the command line (-m \"…\" or -F <file>)",
            "an empty message and stop",
        ),
        Purpose::TodoList => (
            "an editor for the to-do list of rebase -i",
            "run the rebase without -i",
            "the to-do list unchanged",
        ),
    };
    let editor = format!("`{}` ({})", r.command.trim(), r.origin.text());
    let place = where_to_set(r);
    let set_example = match place.strip_prefix('$') {
        Some(v) => format!("set ${v} to one, e.g. {v}=\"code --wait\""),
        None => format!("set {place} to one, e.g. git config --global {place} \"code --wait\""),
    };
    let msg = match class {
        Class::ReturnsAtOnce { fix } => {
            // Where the command is written.
            let source = match r.origin {
                Origin::Env(v) => format!("${v}"),
                Origin::Config(k) => k.to_string(),
                Origin::Default => place,
            };
            format!(
                "git wanted {what}, but {editor} returns at once without waiting for its window, \
                 so git would get {empty}. In {source}, {fix} — or {instead}."
            )
        }
        Class::Terminal => format!(
            "git wanted {what}, but {editor} runs in a terminal, and git runs here without one. \
             Instead {instead}, or use an editor with a window that waits until it is closed: \
             {set_example}."
        ),
        _ => format!(
            "git wanted {what}, but {editor} is not an editor known to open a window and wait \
             until it is closed, and git runs here without a terminal: it could wait forever. \
             Instead {instead}, or use a known editor with its wait flag ({WAITING_EXAMPLES}): \
             {set_example}."
        ),
    };
    Decision::Guard(msg)
}

/// The editors of a user-started git command: for messages and for `rebase -i`'s to-do list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserEditors {
    pub editor: Decision,
    pub sequence: Decision,
}

impl UserEditors {
    /// From the environment `env` and the config values `core.editor` / `sequence.editor`.
    pub fn resolve(
        env: &dyn Fn(&str) -> Option<String>,
        core_editor: Option<&str>,
        sequence_editor: Option<&str>,
    ) -> Self {
        let editor = resolve_editor(env, core_editor);
        let sequence = resolve_sequence_editor(env, sequence_editor).unwrap_or_else(|| editor.clone());
        Self {
            editor: decide(&editor, Purpose::Message),
            sequence: decide(&sequence, Purpose::TodoList),
        }
    }

    /// The environment that makes git use them (after [`crate::git_cli::Git`]'s defaults).
    pub fn env(&self) -> Vec<(&'static str, String)> {
        use crate::git_cli::{NO_EDITOR, NO_EDITOR_VAR, NO_SEQUENCE_EDITOR, NO_SEQUENCE_EDITOR_VAR};
        let mut env = Vec::new();
        match &self.editor {
            Decision::Use(c) => env.push(("GIT_EDITOR", c.clone())),
            Decision::Guard(m) => {
                env.push(("GIT_EDITOR", NO_EDITOR.to_string()));
                env.push((NO_EDITOR_VAR, m.clone()));
            }
        }
        match &self.sequence {
            Decision::Use(c) => env.push(("GIT_SEQUENCE_EDITOR", c.clone())),
            Decision::Guard(m) => {
                env.push(("GIT_SEQUENCE_EDITOR", NO_SEQUENCE_EDITOR.to_string()));
                env.push((NO_SEQUENCE_EDITOR_VAR, m.clone()));
            }
        }
        env
    }
}

impl crate::Repo {
    /// The runner for a git command the user started (typed, custom, a shell command line):
    /// git may start the user's editor when it has a window that waits, else the guard says
    /// what to do ([`UserEditors`]). Reads `core.editor` / `sequence.editor` in process —
    /// no git.
    pub fn user_git(&self) -> crate::git_cli::Git {
        let git = self.git();
        let (core, sequence) = match self.gix_plain() {
            Ok(r) => {
                let c = r.config_snapshot();
                let get = |k: &str| c.string(k).map(|v| v.to_string());
                (get("core.editor"), get("sequence.editor"))
            }
            Err(_) => (None, None),
        };
        let editors = UserEditors::resolve(&|k| git.env_var(k), core.as_deref(), sequence.as_deref());
        let env = editors.env();
        let pairs: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
        git.with_env(&pairs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |k| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string())
    }

    #[gitti_test::test]
    fn classifies_editors_by_window_and_wait_flag() {
        for waits in [
            "code --wait",
            "code -w",
            "\"/Applications/Visual Studio Code.app/Contents/Resources/app/bin/code\" --wait",
            "subl -nw",
            "subl -n -w",
            "zed --wait",
            "mate -w",
            "bbedit --wait",
            "kate -b",
            "gvim -f",
            "notepad",
            "C:/Windows/System32/notepad.exe",
            "code.cmd --wait",
            "\"C:/Program Files/Notepad++/notepad++.exe\" -multiInst -notabbar -nosession -noPlugin",
            "emacsclient -c",
            "open -W -n -e",
            "idea --wait",
        ] {
            assert_eq!(classify(waits), Class::Waits, "{waits}");
        }
        assert_eq!(classify("code"), Class::ReturnsAtOnce { fix: "add --wait".into() });
        assert_eq!(classify("subl -n"), Class::ReturnsAtOnce { fix: "add -w".into() });
        assert_eq!(classify("emacsclient -n"), Class::ReturnsAtOnce { fix: "drop -n".into() });
        assert_eq!(classify("open -e"), Class::ReturnsAtOnce { fix: "add -W -n".into() });
        for terminal in ["vim", "nvim -u NONE", "vi", "nano", "emacs -nw", "emacsclient -t", "hx", "LANG=C vim", "ed"] {
            assert_eq!(classify(terminal), Class::Terminal, "{terminal}");
        }
        assert_eq!(classify("true"), Class::NoOp);
        assert_eq!(classify(":"), Class::NoOp);
        assert_eq!(classify("my-editor --wait"), Class::Unknown);
    }

    /// git's order: $GIT_EDITOR, core.editor, $VISUAL (only with a terminal that isn't
    /// dumb), $EDITOR, vi.
    #[gitti_test::test]
    fn resolves_the_editor_as_git_does() {
        let r = |pairs, core| resolve_editor(&env(pairs), core);
        assert_eq!(
            r(&[("GIT_EDITOR", "code -w"), ("EDITOR", "vim")], Some("subl -w")),
            Resolved { command: "code -w".into(), origin: Origin::Env("GIT_EDITOR") }
        );
        assert_eq!(r(&[("EDITOR", "vim")], Some("subl -w")).origin, Origin::Config("core.editor"));
        assert_eq!(r(&[("TERM", "xterm"), ("VISUAL", "zed -w"), ("EDITOR", "vim")], None).origin, Origin::Env("VISUAL"));
        // From a desktop launcher (no $TERM) git passes $VISUAL over.
        assert_eq!(r(&[("VISUAL", "zed -w"), ("EDITOR", "vim")], None).origin, Origin::Env("EDITOR"));
        assert_eq!(r(&[("GIT_EDITOR", " ")], Some("")), Resolved { command: "vi".into(), origin: Origin::Default });
        let s = resolve_sequence_editor(&env(&[]), Some("code --wait")).unwrap();
        assert_eq!(s.origin, Origin::Config("sequence.editor"));
        assert_eq!(resolve_sequence_editor(&env(&[("GIT_SEQUENCE_EDITOR", "")]), None), None);
    }

    /// A window editor with its wait flag is used; without it, a terminal editor and nothing
    /// set get the guard, saying what happened and what to do.
    #[gitti_test::test]
    fn decides_between_the_users_editor_and_the_guard() {
        let both = |pairs, core, seq| UserEditors::resolve(&env(pairs), core, seq);
        // GUI with its wait flag: used, for the to-do list too.
        let e = both(&[("EDITOR", "vim")], Some("code --wait"), None);
        assert_eq!(e.editor, Decision::Use("code --wait".into()));
        assert_eq!(e.sequence, Decision::Use("code --wait".into()));
        assert!(e.env().contains(&("GIT_SEQUENCE_EDITOR", "code --wait".into())));
        // GUI without it: guarded, saying it returns at once and what to add where.
        let Decision::Guard(m) = both(&[], Some("code"), None).editor else { panic!() };
        assert_eq!(
            m,
            "git wanted a text editor for a message, but `code` (from core.editor) returns at \
             once without waiting for its window, so git would get an empty message and stop. \
             In core.editor, add --wait — or give the message on the command line (-m \"…\" or \
             -F <file>)."
        );
        let Decision::Guard(m) = both(&[("EDITOR", "subl -n")], None, None).editor else { panic!() };
        assert!(m.contains("`subl -n` (from $EDITOR) returns at once") && m.contains("In $EDITOR, add -w — or"), "{m}");
        // A terminal editor: guarded.
        let e = both(&[("EDITOR", "vim")], None, None);
        let Decision::Guard(m) = &e.editor else { panic!() };
        assert_eq!(
            m,
            "git wanted a text editor for a message, but `vim` (from $EDITOR) runs in a \
             terminal, and git runs here without one. Instead give the message on the command \
             line (-m \"…\" or -F <file>), or use an editor with a window that waits until it \
             is closed: set core.editor to one, e.g. git config --global core.editor \"code \
             --wait\"."
        );
        let Decision::Guard(m) = &e.sequence else { panic!() };
        assert!(m.starts_with("git wanted an editor for the to-do list of rebase -i, but `vim`"), "{m}");
        assert!(m.contains("Instead run the rebase without -i"), "{m}");
        let Decision::Guard(first) = &e.editor else { panic!() };
        assert!(e.env().contains(&(crate::git_cli::NO_EDITOR_VAR, first.clone())));
        assert!(e.env().contains(&("GIT_SEQUENCE_EDITOR", crate::git_cli::NO_SEQUENCE_EDITOR.into())));
        // $GIT_EDITOR beats core.editor: the message names it.
        let Decision::Guard(m) = both(&[("GIT_EDITOR", "nano")], Some("code -w"), None).editor else { panic!() };
        assert!(m.contains("set $GIT_EDITOR to one, e.g. GIT_EDITOR=\"code --wait\""), "{m}");
        // Unset: git's vi.
        let Decision::Guard(m) = both(&[], None, None).editor else { panic!() };
        assert!(m.contains("`vi` (git's default: none of $GIT_EDITOR, core.editor, $VISUAL, $EDITOR is set)"), "{m}");
        // A sequence editor of its own decides alone.
        let e = both(&[("EDITOR", "vim")], None, Some("code -w"));
        assert!(matches!(e.editor, Decision::Guard(_)));
        assert_eq!(e.sequence, Decision::Use("code -w".into()));
        // An unknown editor: guarded.
        let Decision::Guard(m) = both(&[], Some("my-editor"), None).editor else { panic!() };
        assert!(m.contains("is not an editor known to open a window"), "{m}");
    }
}
