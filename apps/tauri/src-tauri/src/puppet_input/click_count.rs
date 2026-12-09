//! Linux click counting: WebKitGTK counts a press as a click's second from its time, place and
//! button, so a gesture's first click waits out the last press's double-click window.

use std::time::Duration;

#[cfg(target_os = "linux")]
use super::{trips, ONE_TRIP};
use super::{Phase, Step};

/// A press sent on Linux, where `count` is not sent: WebKitGTK counts clicks itself, a press
/// of the same button inside GTK's double-click time and distance of the one before being
/// that click's next (`ClickCounter` in `WebKitWebViewBase.cpp`). `x`, `y` and `reach` (the
/// distance) are CSS px.
#[derive(Debug, Clone, Copy)]
pub(super) struct Press {
    pub(super) at: std::time::Instant,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) right: bool,
    pub(super) interval: Duration,
    pub(super) reach: f64,
}

#[cfg(target_os = "linux")]
pub(super) static LAST_PRESS: std::sync::Mutex<Option<Press>> = std::sync::Mutex::new(None);

/// How long a gesture must wait before its first step, so that a first click (a press with a
/// `count` of 1) reaches the page as one: on Linux a press that follows the last one within
/// the double-click time and distance would be its double click. A drag back to where the
/// previous one began, a quarter second later, selected a word. The reach and the time get a
/// pixel and a few milliseconds more than GTK's, so a press at their edge waits rather than counts.
pub(super) fn first_click_wait(
    last: Option<Press>,
    first: &Step,
    now: std::time::Instant,
) -> Duration {
    match last {
        Some(last)
            if first.phase == Phase::Down
                && first.count == 1
                && first.right == last.right
                && (first.x - last.x).abs() < last.reach + 1.0
                && (first.y - last.y).abs() < last.reach + 1.0 =>
        {
            (last.at + last.interval + Duration::from_millis(5)).saturating_duration_since(now)
        }
        _ => Duration::ZERO,
    }
}

/// Sleep until a gesture's first click would reach the page as one ([`first_click_wait`]),
/// refusing a gesture that waits and could then not finish inside the bridge's 5 s script
/// limit (each trip to the main thread its delay and up to [`ONE_TRIP`] to land), so no event
/// lands after the call has answered. A gesture that need not wait goes as it always did.
#[cfg(target_os = "linux")]
pub(super) fn wait_for_first_click(steps: &[Step]) -> Result<(), String> {
    let Some(first) = steps.first() else {
        return Ok(());
    };
    let last = *LAST_PRESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let wait = first_click_wait(last, first, std::time::Instant::now());
    if wait.is_zero() {
        return Ok(());
    }
    let gesture: Duration = trips(steps).map(|trip| trip[0].delay + ONE_TRIP).sum();
    if wait + gesture > Duration::from_millis(4500) {
        return Err(format!(
            "this press would be a double click for {} ms more (the desktop's double-click \
             time): send it after that, or with a shorter gesture",
            wait.as_millis()
        ));
    }
    std::thread::sleep(wait);
    Ok(())
}
