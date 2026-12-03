//! gitty — terminal UI for git on top of `gitti-core`, with gitti's look and keys.

mod app;
mod clipboard;
mod edit;
mod graph;
mod input;
mod kb;
mod merge;
mod message_view;
mod modal;
mod script;
mod sidebar;
mod theme;
mod ui;

use std::io::{BufWriter, Stdout, Write as _, stdout};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::sync::mpsc::{self, Receiver};

use anyhow::{Context as _, Result};
use gitti_core::Repo;
use gitti_core::askpass::AskpassServer;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
    EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags, PopKeyboardEnhancementFlags,
    PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::terminal::{
    BeginSynchronizedUpdate, Clear, ClearType, EndSynchronizedUpdate, EnterAlternateScreen,
};
use ratatui::crossterm::{execute, queue};

use crate::app::{App, Msg};

const USAGE: &str = "\
gitty — terminal git client (gitti's TUI sibling)

usage: gitty [PATH]    open the repository containing PATH (default: current directory)
       gitty --version
       gitty --licenses print the third-party licences of this binary

Press ? inside for the key bindings, ctrl-p for all commands.

Colours: 24-bit when COLORTERM=truecolor, 16 under TERM=linux / *-16color, else 256;
GITTY_COLORS=truecolor|256|16 overrides, NO_COLOR turns colours off.";

