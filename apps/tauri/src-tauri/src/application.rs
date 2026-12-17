//! Desktop application composition root.

use crate::application_state::AppState;

/// The debug-only QA bridge, bound to loopback on a per-worktree base port.
///
/// Two deliberate departures from the plugin's defaults, each a fix for
/// repeatedly reported friction:
///
/// * **`127.0.0.1`, not `0.0.0.0`.** The plugin picks a port by trying to BIND
///   it. Binding `0.0.0.0:9223` succeeds even while another process holds
///   `127.0.0.1:9223` (a browser's remote-debugging socket does exactly this),
///   so the plugin logged 9223 as its own while every client — all of which dial
///   `127.0.0.1` — reached the OTHER process. That surfaced as
///   `Could not connect to ws://127.0.0.1:9223` from a perfectly healthy app,
///   and worse, as a harness driving a foreign process. Binding the address
///   clients actually dial makes the scan see what they see, so a squatter
///   pushes the bridge to the next free port instead of aliasing it.
///
/// * **Disjoint per-worktree scan band.** `FUTO_MCP_BASE_PORT` is set by
///   `scripts/tauri-dev.mjs` from the worktree slot (`scripts/lib/slot.mjs`,
///   the single owner of slot derivation — do not re-derive it here). Each slot
///   gets 100 ports because the plugin scans base..base+99; adjacent bases would
///   still overlap and a restart could move one worktree onto another's bridge.
#[cfg(debug_assertions)]
fn mcp_bridge_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let mut builder = tauri_plugin_mcp_bridge::Builder::new().bind_address("127.0.0.1");
    if let Some(port) = std::env::var("FUTO_MCP_BASE_PORT")
        .ok()
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .filter(|port| *port > 0)
    {
        builder = builder.base_port(port);
    }
    builder.build()
}

/// Every plugin the app runs with: the debug QA bridge in debug builds, the updater and window
/// state on desktop.
fn register_plugins(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    let builder = builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_deep_link::init());

    #[cfg(debug_assertions)]
    let builder = builder.plugin(mcp_bridge_plugin());

    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());

    #[cfg(desktop)]
    let builder = match crate::window_state::plugin() {
        Some(plugin) => builder.plugin(plugin),
        None => builder,
    };

    builder
}

