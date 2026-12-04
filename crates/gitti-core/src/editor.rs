//! "Open in Editor": the user's editor command (setting `editor_command`) with `{file}` and
//! `{line}` placeholders, e.g. `subl {file}:{line}`, `code -g {file}:{line}`,
//! `ghostty -e nvim +{line} {file}`. Without placeholders the file (with the line in the
//! syntax of well-known editors) is appended; an empty command uses the system's default
//! application for the file.

use std::ffi::OsString;
use std::path::Path;
use anyhow::{Context as _, Result};

use crate::ops::split_command_line;

/// The program and arguments that open `file` at `line` (1-based).
pub fn editor_argv(template: &str, file: &Path, line: u32) -> Result<Vec<String>> {
    let file_s = file.to_string_lossy().into_owned();
    let line = line.max(1);
    if template.trim().is_empty() {
        return Ok(system_opener(&file_s));
    }
    let mut argv = split_command_line(template);
    if argv.is_empty() {
        return Ok(system_opener(&file_s));
    }
    if template.contains("{file}") {
        for a in &mut argv {
            *a = a.replace("{file}", &file_s).replace("{line}", &line.to_string());
        }
        return Ok(argv);
    }
    let program = Path::new(&argv[0])
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match program.as_str() {
        "code" | "code-insiders" | "codium" | "cursor" | "windsurf" => {
            argv.extend(["-g".into(), format!("{file_s}:{line}")])
        }
        "subl" | "smerge" | "zed" | "zeditor" | "idea" | "clion" | "rustrover" | "fleet" => {
            argv.push(format!("{file_s}:{line}"))
        }
        "vim" | "nvim" | "vi" | "nano" | "emacs" | "emacsclient" | "kak" | "micro" | "mate" => {
            argv.extend([format!("+{line}"), file_s])
        }
        "hx" | "helix" => argv.push(format!("{file_s}:{line}")),
        _ => argv.push(file_s),
    }
    Ok(argv)
}

/// `argv` (from [`editor_argv`] for `file`) as the process gets it: where `file`'s name
/// is not UTF-8 (unix), the text shows it with U+FFFD — the editor gets its bytes.
pub fn os_argv(argv: &[String], file: &Path) -> Vec<OsString> {
    #[cfg(unix)]
    if file.to_str().is_none() {
        use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
        let shown = file.to_string_lossy();
        let raw = file.as_os_str().as_bytes();
        return argv
            .iter()
            .map(|a| {
                let mut out = Vec::with_capacity(a.len());
                let mut rest = a.as_str();
                while let Some(at) = rest.find(shown.as_ref()) {
                    out.extend_from_slice(&rest.as_bytes()[..at]);
                    out.extend_from_slice(raw);
                    rest = &rest[at + shown.len()..];
                }
                out.extend_from_slice(rest.as_bytes());
                OsString::from_vec(out)
            })
            .collect();
    }
    let _ = file;
    argv.iter().map(OsString::from).collect()
}

fn system_opener(file: &str) -> Vec<String> {
    if cfg!(target_os = "macos") {
        vec!["open".into(), file.into()]
    } else if cfg!(windows) {
        // `start` is a cmd builtin; the empty string is the window title.
        vec!["cmd".into(), "/c".into(), "start".into(), "".into(), file.into()]
    } else {
        vec!["xdg-open".into(), file.into()]
    }
}

/// Editors that run inside the terminal (gitty has to hand the terminal over and wait).
pub fn is_terminal_editor(argv: &[String]) -> bool {
    let program = argv
        .first()
        .and_then(|p| Path::new(p).file_stem())
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    // `emacs -nw` / `emacsclient -t` stay in the terminal (`-nw` used to count the other
    // way round, so `emacs -nw` was started detached without a terminal).
    let tty_flag = argv
        .iter()
        .skip(1)
        .any(|a| matches!(a.as_str(), "-nw" | "-t" | "--tty" | "--no-window-system"));
    let terminal = match program.as_str() {
        "vim" | "nvim" | "vi" | "nano" | "emacs" | "kak" | "micro" | "hx" | "helix" => true,
        "emacsclient" => tty_flag,
        _ => false,
    };
    terminal && !argv.iter().any(|a| a.contains('{'))
}

