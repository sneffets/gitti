//! Light or dark colours, a setting shared by gitti and gitty (stored as `theme` in
//! `gitti.db`): follow the system (gitti: the OS appearance; gitty: the terminal's
//! background colour, [`terminal_bg`](crate::terminal_bg)), or always light / always dark.

use serde::{Deserialize, Serialize};

/// The chosen theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// gitti: the OS appearance, also when it changes while the app runs. gitty: the
    /// terminal's background (asked at start); dark when the terminal doesn't say.
    #[default]
    System,
    Light,
    Dark,
}

/// What is shown: the light or the dark palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    Light,
    Dark,
}

impl Appearance {
    pub fn is_dark(self) -> bool {
        self == Self::Dark
    }

    /// The other one.
    pub fn other(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }
}

/// Which frontend names the choice: "System" in gitti, "Auto" (the terminal's background)
/// in gitty.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frontend {
    Gitti,
    Gitty,
}

impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// What is shown with this choice; `system` = the OS appearance (gitti) or the
    /// terminal's background (gitty), `None` when unknown — then dark, gitti's look before
    /// there was a choice.
    pub fn resolve(self, system: Option<Appearance>) -> Appearance {
        match self {
            Self::System => system.unwrap_or(Appearance::Dark),
            Self::Light => Appearance::Light,
            Self::Dark => Appearance::Dark,
        }
    }

    /// The menu / palette name of the choice.
    pub fn label(self, f: Frontend) -> &'static str {
        match (self, f) {
            (Self::System, Frontend::Gitti) => "System Theme",
            (Self::System, Frontend::Gitty) => "Auto Theme",
            (Self::Light, _) => "Light Theme",
            (Self::Dark, _) => "Dark Theme",
        }
    }

    /// The short name in a settings row ("Theme: System / Light / Dark").
    pub fn short_name(self, f: Frontend) -> &'static str {
        match (self, f) {
            (Self::System, Frontend::Gitti) => "System",
            (Self::System, Frontend::Gitty) => "Auto",
            (Self::Light, _) => "Light",
            (Self::Dark, _) => "Dark",
        }
    }

    /// The palette entry for this choice, the current one marked: "Light Theme (current)"
    /// (a state `palette::normalize` drops).
    pub fn palette_label(self, current: Self, f: Frontend) -> String {
        let mark = if self == current { " (current)" } else { "" };
        format!("{}{mark}", self.label(f))
    }

    /// What the palette entry says it does.
    pub fn description(self, f: Frontend) -> &'static str {
        match (self, f) {
            (Self::System, Frontend::Gitti) => "light or dark like the system, also when it changes",
            (Self::System, Frontend::Gitty) => {
                "light or dark by the terminal's background (dark if it doesn't say)"
            }
            (Self::Light, _) => "light colours",
            (Self::Dark, _) => "dark colours",
        }
    }

    /// The status message after choosing it; `shown` = what is shown now.
    pub fn chosen_message(self, shown: Appearance, f: Frontend) -> String {
        let now = if shown.is_dark() { "dark" } else { "light" };
        match (self, f) {
            (Self::System, Frontend::Gitti) => format!("Theme: like the system (now {now})"),
            (Self::System, Frontend::Gitty) => {
                format!("Theme: by the terminal's background (now {now})")
            }
            (Self::Light, _) => "Theme: light".to_string(),
            (Self::Dark, _) => "Theme: dark".to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance as A, Frontend as F, ThemeChoice as T};

    #[gitti_test::test]
    fn system_follows_and_falls_back_to_dark() {
        assert_eq!(T::System.resolve(Some(A::Light)), A::Light);
        assert_eq!(T::System.resolve(Some(A::Dark)), A::Dark);
        assert_eq!(T::System.resolve(None), A::Dark);
        assert_eq!(T::Light.resolve(Some(A::Dark)), A::Light);
        assert_eq!(T::Dark.resolve(Some(A::Light)), A::Dark);
    }

    #[gitti_test::test]
    fn stored_as_snake_case_names() {
        for (t, s) in [(T::System, "\"system\""), (T::Light, "\"light\""), (T::Dark, "\"dark\"")] {
            assert_eq!(serde_json::to_string(&t).unwrap(), s);
            assert_eq!(serde_json::from_str::<T>(s).unwrap(), t);
        }
    }

    #[gitti_test::test]
    fn labels_per_frontend() {
        assert_eq!(T::System.label(F::Gitti), "System Theme");
        assert_eq!(T::System.label(F::Gitty), "Auto Theme");
        assert_eq!(T::Light.palette_label(T::Light, F::Gitty), "Light Theme (current)");
        assert_eq!(T::Dark.palette_label(T::Light, F::Gitti), "Dark Theme");
    }
}
