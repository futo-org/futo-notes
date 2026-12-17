//! The desktop's watcher suppression, registered before a store write touches disk.

use futo_notes_store::{BeforeWrite, FileChange};

use crate::filesystem_watcher::WatcherSuppression;

pub(super) struct DesktopBeforeWrite(pub(super) WatcherSuppression);

impl BeforeWrite for DesktopBeforeWrite {
    fn before_write(&self, changes: &[FileChange]) {
        for change in changes {
            match change {
                FileChange::Changed(path) | FileChange::Removed(path) => self.0.register(path),
                FileChange::Renamed { from, to } => {
                    self.0.register(from);
                    self.0.register(to);
                }
            }
        }
    }
}