fn main() {
    // The binary doubles as git's askpass helper; must come first.
    if let Some(code) = gitti_core::askpass::run_client_if_requested() {
        std::process::exit(code);
    }
    // Panics also go to <config dir>/logs/panic.log (the terminal is restored first, see
    // `run_terminal`, whose hook runs this one afterwards).
    gitti_core::panic_log::install("gitty", env!("CARGO_PKG_VERSION"));
    // Many git processes at once (refresh); a low open-file limit (`fd_limit`).
    gitti_core::fd_limit::raise();
    // Command logs from before their redaction go, once per machine.
    gitti_core::redact::purge_unredacted_logs_in_config_dir();
    let result = run();
    // Settings writes are queued on a background thread: let the last ones land.
    gitti_core::store::flush();
    // Quit before the start was complete: keep what was measured.
    gitti_core::startup::abandon();
    if let Err(e) = result {
        eprintln!("gitty: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let arg = std::env::args().nth(1);
    match arg.as_deref() {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            let (version, build) = (env!("CARGO_PKG_VERSION"), env!("GITTI_BUILD"));
            println!("{}", gitti_core::about::version_line("gitty", version, build));
            return Ok(());
        }
        Some("--licenses" | "--licences") => {
            // Into a pager / `head` that quits early: no broken-pipe panic.
            use std::io::Write as _;
            let text = gitti_core::third_party::text("gitty");
            let _ = std::io::stdout().lock().write_all(text.as_bytes());
            return Ok(());
        }
        _ => {}
    }
    let script = std::env::var("GITTY_SCRIPT").ok();
    // Start-up timings; scripted runs would only bury the real starts.
    if script.is_none() {
        gitti_core::startup::begin("gitty", env!("CARGO_PKG_VERSION"));
    }
    // GIT_DIR / GIT_WORK_TREE this start has (checked when that folder opens).
    gitti_core::open_check::LaunchEnv::capture(arg.as_deref().map(std::path::Path::new));
    let path = arg.unwrap_or_else(|| ".".into());
    let mut repo = match Repo::open(&path) {
        Ok(repo) => repo,
        // A bare repository / no git: the message says what to do instead.
        Err(e) => match e.downcast_ref::<gitti_core::OpenError>() {
            Some(kind) => anyhow::bail!("{kind}"),
            None => return Err(e.context(format!("opening repository at {path}"))),
        },
    };

    let (tx, rx) = mpsc::channel::<Msg>();
    // Credential prompts (ssh passphrases, https passwords, host keys) come back to us
    // through the askpass helper and are answered in a dialog.
    let ask_tx = tx.clone();
    let askpass = AskpassServer::start(Arc::new(move |prompt| {
        let (reply_tx, reply_rx) = mpsc::channel();
        let asker = prompt.asker.clone();
        ask_tx.send(Msg::Ask(prompt, reply_tx)).ok()?;
        // A helper that went away (operation cancelled or over): its dialog closes.
        asker.wait(&reply_rx, || {
            let _ = ask_tx.send(Msg::AskGone);
        })
    }))?;
    repo.set_env(askpass.env());
    gitti_core::startup::mark("repository opened, askpass ready");
    let _ = gitti_core::startup::expect_tabs(1);
    let repo = Arc::new(repo);
    // Same log file as gitti, so both show each other's commands.
    repo.command_log()
        .set_file(gitti_core::paths::log_file_for(repo.workdir()));

    let fs_tx = tx.clone();
    let _watcher = gitti_core::watch::watch(repo.workdir(), move |c| {
        let _ = fs_tx.send(Msg::Fs(c));
    })
    .ok();

    let mut app = App::new(repo, tx.clone());
    // Its first report is still to come.
    app.watch_ready = _watcher.is_none();
    app.pal.depth = theme::ColorDepth::detect(script.is_some());
    if let Some(script) = script {
        // Scripted runs don't ask a terminal: `GITTY_TERMINAL_BG=light|dark` plays its answer.
        app.term_bg = match std::env::var("GITTY_TERMINAL_BG").as_deref() {
            Ok("light") => Some(theme::Appearance::Light),
            Ok("dark") => Some(theme::Appearance::Dark),
            _ => None,
        };
        app.apply_theme();
        // A script's outside writes (`write:`) must not come before the watches are in
        // place (macOS / Windows miss them then).
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while _watcher.as_ref().is_some_and(|w| !w.is_armed()) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        return script::run(app, rx, &script);
    }
    run_terminal(app, tx, rx)
}

fn run_terminal(mut app: App, tx: mpsc::Sender<Msg>, rx: Receiver<Msg>) -> Result<()> {
    // The terminal's background for the Auto theme, asked before anything else reads the
    // terminal's input (one round trip; dark when it doesn't say).
    app.term_bg = gitti_core::terminal_bg::detect();
    app.apply_theme();
    gitti_core::startup::mark("terminal background query");
    let enhanced = matches!(
        ratatui::crossterm::terminal::supports_keyboard_enhancement(),
        Ok(true)
    );
    // The query waits for the terminal's answer (long in terminals that never answer).
    gitti_core::startup::mark("terminal keyboard query");
    enter_tui(enhanced)?;
    let mut terminal = new_terminal()?;
    gitti_core::startup::mark("terminal ready");
    let restore = move || leave_tui(enhanced);
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore();
        hook(info);
    }));

    // Paused while a terminal editor owns the terminal (it must get the keys, not us).
    let paused = Arc::new(AtomicBool::new(false));
    let input_paused = paused.clone();
    std::thread::Builder::new()
        .name("gitty-input".into())
        .spawn(move || {
            loop {
                if input_paused.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                match event::poll(Duration::from_millis(50)) {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(_) => break,
                }
                let Ok(ev) = event::read() else { break };
                if tx.send(Msg::Term(ev)).is_err() {
                    break;
                }
            }
        })?;

    app.start();
    let result = event_loop(&mut terminal, &mut app, &rx, &paused, enhanced);
    restore();
    // The typed commit message is kept for the next start.
    app.save_draft_now();
    // A clone / init asked to switch: start over in the new repository.
    if result.is_ok()
        && let Some(path) = app.reopen.take()
    {
        app::reopen(&path).with_context(|| format!("restarting gitty in {}", path.display()))?;
    }
    result
}

/// Raw mode, alternate screen, mouse / focus / paste reporting (+ kitty keyboard flags).
fn enter_tui(enhanced: bool) -> Result<()> {
    ratatui::crossterm::terminal::enable_raw_mode()?;
    execute!(stdout(), EnterAlternateScreen)?;
    let _ = execute!(
        stdout(),
        EnableMouseCapture,
        EnableFocusChange,
        EnableBracketedPaste
    );
    if enhanced {
        // Distinguishes ctrl-enter / alt-enter etc. where the terminal supports it.
        let _ = execute!(
            stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        );
    }
    Ok(())
}

