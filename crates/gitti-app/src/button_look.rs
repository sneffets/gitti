//! How buttons and the controls next to them look. Every labelled button is built with
//! [`ButtonLook::xs`] (rows, banners, pickers) or [`ButtonLook::sm`] (toolbar, dialogs,
//! settings); icon-only ones get [`ButtonLook::round`]. The kit's own sizes pad a label by
//! 4 / 8 px, which hugged the text; these give the label room and one weight, whatever row
//! it sits in (a bold file header, the toolbar), and the corners [`BUTTON_RADIUS`].
//! Colours and edge come from the component theme (`theme::apply_to_components`).
//!
//! Buttons, switches and check boxes are the only rounded controls: menus, popups,
//! dialogs, panels and text fields stay square (the component theme's radius), label
//! badges keep `theme::BADGE_RADIUS`.

use gpui_kit::component::button::{Button, ButtonRounded};
use gpui_kit::component::{Icon, IconName, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::Palette;

/// Corner radius of buttons, choice chips and check boxes.
pub const BUTTON_RADIUS: Pixels = px(3.);

pub trait ButtonLook {
    /// Extra small: 18 px high at the default font (a row of 21 px keeps a margin above and
    /// below it), 8 px left and right of the label.
    fn xs(self) -> Self;
    /// Small: 24 px high at the default font, 12 px left and right of the label.
    fn sm(self) -> Self;
    /// Only the corners, for a button sized otherwise (icon buttons).
    fn round(self) -> Self;
    /// The left part of a split button (rounded on the left only).
    fn split_main(self) -> Self;
    /// The ▾ part of a split button: rounded on the right, sharing the main part's edge.
    fn split_more(self) -> Self;
}

impl ButtonLook for Button {
    fn xs(self) -> Self {
        self.xsmall().h(rems(1.125)).px_2().font_weight(FontWeight::MEDIUM).round()
    }

    fn sm(self) -> Self {
        self.small().px_3().font_weight(FontWeight::MEDIUM).round()
    }

    fn round(self) -> Self {
        self.rounded(BUTTON_RADIUS)
    }

    fn split_main(self) -> Self {
        self.rounded(ButtonRounded::None).rounded_l(BUTTON_RADIUS)
    }

    fn split_more(self) -> Self {
        self.rounded(ButtonRounded::None).rounded_r(BUTTON_RADIUS).border_l_0()
    }
}

/// One of a few choices (a dialog's options; Settings: theme, text smoothing, keyboard
/// layout, commit order): a button like the others, the chosen one selected (tinted with
/// the accent) — not primary, which stays the dialog's action.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, chosen: bool) -> Button {
    use gpui_kit::component::Selectable as _;
    Button::new(id).label(label).sm().selected(chosen)
}

/// The box of a check box (the caller puts it beside its label and handles the click):
/// the buttons' corners and edge, filled with the accent and a check mark when on.
pub fn check_box(p: &Palette, on: bool) -> Div {
    let edge = if p.is_dark() { black().opacity(0.45) } else { p.text_strong.opacity(0.30) };
    let fill = if p.is_dark() { white().opacity(0.10) } else { white() };
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(rems(0.875))
        .rounded(BUTTON_RADIUS)
        .border_1()
        .border_color(if on { p.accent } else { edge })
        .bg(if on { p.accent } else { fill })
        .when(on, |d| d.child(Icon::new(IconName::Check).xsmall().text_color(p.accent_text)))
}

/// A check box with its label, clickable as a whole: the click is the caller's.
pub fn check(
    id: impl Into<ElementId>,
    p: &Palette,
    label: impl Into<SharedString>,
    on: bool,
) -> Stateful<Div> {
    let hover = p.text_strong;
    div()
        .id(id)
        .flex()
        .flex_row()
        .flex_none()
        .items_center()
        .px_1()
        .gap(rems(0.375))
        .cursor_pointer()
        .text_color(p.text)
        .hover(move |s| s.text_color(hover))
        .child(check_box(p, on))
        .child(label.into())
}

/// An on / off switch: a pill track with a round thumb, the accent when on.
pub fn switch_track(p: &Palette, on: bool) -> Div {
    div()
        .flex_none()
        .w(rems(2.25))
        .h(rems(1.25))
        .rounded_full()
        .border_1()
        .border_color(if on { p.accent } else { p.border })
        .bg(if on { p.accent } else { p.bg_list_hover })
        .child(
            div()
                .size(rems(0.875))
                .mt(rems(0.125))
                .ml(if on { rems(1.125) } else { rems(0.125) })
                .rounded_full()
                .bg(if on { p.accent_text } else { p.text_muted }),
        )
}
