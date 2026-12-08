//! Operating-system startup integration, isolated from application composition.

use tauri::Manager;

#[cfg(target_os = "linux")]
mod appimage_library_path;
pub(crate) mod desktop_color_scheme;
#[cfg(target_os = "linux")]
mod no_avx_cpu;
#[cfg(target_os = "linux")]
mod switch_off_overwrite_key;
#[cfg(target_os = "macos")]
mod switch_off_quoted_keystrokes;
#[cfg(target_os = "linux")]
mod xwayland_scale;

#[cfg(target_os = "linux")]
use switch_off_overwrite_key::switch_off_overwrite_key;
#[cfg(target_os = "macos")]
use switch_off_quoted_keystrokes::switch_off_quoted_keystrokes;

pub(crate) fn prepare_process() {
    #[cfg(unix)]
    raise_fd_limit();
    #[cfg(target_os = "linux")]
    {
        let has_nvidia_gpu = linux_has_nvidia_gpu();
        configure_linux_display_backend(has_nvidia_gpu);
        // Before the scale check, which can leave a thread running and restarts the process.
        no_avx_cpu::avoid_webkit_avx_crash();
        xwayland_scale::correct_xwayland_scale();
        // After the scale check: a restarted app needs the AppImage's libraries too.
        appimage_library_path::drop_appimage_library_path();
        configure_linux_renderer(has_nvidia_gpu);
        install_linux_log_filters();
    }
    #[cfg(all(target_os = "macos", debug_assertions))]
    opt_out_of_app_nap();
    #[cfg(target_os = "macos")]
    switch_off_quoted_keystrokes();
}

/// Debug builds only. App Nap throttles an app whose windows are hidden or
/// occluded, and hardest while other worktrees compile: the debug app then
/// answered `just puppet` calls seconds late or not at all. A user-initiated
/// activity keeps it out of App Nap for the life of the process; the
/// `AllowingIdleSystemSleep` variant still lets an idle Mac sleep.
#[cfg(all(target_os = "macos", debug_assertions))]
fn opt_out_of_app_nap() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("FUTO Notes debug build: answer the QA bridge while in the background"),
    );
    // Held until exit: ending the activity would let App Nap back in.
    std::mem::forget(activity);
}

pub(crate) fn is_flatpak() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

