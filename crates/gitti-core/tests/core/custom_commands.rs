//! Custom commands against a real temporary repository: a git command with the selected
//! commit and file, a shell command whose file name tries to run something (it doesn't),
//! failures with their exit code and output, a working folder that is gone, and the Git
//! Log entries both kinds leave.

use gitti_core::Repo;
use gitti_core::custom_command::{self, Context, CustomCommand, Entry, Kind, Scope};

use crate::fixture_kit::{History, f, repo_with};

/// A file name that runs `echo hacked > pwned` if a shell ever reads it unquoted.
const NASTY: &str = "x'; echo hacked > pwned; '.txt";

fn fixture() -> (tempfile::TempDir, std::path::PathBuf, Repo, String) {
    let mut h = History::new();
    let c = h.commit("main", &[], "first commit", &[("a.txt", f("a\n")), (NASTY, f("n\n"))]);
    let (tmp, p, ids) = repo_with(&h);
    let repo = Repo::open(&p).unwrap();
    let id = ids[c].to_string();
    (tmp, p, repo, id)
}

fn entry(kind: Kind, command: &str) -> Entry {
    Entry {
        scope: Scope::Repo,
        cmd: CustomCommand {
            name: "Test".into(),
            kind,
            command: command.into(),
            ..CustomCommand::default()
        },
    }
}

#[gitti_test::test]
fn git_command_gets_the_selection_as_arguments() {
    let (_tmp, p, repo, id) = fixture();
    let mut ctx = Context::new(&p);
    ctx.values.commit = Some(id.clone());
    ctx.values.file = Some(NASTY.into());
    let e = entry(Kind::Git, "git log -1 --format=%s {commit} -- {file}");
    let prepared = custom_command::prepare(&e, &ctx).unwrap();
    let out = repo.run_custom(&prepared).unwrap();
    assert_eq!(out, "first commit");
    let log = repo.command_log().snapshot();
    let last = log.last().unwrap();
    assert!(last.user && last.program.is_none(), "{last:?}");
    assert_eq!(last.args, vec!["log", "-1", "--format=%s", id.as_str(), "--", NASTY]);

    // A failing git command: its exit code and git's words.
    let bad = custom_command::prepare(&entry(Kind::Git, "show no-such-rev"), &ctx).unwrap();
    let err = format!("{:#}", repo.run_custom(&bad).unwrap_err());
    assert!(err.contains("Test failed (git exited with 128)"), "{err}");
    assert!(err.contains("no-such-rev"), "{err}");
}

#[gitti_test::test]
fn shell_command_quotes_names_and_reports_failures() {
    let (_tmp, p, repo, _) = fixture();
    let mut ctx = Context::new(&p);
    ctx.values.file = Some(NASTY.into());
    ctx.values.branch = Some("main".into());
    // Bare and inside single quotes; on unix also inside double quotes. One shell start
    // each way (PowerShell takes long to start on Windows).
    let cmd = if cfg!(unix) {
        "echo {file} '{file}' \"{file}\"; exit 3"
    } else {
        "echo {file} '{file}'; exit 3"
    };
    let prepared = custom_command::prepare(&entry(Kind::Shell, cmd), &ctx).unwrap();
    let err = format!("{:#}", repo.run_custom(&prepared).unwrap_err());
    assert!(!p.join("pwned").exists(), "the file name ran as a command");
    let shell = custom_command::Shell::native().name();
    assert!(err.contains(&format!("Test failed ({shell} exited with 3)")), "{err}");
    assert!(err.contains(NASTY), "{err}");
    let log = repo.command_log().snapshot();
    let last = log.last().unwrap();
    assert_eq!(last.program.as_deref(), Some(shell));
    assert_eq!(last.code, 3);
    assert_eq!(last.command_line(), format!("{shell}: {}", prepared.line));
    assert!(last.output.contains(NASTY), "{}", last.output);

    // A working folder that is gone: said before anything runs.
    let mut gone = entry(Kind::Shell, "echo hi");
    gone.cmd.workdir = "no/such/dir".into();
    let prepared = custom_command::prepare(&gone, &ctx).unwrap();
    let err = format!("{:#}", repo.run_custom(&prepared).unwrap_err());
    assert!(err.contains("doesn't exist"), "{err}");
    assert_eq!(repo.command_log().snapshot().len(), log.len());
}

