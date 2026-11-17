//! The attempt and the scan the desktop holds between commands.

use super::*;

/// Every step that needs an attempt says so as a variant, rather than
/// panicking or reporting a network failure that never happened.
#[test]
fn a_step_before_sign_in_began_reports_not_signed_in() {
    let state = HostedSetupState::default();
    assert!(matches!(
        state.current().err(),
        Some(HostedErrorOutput::NotSignedIn)
    ));
}

/// Pressing "Log in with FUTO" again replaces the attempt rather than
/// leaving two in flight.
#[test]
fn beginning_again_replaces_the_attempt() {
    let state = HostedSetupState::default();
    state.replace(Arc::new(
        HostedSetup::at("https://one.example").expect("setup"),
    ));
    state.replace(Arc::new(
        HostedSetup::at("https://two.example").expect("setup"),
    ));
    assert_eq!(
        state.current().expect("an attempt").server_url(),
        "https://two.example"
    );
}

/// Confirming without having scanned anything has nothing to post, and is
/// refused rather than reaching the relay with whatever was last there.
#[test]
fn confirming_before_a_scan_has_nothing_to_send() {
    let state = HostedSetupState::default();
    assert!(matches!(
        state.held_scan().err(),
        Some(HostedErrorOutput::PairingNotStarted)
    ));
}

/// A scan is held for exactly one confirmation. Pointing the camera
/// somewhere else replaces it, and a confirmation spends it — so a stale
/// sheet cannot re-post a vault key.
#[test]
fn a_held_scan_is_replaced_by_the_next_one_and_spent_by_a_confirm() {
    let state = HostedSetupState::default();
    let setup = HostedSetup::at("https://pairing.example").expect("setup");
    let code = |name: &str| {
        format!(
            concat!(
                r#"{{"futo_notes_pairing":1,"id":"pairing-1","#,
                r#""public_key":"BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc","#,
                r#""device_name":"{}","platform":"desktop"}}"#,
            ),
            name
        )
    };

    state.hold_scan(
        setup
            .complete_pairing(&code("Kitchen laptop"))
            .expect("scan"),
    );
    assert_eq!(
        state.held_scan().expect("held").device_name(),
        "Kitchen laptop"
    );

    state.hold_scan(setup.complete_pairing(&code("Studio iMac")).expect("scan"));
    assert_eq!(
        state.held_scan().expect("held").device_name(),
        "Studio iMac"
    );

    state.forget_scan();
    assert!(state.held_scan().is_err());
}
