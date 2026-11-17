//! The regional transport against the real hosted service: the `api`,
//! `storage` and `mock-oidc` binaries a futo-notes-server release ships, run
//! by its test-stack bundle (`hosted-stack.sh up`, which prints the
//! `HOSTED_STACK_*` lines this reads). Gated on `HOSTED_STACK_API_URL`:
//!
//!   eval "$(futo-notes-hosted-stack/hosted-stack.sh env | sed 's/^/export /')"
//!   cargo test -p futo-notes-sync --test hosted_stack -- --ignored
//!
//! The scenarios are the ones `tests/hosted_setup.rs` runs against the stub;
//! here each signs in as a fresh identity-provider `sub`, so each is its own
//! account.

// Shared with `hosted_setup.rs`, which runs every scenario; this runs two.
#[allow(dead_code, unused_imports)]
mod hosted_scenarios;

fn stack_or_skip(test: &str) -> Option<String> {
    match std::env::var("HOSTED_STACK_API_URL") {
        Ok(api) if !api.trim().is_empty() => Some(api.trim().trim_end_matches('/').to_owned()),
        _ => {
            eprintln!("[skip] {test}: set HOSTED_STACK_API_URL (hosted-stack.sh up prints it)");
            None
        }
    }
}

macro_rules! against_the_stack {
    ($($name:ident,)+) => {
        $(
            #[tokio::test]
            #[ignore = "requires the hosted test stack (HOSTED_STACK_API_URL)"]
            async fn $name() {
                let Some(api) = stack_or_skip(stringify!($name)) else {
                    return;
                };
                let sub = format!("{}-{}", stringify!($name), uuid::Uuid::now_v7());
                hosted_scenarios::ACCOUNT
                    .scope(sub, hosted_scenarios::$name(&api))
                    .await;
            }
        )+
    };
}

against_the_stack! {
    a_note_round_trips_through_the_region,
    a_pending_deletion_stops_sync_until_restored,
}
