//! The theme (light / dark / like the OS, shared with gitty): View ▸ System / Light /
//! Dark Theme, the palette's entries and the row in Settings ▸ Appearance. Showing it is
//! app-wide (`theme::apply_theme`, run by `update_settings`).

use std::rc::Rc;

use gitti_core::theme_choice::{Frontend, ThemeChoice};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::GittiApp;
use super::picker::PickerItem;
use crate::probe::ProbeExt as _;
use crate::theme::{Palette, PaletteExt as _};
use crate::{ThemeDark, ThemeLight, ThemeSystem};

const F: Frontend = Frontend::Gitti;

impl GittiApp {
    /// Chooses the theme (stored, shared with gitty); every window shows it at once.
    pub(super) fn set_theme(&mut self, t: ThemeChoice, cx: &mut Context<Self>) {
        self.update_settings(cx, |s| s.theme = t);
        let shown = cx.palette().appearance;
        self.set_info(t.chosen_message(shown, F));
    }

    /// Registers the View menu's theme actions on the app's root element.
    pub(super) fn theme_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ThemeSystem, _, cx| {
            this.set_theme(ThemeChoice::System, cx)
        }))
        .on_action(cx.listener(|this, _: &ThemeLight, _, cx| this.set_theme(ThemeChoice::Light, cx)))
        .on_action(cx.listener(|this, _: &ThemeDark, _, cx| this.set_theme(ThemeChoice::Dark, cx)))
    }

    /// The palette's "… Theme" entries, the current choice marked.
    pub(super) fn theme_palette_items(&self) -> Vec<PickerItem> {
        let current = self.settings.theme;
        ThemeChoice::ALL
            .into_iter()
            .map(|t| {
                let action: &dyn Action = match t {
                    ThemeChoice::System => &ThemeSystem,
                    ThemeChoice::Light => &ThemeLight,
                    ThemeChoice::Dark => &ThemeDark,
                };
                PickerItem {
                    label: t.palette_label(current, F),
                    detail: t.description(F).to_string(),
                    keys: String::new(),
                    color: None,
                    run: Rc::new(move |a: &mut GittiApp, _: &mut Window, cx: &mut Context<GittiApp>| {
                        a.set_theme(t, cx)
                    }),
                    action: None,
                }
                .act(action)
            })
            .collect()
    }

    /// Settings ▸ Appearance ▸ Theme: one chip per choice.
    pub(super) fn settings_theme(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings.theme;
        let mut chips = h_flex().flex_wrap().gap_1();
        for t in ThemeChoice::ALL {
            let active = t == current;
            let id = SharedString::from(format!("theme-{}", t.short_name(F).to_lowercase()));
            chips = chips.child(
                div()
                    .id(id.clone())
                    .probe(id.to_string())
                    .px_3()
                    .py_1()
                    .cursor_pointer()
                    .when(active, |d| d.bg(p.accent).text_color(p.accent_text))
                    .when(!active, |d| {
                        d.bg(p.bg_list)
                            .text_color(p.text)
                            .hover(|s| s.bg(p.bg_list_hover))
                    })
                    .child(t.short_name(F))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.settings.theme != t {
                            this.set_theme(t, cx);
                        }
                    })),
            );
        }
        v_flex()
            .w_full()
            .gap_2()
            .py_1()
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(div().text_color(p.text_strong).child("Theme"))
                    .child(
                        div()
                            .text_color(p.text_muted)
                            .whitespace_normal()
                            .child(
                                "Light or dark colours. System follows the operating system's \
                                 setting, also when it changes while gitti runs. Shared with \
                                 gitty, where System means the terminal's background.",
                            ),
                    ),
            )
            .child(chips)
            .into_any_element()
    }
}