/// Starts the editor detached (GUI editors, terminal-emulator wrappers); `argv` as
/// [`os_argv`] gives it.
pub fn spawn_editor(argv: &[OsString], workdir: &Path) -> Result<()> {
    let program = argv.first().context("empty editor command")?;
    crate::desktop::spawn_detached(argv, workdir)
        .with_context(|| format!("cannot start editor `{}`", program.to_string_lossy()))
}

/// Where the command of "Open in Editor" comes from ([`effective`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// The setting `editor_command` (Settings ▸ Editor & Tools ▸ Editor, gitty's Choose
    /// Editor…).
    Setting,
    /// The environment variable `VISUAL` or `EDITOR` (the setting is empty), as git uses
    /// them.
    Env(&'static str),
    /// Neither: the system's default application for the file.
    System,
}

/// The editor command "Open in Editor" runs, and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Effective {
    /// Empty for [`Source::System`].
    pub command: String,
    pub source: Source,
    /// A `$VISUAL` / `$EDITOR` passed over because it is a terminal editor and the app has
    /// no terminal to give it (gitti): `(variable, value)`.
    pub skipped: Option<(&'static str, String)>,
}

impl Effective {
    /// For a chooser's label: "subl {file}:{line}", "vim (from $EDITOR)", "System default".
    pub fn label(&self) -> String {
        match &self.source {
            Source::Setting => self.command.clone(),
            Source::Env(var) => format!("{} (from ${var})", self.command),
            Source::System => "System default".into(),
        }
    }

    /// Where the command comes from, in words, for the line after it ("Runs now: `vim` —
    /// from $EDITOR (the setting is empty), as git does.").
    pub fn origin(&self) -> String {
        match &self.source {
            Source::Setting => "from this setting".into(),
            Source::Env(var) => format!("from ${var} (the setting is empty), as git does"),
            Source::System if self.skipped.is_some() => {
                "the setting is empty, no $VISUAL / $EDITOR that can run here".into()
            }
            Source::System => "the setting is empty, no $VISUAL / $EDITOR set".into(),
        }
    }

    /// What runs now, a line of its own: "Runs now: `subl` — from this setting.",
    /// "Runs now: the system's default app for the file — …".
    pub fn now_line(&self) -> String {
        match &self.source {
            Source::System => format!("Runs now: the system's default app for the file — {}.", self.origin()),
            _ => format!("Runs now: `{}` — {}.", self.command, self.origin()),
        }
    }

    /// The `$VISUAL` / `$EDITOR` passed over ([`Effective::skipped`]), a line of its own.
    pub fn skipped_note(&self) -> Option<String> {
        self.skipped.as_ref().map(|(var, value)| {
            format!(
                "${var} (`{value}`) is a terminal editor, which needs a terminal: gitty runs \
                 it, gitti passes it over. For gitti, set it with a terminal around it: \
                 ghostty -e nvim +{{line}} {{file}}."
            )
        })
    }

    /// What it does: [`Effective::now_line`], then [`Effective::skipped_note`] on a line of
    /// its own (the chooser's live text, gitty's Settings…).
    pub fn description(&self) -> String {
        let mut s = self.now_line();
        if let Some(note) = self.skipped_note() {
            s.push('\n');
            s.push_str(&note);
        }
        s
    }
}

/// How the editor command is written, one line each — for the choosers (gitti's Editor
/// dialog, gitty's Editor Command), where it is typed. A terminal editor's wrapper is each
/// app's own line.
pub const COMMAND_HELP: &[&str] = &[
    "{file} and {line} are replaced: subl {file}:{line} · code -g {file}:{line} · \
     nvim +{line} {file}.",
    "Known editors (code, subl, zed, nvim, …) also work without placeholders: the file and \
     line are added in their syntax.",
    "Empty: $VISUAL / $EDITOR as git uses them, else the system's default app.",
];