fn leave_tui(enhanced: bool) {
    if enhanced {
        let _ = execute!(stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        stdout(),
        DisableMouseCapture,
        DisableFocusChange,
        DisableBracketedPaste
    );
    ratatui::restore();
}

/// Runs a terminal editor (vim, nvim, …) with the terminal handed over, then takes it back.
fn run_terminal_editor(
    terminal: &mut Tui,
    app: &mut App,
    paused: &AtomicBool,
    enhanced: bool,
    argv: &[std::ffi::OsString],
    dir: &std::path::Path,
) -> Result<()> {
    let mut cmd = std::process::Command::new(&argv[0]);
    cmd.args(&argv[1..]).current_dir(dir);
    let status = with_terminal(terminal, paused, enhanced, &mut cmd)?;
    app.terminal_editor_done(&argv[0].to_string_lossy(), status);
    Ok(())
}

/// Runs `cmd` (a terminal editor, a terminal diff / merge tool) with the terminal handed
/// over until it exits, then takes the terminal back; its exit status.
fn with_terminal(
    terminal: &mut Tui,
    paused: &AtomicBool,
    enhanced: bool,
    cmd: &mut std::process::Command,
) -> Result<std::io::Result<std::process::ExitStatus>> {
    paused.store(true, Ordering::SeqCst);
    // Let the input thread leave its poll before the program reads the keyboard.
    std::thread::sleep(Duration::from_millis(80));
    leave_tui(enhanced);
    let status = cmd.status();
    enter_tui(enhanced)?;
    // A fresh terminal redraws everything; `Terminal::clear` would query the cursor position.
    execute!(stdout(), Clear(ClearType::All))?;
    *terminal = new_terminal()?;
    paused.store(false, Ordering::SeqCst);
    Ok(status)
}

type Tui = Terminal<CrosstermBackend<BufWriter<Stdout>>>;

/// One buffered write per frame: the terminal gets the whole frame at once instead of ~1 KB
/// chunks from the line-buffered stdout (matters most on terminals without synchronized
/// output, e.g. cmd / conhost).
fn new_terminal() -> Result<Tui> {
    Ok(Terminal::new(CrosstermBackend::new(BufWriter::with_capacity(1 << 20, stdout())))?)
}

fn event_loop(
    terminal: &mut Tui,
    app: &mut App,
    rx: &Receiver<Msg>,
    paused: &AtomicBool,
    enhanced: bool,
) -> Result<()> {
    let mut first_frame = true;
    loop {
        // Synchronized output: the terminal shows the frame at once instead of painting it
        // top to bottom while the bytes arrive (terminals without support ignore it). Begin,
        // frame and end leave in one buffered write.
        queue!(terminal.backend_mut(), BeginSynchronizedUpdate)?;
        terminal.draw(|f| ui::draw(f, app))?;
        queue!(terminal.backend_mut(), EndSynchronizedUpdate)?;
        terminal.backend_mut().flush()?;
        if std::mem::take(&mut first_frame)
            && let Some(record) = gitti_core::startup::first_frame()
        {
            // Completed the start (the repository was read before the first frame).
            app.startup_finished(&record);
            continue;
        }
        let msg = rx.recv()?;
        app.handle(msg);
        // Coalesce bursts (key repeat, fs events) into one frame.
        while let Ok(msg) = rx.try_recv() {
            app.handle(msg);
        }
        if let Some((argv, dir)) = app.run_in_terminal.take() {
            run_terminal_editor(terminal, app, paused, enhanced, &argv, &dir)?;
        }
        if let Some(run) = app.run_tool_in_terminal.take() {
            let start = std::time::Instant::now();
            let status = with_terminal(terminal, paused, enhanced, &mut run.command())?;
            app.terminal_tool_done(*run, status, start.elapsed());
        }
        if app.quit || app.reopen.is_some() {
            return Ok(());
        }
    }
}