/// The runner env of a repository whose user started commands meet `editor` as
/// `$GIT_EDITOR` (beats the machine's own core.editor / $EDITOR), with an identity.
fn with_editor(p: &std::path::Path, editor: &str) -> Repo {
    let mut repo = Repo::open(p).unwrap();
    let env = [
        ("GIT_EDITOR", editor),
        ("GIT_AUTHOR_NAME", "Jane"),
        ("GIT_AUTHOR_EMAIL", "jane@example.com"),
        ("GIT_COMMITTER_NAME", "Jane"),
        ("GIT_COMMITTER_EMAIL", "jane@example.com"),
    ];
    repo.set_env(env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
    repo
}

/// `git commit` without -m from a custom command (and from a shell command line, and
/// typed): with a terminal editor git can't wait for, it fails at once and says what
/// happened and what to do — it never hangs.
#[gitti_test::test]
fn commit_without_message_fails_fast_with_a_terminal_editor() {
    let (_tmp, p, _, _) = fixture();
    let repo = with_editor(&p, "vim");
    let ctx = Context::new(&p);
    let want = "git wanted a text editor for a message, but `vim` (from $GIT_EDITOR) runs in a terminal";
    let git = custom_command::prepare(&entry(Kind::Git, "commit --allow-empty"), &ctx).unwrap();
    let err = format!("{:#}", repo.run_custom(&git).unwrap_err());
    assert!(err.contains(want) && err.contains("-m \"…\" or -F <file>"), "{err}");
    assert!(err.contains("set $GIT_EDITOR to one, e.g. GIT_EDITOR=\"code --wait\""), "{err}");
    let shell = custom_command::prepare(&entry(Kind::Shell, "git commit --allow-empty"), &ctx).unwrap();
    let err = format!("{:#}", repo.run_custom(&shell).unwrap_err());
    assert!(err.contains(want), "{err}");
    let err = format!("{:#}", repo.run_user_command(&["commit".into(), "--allow-empty".into()]).unwrap_err());
    assert!(err.contains(want), "{err}");
}

/// An editor with a window that carries its wait flag (here a stand-in named `code`
/// that writes the message): git uses it for a user's command.
#[cfg(unix)]
#[gitti_test::test]
fn commit_without_message_uses_a_window_editor_that_waits() {
    use std::os::unix::fs::PermissionsExt as _;
    let (tmp, p, _, _) = fixture();
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let code = bin.join("code");
    // git appends the file: `code --wait <file>`.
    std::fs::write(&code, "#!/bin/sh\nprintf 'From the editor\\n' > \"$2\"\n").unwrap();
    std::fs::set_permissions(&code, std::fs::Permissions::from_mode(0o755)).unwrap();
    let repo = with_editor(&p, &format!("{} --wait", code.display()));
    let ctx = Context::new(&p);
    let e = custom_command::prepare(&entry(Kind::Git, "commit --allow-empty -q"), &ctx).unwrap();
    repo.run_custom(&e).unwrap();
    let out = repo.run_user_command(&["log".into(), "-1".into(), "--format=%s".into()]).unwrap();
    assert_eq!(out, "From the editor");
    // Without its wait flag it would return before writing: refused, saying what to add.
    let repo = with_editor(&p, &code.display().to_string());
    let err = format!("{:#}", repo.run_custom(&e).unwrap_err());
    assert!(err.contains("returns at once without waiting for its window") && err.contains("add --wait"), "{err}");
}