/// The editor command for "Open in Editor": the setting when set, else `$VISUAL`, else
/// `$EDITOR` (set but blank counts as unset), else the system's default app. Without a
/// terminal to hand over (`terminal_ok` false: gitti), a terminal editor from the
/// environment (`vim`, `nano`, …) is passed over — it could not run; the setting is taken
/// as it is (its own wrapper, e.g. `ghostty -e nvim`, or a clear error). Both apps use
/// this, so the same setting and environment pick the same editor wherever it can run.
pub fn effective(setting: &str, env: &dyn Fn(&str) -> Option<String>, terminal_ok: bool) -> Effective {
    if !setting.trim().is_empty() {
        return Effective {
            command: setting.to_string(),
            source: Source::Setting,
            skipped: None,
        };
    }
    let mut skipped = None;
    for var in ["VISUAL", "EDITOR"] {
        let Some(value) = env(var).filter(|v| !v.trim().is_empty()) else {
            continue;
        };
        if !terminal_ok && is_terminal_editor(&split_command_line(&value)) {
            skipped.get_or_insert((var, value));
            continue;
        }
        return Effective {
            command: value,
            source: Source::Env(var),
            skipped,
        };
    }
    Effective {
        command: String::new(),
        source: Source::System,
        skipped,
    }
}

/// [`effective`] with this process's environment.
pub fn effective_now(setting: &str, terminal_ok: bool) -> Effective {
    effective(setting, &|k| std::env::var(k).ok(), terminal_ok)
}

/// Editors a chooser offers when found on `PATH`: (name, command). The command is the bare
/// program: [`editor_argv`] adds the file and line in its syntax.
pub const KNOWN_EDITORS: &[(&str, &str)] = &[
    ("Visual Studio Code", "code"),
    ("Cursor", "cursor"),
    ("VSCodium", "codium"),
    ("Windsurf", "windsurf"),
    ("Zed", "zed"),
    ("subl", "subl"),
    ("TextMate", "mate"),
    ("Helix", "hx"),
    ("Neovim", "nvim"),
    ("Vim", "vim"),
    ("Emacs", "emacs"),
    ("Nano", "nano"),
    ("Micro", "micro"),
    ("Kakoune", "kak"),
];

