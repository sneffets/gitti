//! Files and folders dragged onto the window from outside (Finder, Explorer, a file
//! manager) — and paths the OS hands over (the Dock icon, "Open With"): each opens the
//! repository it belongs to (`gitti_core::open_target`), or switches to its tab.
//!
//! While such a drag is over the window, an overlay (probe `drop-overlay`) says per
//! repository what dropping does. It lies over everything, dialogs included, and takes the
//! drop itself; the window root takes one that comes before the overlay is drawn.
//! Resolving reads files only: hovering runs no git.
//!
//! Several items: each repository opens once, in drop order; the first one's tab is shown
//! (the user sees the tab of the item listed first, the others follow it in the tab bar)
//! and the others read their repository one at a time after it, as restored tabs do. A
//! dropped file with uncommitted changes is selected in its tab's working directory.

use std::path::{Path, PathBuf};

use gitti_core::open_target::{OpenTarget, resolve_all};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{Tab, Workspace};
use crate::app::GittiApp;
use crate::probe::ProbeExt as _;
use crate::theme::{PaletteExt as _, Settings};

/// Paths dragged over the window and what they open (resolved once per drag).
pub(super) struct FileDrag {
    paths: Vec<PathBuf>,
    targets: Vec<OpenTarget>,
}

/// What dropping does with `t`, in plain words. `open`: a tab shows it already;
/// `shown`: it is the one whose tab is shown afterwards (several targets).
fn drop_action(t: &OpenTarget, open: bool, shown: Option<bool>) -> String {
    let tab = match (open, shown) {
        (true, Some(false)) => "is already open in a tab",
        (true, _) => "switches to its tab",
        (false, Some(false)) => "opens in a new tab, behind the first",
        (false, _) => "opens in a new tab",
    };
    match t {
        OpenTarget::Repo { .. } => tab.to_string(),
        OpenTarget::Bare { .. } => format!("{tab}, which says how to get a working tree"),
        OpenTarget::NoRepo { .. } => {
            format!("{tab}, where you can initialize a repository")
        }
        OpenTarget::Unreadable { .. } => format!("{tab}, which shows the error"),
        OpenTarget::Missing { .. } => "is skipped".to_string(),
    }
}

/// The dropped file of `t`, if any (selected once its tab has read it).
fn dropped_file(t: &OpenTarget) -> Option<String> {
    match t {
        OpenTarget::Repo { file, .. } => file.clone(),
        _ => None,
    }
}

impl Workspace {
    /// Files dragged from outside are over the window at `paths`: the overlay shows what
    /// they open (resolved once per drag).
    pub(super) fn file_drag_over(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if self.file_drag.as_ref().is_some_and(|d| d.paths == paths) {
            return;
        }
        let targets = resolve_all(paths.iter().map(PathBuf::as_path));
        self.file_drag = Some(FileDrag { paths: paths.to_vec(), targets });
        cx.notify();
    }

    /// The drag left the window (or ended elsewhere): the overlay goes.
    pub(super) fn end_file_drag(&mut self, cx: &App) {
        if self.file_drag.is_some() && !cx.has_active_drag() {
            self.file_drag = None;
        }
    }

    fn tab_of(&self, path: &Path) -> Option<usize> {
        self.tabs.iter().position(|t| t.path == path)
    }

    /// Opens what `paths` belong to (dropped onto the window, the Dock icon, "Open
    /// With"): each repository once, the first one shown; the window comes to the front.
    pub fn open_dropped(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        self.file_drag = None;
        window.activate_window();
        let all = resolve_all(paths.iter().map(PathBuf::as_path));
        let missing: Vec<String> = all
            .iter()
            .filter(|t| matches!(t, OpenTarget::Missing { .. }))
            .map(|t| t.open_path().display().to_string())
            .collect();
        let targets: Vec<OpenTarget> =
            all.into_iter().filter(|t| !matches!(t, OpenTarget::Missing { .. })).collect();
        let Some((first, rest)) = targets.split_first() else {
            if let Some(app) = self.script_app() {
                let text = format!("Not found: {}", missing.join(", "));
                app.update(cx, |a, cx| a.drop_note(text, true, cx));
            }
            cx.notify();
            return;
        };
        self.open(first.open_path().to_path_buf(), window, cx);
        let shown = self.active_app();
        if let (Some(app), Some(file)) = (&shown, dropped_file(first)) {
            app.update(cx, |a, cx| a.reveal_dropped_file(file, cx));
        }
        // The others: tabs of their own that read their repository after the shown one.
        let (mut opened, mut already) = (Vec::new(), Vec::new());
        let mut queued = Vec::new();
        let settings = (!rest.is_empty()).then(Settings::load);
        for t in rest {
            let path = t.open_path().to_path_buf();
            let app = match self.tab_of(&path) {
                Some(ix) => {
                    already.push(t.label());
                    self.tabs[ix].app.clone()
                }
                None => {
                    if t.is_repo() && self.records_recent() {
                        crate::store::note_recent_repo(&path);
                    }
                    let (env, panes) = (self.askpass_env.clone(), self.panes.clone());
                    let settings = settings.clone().unwrap_or_default();
                    let app = cx.new(|cx| {
                        GittiApp::restored(path.clone(), env, panes, settings, window, cx)
                    });
                    self.watch_app(&app, window, cx);
                    self.tabs.push(Tab { path, app: app.clone() });
                    opened.push(t.label());
                    queued.push(app.downgrade());
                    app
                }
            };
            if let Some(file) = dropped_file(t) {
                app.update(cx, |a, cx| a.reveal_dropped_file(file, cx));
            }
        }
        self.load_queue.extend(queued);
        if self.loading.is_none() {
            self.loading = shown
                .as_ref()
                .filter(|a| a.read(cx).first_load_running())
                .map(|a| a.entity_id());
            if self.loading.is_none() {
                self.load_next_tab(window, cx);
            }
        }
        let mut note = Vec::new();
        if !opened.is_empty() {
            note.push(format!("Also opened in new tabs: {}.", opened.join(", ")));
        }
        if !already.is_empty() {
            note.push(format!("Already open: {}.", already.join(", ")));
        }
        if !missing.is_empty() {
            note.push(format!("Not found: {}.", missing.join(", ")));
        }
        if !note.is_empty()
            && let Some(app) = shown
        {
            app.update(cx, |a, cx| a.drop_note(note.join(" "), false, cx));
        }
        self.save();
        cx.notify();
    }

