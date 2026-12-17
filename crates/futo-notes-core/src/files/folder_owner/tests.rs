use super::*;

const PROD: &str = "com.futo.notes";
const DEV: &str = "com.futo.notes.dev";

fn scratch(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "futo-owner-{label}-{}-{}",
        std::process::id(),
        super::super::now_ms()
    ));
    fs::create_dir_all(&dir).unwrap();
    fs::canonicalize(dir).unwrap()
}

#[derive(serde::Deserialize)]
struct Case {
    name: String,
    #[serde(rename = "ownIdentifier")]
    own: String,
    marker: Option<String>,
    #[serde(rename = "hasSyncState")]
    has_sync_state: bool,
    #[serde(rename = "isOwnDefault")]
    is_own_default: bool,
    expected: String,
}

/// The same cases the Kotlin test reads: one rule, two implementations.
#[test]
fn the_rule_matches_the_cross_platform_cases() {
    #[derive(serde::Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }
    let fixture: Fixture = serde_json::from_str(include_str!(
        "../../../../../tests/conformance/folder-owner.json"
    ))
    .unwrap();
    assert!(!fixture.cases.is_empty());
    for case in fixture.cases {
        let got = match decide(
            &case.own,
            case.marker.as_deref(),
            case.has_sync_state,
            case.is_own_default,
        ) {
            Ok(()) => "accept",
            Err(OwnerRefusal::ProductionFolder) => "production-folder",
            Err(OwnerRefusal::UnmarkedSyncedFolder) => "unmarked-synced-folder",
            Err(other) => panic!("{}: decide never answers {other:?}", case.name),
        };
        assert_eq!(got, case.expected, "{}", case.name);
    }
}

/// The claim cases, shared with the Kotlin test.
#[test]
fn the_claim_rule_matches_the_cross_platform_cases() {
    #[derive(serde::Deserialize)]
    struct ClaimCase {
        name: String,
        #[serde(rename = "ownIdentifier")]
        own: String,
        marker: Option<String>,
        expected: String,
    }
    #[derive(serde::Deserialize)]
    struct Fixture {
        #[serde(rename = "claimCases")]
        claim_cases: Vec<ClaimCase>,
    }
    let fixture: Fixture = serde_json::from_str(include_str!(
        "../../../../../tests/conformance/folder-owner.json"
    ))
    .unwrap();
    assert!(!fixture.claim_cases.is_empty());
    for case in fixture.claim_cases {
        let got = match claim_action(&case.own, case.marker.as_deref()) {
            ClaimAction::Leave => "leave",
            ClaimAction::Write => "write",
            ClaimAction::Refuse => "refuse",
        };
        assert_eq!(got, case.expected, "{}", case.name);
    }
}

