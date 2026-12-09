//! Linux: each step as a `GdkEvent`, straight to the WebKitGTK widget.

use super::{gtk_scroll_units, widget_coordinate, Phase, Press, Sent, Step, LAST_PRESS};

/// GDK's event clock: milliseconds, as a real event's `time`. WebKitGTK counts a double
/// click by these, as GDK does.
#[cfg(target_os = "linux")]
pub(crate) fn gdk_time() -> u32 {
    (glib::monotonic_time() / 1000) as u32
}

/// How many GTK widget pixels one CSS pixel takes: the page's `devicePixelRatio` over the
/// widget's own (whole-number) GDK scale. They differ when WebKitGTK scales the page by the
/// font DPI, as under XWayland at a fractional scale: at 1.6, CSS 430,200 is widget 688,320,
/// and sent unscaled a click landed at CSS 269,125. The page's own ratio, not one worked out
/// here from the DPI, because how WebKitGTK turns DPI into a ratio varies by version.
#[cfg(target_os = "linux")]
fn css_scale(view: &gtk::Widget, pixel_ratio: Option<f64>) -> f64 {
    use gtk::prelude::*;

    let Some(pixel_ratio) = pixel_ratio else {
        return 1.0;
    };
    let scale = pixel_ratio / f64::from(view.scale_factor().max(1));
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// The web view's size in CSS px: its GTK allocation over [`css_scale`].
#[cfg(target_os = "linux")]
pub(super) fn view_size(
    webview: &tauri::webview::PlatformWebview,
    pixel_ratio: Option<f64>,
) -> Result<(f64, f64), String> {
    use gtk::prelude::*;

    let view = webview.inner();
    let allocation = view.allocation();
    let scale = css_scale(view.upcast_ref(), pixel_ratio);
    Ok((
        f64::from(allocation.width()) / scale,
        f64::from(allocation.height()) / scale,
    ))
}

/// One pointer event, straight to the WebKitGTK widget (`gtk_widget_event`) at a point in
/// its own window, as GDK delivers a real one: WebKitGTK hit-tests it, counts clicks by
/// time and place, and reads the held button from a motion's `state`, so a drag selects.
/// A wheel notch is a smooth scroll from the seat's mouse, in [`gtk_scroll_units`].
#[cfg(target_os = "linux")]
pub(super) fn send_event(
    webview: &tauri::webview::PlatformWebview,
    step: Step,
    pixel_ratio: Option<f64>,
) -> Result<Sent, String> {
    use glib::translate::{ToGlibPtr, ToGlibPtrMut};
    use gtk::gdk;
    use gtk::prelude::*;

    let view = webview.inner();
    let allocation = view.allocation();
    let window = view.window().ok_or("the web view has no GDK window yet")?;
    // The step is in CSS px; GDK wants widget px.
    let scale = css_scale(view.upcast_ref(), pixel_ratio);
    let (x, y) = (
        widget_coordinate(step.x, scale, f64::from(allocation.width())),
        widget_coordinate(step.y, scale, f64::from(allocation.height())),
    );
    // A widget without a window of its own draws in its parent's, whose origin is not its own.
    let (x, y) = if view.has_window() {
        (x, y)
    } else {
        (x + f64::from(allocation.x()), y + f64::from(allocation.y()))
    };
    let (origin_x, origin_y) = window.root_coords(0, 0);
    let (root_x, root_y) = (x + f64::from(origin_x), y + f64::from(origin_y));
    let pointer = window
        .display()
        .default_seat()
        .and_then(|seat| seat.pointer())
        .ok_or("this display has no pointer device")?;
    let held = if step.right {
        gdk::ModifierType::BUTTON3_MASK
    } else {
        gdk::ModifierType::BUTTON1_MASK
    };
    let shift = if step.shift {
        gdk::ModifierType::SHIFT_MASK
    } else {
        gdk::ModifierType::empty()
    };
    let kind = match step.phase {
        Phase::Down => gdk::EventType::ButtonPress,
        Phase::Up => gdk::EventType::ButtonRelease,
        Phase::Dragged | Phase::Moved => gdk::EventType::MotionNotify,
        Phase::Wheel => gdk::EventType::Scroll,
    };
    let mut event = gdk::Event::new(kind);
    event.set_device(Some(&pointer));
    event.set_source_device(Some(&pointer));
    // SAFETY: a fresh event of `kind`, so the matching union member is the live one. The
    // window goes in with a reference of its own, which freeing the event releases; the
    // device is the seat's and outlives the event.
    unsafe {
        let raw: *mut gdk::ffi::GdkEvent = event.to_glib_none_mut().0;
        let device: *mut gdk::ffi::GdkDevice = pointer.to_glib_none().0;
        match step.phase {
            Phase::Down | Phase::Up => {
                let button = &mut (*raw).button;
                button.window = window.to_glib_full();
                button.time = gdk_time();
                (button.x, button.y, button.x_root, button.y_root) = (x, y, root_x, root_y);
                button.button = if step.right { 3 } else { 1 };
                // A press reports the buttons held before it, a release the ones that were.
                button.state = if step.phase == Phase::Up {
                    held.bits()
                } else {
                    0
                } | shift.bits();
                button.device = device;
            }
            Phase::Dragged | Phase::Moved => {
                let motion = &mut (*raw).motion;
                motion.window = window.to_glib_full();
                motion.time = gdk_time();
                (motion.x, motion.y, motion.x_root, motion.y_root) = (x, y, root_x, root_y);
                // A hover's motion holds no button; a drag's holds the one it pressed.
                motion.state = if step.phase == Phase::Moved {
                    shift.bits()
                } else {
                    held.bits() | shift.bits()
                };
                motion.device = device;
            }
            Phase::Wheel => {
                let scroll = &mut (*raw).scroll;
                scroll.window = window.to_glib_full();
                scroll.time = gdk_time();
                (scroll.x, scroll.y, scroll.x_root, scroll.y_root) = (x, y, root_x, root_y);
                scroll.direction = gdk::ffi::GDK_SCROLL_SMOOTH;
                // `dx`/`dy` is how far the page moves. WebKitGTK scrolls widget px, so it goes
                // in those: at a fractional scale the page's wheel delta then reads `dy` times
                // the scale, as a real wheel's does that scrolls as far.
                scroll.delta_x = gtk_scroll_units(step.dx * scale, f64::from(allocation.width()));
                scroll.delta_y = gtk_scroll_units(step.dy * scale, f64::from(allocation.height()));
                scroll.device = device;
            }
        }
    }
    if step.phase == Phase::Down {
        // GTK's double-click window, as WebKitGTK reads it for this press: what the next
        // gesture's first click waits out (`first_click_wait`).
        let (interval, distance) = view.settings().map_or((400, 5), |settings| {
            (
                settings.property::<i32>("gtk-double-click-time"),
                settings.property::<i32>("gtk-double-click-distance"),
            )
        });
        *LAST_PRESS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Press {
            at: std::time::Instant::now(),
            x: step.x,
            y: step.y,
            right: step.right,
            interval: std::time::Duration::from_millis(interval.max(0) as u64),
            reach: f64::from(distance) / scale,
        });
    }
    view.event(&event);
    Ok(())
}