pub(crate) fn configure_app(app: &tauri::AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(desktop)]
    if std::env::var("FUTO_NOTES_MULTI_INSTANCE").is_err() {
        app.plugin(tauri_plugin_single_instance::init(|app, arguments, cwd| {
            // On Linux and Windows a `futonotes://` link launches a second
            // process whose only argument is the URL; single-instance hands
            // that argv here, and it is the only place the link appears.
            crate::license::handle_single_instance_arguments(app, &arguments);
            crate::external_file_open::emit_arguments(app, arguments, cwd);
            if let Some(window) = app.get_webview_window("main") {
                // The window starts hidden (window_reveal): a second launch
                // during that gap must reveal it, not just focus a window
                // nobody can see.
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))?;
    }

    #[cfg(target_os = "linux")]
    {
        switch_off_overwrite_key();
        if let Some(window) = app.get_webview_window("main") {
            send_drag_motion_to_page(&window);
        }
        let app = app.clone();
        crate::background_tasks::spawn("futo-linux-desktop-settings", move || {
            if let Err(error) = crate::desktop_settings::watch(app) {
                futo_notes_core::log_to_stderr!("Linux desktop settings watcher stopped: {error}");
            }
        })?;
    }

    Ok(())
}

#[cfg(any(test, target_os = "linux"))]
fn should_suppress_libsoup_warning(domain: Option<&str>, message: &str) -> bool {
    domain == Some("libsoup-http2")
        && message.contains("Unexpected state changed WRITE_DATA -> READ_DATA_START")
        && message.contains("expected to be from READ_HEADERS")
}

/// A drag's pointer motion goes to the page wherever the pointer is. Tauri's resize border for
/// an undecorated window (tauri-runtime-wry `undecorated_resizing`) takes every motion on the
/// web view within 5 px of the window's edge or past it, a held button's too, to show a resize
/// cursor, and stops it there: a selection drag out through the bottom of the window stopped
/// reaching the page, so the note pane, which ends at the window's bottom edge, never scrolled
/// and the selection froze. A motion with a button held that the border would take goes to the
/// web view's own handler instead, as it would without that border; every other motion goes
/// the usual way, and a press on the border still resizes.
#[cfg(target_os = "linux")]
fn send_drag_motion_to_page(window: &tauri::WebviewWindow) {
    let _ = window.with_webview(|webview| {
        use glib::translate::ToGlibPtr;
        use gtk::gdk::{EventType, ModifierType};
        use gtk::prelude::*;

        webview.inner().connect_event(|view, event| {
            let held = ModifierType::BUTTON1_MASK
                | ModifierType::BUTTON2_MASK
                | ModifierType::BUTTON3_MASK;
            if event.event_type() != EventType::MotionNotify
                || !event.state().is_some_and(|state| state.intersects(held))
                || !on_resize_border(view, event)
            {
                return glib::Propagation::Proceed;
            }
            let widget: *mut gtk::ffi::GtkWidget =
                view.upcast_ref::<gtk::Widget>().to_glib_none().0;
            let event: *const gtk::gdk::ffi::GdkEvent = event.to_glib_none().0;
            // SAFETY: the widget is live for this signal's emission, and its class (WebKitGTK's
            // web view) is a GtkWidgetClass whose motion handler takes this motion event, as the
            // `motion-notify-event` signal would have called it.
            unsafe {
                let class = (*widget.cast::<glib::gobject_ffi::GTypeInstance>())
                    .g_class
                    .cast::<gtk::ffi::GtkWidgetClass>();
                if let Some(motion) = (*class).motion_notify_event {
                    motion(widget, event.cast_mut().cast());
                }
            }
            glib::Propagation::Stop
        });
    });
}

/// Whether tauri's resize border takes this motion: the window undecorated, resizable and not
/// maximized, and the pointer within 5 px (times the scale) of its edge or past it, as
/// `undecorated_resizing`'s hit test reads it.
#[cfg(target_os = "linux")]
fn on_resize_border(view: &webkit2gtk::WebView, event: &gtk::gdk::Event) -> bool {
    use gtk::prelude::*;

    let Some(toplevel) = view
        .toplevel()
        .and_then(|w| w.downcast::<gtk::Window>().ok())
    else {
        return false;
    };
    if toplevel.is_decorated() || !toplevel.is_resizable() || toplevel.is_maximized() {
        return false;
    }
    let (Some(window), Some((x, y))) = (toplevel.window(), event.root_coords()) else {
        return false;
    };
    let (left, top) = window.position();
    let border = f64::from(window.scale_factor() * 5);
    let (left, top) = (f64::from(left), f64::from(top));
    let (right, bottom) = (
        left + f64::from(window.width()),
        top + f64::from(window.height()),
    );
    x < left + border || x >= right - border || y < top + border || y >= bottom - border
}

#[cfg(target_os = "linux")]
fn install_linux_log_filters() {
    glib::log_set_handler(
        Some("libsoup-http2"),
        glib::LogLevels::LEVEL_WARNING,
        false,
        false,
        |domain, level, message| {
            if !should_suppress_libsoup_warning(domain, message) {
                glib::log_default_handler(domain, level, Some(message));
            }
        },
    );
}

#[cfg(target_os = "linux")]
fn linux_has_nvidia_gpu() -> bool {
    let drm_vendor_is_nvidia = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("card"))
        .filter_map(|entry| std::fs::read_to_string(entry.path().join("device/vendor")).ok())
        .any(|vendor| is_nvidia_drm_vendor(&vendor));

    if drm_vendor_is_nvidia {
        return true;
    }

    std::fs::read_to_string("/proc/modules")
        .map(|modules| has_nvidia_kernel_module(&modules))
        .unwrap_or(false)
}

