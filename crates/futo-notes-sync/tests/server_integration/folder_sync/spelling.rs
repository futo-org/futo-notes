//! A case-insensitive device and a case-sensitive peer: a case-only folder
//! rename (`Plans` -> `plans`) reaches the case-insensitive disk as a respell
//! of its one directory, with every note and subfolder intact, and the
//! respell is never answered with a record of the old spelling.
//!
//! The case-insensitive vault lives where `FUTO_TEST_CASEFOLD_DIR` points: a
//! directory with the casefold attribute on a casefold ext4 image, made without
//! root (`mkfs.ext4 -O casefold -E encoding=utf8,root_owner=$UID:$GID`, mounted
//! with `udisksctl loop-setup` + `mount`, then `chattr +F <dir>`). Where the
//! temp dir is case-insensitive already (macOS) it needs no variable. Anywhere
//! else the tests report a skip and the unit tests in `sync/folders/tests`
//! carry the rule. The peer that keeps two spellings of one folder at once
//! needs a case-sensitive disk: the temp dir on Linux, a case-sensitive APFS
//! image that `hdiutil` attaches for the test on macOS.

use super::*;

/// Whether `parent` folds the case of directory names.
/// Asked by creating a second spelling, not by looking one up: an iOS
/// Simulator process looks names up case-sensitively on the Mac's
/// case-insensitive volume, which still refuses a second spelling.
fn folds_case(parent: &Path) -> bool {
    let probe = parent.join(common::unique("casefold-probe"));
    std::fs::create_dir_all(&probe).expect("create the probe directory");
    let variant = parent.join(probe.file_name().unwrap().to_ascii_uppercase());
    let folds = match std::fs::create_dir(&variant) {
        Ok(()) => {
            let _ = std::fs::remove_dir(&variant);
            false
        }
        Err(error) => error.kind() == std::io::ErrorKind::AlreadyExists,
    };
    let _ = std::fs::remove_dir_all(&probe);
    folds
}

/// A directory on a case-insensitive filesystem, if this machine has one.
#[allow(clippy::print_stderr)] // The skip must be loud: a silent pass proves nothing.
fn case_insensitive_parent(test: &str) -> Option<PathBuf> {
    let parent = std::env::var_os("FUTO_TEST_CASEFOLD_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    if !folds_case(&parent) {
        eprintln!(
            "[skip] {test}: no case-insensitive filesystem; set FUTO_TEST_CASEFOLD_DIR \
             to a directory on one (see this file's header)"
        );
        return None;
    }
    Some(parent)
}

/// A directory on a case-SENSITIVE filesystem, for the peer that keeps two
/// spellings of one folder side by side. The temp dir folds case on macOS, so
/// there the peer lives on a case-sensitive APFS volume attached for the
/// test's length. Hold the value until the test ends.
struct CaseSensitiveParent {
    path: PathBuf,
    /// The disk image and its mount point, when this value attached them.
    attached: Option<(PathBuf, PathBuf)>,
}

impl Drop for CaseSensitiveParent {
    fn drop(&mut self) {
        if let Some((image, mount)) = &self.attached {
            let _ = std::process::Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(mount)
                .output();
            let _ = std::fs::remove_file(image);
        }
    }
}

#[allow(clippy::print_stderr)] // The skip must be loud: a silent pass proves nothing.
fn case_sensitive_parent(test: &str) -> Option<CaseSensitiveParent> {
    let temp = std::env::temp_dir();
    if !folds_case(&temp) {
        return Some(CaseSensitiveParent {
            path: temp,
            attached: None,
        });
    }
    // Needs no root: `hdiutil` attaches a disk image the caller owns.
    let image = temp.join(format!("{}.dmg", common::unique("futo-it-casesensitive")));
    let volume = common::unique("futo-it-cs");
    let made = std::process::Command::new("hdiutil")
        .args(["create", "-size", "32m", "-fs", "Case-sensitive APFS"])
        .args(["-volname", &volume, "-attach"])
        .arg(&image)
        .output();
    let mount = PathBuf::from("/Volumes").join(&volume);
    match made {
        Ok(out) if out.status.success() && mount.is_dir() => Some(CaseSensitiveParent {
            path: mount.clone(),
            attached: Some((image, mount)),
        }),
        _ => {
            let _ = std::fs::remove_file(&image);
            eprintln!(
                "[skip] {test}: the temp dir folds case and no case-sensitive volume \
                 could be attached (hdiutil)"
            );
            None
        }
    }
}

