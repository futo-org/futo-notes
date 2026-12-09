//! The desktop's own light/dark preference.
//!
//! On Linux the page's `prefers-color-scheme` is NOT a reading of the desktop:
//! tao's `set_theme` writes `gtk-application-prefer-dark-theme` and WebKitGTK
//! derives the media query from that same property, so once the window carries a
//! pinned appearance the query only echoes the app's own choice. The xdg desktop
//! portal's `org.freedesktop.appearance` / `color-scheme` is the desktop's
//! answer, and nothing this app does can overwrite it — so it is what `auto`
//! resolves from on a one-shot read. Live changes are the desktop_settings
//! module's portal watcher.

/// The innermost D-Bus variant payload in a `gdbus` line: the text between the
/// last `<` and the `>` that closes it. `<uint32 1>` and the doubly-wrapped
/// `(<<uint32 1>>,)` a `Settings.Read` reply arrives in both yield `uint32 1`.
#[cfg(any(test, target_os = "linux"))]
fn variant_payload(text: &str) -> Option<&str> {
    let after = &text[text.rfind('<')? + 1..];
    Some(after[..after.find('>')?].trim())
}

/// A portal `color-scheme` value as light or dark. The standard key is a
/// `uint32` (0 no preference, 1 prefer dark, 2 prefer light); the
/// `org.gnome.desktop.interface` mirror of it is a string. "No preference" is
/// light, which is what every toolkit renders for it.
#[cfg(any(test, target_os = "linux"))]
fn color_scheme_value_to_theme(payload: &str) -> Option<&'static str> {
    match payload {
        "uint32 1" | "'prefer-dark'" => Some("dark"),
        "uint32 2" | "uint32 0" | "'prefer-light'" | "'default'" => Some("light"),
        _ => None,
    }
}

/// The desktop light/dark preference in a `Settings.Read` reply, or `None` when
/// the portal answered nothing usable (no portal, an error, an unknown value) —
/// in which case `auto` falls back rather than inventing a theme.
#[cfg(any(test, target_os = "linux"))]
fn desktop_theme_from_portal_read(reply: &str) -> Option<&'static str> {
    color_scheme_value_to_theme(variant_payload(reply)?)
}

/// Read the desktop's current light/dark preference.
///
/// `None` off Linux: macOS and Windows report the system appearance through the
/// window itself, and their `auto` leaves the window following the OS, so their
/// `prefers-color-scheme` is a signal they never overwrite. Only Linux needs a
/// channel the app cannot poison.
///
/// `async` + `blocking` because a sync command runs on the main thread, and the
/// Linux read spawns `gdbus` and waits for it — a D-Bus round trip per `auto`
/// resolve, five of them on one KDE theme flip, each of which would otherwise
/// stall the UI.
#[tauri::command]
pub(crate) async fn read_desktop_color_scheme() -> Option<String> {
    crate::background_tasks::blocking(|| Ok(read_desktop_color_scheme_blocking()))
        .await
        .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn read_desktop_color_scheme_blocking() -> Option<String> {
    let output = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let reply = String::from_utf8_lossy(&output.stdout);
    desktop_theme_from_portal_read(&reply).map(str::to_owned)
}

#[cfg(not(target_os = "linux"))]
fn read_desktop_color_scheme_blocking() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_settings_read_reply() {
        assert_eq!(
            desktop_theme_from_portal_read("(<<uint32 1>>,)\n"),
            Some("dark")
        );
        assert_eq!(
            desktop_theme_from_portal_read("(<<uint32 2>>,)\n"),
            Some("light")
        );
        assert_eq!(
            desktop_theme_from_portal_read("(<<uint32 0>>,)\n"),
            Some("light")
        );
        assert_eq!(
            desktop_theme_from_portal_read("(<<'prefer-dark'>>,)\n"),
            Some("dark")
        );
        // A desktop with no portal answers nothing usable; `auto` must fall
        // back rather than invent a theme.
        assert_eq!(desktop_theme_from_portal_read(""), None);
        assert_eq!(
            desktop_theme_from_portal_read(
                "Error: GDBus.Error:org.freedesktop.DBus.Error.ServiceUnknown"
            ),
            None
        );
    }
}
