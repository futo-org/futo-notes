//! FUTO Notes desktop adapter.
//!
//! Domain behavior lives in the shared `futo-notes-*` crates. This crate owns
//! only Tauri IPC, desktop lifecycle, OS integration, and translation between
//! those two boundaries.

mod app_data;
mod app_menu;
mod application;
mod application_state;
mod background_tasks;
mod close_deadline;
mod desktop_settings;
#[cfg(all(target_os = "macos", debug_assertions))]
mod dev_app_name;
#[cfg(debug_assertions)]
mod dev_console_log;
#[cfg(debug_assertions)]
mod dev_log_file;
mod dev_open_url;
mod device_identity;
mod editor_host;
mod external_file_open;
mod filesystem_watcher;
mod image_commands;
mod instance_journal;
mod license;
mod local_notes;
#[cfg(target_os = "macos")]
mod macos_terminate;
mod open_url_behind;
mod panic_reporter;
mod pdf_export;
mod platform_integration;
mod portal_vault;
mod puppet_input;
mod puppet_keys;
mod puppet_notes_dir;
mod puppet_screenshot;
mod sync;
mod system_trash;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod terminate;
mod updater_commands;
mod vault_location;
mod window_controls;
mod window_minimum;
mod window_reveal;
mod window_state;

pub fn run() {
    application::run();
}