/// Every directory name in the vault root that equals `name` ignoring case.
fn root_spellings(device: &Device, name: &str) -> Vec<String> {
    let mut found: Vec<String> = std::fs::read_dir(&device.vault)
        .expect("list the vault")
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|entry| entry.eq_ignore_ascii_case(name))
        .collect();
    found.sort();
    found
}

/// Every directory path under the vault that holds `needle` ignoring case,
/// with its exact on-disk spelling.
fn dir_spellings(device: &Device, needle: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![device.vault.clone()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let relative = path
                .strip_prefix(&device.vault)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            if relative
                .to_ascii_lowercase()
                .contains(&needle.to_ascii_lowercase())
            {
                found.push(relative);
            }
            pending.push(path);
        }
    }
    found.sort();
    found
}

/// The failure QA saw on iOS (APFS) against a Linux peer: a folder holding
/// notes and a subfolder, renamed `Plans` -> `plans` by the peer, stayed
/// `Plans` on the case-insensitive device, and that device then re-recorded
/// the old spelling, so the peer ended with a recreated `Plans/sub`.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_case_only_rename_of_a_folder_of_notes_respells_it_on_a_case_insensitive_peer() {
    let Some(parent) = case_insensitive_parent("case-only rename with notes") else {
        return;
    };
    let server = server();
    let top = common::unique("spell-top");
    let (old, new) = (format!("{top}/Plans"), format!("{top}/plans"));
    let mut a = Device::connect(&server).await;
    a.store
        .create(&old, &format!("{top} one"), "One")
        .expect("A writes one");
    a.store
        .create(&old, &format!("{top} two"), "Two")
        .expect("A writes two");
    a.store
        .create(&format!("{old}/sub"), &format!("{top} deep"), "Deep")
        .expect("A writes a note in a subfolder");
    a.sync("A baseline").await;
    let mut b = Device::connect_in(&server, &parent).await;
    b.sync("B baseline").await;
    assert_eq!(
        b.read(&format!("{old}/{top} one.md")).as_deref(),
        Some("One")
    );

    // The peer is a CLI: a plain `mv`, no store workflow behind it.
    std::fs::rename(a.vault.join(&old), a.vault.join(&new)).expect("A runs mv");
    a.sync("A pushes the rename").await;
    // The app polls: pull then push, over and over.
    for cycle in 1..=4 {
        b.sync(&format!("B cycle {cycle}")).await;
        a.sync(&format!("A cycle {cycle}")).await;
    }

    let b_dirs = dir_spellings(&b, &top);
    let (new_sub, new_top) = (format!("{new}/sub"), top.clone());
    assert_eq!(
        b_dirs,
        [new_top, new.clone(), new_sub],
        "B must hold exactly the new spelling"
    );
    assert_eq!(
        dir_spellings(&a, &top),
        b_dirs,
        "A must not be handed back a record of the old spelling"
    );
    for device in [&a, &b] {
        assert_eq!(
            device.read(&format!("{new}/{top} one.md")).as_deref(),
            Some("One")
        );
        assert_eq!(
            device.read(&format!("{new}/sub/{top} deep.md")).as_deref(),
            Some("Deep")
        );
    }
    finish(
        a,
        b,
        &top,
        &[&top, &new, &format!("{new}/sub")],
        "after respelling",
    )
    .await;
}

/// The same rename at the vault root, the shape QA drove (`ios-Plans` ->
/// `ios-plans`): the renamed folder is a top-level folder.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_case_only_rename_of_a_top_level_folder_respells_it_on_a_case_insensitive_peer() {
    let Some(parent) = case_insensitive_parent("top-level case-only rename") else {
        return;
    };
    let server = server();
    let stem = common::unique("spell-root");
    let (old, new) = (format!("Ios-{stem}"), format!("ios-{stem}"));
    let mut a = Device::connect(&server).await;
    for title in ["one", "two", "three"] {
        a.store
            .create(&old, &format!("{stem} {title}"), "Body")
            .expect("A writes a note");
    }
    a.store
        .create(&format!("{old}/sub"), &format!("{stem} deep"), "Deep")
        .expect("A writes a note in a subfolder");
    a.sync("A baseline").await;
    let mut b = Device::connect_in(&server, &parent).await;
    b.sync("B baseline").await;

    // The peer is a CLI: a plain `mv`, no store workflow behind it.
    std::fs::rename(a.vault.join(&old), a.vault.join(&new)).expect("A runs mv");
    a.sync("A pushes the rename").await;
    for cycle in 1..=4 {
        b.sync(&format!("B cycle {cycle}")).await;
        a.sync(&format!("A cycle {cycle}")).await;
    }

    for (label, device) in [("A", &a), ("B", &b)] {
        assert_eq!(
            root_spellings(device, &new),
            [new.clone()],
            "{label} must hold only the new spelling at the root"
        );
        assert_eq!(
            dir_spellings(device, &stem),
            [new.clone(), format!("{new}/sub")],
            "{label}'s folders"
        );
        assert_eq!(
            device.read(&format!("{new}/sub/{stem} deep.md")).as_deref(),
            Some("Deep")
        );
        let conflicts: Vec<String> = device
            .paths_of(&stem)
            .into_iter()
            .filter(|path| path.contains("(conflict"))
            .collect();
        assert!(
            conflicts.is_empty(),
            "{label} holds conflict copies {conflicts:?}"
        );
    }
    for _ in 0..2 {
        for device in [&mut a, &mut b] {
            let quiet = device.sync("settle").await;
            assert_eq!(quiet.local_writes_applied, 0, "kept changing: {quiet:?}");
        }
    }
    common::cleanup(&a.vault);
    common::cleanup(&b.vault);
}

