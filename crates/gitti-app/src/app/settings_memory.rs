//! What gitti (and gitty) remember on their own, shown in Settings with a way back: the
//! choices remembered for this repository and the known self-hosted servers (Git Config &
//! Identity), the dragged pane sizes (History & Sidebar ▸ Pane sizes, View ▸ Reset Pane
//! Sizes). The lists are read from the settings db when Settings opens and after a Forget,
//! not per frame.

use gitti_core::forge::HostEntry;
use gitti_core::remembered::{self, Kind, Remembered};
use gpui_kit::component::button::Button;
use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::GittiApp;
use super::picker::{PickerItem, item};
use super::settings_view::setting_row;
use crate::ResetPaneSizes;
use crate::button_look::ButtonLook as _;
use crate::probe::ProbeExt as _;
use crate::theme::Palette;

/// The lists as read last (`refresh_settings_memory`).
#[derive(Default)]
pub(super) struct SettingsMemory {
    remembered: Vec<Remembered>,
    hosts: Vec<(String, HostEntry)>,
}

impl GittiApp {
    pub(super) fn settings_memory_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ResetPaneSizes, _, cx| this.reset_pane_sizes(cx)))
    }

    pub(super) fn settings_memory_palette_items(&self) -> Vec<PickerItem> {
        vec![
            item(
                "Reset Pane Sizes",
                "sidebar, commit list and git log panel back to their default sizes",
                |t, _, cx| t.reset_pane_sizes(cx),
            )
            .act(&ResetPaneSizes),
        ]
    }

    /// Reads what is remembered for this repository and the known servers (db only).
    pub(super) fn refresh_settings_memory(&mut self) {
        self.settings_memory = SettingsMemory {
            remembered: self
                .repo
                .as_ref()
                .map(|r| remembered::Stored::load(r).list())
                .unwrap_or_default(),
            hosts: gitti_core::forge::known_hosts(),
        };
    }

    /// View ▸ Reset Pane Sizes, Settings ▸ History & Sidebar ▸ Pane sizes: the dragged
    /// sizes forgotten (shared with gitty), every tab back to the default arrangement.
    pub(super) fn reset_pane_sizes(&mut self, cx: &mut Context<Self>) {
        self.update_settings(cx, |s| {
            s.pane_sidebar = 0.;
            s.pane_list = 0.;
            s.pane_log = 0.;
        });
        // The panes keep their dragged sizes in these states (shared by all tabs): cleared,
        // the next frame lays them out from the (now default) settings.
        for state in [&self.panes.main, &self.panes.vertical, &self.panes.main_no_sidebar] {
            state.update(cx, |s, _| s.clear());
        }
        self.set_info("Pane sizes reset: sidebar, commit list and git log panel at their default sizes");
        cx.notify();
    }

    /// Forgets `kind` for this repository and takes it back here (sign off, pins).
    pub(super) fn forget_remembered(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let Some(repo) = self.repo.clone() else {
            return;
        };
        remembered::forget(&repo, kind);
        match kind {
            Kind::SignOff => self.set_sign_off_loaded(false, cx),
            Kind::PinnedBranches => self.reload_pins(cx),
            Kind::PullStrategy | Kind::PushChoices => {}
        }
        self.refresh_settings_memory();
        self.set_info(kind.forgotten());
        cx.notify();
    }

    /// Forgets what a self-hosted server is: asked / probed again when next used.
    pub(super) fn forget_known_host(&mut self, host: String, cx: &mut Context<Self>) {
        gitti_core::forge::forget_host(&host);
        self.refresh_settings_memory();
        self.set_info(format!("Forgot what {host} is: it is asked again when next used"));
        cx.notify();
    }

    /// Settings ▸ History & Sidebar ▸ Pane sizes.
    pub(super) fn settings_pane_sizes_row(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        setting_row(
            p,
            "Pane sizes",
            "The sidebar, commit list and git log panel as you dragged their edges — one \
             arrangement for every repository, shared with gitty. Reset: back to the default \
             sizes (View ▸ Reset Pane Sizes).",
            Button::new("reset-panes")
                .label("Reset")
                .sm()
                .probe("setting:reset-panes")
                .on_click(cx.listener(|this, _, _, cx| this.reset_pane_sizes(cx)))
                .into_any_element(),
        )
    }

    /// Settings ▸ Git Config & Identity: "Remembered for this repository" and "Known
    /// servers", each entry with what it does and its Forget.
    pub(super) fn settings_memory_rows(&self, p: &Palette, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mem = &self.settings_memory;
        let mut rows = vec![heading(
            p,
            "Remembered for this repository",
            if mem.remembered.is_empty() {
                remembered::NOTHING
            } else {
                "Choices gitti and gitty keep for this repository in their own settings (not \
                 in git's config); each changes what an action does without asking."
            },
        )];
        for r in &mem.remembered {
            let kind = r.kind;
            let id = SharedString::from(format!("forget-{kind:?}").to_lowercase());
            rows.push(setting_row(
                p,
                r.title(),
                &r.description(),
                Button::new(id.clone())
                    .label(kind.forget_label())
                    .sm()
                    .probe(id.to_string())
                    .on_click(cx.listener(move |this, _, _, cx| this.forget_remembered(kind, cx)))
                    .into_any_element(),
            ));
        }
        rows.push(heading(
            p,
            "Known servers",
            if mem.hosts.is_empty() {
                "None yet. When \"Get Signing Keys from the Remote's Server…\" meets a \
                 self-hosted server, what it is (GitLab, Gitea, …) is found out or asked once \
                 and kept here, for every repository and gitty."
            } else {
                "Self-hosted servers whose kind was found out or asked for \"Get Signing Keys \
                 from the Remote's Server…\" — for every repository, shared with gitty."
            },
        ));
        for (i, (host, entry)) in mem.hosts.iter().enumerate() {
            let id = SharedString::from(format!("forget-host-{i}"));
            let forget = host.clone();
            rows.push(setting_row(
                p,
                host,
                &format!(
                    "{}. {}",
                    gitti_core::forge::describe_host(entry),
                    gitti_core::forge::FORGET_HOST_EFFECT
                ),
                Button::new(id.clone())
                    .label("Forget")
                    .sm()
                    .probe(id.to_string())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.forget_known_host(forget.clone(), cx)
                    }))
                    .into_any_element(),
            ));
        }
        rows
    }
}

/// A group's title and what it is about, above its rows.
fn heading(p: &Palette, title: &str, description: &str) -> AnyElement {
    v_flex()
        .w_full()
        .pt_3()
        .gap(px(2.))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(p.text_strong)
                .child(title.to_string()),
        )
        .child(
            div()
                .text_color(p.text_muted)
                .whitespace_normal()
                .child(description.to_string()),
        )
        .into_any_element()
}
