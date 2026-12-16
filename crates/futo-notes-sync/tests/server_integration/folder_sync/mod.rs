//! Folders converge across devices (`sync/folders.rs`): after both devices
//! finish syncing, each lists the same folders, and no step ever produces a
//! conflict copy.
//!
//! Each test drives the same steps a shell takes after every cycle: a store
//! workflow on one device, `run_sync`, then the shell's
//! `refresh_external_changes(summary)` projection. Every folder and note name
//! carries the test's unique prefix, because every dev-mode client shares one
//! server vault; `finish` checks both devices against that prefix.

use super::*;
use futo_notes_store::{LocalNoteStore, NoteRename};
use futo_notes_sync::SyncSummary;

/// One device: its sync state, its vault, and the store its shell uses.
struct Device {
    server: String,
    state: ConnectedState,
    vault: PathBuf,
    store: LocalNoteStore,
    /// The note list a native shell keeps: read from the store when the app
    /// starts (here, at its first sync), then changed only by the mutations
    /// its sync projections return, as Android's `applyMutation` does.
    listed: Option<std::collections::BTreeSet<String>>,
}

impl Device {
    async fn connect(server: &str) -> Self {
        let (state, vault) = fresh_client(server).await;
        Self::around(server, state, vault)
    }

    /// A device whose vault is created inside `parent` (a different disk).
    async fn connect_in(server: &str, parent: &Path) -> Self {
        let vault = common::temp_vault_in(parent);
        let (state, _info) = futo_notes_sync::connect(&vault, server, common::TEST_PASSWORD)
            .await
            .expect("connect");
        Self::around(server, state, vault)
    }

    fn around(server: &str, state: ConnectedState, vault: PathBuf) -> Self {
        let store = LocalNoteStore::new(vault.clone());
        Self {
            server: server.to_owned(),
            state,
            vault,
            store,
            listed: None,
        }
    }

    /// The app starts again: a fresh store, and a note list read from it.
    fn relaunch(&mut self) {
        self.store = LocalNoteStore::new(self.vault.clone());
        self.listed = None;
    }

    /// One sync cycle, without the shell's projection step.
    async fn sync_only(&mut self, label: &str) -> SyncSummary {
        let (summary, state) =
            futo_notes_sync::run_sync(&self.state, &self.vault, &no_progress, &no_pre_write)
                .await
                .unwrap_or_else(|error| panic!("{label} sync: {error:?}"));
        assert!(
            summary.failures.is_empty(),
            "{label} sync failures: {:?}",
            summary.failures
        );
        self.state = state;
        summary
    }

    /// One sync cycle followed by the projection every shell runs on its
    /// summary (`localTreeChanged` on iOS, `refreshNotesAfterSync` on desktop).
    async fn sync(&mut self, label: &str) -> SyncSummary {
        let listed = self.listed.take().unwrap_or_else(|| {
            self.store
                .snapshot()
                .unwrap()
                .notes
                .into_iter()
                .map(|note| note.id)
                .collect()
        });
        let summary = self.sync_only(label).await;
        let renamed = summary
            .renamed
            .iter()
            .map(|pair| NoteRename {
                from: pair.from_id.clone(),
                to: pair.to_id.clone(),
            })
            .collect::<Vec<_>>();
        let mutation = self
            .store
            .refresh_external_changes(&summary.updated_ids, &summary.deleted_ids, &renamed)
            .unwrap_or_else(|error| panic!("{label} projection: {error}"));
        let mut listed = listed;
        for id in &mutation.removed {
            listed.remove(id);
        }
        listed.extend(mutation.upserted.into_iter().map(|entry| entry.note.id));
        self.listed = Some(listed);
        summary
    }

    /// Turn this device into one that ran a version without folder records:
    /// its checkpoint keeps every note mapping but forgets folders, and the
    /// app starts again from it.
    async fn relaunch_as_upgraded_from_before_folder_records(&mut self) {
        let path = self.vault.join(".e2ee-state.json");
        let raw = std::fs::read_to_string(&path).expect("read checkpoint");
        let mut checkpoint: serde_json::Value = serde_json::from_str(&raw).expect("checkpoint");
        checkpoint
            .as_object_mut()
            .expect("checkpoint object")
            .remove("folders");
        std::fs::write(&path, serde_json::to_string(&checkpoint).unwrap())
            .expect("write checkpoint");
        let (state, _) = futo_notes_sync::connect(&self.vault, &self.server, common::TEST_PASSWORD)
            .await
            .expect("reconnect");
        assert!(
            !state.object_map.is_empty(),
            "the relaunch must keep the note mappings"
        );
        self.state = state;
        self.relaunch();
    }

    /// Sign out of sync: the checkpoint is demoted to ancestry, as every
    /// shell's disconnect does.
    fn disconnect(&self) {
        futo_notes_sync::demote_state_to_ancestry(&self.vault).expect("demote");
    }