/// The peer's rename reaches the device in two cycles, as it does when the
/// live app pulls between the peer's writes: first the notes (and the new
/// directory's record), then the old directory's delete. The notes must not be
/// pushed back to the old spelling in between, which would undo the peer's
/// rename everywhere.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_rename_that_arrives_in_two_cycles_is_not_pushed_back_by_a_case_insensitive_peer() {
    let Some(parent) = case_insensitive_parent("case-only rename in two cycles") else {
        return;
    };
    // A keeps `Ios-x` and `ios-x` side by side for a cycle, which only a
    // case-sensitive disk can do; B is the case-insensitive one.
    let Some(a_parent) = case_sensitive_parent("case-only rename in two cycles") else {
        return;
    };
    let server = server();
    let stem = common::unique("spell-two");
    let (old, new) = (format!("Ios-{stem}"), format!("ios-{stem}"));
    let mut a = Device::connect_in(&server, &a_parent.path).await;
    let titles = ["one", "two", "three"];
    for title in titles {
        a.store
            .create(&old, &format!("{stem} {title}"), "Body")
            .expect("A writes a note");
    }
    a.store
        .create(&format!("{old}/sub"), &format!("{stem} deep"), "Deep")
        .expect("A writes a note in a subfolder");
    a.sync("A baseline").await;
    let mut b = Device::connect_in(&server, &parent).await;
    b.sync("B baseline").await;

    // Cycle one: the notes move to the new spelling. The old directory lives
    // on (it still holds `sub`), so none of its records is deleted yet.
    std::fs::create_dir(a.vault.join(&new)).expect("A makes the new directory");
    for title in titles {
        let file = format!("{stem} {title}.md");
        std::fs::rename(
            a.vault.join(&old).join(&file),
            a.vault.join(&new).join(&file),
        )
        .expect("A moves a note");
    }
    a.sync("A pushes the notes").await;
    // The pull alone leaves B nothing to push: its note names are the
    // disk's, so a second cycle uploads nothing.
    for cycle in 1..=2 {
        let summary = b.sync(&format!("B pulls the notes, cycle {cycle}")).await;
        assert_eq!(
            summary.uploaded, 0,
            "cycle {cycle}: B pushed the peer's notes back to the old spelling: {summary:?}"
        );
    }

    // Cycle two: the subfolder follows and the old directory goes.
    std::fs::rename(
        a.vault.join(&old).join("sub"),
        a.vault.join(&new).join("sub"),
    )
    .expect("A moves the subfolder");
    std::fs::remove_dir(a.vault.join(&old)).expect("A removes the old directory");
    a.sync("A pushes the folder moves").await;
    for cycle in 1..=3 {
        b.sync(&format!("B cycle {cycle}")).await;
        a.sync(&format!("A cycle {cycle}")).await;
    }

    let expected = [new.clone(), format!("{new}/sub")];
    for (label, device) in [("A", &a), ("B", &b)] {
        assert_eq!(
            dir_spellings(device, &stem),
            expected,
            "{label} must hold only the new spelling"
        );
        for title in titles {
            assert_eq!(
                device.read(&format!("{new}/{stem} {title}.md")).as_deref(),
                Some("Body"),
                "{label}: {title}"
            );
        }
        assert_eq!(
            device.read(&format!("{new}/sub/{stem} deep.md")).as_deref(),
            Some("Deep")
        );
        let mut listed: Vec<String> = titles
            .iter()
            .map(|title| format!("{new}/{stem} {title}"))
            .chain([format!("{new}/sub/{stem} deep")])
            .collect();
        listed.sort();
        assert_eq!(
            listed_note_ids(device, &stem),
            listed,
            "{label}'s note list must hold no ghost at the old spelling"
        );
        let conflicts: Vec<String> = device
            .paths_of(&stem)
            .into_iter()
            .filter(|path| path.contains("(conflict"))
            .collect();
        assert!(
            conflicts.is_empty(),
            "{label} holds conflict copies {conflicts:?}"
        );
    }
    common::cleanup(&a.vault);
    common::cleanup(&b.vault);
}

