//! The staged copy: the source manifest, verified file copies, and content hashes.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use futo_notes_core::files::{
    app_files::TXT_MIGRATION_SENTINEL, folder_owner::OWNER_MARKER_FILE, write_atomic_text,
};
use sha2::{Digest, Sha256};

use super::{io_error, ManifestEntry};

pub(super) struct VaultCopyPlan {
    entries: BTreeMap<PathBuf, VaultCopyEntry>,
    pub(super) source_files: u32,
}

enum VaultCopyEntry {
    Source(ManifestEntry),
    Generated {
        text: &'static str,
        entry: ManifestEntry,
    },
}

impl VaultCopyPlan {
    pub(super) fn new(source: &Path, adopted: bool) -> Result<Self, String> {
        let source_entries = manifest(source)?;
        let source_files = source_entries
            .values()
            .filter(|entry| !entry.is_directory)
            .count()
            .try_into()
            .unwrap_or(u32::MAX);
        let mut entries: BTreeMap<_, _> = source_entries
            .into_iter()
            .map(|(path, entry)| (path, VaultCopyEntry::Source(entry)))
            .collect();
        if adopted && !entries.is_empty() {
            entries
                .entry(TXT_MIGRATION_SENTINEL.into())
                .or_insert_with(|| {
                    let text = "1";
                    VaultCopyEntry::Generated {
                        text,
                        entry: ManifestEntry {
                            is_directory: false,
                            size: text.len() as u64,
                            digest: hex::encode(Sha256::digest(text)),
                        },
                    }
                });
        }
        Ok(Self {
            entries,
            source_files,
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Whether `actual` is exactly the planned copy. The owner mark
    /// (`folder_owner`) is the one thing a destination may carry that the plan
    /// does not: a development build marks the copy as its own as soon as it is
    /// verified, before the source goes (a build that did not could not reopen its
    /// only copy), and the mark is not the user's notes.
    pub(super) fn matches(&self, actual: &BTreeMap<PathBuf, ManifestEntry>) -> bool {
        let mark = Path::new(OWNER_MARKER_FILE);
        let planned_mark = self.entries.contains_key(mark);
        self.entries
            .iter()
            .map(|(relative, planned)| {
                let entry = match planned {
                    VaultCopyEntry::Source(entry) | VaultCopyEntry::Generated { entry, .. } => {
                        entry
                    }
                };
                (relative, entry)
            })
            .eq(actual
                .iter()
                .filter(|(relative, _)| planned_mark || relative.as_path() != mark))
    }

    pub(super) fn write_to(&self, source: &Path, staging: &Path) -> Result<(), String> {
        for (relative, entry) in &self.entries {
            let destination = staging.join(relative);
            match entry {
                VaultCopyEntry::Source(entry) if entry.is_directory => {
                    fs::create_dir(&destination).map_err(io_error)?;
                }
                VaultCopyEntry::Source(_) => copy_file(&source.join(relative), &destination)?,
                VaultCopyEntry::Generated { text, .. } => write_atomic_text(&destination, text)?,
            }
        }
        Ok(())
    }
}

pub(super) fn manifest(root: &Path) -> Result<BTreeMap<PathBuf, ManifestEntry>, String> {
    fn walk(
        root: &Path,
        directory: &Path,
        entries: &mut BTreeMap<PathBuf, ManifestEntry>,
    ) -> Result<(), String> {
        for entry in fs::read_dir(directory).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let path = entry.path();
            let file_type = entry.file_type().map_err(io_error)?;
            if file_type.is_symlink() {
                return Err(format!(
                    "vault migration does not follow symbolic links: {}",
                    path.display()
                ));
            }
            let relative = path
                .strip_prefix(root)
                .map_err(|error| format!("vault entry escaped the root: {error}"))?
                .to_path_buf();
            if file_type.is_dir() {
                entries.insert(
                    relative,
                    ManifestEntry {
                        is_directory: true,
                        size: 0,
                        digest: String::new(),
                    },
                );
                walk(root, &path, entries)?;
            } else if file_type.is_file() {
                entries.insert(
                    relative,
                    ManifestEntry {
                        is_directory: false,
                        size: entry.metadata().map_err(io_error)?.len(),
                        digest: sha256(&path)?,
                    },
                );
            } else {
                return Err(format!(
                    "unsupported vault entry during migration: {}",
                    path.display()
                ));
            }
        }
        Ok(())
    }

    let mut entries = BTreeMap::new();
    walk(root, root, &mut entries)?;
    Ok(entries)
}

fn copy_file(source: &Path, destination: &Path) -> Result<(), String> {
    let mut input = fs::File::open(source).map_err(io_error)?;
    let modified = input
        .metadata()
        .and_then(|metadata| metadata.modified())
        .ok();
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(io_error)?;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer).map_err(io_error)?;
        if read == 0 {
            break;
        }
        output.write_all(&buffer[..read]).map_err(io_error)?;
    }
    if let Some(modified) = modified {
        let _ = output.set_modified(modified);
    }
    output.sync_all().map_err(io_error)?;
    Ok(())
}

fn sha256(path: &Path) -> Result<String, String> {
    let mut input = fs::File::open(path).map_err(io_error)?;
    let mut digest = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = input.read(&mut buffer).map_err(io_error)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(hex::encode(digest.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file larger than the 64 KiB read buffer, so the digest is fed in
    /// several chunks. Expected value from Python `hashlib.sha256`.
    #[test]
    fn sha256_of_a_multi_chunk_file_matches_an_independent_implementation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("big.bin");
        let bytes: Vec<u8> = (0..200_000u32).map(|index| (index % 251) as u8).collect();
        fs::write(&path, bytes).unwrap();
        assert_eq!(
            sha256(&path).unwrap(),
            "e24bc62381f1224fbbb74688663f8f9743b9680b193edd666835e97b06e730eb",
        );
    }
}
