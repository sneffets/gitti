//! What gitty and gitti remember on their own, with a way back (gitti: Settings ▸ Git
//! Config & Identity, History & Sidebar ▸ Pane sizes): palette ▸ Remembered for This
//! Repository… (pull strategy, push choices, sign off, pinned branches — each forgotten
//! with ⏎), Known Servers… (the self-hosted servers learned for Get Signing Keys) and
//! Reset Pane Sizes.

use gitti_core::remembered::{self, Kind, NOTHING};
use gitti_core::store::{self, PaneLayout};

use super::App;
use crate::modal::{Modal, PickItem};

impl App {
    pub(super) fn remembered_palette_items(&self) -> Vec<PickItem> {
        vec![
            PickItem::new(
                "Remembered for This Repository…",
                "pull strategy, push choices, sign off, pinned branches — forget them",
                |app: &mut App| app.remembered_picker(),
            ),
            PickItem::new(
                "Known Servers…",
                "self-hosted servers learned for Get Signing Keys — forget them",
                |app: &mut App| app.known_servers_picker(),
            ),
            PickItem::new(
                "Reset Pane Sizes",
                "sidebar, commit list and git log panel back to their default sizes",
                |app: &mut App| app.reset_pane_sizes(),
            ),
        ]
    }

    /// The remembered choices of this repository: ⏎ forgets one (its label says how).
    pub fn remembered_picker(&mut self) {
        let list = remembered::Stored::load(&self.repo).list();
        if list.is_empty() {
            self.set_info(NOTHING);
            return;
        }
        let items = list
            .into_iter()
            .map(|r| {
                let kind = r.kind;
                PickItem::new(
                    format!("{}: {} — {}", r.title(), r.value, kind.forget_label()),
                    kind.effect(),
                    move |app: &mut App| app.forget_remembered(kind),
                )
            })
            .collect();
        self.modal = Some(Modal::picker("Remembered for This Repository", items));
    }

    /// Forgets `kind` for this repository and takes it back here (sign off, pins).
    pub fn forget_remembered(&mut self, kind: Kind) {
        remembered::forget(&self.repo, kind);
        match kind {
            Kind::SignOff => self.commit_box.sign_off = false,
            Kind::PinnedBranches => self.reload_pins(),
            Kind::PullStrategy | Kind::PushChoices => {}
        }
        self.set_info(kind.forgotten());
    }

    /// The known self-hosted servers: ⏎ forgets one.
    pub fn known_servers_picker(&mut self) {
        let hosts = gitti_core::forge::known_hosts();
        if hosts.is_empty() {
            self.set_info(
                "No known servers yet: Get Signing Keys from the Remote's Server… finds out (or \
                 asks) what a self-hosted server is and keeps it",
            );
            return;
        }
        let items = hosts
            .into_iter()
            .map(|(host, entry)| {
                let detail = gitti_core::forge::describe_host(&entry);
                PickItem::new(format!("Forget {host}"), detail, move |app: &mut App| {
                    gitti_core::forge::forget_host(&host);
                    app.set_info(format!("Forgot what {host} is: it is asked again when next used"));
                })
            })
            .collect();
        self.modal = Some(Modal::picker("Known Servers", items));
    }

    /// Palette ▸ Reset Pane Sizes (gitti: View ▸ Reset Pane Sizes): the dragged sizes
    /// forgotten, shared with gitti.
    pub fn reset_pane_sizes(&mut self) {
        let saved: PaneLayout = store::load_settings();
        self.layout = PaneLayout::default();
        store::save_changed_settings(&saved, &self.layout);
        self.set_info("Pane sizes reset: sidebar, commit list and git log panel at their default sizes");
    }
}
