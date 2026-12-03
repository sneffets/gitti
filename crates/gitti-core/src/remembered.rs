//! What gitti and gitty remember for a repository in their own settings (`gitti.db`, not
//! git's config) — choices that silently change what Pull, Push, Commit and the sidebar
//! do: the pull strategy for diverged branches, the Push dialog's choices, Sign Off, the
//! pinned branches. Both apps list them (gitti: Settings ▸ Git Config & Identity; gitty:
//! palette ▸ Remembered for This Repository…), each with what it does and a Forget.
//! Custom commands for one repository are kept apart: their manager lists and removes
//! them.

use crate::Repo;
use crate::pull::PullStrategy;
use crate::push::{PushChoices, PushTags};

/// A remembered choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    PullStrategy,
    PushChoices,
    SignOff,
    PinnedBranches,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::PullStrategy, Kind::PushChoices, Kind::SignOff, Kind::PinnedBranches];

    /// The row's title.
    pub fn title(self) -> &'static str {
        match self {
            Kind::PullStrategy => "Pull strategy",
            Kind::PushChoices => "Push dialog choices",
            Kind::SignOff => "Sign off commits",
            Kind::PinnedBranches => "Pinned branches",
        }
    }

    /// What the remembered choice does.
    pub fn effect(self) -> &'static str {
        match self {
            Kind::PullStrategy => {
                "Pull uses it when the branches have diverged, instead of asking \
                 (\"Remember for this repository\" in that question; Pull with… changes it)."
            }
            Kind::PushChoices => {
                "Push… starts with these choices (force is never remembered)."
            }
            Kind::SignOff => {
                "Every commit gets a Signed-off-by line with your name (Commit ▸ Sign Off \
                 Commits)."
            }
            Kind::PinnedBranches => {
                "They stay on top of BRANCHES / REMOTES in the sidebar (Pin to Top in a \
                 branch's menu)."
            }
        }
    }

    /// The button / palette word for forgetting it.
    pub fn forget_label(self) -> &'static str {
        match self {
            Kind::PullStrategy | Kind::PushChoices => "Forget",
            Kind::SignOff => "Turn Off",
            Kind::PinnedBranches => "Unpin All",
        }
    }

    /// What follows from forgetting it — the status line after Forget.
    pub fn forgotten(self) -> &'static str {
        match self {
            Kind::PullStrategy => "Pull strategy forgotten: Pull asks again when the branches have diverged",
            Kind::PushChoices => "Push dialog choices forgotten: Push… starts with its defaults",
            Kind::SignOff => "Sign off turned off: commits get no Signed-off-by line",
            Kind::PinnedBranches => "All branches unpinned: the sidebar sorts them like the others",
        }
    }
}

/// One remembered choice: what it is, its value in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remembered {
    pub kind: Kind,
    /// "Rebase (git pull --rebase)", "to origin, sets the upstream", "main, release".
    pub value: String,
}

impl Remembered {
    pub fn title(&self) -> &'static str {
        self.kind.title()
    }

    /// The value and what it does, for a row's description.
    pub fn description(&self) -> String {
        format!("{} — {}", self.value, self.kind.effect())
    }
}

/// What is remembered, as found in the store: `None` / off / empty = nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stored {
    pub pull: Option<PullStrategy>,
    pub push: Option<PushChoices>,
    pub sign_off: bool,
    pub pins: Vec<String>,
}

impl Stored {
    /// Reads them for `repo` (settings db only, no git).
    pub fn load(repo: &Repo) -> Self {
        let workdir = repo.workdir();
        Stored {
            pull: crate::pull::saved_strategy(workdir),
            push: crate::store::load_repo_pref(workdir, crate::push::PUSH_CHOICES_KEY),
            sign_off: crate::commit_message::load_sign_off(workdir),
            pins: crate::branch_order::load_pins(repo),
        }
    }

