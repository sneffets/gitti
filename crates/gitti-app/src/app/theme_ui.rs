//! The theme (light / dark / like the OS) and the colour scheme, both shared with gitty:
//! View ▸ System / Light / Dark Theme and View ▸ Colour Scheme ▸, the palette's entries and
//! the rows in Settings ▸ Appearance. Showing them is app-wide (`theme::apply_theme`, run
//! by `update_settings`).

use std::rc::Rc;

use gitti_core::scheme;
use gitti_core::theme_choice::{Frontend, ThemeChoice};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::GittiApp;
use super::picker::PickerItem;
use crate::probe::ProbeExt as _;
use crate::theme::{Palette, PaletteExt as _};
use crate::{SetColourScheme, ThemeDark, ThemeLight, ThemeSystem};

const F: Frontend = Frontend::Gitti;

impl GittiApp {
    /// Chooses the theme (stored, shared with gitty); every window shows it at once.
    pub(super) fn set_theme(&mut self, t: ThemeChoice, cx: &mut Context<Self>) {
        self.update_settings(cx, |s| s.theme = t);
        let shown = cx.palette().appearance;
        self.set_info(t.chosen_message(shown, F));
    }

    /// Chooses colour scheme `id` (stored, shared with gitty); every window shows it at
    /// once.
    pub(super) fn set_color_scheme(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(s) = scheme::find(id) else {
            self.set_info(scheme::unknown_message(id));
            return;
        };
        self.update_settings(cx, |st| st.color_scheme = s.id.clone());
        self.set_info(s.chosen_message());
    }

    /// Registers the View menu's theme and colour scheme actions on the app's root element.
    pub(super) fn theme_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
        root.on_action(cx.listener(|this, _: &ThemeSystem, _, cx| {
            this.set_theme(ThemeChoice::System, cx)
        }))
        .on_action(cx.listener(|this, _: &ThemeLight, _, cx| this.set_theme(ThemeChoice::Light, cx)))
        .on_action(cx.listener(|this, _: &ThemeDark, _, cx| this.set_theme(ThemeChoice::Dark, cx)))
        .on_action(cx.listener(|this, a: &SetColourScheme, _, cx| {
            this.set_color_scheme(&a.id, cx)
        }))
    }

    /// The palette's "Colour Scheme: …" entries (the current one marked, a swatch of its
    /// accent in the shown half) and "Next Colour Scheme".
    pub(super) fn scheme_palette_items(&self, shown: gitti_core::theme_choice::Appearance) -> Vec<PickerItem> {
        let current = self.settings.color_scheme.clone();
        let next = scheme::next(&current);
        let mut items: Vec<PickerItem> = scheme::all()
            .iter()
            .map(|s| {
                let id = s.id.clone();
                PickerItem {
                    label: s.palette_label(&current),
                    detail: s.summary.clone(),
                    keys: String::new(),
                    color: Some(gpui_kit::rgb(s.colours(shown).accent).into()),
                    run: Rc::new(move |a: &mut GittiApp, _: &mut Window, cx: &mut Context<GittiApp>| {
                        a.set_color_scheme(&id, cx)
                    }),
                    action: None,
                }
                .act(&SetColourScheme { id: s.id.clone() })
            })
            .collect();
        let next_id = next.id.clone();
        items.push(PickerItem {
            label: "Next Colour Scheme".into(),
            detail: next.name.clone(),
            keys: String::new(),
            color: None,
            run: Rc::new(move |a: &mut GittiApp, _: &mut Window, cx: &mut Context<GittiApp>| {
                a.set_color_scheme(&next_id, cx)
            }),
            action: None,
        });
        items
    }

    /// Settings ▸ Appearance ▸ Colour scheme: one row per scheme with a strip of its
    /// colours in the shown half (ground, text, accent, added, removed, lanes); a click
    /// chooses it.
    pub(super) fn settings_color_scheme(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let current = self.settings.color_scheme.clone();
        let known = scheme::find(&current).is_some();
        let shown = p.appearance;
        let mut list = v_flex().w_full().gap(px(2.)).probe("scheme-list");
        for s in scheme::all() {
            let chosen = s.id == current || (!known && s.id == scheme::DEFAULT);
            let strip = s.strip(shown);
            let swatches = h_flex()
                .flex_none()
                .gap(px(3.))
                .p(px(3.))
                .bg(gpui_kit::rgb(strip[0]))
                .border_1()
                .border_color(p.border)
                .children(strip[1..].iter().map(|c| {
                    div().w(rems(0.9)).h(rems(0.7)).bg(gpui_kit::rgb(*c))
                }));
            let id = s.id.clone();
            let name = SharedString::from(format!("scheme-{}", s.id));
            list = list.child(
                h_flex()
                    .id(name.clone())
                    .probe(name.to_string())
                    .w_full()
                    .min_w_0()
                    .gap_3()
                    .px_2()
                    .py(px(3.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if chosen { p.accent } else { gpui_kit::transparent_black() })
                    .when(chosen, |d| d.bg(p.bg_list_selected))
                    .when(!chosen, |d| d.hover(|d| d.bg(p.bg_list_hover)))
                    .child(swatches)
                    .child(
                        div()
                            .flex_none()
                            .w(rems(7.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_color(p.text_strong)
                            .child(s.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(p.text_muted)
                            .child(s.summary.clone()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.settings.color_scheme != id {
                            this.set_color_scheme(&id, cx);
                        }
                    })),
            );
        }
        let mut note = String::from(
            "The colours of every window, in its light and its dark half (Theme picks the \
             half). Shared with gitty.",
        );
        if !known {
            note.push(' ');
            note.push_str(&scheme::unknown_message(&current));
            note.push('.');
        }
        v_flex()
            .w_full()
            .gap_2()
            .py_1()
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(div().text_color(p.text_strong).child("Colour scheme"))
                    .child(div().text_color(p.text_muted).whitespace_normal().child(note)),
            )
            .child(list)
            .into_any_element()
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
                crate::button_look::chip(id.clone(), t.short_name(F), active)
                    .probe(id.to_string())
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
