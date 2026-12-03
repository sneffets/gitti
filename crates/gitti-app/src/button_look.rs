//! The size every labelled button is built with: [`ButtonLook::xs`] (rows, banners,
//! pickers) and [`ButtonLook::sm`] (toolbar, dialogs, settings). The kit's own sizes pad a
//! label by 4 / 8 px, which sat tight on square corners: the box (or its hover fill) hugged
//! the text. These give the label room and one weight, whatever row it sits in (a bold file
//! header, the toolbar). Colours, border and corners come from the component theme
//! (`theme::apply_to_components`).

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;

pub trait ButtonLook {
    /// Extra small: 18 px high at the default font (a row of 21 px keeps a margin above and
    /// below it), 8 px left and right of the label.
    fn xs(self) -> Self;
    /// Small: 24 px high at the default font, 12 px left and right of the label.
    fn sm(self) -> Self;
}

impl ButtonLook for Button {
    fn xs(self) -> Self {
        self.xsmall().h(rems(1.125)).px_2().font_weight(FontWeight::MEDIUM)
    }

    fn sm(self) -> Self {
        self.small().px_3().font_weight(FontWeight::MEDIUM)
    }
}

/// One of a few choices (a dialog's options; Settings: theme, text smoothing, keyboard
/// layout, commit order): a button like the others, the chosen one selected (tinted with
/// the accent) — not primary, which stays the dialog's action.
pub fn chip(id: impl Into<ElementId>, label: impl Into<SharedString>, chosen: bool) -> Button {
    use gpui_kit::component::Selectable as _;
    Button::new(id).label(label).sm().selected(chosen)
}