    async fn reconnect(&mut self) {
        let (state, _) = futo_notes_sync::connect(&self.vault, &self.server, common::TEST_PASSWORD)
            .await
            .expect("reconnect");
        self.state = state;
    }

    /// The folders this device's shell lists, limited to this test's folders
    /// (the dev server vault is shared by every test).
    fn folders_under(&self, top: &str) -> Vec<String> {
        let prefix = format!("{top}/");
        let mut folders = self
            .store
            .snapshot()
            .unwrap()
            .folders
            .into_iter()
            .filter(|folder| folder == top || folder.starts_with(&prefix))
            .collect::<Vec<_>>();
        folders.sort();
        folders
    }

    /// Every vault path that belongs to this test (its name holds `top`).
    fn paths_of(&self, top: &str) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, top: &str, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                let relative = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                if relative.contains(top) {
                    found.push(relative);
                }
                if path.is_dir() {
                    walk(root, &path, top, found);
                }
            }
        }
        let mut found = Vec::new();
        walk(&self.vault, &self.vault, top, &mut found);
        found.sort();
        found
    }

    fn read(&self, relative: &str) -> Option<String> {
        std::fs::read_to_string(self.vault.join(relative)).ok()
    }
}

fn assert_same_folders(a: &Device, b: &Device, top: &str, what: &str) {
    let on_a = a.folders_under(top);
    let on_b = b.folders_under(top);
    assert_eq!(
        on_b, on_a,
        "{what}: B lists {on_b:?} but A lists {on_a:?} (folders must match once both devices synced)"
    );
}

/// The checks every test ends with: both devices list `expected` exactly, no
/// path of this test is a conflict copy, and one more quiet cycle on each
/// changes nothing (a converged pair stays converged).
async fn finish(mut a: Device, mut b: Device, top: &str, expected: &[&str], what: &str) {
    let expected: Vec<String> = expected.iter().map(|folder| (*folder).to_owned()).collect();
    assert_eq!(a.folders_under(top), expected, "{what}: A's folders");
    assert_same_folders(&a, &b, top, what);
    for (label, device) in [("A", &a), ("B", &b)] {
        let conflicts: Vec<String> = device
            .paths_of(top)
            .into_iter()
            .filter(|path| path.contains("(conflict"))
            .collect();
        assert!(
            conflicts.is_empty(),
            "{what}: {label} holds conflict copies {conflicts:?}"
        );
    }
    for _ in 0..2 {
        let quiet_a = a.sync("A settles").await;
        let quiet_b = b.sync("B settles").await;
        for (label, quiet) in [("A", &quiet_a), ("B", &quiet_b)] {
            assert_eq!(
                quiet.local_writes_applied, 0,
                "{what}: {label} kept changing its vault after convergence: {quiet:?}"
            );
        }
    }
    assert_eq!(a.folders_under(top), expected, "{what}: A after settling");
    assert_same_folders(&a, &b, top, &format!("{what}, after settling"));
    common::cleanup(&a.vault);
    common::cleanup(&b.vault);
}

/// Two devices with `top/` holding one note (named after `top`), synced.
async fn pair_sharing_folder(server: &str, top: &str) -> (Device, Device) {
    let mut a = Device::connect(server).await;
    a.store
        .create(top, &format!("{top} note"), "Inside the folder")
        .expect("A creates a note in the folder");
    a.sync("A baseline").await;
    let mut b = Device::connect(server).await;
    b.sync("B baseline").await;
    assert_eq!(
        b.folders_under(top),
        vec![top.to_owned()],
        "baseline: B must see the shared folder before the test starts"
    );
    (a, b)
}

/// Two synced devices; `folders` were made empty on A and reached B.
async fn pair_sharing_empty_folders(server: &str, top: &str, folders: &[&str]) -> (Device, Device) {
    let mut a = Device::connect(server).await;
    // A note at the root keeps B's note map non-empty, so a relaunch takes the
    // updated-device path, never the fresh-device bootstrap.
    a.store
        .create("", &format!("{top} anchor"), "Anchor")
        .expect("A writes an anchor note");
    a.sync("A baseline").await;
    for folder in folders {
        a.store.create_folder(folder).expect("A creates a folder");
    }
    a.sync("A pushes its folders").await;
    let mut b = Device::connect(server).await;
    b.sync("B baseline").await;
    let mut wanted: Vec<String> = folders.iter().map(|folder| (*folder).to_owned()).collect();
    wanted.sort();
    assert_eq!(
        b.folders_under(top),
        wanted,
        "baseline: B must hold A's empty folders"
    );
    (a, b)
}

fn server() -> String {
    common::server_url().expect("FUTO_TEST_SERVER must be configured")
}

mod concurrent;
mod create;
mod delete;
mod disconnect;
mod junk;
mod rename;
mod spelling;
mod upgrade;