pub(crate) fn run() {
    #[cfg(target_os = "macos")]
    crate::app_relaunch::prepare_relaunch_pipe();
    #[cfg(all(target_os = "macos", debug_assertions))]
    crate::dev_app_name::relaunch_under_dev_app_name();
    #[cfg(debug_assertions)]
    crate::dev_log_file::start_dev_log_file();
    crate::platform_integration::prepare_process();

    register_plugins(tauri::Builder::default())
        .manage(AppState::default())
        .on_window_event(crate::close_deadline::on_window_event)
        .on_window_event(crate::window_minimum::on_window_event)
        .on_page_load(on_page_load)
        .setup(setup)
        .invoke_handler(tauri::generate_handler![
            crate::app_data::app_data_write,
            crate::image_commands::fs_save_image,
            crate::image_commands::fs_image_path,
            crate::image_commands::fs_read_image,
            crate::puppet_input::puppet_pointer,
            crate::puppet_keys::puppet_key,
            crate::puppet_notes_dir::puppet_notes_dir_refusal,
            crate::puppet_screenshot::puppet_screenshot,
            crate::dev_open_url::dev_open_url,
            #[cfg(debug_assertions)]
            crate::dev_console_log::dev_console_log,
            crate::open_url_behind::open_url_behind,
            crate::image_commands::fs_paste_clipboard_image,
            crate::close_deadline::close_deadline_set_dirty,
            crate::pdf_export::note_pdf_destination,
            crate::pdf_export::note_pdf_export_ready,
            crate::pdf_export::export_note_pdf,
            crate::pdf_export::publish_note_pdf,
            crate::pdf_export::discard_note_pdf,
            crate::app_menu::app_menu_set_labels,
            crate::app_menu::app_menu_dispatch_for_test,
            crate::platform_integration::desktop_color_scheme::read_desktop_color_scheme,
            crate::filesystem_watcher::fs_start_watcher,
            crate::vault_location::notes_dir_override_load,
            crate::vault_location::notes_dir_override_save,
            crate::vault_location::resolve_default_notes_root,
            crate::vault_location::resolve_notes_root,
            crate::vault_location::vault_status,
            crate::vault_location::vault_display_path,
            crate::desktop_settings::linux_desktop_settings,
            crate::window_controls::window_controls_layout,
            crate::window_reveal::window_reveal,
            crate::external_file_open::external_file_open_requests,
            crate::updater_commands::app_self_update_supported,
            crate::app_relaunch::relaunch_app,
            crate::updater_commands::app_update_check,
            crate::updater_commands::app_update_install,
            crate::updater_commands::app_update_installing,
            crate::license::license_status,
            crate::license::license_enter_key,
            crate::license::license_remove,
            crate::license::license_links,
            crate::license::license_take_pending_link,
            crate::sync::tauri_commands::e2ee_connect,
            crate::sync::tauri_commands::e2ee_resume,
            crate::sync::tauri_commands::e2ee_disconnect,
            crate::sync::tauri_commands::e2ee_status,
            crate::sync::tauri_commands::e2ee_sync_run,
            crate::sync::tauri_commands::e2ee_start_live,
            crate::sync::tauri_commands::e2ee_stop_live,
            crate::sync::tauri_commands::e2ee_note_changed,
            crate::sync::network_link::network_link_up,
            crate::sync::tauri_commands::e2ee_classify_open_note,
            crate::sync::hosted_commands::e2ee_hosted_server_url,
            crate::sync::hosted_commands::e2ee_hosted_probe,
            crate::sync::hosted_commands::sign_in::e2ee_hosted_begin_sign_in,
            crate::sync::hosted_commands::sign_in::e2ee_hosted_resume_sign_in,
            crate::sync::hosted_commands::sign_in::e2ee_hosted_await_sign_in,
            crate::sync::hosted_commands::sign_in::e2ee_hosted_cancel_sign_in,
            #[cfg(debug_assertions)]
            crate::sync::hosted_commands::sign_in::e2ee_hosted_debug_finish_sign_in,
            crate::sync::hosted_commands::account::e2ee_hosted_regions,
            crate::sync::hosted_commands::account::e2ee_hosted_account,
            crate::sync::hosted_commands::account::e2ee_hosted_account_page,
            crate::sync::hosted_commands::account::e2ee_hosted_choose_region,
            crate::sync::hosted_commands::account::e2ee_hosted_delete_account,
            crate::sync::hosted_commands::account::e2ee_hosted_restore_account,
            crate::sync::hosted_commands::account::e2ee_hosted_revoke_session,
            crate::sync::hosted_commands::e2ee_hosted_cancel_wait,
            crate::sync::hosted_commands::e2ee_hosted_billing_status,
            crate::sync::hosted_commands::e2ee_hosted_begin_checkout,
            crate::sync::hosted_commands::e2ee_hosted_billing_portal,
            crate::sync::hosted_commands::e2ee_hosted_await_entitled,
            crate::sync::hosted_commands::e2ee_hosted_current_step,
            crate::sync::hosted_commands::e2ee_hosted_create_vault,
            crate::sync::hosted_commands::e2ee_hosted_unlock_with_recovery_key,
            crate::sync::hosted_commands::e2ee_hosted_new_recovery_key,
            crate::sync::hosted_commands::e2ee_hosted_recovery_key_to_save,
            crate::sync::hosted_commands::e2ee_hosted_confirm_recovery_key_saved,
            crate::sync::hosted_commands::e2ee_hosted_has_unsaved_recovery_key,
            crate::sync::hosted_commands::e2ee_hosted_begin_pairing,
            crate::sync::hosted_commands::e2ee_hosted_complete_pairing,
            crate::sync::hosted_commands::e2ee_hosted_confirm_pairing,
            crate::sync::hosted_commands::e2ee_hosted_await_pairing,
            crate::sync::hosted_commands::e2ee_hosted_has_saved_vault,
            crate::sync::hosted_commands::e2ee_hosted_connect,
            crate::sync::hosted_commands::e2ee_hosted_sign_out,
            crate::sync::hosted_commands::forget::e2ee_hosted_holds_vault,
            crate::sync::hosted_commands::forget::e2ee_hosted_forget_vault,
            crate::sync::agent_pairing_commands::e2ee_server_info,
            crate::sync::agent_pairing_commands::e2ee_pairing_links,
            crate::sync::agent_pairing_commands::e2ee_invite_create,
            crate::sync::agent_pairing_commands::e2ee_invite_status,
            crate::sync::agent_pairing_commands::e2ee_invite_cancel,
            crate::sync::agent_pairing_commands::e2ee_access_list,
            crate::sync::agent_pairing_commands::e2ee_access_remove,
            crate::sync::password_store::e2ee_password_get,
            crate::sync::password_store::file_storage::e2ee_secrets_in_file,
            crate::sync::password_store::e2ee_password_set,
            crate::sync::password_store::e2ee_password_delete,
            crate::sync::password_store::e2ee_session_token_get,
            crate::sync::password_store::e2ee_session_token_set,
            crate::sync::password_store::e2ee_session_token_delete,
            crate::local_notes::local_notes_bootstrap,
            crate::local_notes::local_notes_startup_listing,
            crate::local_notes::local_notes_set_sort_order,
            crate::local_notes::local_notes_recent_ids,
            crate::local_notes::local_notes_snapshot,
            crate::local_notes::local_notes_inventory,
            crate::local_notes::local_notes_scrub_crash_report,
            crate::local_notes::local_notes_read,
            crate::local_notes::local_notes_exists,
            crate::local_notes::local_notes_import_external,
            crate::local_notes::local_notes_save,
            crate::local_notes::local_notes_delete,
            crate::local_notes::local_notes_move,
            crate::local_notes::local_notes_create_folder,
            crate::local_notes::local_notes_rename_folder,
            crate::local_notes::local_notes_move_folder,
            crate::local_notes::local_notes_delete_folder,
            crate::local_notes::local_notes_reset,
            crate::local_notes::reset_check::local_notes_reset_check,
            crate::local_notes::local_notes_search,
            crate::local_notes::local_notes_wait_until_search_ready,
            crate::local_notes::local_notes_rescan,
            crate::local_notes::local_notes_refresh_external_changes,
            crate::editor_host::editor_switch,
            crate::editor_host::editor_request,
            crate::editor_host::editor_checkpoint,
            crate::editor_host::editor_close,
            crate::editor_host::editor_rename,
            crate::editor_host::editor_reload,
            crate::editor_host::editor_note_ids,
            crate::editor_host::editor_hold_saves,
        ])
        .build(crate::platform_integration::with_linux_windows(
            tauri::generate_context!(),
        ))
        .expect("error while building tauri application")
        .run(|_app, _event| {
            // Release the editor lease after a final save.
            if matches!(_event, tauri::RunEvent::Exit) {
                use tauri::Manager;
                let state = _app.state::<crate::application_state::AppState>();
                state.editor.close_all();
                // No page is left to publish a printed PDF: its private file goes.
                state.pdf_exports.discard_all();
            }
            // Every exit, however it was reached, ends a terminate: that AppKit is waiting on.
            #[cfg(target_os = "macos")]
            if matches!(_event, tauri::RunEvent::ExitRequested { .. }) {
                crate::macos_terminate::reply_to_pending_terminate();
            }
        });
}