    /// The overlay's lines: per target its label and what dropping does (tests, script).
    fn drop_lines(&self, drag: &FileDrag) -> Vec<(String, String, Option<String>)> {
        let several = drag.targets.iter().filter(|t| !matches!(t, OpenTarget::Missing { .. })).count() > 1;
        let mut first = true;
        drag.targets
            .iter()
            .map(|t| {
                let missing = matches!(t, OpenTarget::Missing { .. });
                let shown = (several && !missing).then(|| std::mem::replace(&mut first, false));
                let open = self.tab_of(t.open_path()).is_some();
                let mut detail = dropped_file(t).map(|f| format!("Shows the changes of {f}, if it has any."));
                if detail.is_none() {
                    detail = t.note("gitti");
                }
                (t.label(), drop_action(t, open, shown), detail)
            })
            .collect()
    }

    /// The overlay's lines as `label — what happens` (`None`: no file drag), for tests.
    pub fn script_file_drag(&self) -> Option<Vec<String>> {
        let drag = self.file_drag.as_ref()?;
        Some(self.drop_lines(drag).into_iter().map(|(l, a, _)| format!("{l} — {a}")).collect())
    }

    /// The overlay while files dragged from outside are over the window: over everything
    /// (dialogs too), it takes the drop.
    pub(super) fn render_drop_overlay(&self, settings: &Settings, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drag = self.file_drag.as_ref()?;
        let p = cx.palette().clone();
        let lines = self.drop_lines(drag);
        let several = drag.targets.len() > 1;
        let items = lines.into_iter().enumerate().map(|(i, (label, action, detail))| {
            v_flex()
                .probe(format!("drop-target:{i}"))
                .w_full()
                .gap_0p5()
                .child(
                    div()
                        .text_color(p.text_strong)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(label),
                )
                .child(div().text_color(p.text).child(action))
                .when_some(detail, |d, text| {
                    d.child(div().text_color(p.text_muted).text_size(settings.ui_small()).child(text))
                })
        });
        let card = v_flex()
            .id("drop-card")
            .probe("drop-card")
            .w(rems(30.))
            .max_w(relative(0.9))
            .max_h(relative(0.85))
            .overflow_y_scroll()
            .p_4()
            .gap_3()
            .bg(p.bg_modal)
            .border_2()
            .border_dashed()
            .border_color(p.accent)
            .rounded_lg()
            .shadow_lg()
            .whitespace_normal()
            .text_size(settings.ui())
            .child(
                div()
                    .text_color(p.accent)
                    .font_weight(FontWeight::BOLD)
                    .child("Drop to open its repository"),
            )
            .when(several, |d| {
                d.child(div().text_color(p.text_muted).child(
                    "Each repository opens once; the first one's tab is shown.",
                ))
            })
            .children(items);
        let overlay = div()
            .id("drop-overlay")
            .probe("drop-overlay")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(hsla(0., 0., 0., 0.45))
            .occlude()
            .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                this.open_dropped(paths.paths(), window, cx)
            }))
            .child(card);
        Some(deferred(overlay).with_priority(100).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gitti_core::open_target::{OpenTarget, RepoKind};

    use super::drop_action;

    #[gitti_test::test]
    fn the_action_says_where_it_goes() {
        let repo = OpenTarget::Repo { root: PathBuf::from("/r/app"), kind: RepoKind::Main, file: None };
        assert_eq!(drop_action(&repo, false, None), "opens in a new tab");
        assert_eq!(drop_action(&repo, true, None), "switches to its tab");
        assert_eq!(drop_action(&repo, true, Some(true)), "switches to its tab");
        assert_eq!(drop_action(&repo, true, Some(false)), "is already open in a tab");
        assert_eq!(drop_action(&repo, false, Some(false)), "opens in a new tab, behind the first");
        let none = OpenTarget::NoRepo { folder: PathBuf::from("/r/docs") };
        assert_eq!(drop_action(&none, false, None), "opens in a new tab, where you can initialize a repository");
        let gone = OpenTarget::Missing { path: PathBuf::from("/r/gone") };
        assert_eq!(drop_action(&gone, false, None), "is skipped");
    }
}