/// The [`KNOWN_EDITORS`] found on `path` (the `PATH` value); `terminal_ok` false leaves
/// out the terminal editors (gitti has no terminal to give them).
pub fn installed_editors(path: Option<&std::ffi::OsStr>, terminal_ok: bool) -> Vec<(&'static str, &'static str)> {
    KNOWN_EDITORS
        .iter()
        .copied()
        .filter(|(_, cmd)| terminal_ok || !is_terminal_editor(&[cmd.to_string()]))
        .filter(|(_, cmd)| crate::terminal::find_on_path(cmd, path).is_some())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(t: &str) -> Vec<String> {
        editor_argv(t, Path::new("/r/src/a b.rs"), 42).unwrap()
    }

    #[gitti_test::test]
    fn placeholders_and_known_editors() {
        assert_eq!(argv("subl {file}:{line}"), ["subl", "/r/src/a b.rs:42"]);
        assert_eq!(
            argv("ghostty -e nvim +{line} {file}"),
            ["ghostty", "-e", "nvim", "+42", "/r/src/a b.rs"]
        );
        assert_eq!(argv("code"), ["code", "-g", "/r/src/a b.rs:42"]);
        assert_eq!(argv("/usr/local/bin/subl"), ["/usr/local/bin/subl", "/r/src/a b.rs:42"]);
        assert_eq!(argv("nvim"), ["nvim", "+42", "/r/src/a b.rs"]);
        assert_eq!(argv("myeditor --wait"), ["myeditor", "--wait", "/r/src/a b.rs"]);
        assert_eq!(argv("  ").last().map(String::as_str), Some("/r/src/a b.rs"));
        assert!(is_terminal_editor(&argv("nvim")));
        assert!(!is_terminal_editor(&argv("ghostty -e nvim +{line} {file}")));
        assert!(!is_terminal_editor(&argv("code")));
        // `-nw` keeps emacs in the terminal (the check was inverted).
        assert!(is_terminal_editor(&argv("emacs -nw")));
        assert!(is_terminal_editor(&argv("emacsclient -t")));
        assert!(!is_terminal_editor(&argv("emacsclient -c")));
    }

    /// A file name that is not UTF-8 reaches the editor as its bytes, wherever the
    /// template puts it.
    #[cfg(unix)]
    #[gitti_test::test]
    fn names_that_are_not_utf8_reach_the_editor_as_bytes() {
        use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
        let file = Path::new(std::ffi::OsStr::from_bytes(b"/r/caf\xe9.txt"));
        let argv = editor_argv("subl {file}:{line}", file, 3).unwrap();
        assert_eq!(argv, ["subl", "/r/caf\u{fffd}.txt:3"]);
        let os: Vec<Vec<u8>> = os_argv(&argv, file).into_iter().map(|a| a.into_vec()).collect();
        assert_eq!(os, [b"subl".to_vec(), b"/r/caf\xe9.txt:3".to_vec()]);
        let plain = Path::new("/r/a.txt");
        assert_eq!(os_argv(&editor_argv("nvim", plain, 1).unwrap(), plain), ["nvim", "+1", "/r/a.txt"]);
    }

    #[gitti_test::test]
    fn effective_command_setting_then_visual_then_editor() {
        let env = |visual: Option<&'static str>, editor: Option<&'static str>| {
            move |k: &str| match k {
                "VISUAL" => visual.map(String::from),
                "EDITOR" => editor.map(String::from),
                _ => None,
            }
        };
        let e = effective("subl", &env(Some("vim"), None), false);
        assert_eq!((e.command.as_str(), &e.source), ("subl", &Source::Setting));
        // gitty: as git, $VISUAL first.
        let e = effective("", &env(Some("vim"), Some("code -w")), true);
        assert_eq!((e.command.as_str(), &e.source), ("vim", &Source::Env("VISUAL")));
        assert_eq!(e.label(), "vim (from $VISUAL)");
        // gitti: no terminal for vim, $EDITOR's GUI editor instead.
        let e = effective("", &env(Some("vim"), Some("code -w")), false);
        assert_eq!((e.command.as_str(), &e.source), ("code -w", &Source::Env("EDITOR")));
        assert_eq!(e.skipped, Some(("VISUAL", "vim".to_string())));
        // Only a terminal editor: the system default, saying why.
        let e = effective("  ", &env(Some(""), Some("nano")), false);
        assert_eq!(e.source, Source::System);
        assert!(e.description().contains("$EDITOR (`nano`) is a terminal editor"), "{}", e.description());
        // Each on a line of its own: what runs, where from; the editor passed over.
        assert_eq!(
            e.now_line(),
            "Runs now: the system's default app for the file — the setting is empty, no \
             $VISUAL / $EDITOR that can run here."
        );
        assert_eq!(e.description().lines().count(), 2);
        let e = effective("", &env(Some("vim"), Some("code -w")), false);
        assert_eq!(
            e.now_line(),
            "Runs now: `code -w` — from $EDITOR (the setting is empty), as git does."
        );
        let e = effective("subl {file}:{line}", &env(None, None), false);
        assert_eq!(e.description(), "Runs now: `subl {file}:{line}` — from this setting.");
        let e = effective("", &env(None, None), true);
        assert_eq!((e.label().as_str(), e.skipped), ("System default", None));
    }

    #[gitti_test::test]
    fn installed_editors_found_on_path() {
        let dir = tempfile::tempdir().unwrap();
        for p in ["subl", "nvim"] {
            let f = dir.path().join(if cfg!(windows) { format!("{p}.exe") } else { p.to_string() });
            std::fs::write(&f, "").unwrap();
        }
        let path = dir.path().as_os_str();
        assert_eq!(installed_editors(Some(path), true), [("subl", "subl"), ("Neovim", "nvim")]);
        assert_eq!(installed_editors(Some(path), false), [("subl", "subl")]);
    }
}