/// The note ids a device's shell lists for this test: the list it built from
/// its sync projections (`Device::sync`), which a disk scan would not catch
/// holding a ghost.
fn listed_note_ids(device: &Device, stem: &str) -> Vec<String> {
    let mut ids: Vec<String> = device
        .listed
        .iter()
        .flatten()
        .filter(|id| id.to_ascii_lowercase().contains(stem))
        .cloned()
        .collect();
    ids.sort();
    ids
}

/// The round trip QA drove on Android: the peer respells `Plans` -> `plans`,
/// then the case-insensitive device respells it again (`plans` -> `PLANS`, done
/// on disk). The shell's note list must follow each respell with no ghost id at
/// the old spelling, and the case-sensitive peer must not be handed back an
/// empty directory at a spelling the folder had before.
#[tokio::test]
#[ignore = "requires a running FUTO_TEST_SERVER"]
async fn a_case_insensitive_device_can_respell_a_folder_back_and_forth_with_its_peer() {
    let Some(parent) = case_insensitive_parent("respell back and forth") else {
        return;
    };
    let server = server();
    let stem = common::unique("spell-round");
    let (first, second, third) = (
        format!("Mesh-{stem}"),
        format!("mesh-{stem}"),
        format!("MESH-{stem}"),
    );
    let ids = |folder: &str| -> Vec<String> {
        let mut ids: Vec<String> = ["one", "two"]
            .iter()
            .map(|title| format!("{folder}/{stem} {title}"))
            .collect();
        ids.sort();
        ids
    };
    let mut a = Device::connect(&server).await;
    for title in ["one", "two"] {
        a.store
            .create(&first, &format!("{stem} {title}"), "Body")
            .expect("A writes a note");
    }
    a.sync("A baseline").await;
    let mut b = Device::connect_in(&server, &parent).await;
    b.sync("B baseline").await;

    std::fs::rename(a.vault.join(&first), a.vault.join(&second)).expect("A runs mv");
    a.sync("A pushes the first respell").await;
    for cycle in 1..=3 {
        b.sync(&format!("B cycle {cycle}")).await;
        a.sync(&format!("A cycle {cycle}")).await;
    }
    assert_eq!(dir_spellings(&b, &stem), [second.clone()], "B's directory");
    assert_eq!(
        listed_note_ids(&b, &stem),
        ids(&second),
        "B's note list must follow the respell, with no ghost at the old spelling"
    );

    // B's user renames the folder while the app is closed: through a temporary
    // name, as a case-insensitive disk requires, then a relaunch and a sync.
    let hop = b.vault.join(format!("tmp-{stem}"));
    std::fs::rename(b.vault.join(&second), &hop).expect("B moves aside");
    std::fs::rename(&hop, b.vault.join(&third)).expect("B takes the new spelling");
    b.relaunch();
    for cycle in 1..=3 {
        b.sync(&format!("B pushes, cycle {cycle}")).await;
        a.sync(&format!("A cycle {cycle}")).await;
    }
    for (label, device) in [("A", &a), ("B", &b)] {
        assert_eq!(
            dir_spellings(device, &stem),
            [third.clone()],
            "{label} must hold only the newest spelling, never an earlier one"
        );
        assert_eq!(
            listed_note_ids(device, &stem),
            ids(&third),
            "{label}'s note list"
        );
        for title in ["one", "two"] {
            assert_eq!(
                device
                    .read(&format!("{third}/{stem} {title}.md"))
                    .as_deref(),
                Some("Body")
            );
        }
    }
    for _ in 0..2 {
        for device in [&mut a, &mut b] {
            let quiet = device.sync("settle").await;
            assert_eq!(quiet.local_writes_applied, 0, "kept changing: {quiet:?}");
        }
    }
    assert_eq!(
        dir_spellings(&a, &stem),
        [third.clone()],
        "A after settling"
    );
    common::cleanup(&a.vault);
    common::cleanup(&b.vault);
}