    /// The remembered choices in words, in [`Kind::ALL`]'s order; what isn't remembered
    /// (or is the default) is left out.
    pub fn list(&self) -> Vec<Remembered> {
        let mut out = Vec::new();
        if let Some(s) = self.pull {
            out.push(Remembered {
                kind: Kind::PullStrategy,
                value: format!("{} (git pull {})", s.label(), s.flag()),
            });
        }
        if let Some(p) = self.push.as_ref().filter(|p| **p != PushChoices::default()) {
            out.push(Remembered {
                kind: Kind::PushChoices,
                value: push_words(p),
            });
        }
        if self.sign_off {
            out.push(Remembered {
                kind: Kind::SignOff,
                value: "On".into(),
            });
        }
        if !self.pins.is_empty() {
            let names: Vec<&str> = self
                .pins
                .iter()
                .map(|p| {
                    p.strip_prefix("refs/heads/")
                        .or_else(|| p.strip_prefix("refs/remotes/"))
                        .unwrap_or(p)
                })
                .collect();
            out.push(Remembered {
                kind: Kind::PinnedBranches,
                value: names.join(", "),
            });
        }
        out
    }
}

/// The Push dialog's remembered choices in words.
fn push_words(p: &PushChoices) -> String {
    let mut parts = Vec::new();
    if !p.remotes.is_empty() {
        parts.push(format!("to {}", p.remotes.join(" and ")));
    }
    if p.set_upstream {
        parts.push("sets the upstream".to_string());
    }
    match p.tags {
        PushTags::None => {}
        PushTags::Follow => parts.push("with annotated tags (--follow-tags)".into()),
        PushTags::All => parts.push("with all tags (--tags)".into()),
    }
    if p.no_verify {
        parts.push("without the pre-push hook (--no-verify)".into());
    }
    let mut s = parts.join(", ");
    if let Some(first) = s.get(..1) {
        s = first.to_uppercase() + &s[1..];
    }
    s
}

/// Forgets `kind` for `repo`: the app behaves as if it had never been chosen.
pub fn forget(repo: &Repo, kind: Kind) {
    let workdir = repo.workdir();
    match kind {
        Kind::PullStrategy => crate::pull::forget_strategy(workdir),
        Kind::PushChoices => crate::store::forget_repo_pref(workdir, crate::push::PUSH_CHOICES_KEY),
        Kind::SignOff => crate::store::forget_repo_pref(workdir, crate::commit_message::SIGN_OFF_KEY),
        Kind::PinnedBranches => crate::branch_order::save_pins(repo, &[]),
    }
}

/// The text both apps show when nothing is remembered.
pub const NOTHING: &str = "Nothing is remembered for this repository: Pull asks when branches \
                           diverge, Push… starts with its defaults, no commit is signed off \
                           and no branch is pinned.";

#[cfg(test)]
mod tests {
    use super::*;

    #[gitti_test::test]
    fn nothing_stored_lists_nothing() {
        assert!(Stored::default().list().is_empty());
        // Default push choices are no choice.
        let s = Stored {
            push: Some(PushChoices::default()),
            ..Default::default()
        };
        assert!(s.list().is_empty());
    }

    #[gitti_test::test]
    fn every_remembered_choice_in_words() {
        let s = Stored {
            pull: Some(PullStrategy::Rebase),
            push: Some(PushChoices {
                remotes: vec!["origin".into(), "backup".into()],
                set_upstream: true,
                tags: PushTags::Follow,
                no_verify: true,
            }),
            sign_off: true,
            pins: vec!["refs/heads/main".into(), "refs/remotes/origin/release".into()],
        };
        let l = s.list();
        let kinds: Vec<Kind> = l.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, Kind::ALL);
        assert_eq!(l[0].value, "Rebase (git pull --rebase)");
        assert_eq!(
            l[1].value,
            "To origin and backup, sets the upstream, with annotated tags (--follow-tags), \
             without the pre-push hook (--no-verify)"
        );
        assert_eq!(l[2].value, "On");
        assert_eq!(l[3].value, "main, origin/release");
        assert!(l[0].description().starts_with("Rebase (git pull --rebase) — Pull uses it"));
    }
}