#[test]
fn claiming_writes_the_identifier_and_the_own_mark_is_accepted() {
    let folder = scratch("own");
    claim_folder(DEV, &folder).unwrap();
    assert_eq!(
        fs::read_to_string(folder.join(OWNER_MARKER_FILE)).unwrap(),
        format!("{DEV}\n")
    );
    assert_eq!(check_folder(DEV, &folder, false), Ok(()));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_dev_build_refuses_a_folder_a_production_install_marked() {
    let folder = scratch("prod-marked");
    claim_folder(PROD, &folder).unwrap();
    assert_eq!(
        check_folder(DEV, &folder, false),
        Err(OwnerRefusal::ProductionFolder)
    );
    // Not even its own default folder may be a production folder.
    assert_eq!(
        check_folder(DEV, &folder, true),
        Err(OwnerRefusal::ProductionFolder)
    );
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_production_build_is_never_refused_and_takes_over_a_dev_mark() {
    let folder = scratch("dev-marked");
    claim_folder(DEV, &folder).unwrap();
    assert_eq!(check_folder(PROD, &folder, false), Ok(()));
    // Dev first, production second: its claim wins, so the dev build that
    // marked the folder first now refuses it, even with production sync state.
    claim_folder(PROD, &folder).unwrap();
    assert_eq!(
        fs::read_to_string(folder.join(OWNER_MARKER_FILE)).unwrap(),
        format!("{PROD}\n")
    );
    fs::write(folder.join(SYNC_STATE_FILE), "{}").unwrap();
    assert_eq!(
        check_folder(DEV, &folder, false),
        Err(OwnerRefusal::ProductionFolder)
    );
    assert!(matches!(
        claim_folder(DEV, &folder),
        Err(ClaimError::Refused(OwnerRefusal::ProductionFolder))
    ));
    // The re-mark leaves no temp file behind.
    let leftovers = fs::read_dir(&folder)
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().contains("tmp"))
        .count();
    assert_eq!(leftovers, 0);
    // An unmarked folder gets the production mark.
    let unmarked = scratch("prod-unmarked");
    claim_folder(PROD, &unmarked).unwrap();
    assert_eq!(
        fs::read_to_string(unmarked.join(OWNER_MARKER_FILE)).unwrap(),
        format!("{PROD}\n")
    );
    fs::remove_dir_all(folder).unwrap();
    fs::remove_dir_all(unmarked).unwrap();
}

/// A crash between creating the mark and writing it leaves it zero-length. The
/// adapters read that as no mark, as the shared fixture does: with sync state
/// beside it the folder is refused, and without any it is the user's.
#[test]
fn an_empty_or_blank_mark_beside_sync_state_counts_as_no_mark() {
    for (label, blank) in [("empty", ""), ("blank", "  \n\n")] {
        let folder = scratch(&format!("blank-{label}"));
        fs::write(folder.join(OWNER_MARKER_FILE), blank).unwrap();
        fs::write(folder.join(SYNC_STATE_FILE), "{}").unwrap();
        assert_eq!(
            check_folder(DEV, &folder, false),
            Err(OwnerRefusal::UnmarkedSyncedFolder),
            "{label}"
        );
        // The same in a subfolder and an ancestor.
        let sub = folder.join("Sub");
        fs::create_dir(&sub).unwrap();
        assert_eq!(
            check_folder(DEV, &sub, false),
            Err(OwnerRefusal::UnmarkedSyncedFolder),
            "{label} ancestor"
        );
        // Its own default folder is exempt, exactly as with no mark at all.
        assert_eq!(check_folder(DEV, &folder, true), Ok(()));
        assert_eq!(check_folder(PROD, &folder, false), Ok(()));
        fs::remove_file(folder.join(SYNC_STATE_FILE)).unwrap();
        assert_eq!(check_folder(DEV, &folder, false), Ok(()));
        fs::remove_dir_all(folder).unwrap();
    }
}

#[test]
fn a_blank_mark_is_written_over_when_claiming() {
    let folder = scratch("blank-claim");
    fs::write(folder.join(OWNER_MARKER_FILE), "").unwrap();
    claim_folder(DEV, &folder).unwrap();
    assert_eq!(
        fs::read_to_string(folder.join(OWNER_MARKER_FILE)).unwrap(),
        format!("{DEV}\n")
    );
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn reach_decides_how_far_the_check_reads() {
    let folder = scratch("reach");
    let hidden = folder.join(".private").join("Notes");
    fs::create_dir_all(&hidden).unwrap();
    claim_folder(PROD, &hidden).unwrap();
    let synced = folder.join(".archive").join("old");
    fs::create_dir_all(&synced).unwrap();
    fs::write(synced.join(SYNC_STATE_FILE), "{}").unwrap();
    let check = |reach| check_folder_reaching(DEV, &folder, false, reach);
    assert_eq!(check(Reach::Spine), Ok(()));
    assert_eq!(check(Reach::Visible), Ok(()));
    assert_eq!(
        check(Reach::Everything),
        Err(OwnerRefusal::ProductionFolder)
    );
    fs::remove_dir_all(&hidden).unwrap();
    assert_eq!(
        check(Reach::Everything),
        Err(OwnerRefusal::UnmarkedSyncedFolder)
    );
    // The spine reads the folder and its ancestors, not what is below.
    let below = scratch("reach-below");
    let inner = below.join("Notes");
    fs::create_dir_all(&inner).unwrap();
    claim_folder(PROD, &inner).unwrap();
    assert_eq!(
        check_folder_reaching(DEV, &below, false, Reach::Spine),
        Ok(())
    );
    assert_eq!(
        check_folder_reaching(DEV, &inner, false, Reach::Spine),
        Err(OwnerRefusal::ProductionFolder)
    );
    fs::remove_dir_all(folder).unwrap();
    fs::remove_dir_all(below).unwrap();
}

#[test]
fn a_production_folder_wins_over_an_unmarked_synced_one_in_either_order() {
    // Directory order differs by filesystem; names fix the walk order, so
    // put the production folder both before and after the synced one.
    for (prod_name, synced_name) in [("a-prod", "z-synced"), ("z-prod", "a-synced")] {
        let folder = scratch(&format!("both-{prod_name}"));
        let synced = folder.join(synced_name);
        fs::create_dir(&synced).unwrap();
        fs::write(synced.join(SYNC_STATE_FILE), "{}").unwrap();
        let prod = folder.join(prod_name);
        fs::create_dir(&prod).unwrap();
        claim_folder(PROD, &prod).unwrap();
        assert_eq!(
            check_folder(DEV, &folder, false),
            Err(OwnerRefusal::ProductionFolder),
            "{prod_name} before/after {synced_name}"
        );
        fs::remove_dir_all(&prod).unwrap();
        assert_eq!(
            check_folder(DEV, &folder, false),
            Err(OwnerRefusal::UnmarkedSyncedFolder)
        );
        fs::remove_dir_all(folder).unwrap();
    }
}

#[test]
fn a_dev_build_never_overwrites_a_production_mark_when_claiming() {
    let folder = scratch("claim-over-prod");
    claim_folder(PROD, &folder).unwrap();
    assert!(matches!(
        claim_folder(DEV, &folder),
        Err(ClaimError::Refused(OwnerRefusal::ProductionFolder))
    ));
    assert_eq!(
        fs::read_to_string(folder.join(OWNER_MARKER_FILE)).unwrap(),
        format!("{PROD}\n")
    );
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_unmarked_folder_with_sync_state_is_refused_by_dev_unless_it_is_its_default() {
    let folder = scratch("unmarked-synced");
    fs::write(folder.join(SYNC_STATE_FILE), "{}").unwrap();
    assert_eq!(
        check_folder(DEV, &folder, false),
        Err(OwnerRefusal::UnmarkedSyncedFolder)
    );
    assert_eq!(check_folder(DEV, &folder, true), Ok(()));
    assert_eq!(check_folder(PROD, &folder, false), Ok(()));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_folder_inside_or_holding_the_production_folder_is_refused_at_any_depth() {
    let outer = scratch("outer");
    let inner = outer.join("Notes");
    let deeper = inner.join("Deeper");
    fs::create_dir_all(&deeper).unwrap();
    claim_folder(PROD, &inner).unwrap();
    // Holding it.
    assert_eq!(
        check_folder(DEV, &outer, false),
        Err(OwnerRefusal::ProductionFolder)
    );
    // Inside it.
    assert_eq!(
        check_folder(DEV, &deeper, false),
        Err(OwnerRefusal::ProductionFolder)
    );
    // Production never is refused.
    assert_eq!(check_folder(PROD, &outer, false), Ok(()));
    fs::remove_dir_all(outer).unwrap();
}

#[test]
fn a_folder_two_or_more_levels_above_the_production_folder_is_refused() {
    let grandparent = scratch("grandparent");
    let vault = grandparent.join("a").join("b").join("c").join("Notes");
    fs::create_dir_all(&vault).unwrap();
    claim_folder(PROD, &vault).unwrap();
    assert_eq!(
        check_folder(DEV, &grandparent, false),
        Err(OwnerRefusal::ProductionFolder)
    );
    assert_eq!(
        check_folder(DEV, &grandparent.join("a"), false),
        Err(OwnerRefusal::ProductionFolder)
    );
    // A sibling branch is fine.
    fs::create_dir_all(grandparent.join("elsewhere")).unwrap();
    assert_eq!(
        check_folder(DEV, &grandparent.join("elsewhere"), false),
        Ok(())
    );
    fs::remove_dir_all(grandparent).unwrap();
}

#[test]
fn a_folder_inside_an_unmarked_synced_vault_is_refused_by_dev() {
    let vault = scratch("legacy-vault");
    let sub = vault.join("Work");
    fs::create_dir_all(&sub).unwrap();
    fs::write(vault.join(SYNC_STATE_FILE), "{}").unwrap();
    assert_eq!(
        check_folder(DEV, &sub, false),
        Err(OwnerRefusal::UnmarkedSyncedFolder)
    );
    // And the folder holding such a vault.
    let parent = scratch("legacy-parent");
    let held = parent.join("Notes");
    fs::create_dir_all(&held).unwrap();
    fs::write(held.join(SYNC_STATE_FILE), "{}").unwrap();
    assert_eq!(
        check_folder(DEV, &parent, false),
        Err(OwnerRefusal::UnmarkedSyncedFolder)
    );
    fs::remove_dir_all(vault).unwrap();
    fs::remove_dir_all(parent).unwrap();
}

#[test]
fn a_walk_that_hits_the_folder_cap_refuses_a_dev_build_with_a_reason() {
    let folder = scratch("wide");
    for index in 0..=MAX_DESCENDANT_FOLDERS {
        fs::create_dir(folder.join(format!("f{index}"))).unwrap();
    }
    assert_eq!(
        check_folder(DEV, &folder, false),
        Err(OwnerRefusal::TreeTooLarge)
    );
    assert_eq!(check_folder(PROD, &folder, false), Ok(()));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn dot_folders_are_not_walked() {
    let folder = scratch("dots");
    let hidden = folder.join(".git").join("Notes");
    fs::create_dir_all(&hidden).unwrap();
    claim_folder(PROD, &hidden).unwrap();
    assert_eq!(check_folder(DEV, &folder, false), Ok(()));
    fs::remove_dir_all(folder).unwrap();
}

#[cfg(unix)]
#[test]
fn the_walk_does_not_follow_a_symlinked_folder() {
    let folder = scratch("link-walk");
    let elsewhere = scratch("link-target");
    claim_folder(PROD, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, folder.join("link")).unwrap();
    assert_eq!(check_folder(DEV, &folder, false), Ok(()));
    fs::remove_dir_all(folder).unwrap();
    fs::remove_dir_all(elsewhere).unwrap();
}

#[cfg(unix)]
#[test]
fn a_folder_reached_through_a_symlinked_ancestor_is_judged_where_it_is() {
    let real = scratch("link-real");
    let vault = real.join("Notes");
    fs::create_dir_all(vault.join("Sub")).unwrap();
    claim_folder(PROD, &vault).unwrap();
    let elsewhere = scratch("link-home");
    std::os::unix::fs::symlink(&real, elsewhere.join("shortcut")).unwrap();
    let through_link = elsewhere.join("shortcut").join("Notes").join("Sub");
    assert_eq!(
        check_folder(DEV, &through_link, false),
        Err(OwnerRefusal::ProductionFolder)
    );
    fs::remove_dir_all(real).unwrap();
    fs::remove_dir_all(elsewhere).unwrap();
}

#[cfg(unix)]
#[test]
fn claiming_never_writes_through_a_symlinked_mark() {
    let folder = scratch("link-mark");
    let victim = scratch("link-victim").join("precious.txt");
    fs::write(&victim, "keep me").unwrap();
    std::os::unix::fs::symlink(&victim, folder.join(OWNER_MARKER_FILE)).unwrap();
    assert!(matches!(
        claim_folder(DEV, &folder),
        Err(ClaimError::Refused(OwnerRefusal::UnsafeMarker))
    ));
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
    assert_eq!(
        check_folder(DEV, &folder, false),
        Err(OwnerRefusal::UnsafeMarker)
    );
    // A production build leaves it alone and is not refused.
    claim_folder(PROD, &folder).unwrap();
    assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
    // A dangling link is no different.
    fs::remove_file(folder.join(OWNER_MARKER_FILE)).unwrap();
    std::os::unix::fs::symlink(folder.join("nothing"), folder.join(OWNER_MARKER_FILE)).unwrap();
    assert!(matches!(
        claim_folder(DEV, &folder),
        Err(ClaimError::Refused(OwnerRefusal::UnsafeMarker))
    ));
    assert!(!folder.join("nothing").exists());
    fs::remove_dir_all(folder).unwrap();
    fs::remove_dir_all(victim.parent().unwrap()).unwrap();
}

#[test]
fn a_mark_that_is_a_directory_is_unsafe() {
    let folder = scratch("dir-mark");
    fs::create_dir(folder.join(OWNER_MARKER_FILE)).unwrap();
    assert!(matches!(
        claim_folder(DEV, &folder),
        Err(ClaimError::Refused(OwnerRefusal::UnsafeMarker))
    ));
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn concurrent_first_opens_end_with_the_folder_production_owned() {
    let folder = scratch("race");
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let spawn = |identifier: &'static str| {
        let folder = folder.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            barrier.wait();
            claim_folder(identifier, &folder)
        })
    };
    let (prod, dev) = (spawn(PROD), spawn(DEV));
    let (prod, dev) = (prod.join().unwrap(), dev.join().unwrap());
    assert!(prod.is_ok());
    // Production's claim wins whichever got there first: either the dev build
    // was told no and wrote nothing, or it marked the folder and production
    // then took the mark over. Either way the folder ends up production's and
    // every later dev check refuses it.
    assert_eq!(
        fs::read_to_string(folder.join(OWNER_MARKER_FILE))
            .unwrap()
            .trim(),
        PROD
    );
    assert_eq!(
        check_folder(DEV, &folder, false),
        Err(OwnerRefusal::ProductionFolder)
    );
    let _ = dev;
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn claiming_never_creates_a_vanished_folder_and_is_idempotent() {
    let folder = scratch("vanished");
    fs::remove_dir_all(&folder).unwrap();
    claim_folder(DEV, &folder).unwrap();
    assert!(!folder.exists());

    fs::create_dir_all(&folder).unwrap();
    claim_folder(DEV, &folder).unwrap();
    let first = fs::metadata(folder.join(OWNER_MARKER_FILE))
        .unwrap()
        .modified()
        .unwrap();
    claim_folder(DEV, &folder).unwrap();
    let again = fs::metadata(folder.join(OWNER_MARKER_FILE))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(first, again);
    fs::remove_dir_all(folder).unwrap();
}