/// A page started loading: what the old one left in progress has nobody to finish it.
fn on_page_load(webview: &tauri::Webview, payload: &tauri::webview::PageLoadPayload<'_>) {
    if !matches!(payload.event(), tauri::webview::PageLoadEvent::Started) {
        return;
    }
    // A new page has not reported anything yet; the old one's dirty flag is void.
    crate::close_deadline::mark_clean();
    // Nor will it publish or discard the PDFs the old page printed.
    use tauri::Manager;
    webview
        .state::<crate::application_state::AppState>()
        .pdf_exports
        .page_loaded(webview.label());
}

/// Everything the app installs once its handle exists, in order.
fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    use tauri::Manager;
    let handle = app.handle();
    if let Ok(root) = crate::vault_location::root(handle) {
        futo_notes_core::panic_reporter::install(
            root.join(".crashlogs"),
            futo_notes_core::panic_reporter::PanicReportIdentity {
                app_version: env!("CARGO_PKG_VERSION").to_owned(),
                platform: "tauri-rust".to_owned(),
                device_info: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
                // One id per process, like the JS reporter's per-launch
                // `sessionId`; a resent report keeps it, so the collector
                // stores it once.
                session_id: Some(format!("{:032x}", rand::random::<u128>())),
            },
        );
    }
    crate::platform_integration::configure_app(handle)?;
    crate::app_menu::install(handle)?;
    #[cfg(target_os = "macos")]
    if let Err(error) = crate::macos_terminate::install(handle) {
        // Dock/AppleScript quit then end the old way (no save flush).
        futo_notes_core::log_to_stderr!(
            "[quit] cannot route terminate: through the close handler: {error}"
        );
    }
    #[cfg(target_os = "linux")]
    crate::terminate::install_signal_handlers(handle);
    crate::window_reveal::install(handle)?;
    crate::puppet_input::keep_drawing_when_hidden(handle);
    crate::instance_journal::install(handle);
    // Before the frontend can start a cycle: a dev build never syncs into a
    // folder a production install owns, whenever it came to own it.
    handle
        .state::<crate::application_state::AppState>()
        .sync
        .set_root_guard(crate::vault_location::folder_owner::sync_root_guard(handle));
    // Before the frontend exists, so its first sign-in already names this computer.
    crate::device_identity::install(handle);
    crate::close_deadline::watch_web_process(handle);
    crate::license::install(handle);
    crate::local_notes::init_on_startup(handle);
    Ok(())
}
