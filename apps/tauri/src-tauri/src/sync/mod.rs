//! Desktop adapter for the shared end-to-end encrypted sync crate.

pub(crate) mod agent_pairing_commands;
mod cycle_runner;
mod frontend_contract;
pub(crate) mod hosted_commands;
pub(crate) mod network_link;
pub(crate) mod password_store;
pub(crate) mod tauri_commands;
mod tauri_events;