/// GTK backend order when the user has not chosen one. X11 first, so a Wayland session runs the
/// app under XWayland, then Wayland for a session with no X server. WebKitGTK is GTK3, which on
/// Wayland renders only at whole-number scales: at a 1.6x display it draws at 2x and the
/// compositor shrinks the window, softening every glyph edge. Under XWayland (KDE "apply scaling
/// themselves") it draws at the true scale.
///
/// With an NVIDIA GPU, Wayland first, as deb and rpm installs ran before 2.0.0. Under XWayland
/// on NVIDIA the window stayed blank: reported on Kubuntu 24.04 (GitHub #67), and reproduced
/// with WebKitGTK's GPU renderer on both XWayland 23.2 (Kubuntu 24.04's) and a current one,
/// while native Wayland drew the same build. A blurry fractional scale beats an empty window.
///
/// The AppImage launch hook leaves the choice to this (`scripts/patch-appimage.mjs`).
#[cfg(any(test, target_os = "linux"))]
fn linux_default_gdk_backend(has_nvidia_gpu: bool) -> &'static str {
    if has_nvidia_gpu {
        "wayland,x11"
    } else {
        "x11,wayland"
    }
}

#[cfg(target_os = "linux")]
fn configure_linux_display_backend(has_nvidia_gpu: bool) {
    if std::env::var_os("GDK_BACKEND").is_none() {
        std::env::set_var("GDK_BACKEND", linux_default_gdk_backend(has_nvidia_gpu));
    }
}

/// The configured windows, made ready for Linux before any is built.
///
/// Every window is undecorated: the app draws its own header controls. Decorations go off in
/// the config, not on the built window, because on native Wayland only a window built
/// undecorated is one KDE leaves bare: tao gives it an empty GTK titlebar, which tells the
/// compositor the client draws its own frame. `set_decorations(false)` on a built window only
/// hides GTK's, so KWin kept its titlebar above the app's controls (two bars, NVIDIA default).
///
/// Under X11 GTK sizes windows in screen pixels, while the page's CSS pixels grow with the
/// desktop's font DPI (or the XWayland correction's `GDK_DPI_SCALE`). The configured window
/// size and minimum are CSS sizes, so on Linux they grow by the same factor: at 1.6x the first
/// window is 1200×800 CSS pixels, not 750×500. A size the window-state plugin saved still wins.
#[cfg_attr(not(target_os = "linux"), allow(unused_mut))]
pub(crate) fn with_linux_windows(mut context: tauri::Context) -> tauri::Context {
    #[cfg(target_os = "linux")]
    {
        let css_scale = xwayland_scale::x11_css_scale();
        for window in &mut context.config_mut().app.windows {
            prepare_linux_window(window, css_scale);
        }
    }
    context
}

#[cfg(any(test, target_os = "linux"))]
fn prepare_linux_window(window: &mut tauri::utils::config::WindowConfig, css_scale: Option<f64>) {
    window.decorations = false;
    if let Some(factor) = css_scale {
        window.width *= factor;
        window.height *= factor;
        window.min_width = window.min_width.map(|width| width * factor);
        window.min_height = window.min_height.map(|height| height * factor);
    }
}

#[cfg(target_os = "linux")]
fn configure_linux_renderer(has_nvidia_gpu: bool) {
    const WEBKIT_SOFTWARE_RENDER: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

    // Preserve an explicit WebKit setting. Otherwise retain the blank-window
    // workaround only for NVIDIA, with a distro/user escape hatch for machines
    // whose GPU cannot be identified reliably.
    if linux_should_set_software_render(
        std::env::var_os(WEBKIT_SOFTWARE_RENDER).is_some(),
        std::env::var_os("FUTO_NOTES_SOFTWARE_RENDER").as_deref(),
        has_nvidia_gpu,
    ) {
        std::env::set_var(WEBKIT_SOFTWARE_RENDER, "1");
    }
}

#[cfg(any(test, target_os = "linux"))]
pub(crate) fn linux_should_set_software_render(
    webkit_override_exists: bool,
    futo_override: Option<&std::ffi::OsStr>,
    has_nvidia_gpu: bool,
) -> bool {
    if webkit_override_exists {
        return false;
    }
    match futo_override.and_then(std::ffi::OsStr::to_str) {
        Some("1") => true,
        Some("0") => false,
        _ => has_nvidia_gpu,
    }
}

