//! Reopen the window where the user left it: tauri-plugin-window-state, with one record for a
//! window on native Wayland and another for every other display.
//!
//! The plugin saves the window's size in screen pixels and does not say which display measured
//! them, and on Linux the same pixels mean a different window under each. Under XWayland at 1.5x
//! KDE, 2.0.5 saved 1800×1200 for a 1200×800 window, which native Wayland (GTK's whole-number
//! scale of 2) reopened at 900×600; on GNOME 46 with fractional scaling on it saved 1200×800,
//! which reopened at the 720×600 minimum. Either then saved itself again, so the window stayed
//! small. Its own record gives native Wayland the configured 1200×800 on its first launch, and
//! leaves the X11 record, position included, to `GDK_BACKEND=x11` and to an older version.
//!
//! Native Wayland records no position: Wayland gives an app no request that places its own
//! window, so GTK reports 0,0 and the compositor chooses where the window opens.
//!
//! A launch on which GTK has opened no display by the time the plugin is built (or one of a type
//! this does not know) records nothing: either record could be the wrong one.

use tauri_plugin_window_state::StateFlags;

/// The record native Wayland keeps, beside the plugin's `.window-state.json` in the app config
/// directory.
#[cfg(any(test, target_os = "linux"))]
const NATIVE_WAYLAND_FILENAME: &str = ".window-state-wayland.json";

/// The file the plugin reads and writes, and what it saves and restores.
#[derive(Debug)]
struct Record {
    filename: &'static str,
    flags: StateFlags,
}

/// What every version before native Wayland had its own record kept, and what X11, XWayland,
/// macOS and Windows still keep.
///
/// VISIBLE and DECORATIONS are never restored: a saved `visible: false` would relaunch the app
/// invisible with no way back, and Linux builds its window undecorated
/// (platform_integration::with_linux_windows) rather than from a stored value.
fn earlier_record() -> Record {
    Record {
        filename: tauri_plugin_window_state::DEFAULT_FILENAME,
        flags: StateFlags::SIZE
            | StateFlags::POSITION
            | StateFlags::MAXIMIZED
            | StateFlags::FULLSCREEN,
    }
}

/// What a window records on the display GTK opened (`GdkWaylandDisplay`, `GdkX11Display`), or
/// `None` to record nothing this launch. With no display opened yet, GTK and tao try again later
/// and may reach either backend, so either record could be the wrong one; so could either for a
/// display this does not know.
#[cfg(any(test, target_os = "linux"))]
fn record_for(gdk_display: Option<&str>) -> Option<Record> {
    match gdk_display? {
        "GdkX11Display" => Some(earlier_record()),
        "GdkWaylandDisplay" => Some(Record {
            filename: NATIVE_WAYLAND_FILENAME,
            flags: earlier_record().flags.difference(StateFlags::POSITION),
        }),
        _ => None,
    }
}

/// The plugin, for the display GTK opened. Built after `prepare_process`, which settles
/// `GDK_BACKEND` and may start the process again.
pub(crate) fn plugin() -> Option<tauri::plugin::TauriPlugin<tauri::Wry>> {
    #[cfg(target_os = "linux")]
    let record = record_for(gdk_display().as_deref())?;
    #[cfg(not(target_os = "linux"))]
    let record = earlier_record();
    Some(
        tauri_plugin_window_state::Builder::new()
            .with_filename(record.filename)
            .with_state_flags(record.flags)
            .build(),
    )
}

/// The type of display GTK opens, from `GDK_BACKEND`, a list it falls back along, so
/// `wayland,x11` with no compositor to reach opens X11. GTK is started here; the app's own start
/// then finds it running.
#[cfg(target_os = "linux")]
fn gdk_display() -> Option<String> {
    use gtk::glib::object::ObjectExt;
    gtk::init().ok()?;
    Some(gtk::gdk::Display::default()?.type_().name().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(record: Option<Record>) -> Option<(&'static str, u32)> {
        record.map(|record| (record.filename, record.flags.bits()))
    }

    #[test]
    fn native_wayland_keeps_its_own_record_without_a_position() {
        assert_eq!(
            read(record_for(Some("GdkWaylandDisplay"))),
            Some((
                ".window-state-wayland.json",
                (StateFlags::SIZE | StateFlags::MAXIMIZED | StateFlags::FULLSCREEN).bits()
            ))
        );
    }

    #[test]
    fn x11_and_platforms_without_gtk_keep_the_record_earlier_versions_wrote() {
        let earlier = Some((
            ".window-state.json",
            (StateFlags::SIZE
                | StateFlags::POSITION
                | StateFlags::MAXIMIZED
                | StateFlags::FULLSCREEN)
                .bits(),
        ));
        assert_eq!(read(record_for(Some("GdkX11Display"))), earlier);
        assert_eq!(read(Some(earlier_record())), earlier);
    }

    /// GTK may yet open Wayland or X11, and the other's pixels are what shrank the window.
    #[test]
    fn a_display_gtk_has_not_opened_or_does_not_know_touches_neither_record() {
        assert_eq!(read(record_for(None)), None);
        assert_eq!(read(record_for(Some("GdkBroadwayDisplay"))), None);
    }
}
