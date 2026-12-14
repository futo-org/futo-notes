use super::*;

fn swapped_folder() -> (std::path::PathBuf, ConnectedState) {
    let root = std::env::temp_dir().join(format!(
        "futo-ended-by-swap-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let mut state = ConnectedState::new(
        "http://127.0.0.1:1".into(),
        "token".into(),
        "user".into(),
        "collection".into(),
        [7; 32],
    );
    checkpoint::save(&root, &mut state).unwrap();
    std::fs::write(checkpoint::state_path(&root), "another vault").unwrap();
    (root, state)
}

fn stopped_by(kind: SyncErrorKind, reached: ConnectedState) -> StoppedStep {
    StoppedStep {
        kind,
        summary: SyncSummary::default(),
        reached,
    }
}

#[test]
fn a_step_stopped_by_the_swap_ends_with_what_it_did() {
    for kind in [
        SyncErrorKind::Io("refused".into()),
        SyncErrorKind::VaultMissing("gone".into()),
    ] {
        let (root, state) = swapped_folder();
        let stopped = stopped_by(kind, state.clone());

        let ended = ended_by_swap(&root, &state, stopped);

        std::fs::remove_dir_all(&root).unwrap();
        assert!(ended.is_ok());
    }
}

#[test]
fn an_account_refusal_met_during_a_swap_still_fails_the_step() {
    let (root, state) = swapped_folder();
    let stopped = stopped_by(SyncErrorKind::NoRegion, state.clone());

    let ended = ended_by_swap(&root, &state, stopped);

    std::fs::remove_dir_all(&root).unwrap();
    assert!(matches!(
        ended,
        Err(CycleFailure {
            kind: SyncErrorKind::NoRegion,
            ..
        })
    ));
}