#[cfg(any(test, target_os = "linux"))]
fn is_nvidia_drm_vendor(vendor: &str) -> bool {
    vendor.trim().eq_ignore_ascii_case("0x10de")
}

#[cfg(any(test, target_os = "linux"))]
fn has_nvidia_kernel_module(modules: &str) -> bool {
    modules.lines().any(|line| {
        line.split_ascii_whitespace()
            .next()
            .is_some_and(|module| module == "nvidia")
    })
}

#[cfg(unix)]
fn raise_fd_limit() {
    unsafe {
        let mut limit: libc::rlimit = std::mem::zeroed();
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) == 0 {
            let target = limit.rlim_max.min(10_240);
            if limit.rlim_cur < target {
                limit.rlim_cur = target;
                libc::setrlimit(libc::RLIMIT_NOFILE, &limit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Tests for operating-system integration policy.
    use super::*;

    #[test]
    fn a_linux_window_is_built_undecorated_and_css_sized() {
        let mut window = tauri::utils::config::WindowConfig {
            width: 1200.0,
            height: 800.0,
            min_width: Some(720.0),
            min_height: Some(600.0),
            ..Default::default()
        };
        assert!(window.decorations);
        prepare_linux_window(&mut window, Some(1.5));
        assert!(!window.decorations);
        assert_eq!((window.width, window.height), (1800.0, 1200.0));
        assert_eq!(
            (window.min_width, window.min_height),
            (Some(1080.0), Some(900.0))
        );

        let mut wayland = tauri::utils::config::WindowConfig::default();
        let size = (wayland.width, wayland.height);
        prepare_linux_window(&mut wayland, None);
        assert!(!wayland.decorations);
        assert_eq!((wayland.width, wayland.height), size);
    }

    #[test]
    fn warning_filter_is_narrow() {
        let warning =
            "Unexpected state changed WRITE_DATA -> READ_DATA_START, expected to be from READ_HEADERS";
        assert!(should_suppress_libsoup_warning(
            Some("libsoup-http2"),
            warning
        ));
        assert!(!should_suppress_libsoup_warning(
            Some("webkit2gtk"),
            warning
        ));
        assert!(!should_suppress_libsoup_warning(
            Some("libsoup-http2"),
            "different warning"
        ));
    }

    #[test]
    fn recognizes_nvidia_drm_vendor_case_and_whitespace() {
        assert!(is_nvidia_drm_vendor("0x10de\n"));
        assert!(is_nvidia_drm_vendor("  0X10DE  "));
        assert!(!is_nvidia_drm_vendor("0x1002\n"));
        assert!(!is_nvidia_drm_vendor("0x8086\n"));
    }

    #[test]
    fn recognizes_only_the_base_nvidia_kernel_module() {
        assert!(has_nvidia_kernel_module(
            "nvidia_uvm 1 0 - Live 0x0\nnvidia 2 1 nvidia_uvm, Live 0x0\n"
        ));
        assert!(!has_nvidia_kernel_module(
            "nvidia_uvm 1 0 - Live 0x0\nnouveau 2 1 - Live 0x0\n"
        ));
    }

    #[test]
    fn nvidia_keeps_native_wayland_first() {
        // GitHub #67: under XWayland on NVIDIA the window stayed blank.
        assert_eq!(linux_default_gdk_backend(true), "wayland,x11");
        assert_eq!(linux_default_gdk_backend(false), "x11,wayland");
    }

    #[test]
    fn renderer_policy_preserves_webkit_and_honors_both_explicit_overrides() {
        use std::ffi::OsStr;

        assert!(!linux_should_set_software_render(
            true,
            Some(OsStr::new("1")),
            true
        ));
        assert!(linux_should_set_software_render(
            false,
            Some(OsStr::new("1")),
            false
        ));
        assert!(!linux_should_set_software_render(
            false,
            Some(OsStr::new("0")),
            true
        ));
        assert!(linux_should_set_software_render(false, None, true));
        assert!(!linux_should_set_software_render(false, None, false));
    }
}
