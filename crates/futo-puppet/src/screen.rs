//! One phone screen, one outline: what `elements` shows and what every receipt diffs, the
//! same on a native screen and in the editor.
//!
//! A phone screen is the native views the app's accessibility reports (`/tree`, read into
//! rows by native.rs), the native editor among them, all in the points (iOS) or dp
//! (Android) the agent aims in. Desktop has no native half: its window is the page, which
//! answers for itself (desktop_bridge.rs).

use super::*;

mod gesture_receipt;
mod outline;
mod phone_gesture;
mod row_verbs;

pub(crate) use gesture_receipt::{not_a_control_hint, render_keys, render_touch};
pub(crate) use outline::render_outline;
pub(crate) use phone_gesture::gesture;
#[cfg(test)]
pub(crate) use phone_gesture::{aim, late_keys, one_key_each};
pub(crate) use row_verbs::{needs_row, row_refusal};

const NATIVE_REFS_FILE: &str = ".puppet/native-refs.json";

/// A phone screen as a person sees it right now.
#[derive(Clone)]
pub(crate) struct View {
    pub screen: String,
    pub size: native::Rect,
    /// Device units per screen unit: 1 on iOS (points), the density on Android (pixels).
    pub scale: f64,
    pub platform: NativePlatform,
    pub rows: Vec<Value>,
    pub scroll: Vec<Value>,
    /// An explicitly reported native editor. Its geometry already uses screen units.
    pub native_editor: bool,
    /// A push or presentation is still running, so this is not yet what the screen will show.
    pub moving: bool,
    /// The editor says its note has loaded (`state.editor.ready`).
    pub ready: bool,
}

impl View {
    pub fn unit(&self) -> &'static str {
        match self.platform {
            NativePlatform::Ios => "pt",
            NativePlatform::Android => "dp",
        }
    }

    /// The whole screen as the box a touch is aimed into.
    pub fn frame(&self) -> Frame {
        Frame {
            scale: self.scale,
            width: self.size.w,
            height: self.size.h,
        }
    }

    pub fn body(&self) -> Value {
        json!({
            "screen": self.screen,
            "size": {
                "w": self.size.w.round() as i64,
                "h": self.size.h.round() as i64,
                "unit": self.unit(),
            },
            "elements": self.rows,
            "scroll": self.scroll,
        })
    }

    /// Where the editor's reads sit in screen units, when the editor is up: at the origin,
    /// as a native editor already speaks screen units.
    pub fn editor_offset(&self) -> Option<(f64, f64)> {
        self.native_editor.then_some((0.0, 0.0))
    }

    pub fn has_editor(&self) -> bool {
        self.native_editor
    }

    fn same_as(&self, other: &View) -> bool {
        self.screen == other.screen && self.rows == other.rows && self.scroll == other.scroll
    }
}

/// Shift every point and rect in a page reply by `(dx, dy)`: CSS pixels to screen units
/// and back. A point is any object with a numeric `x` and `y`: rects, event positions.
pub(crate) fn shift(value: &mut Value, (dx, dy): (f64, f64)) {
    match value {
        Value::Object(object) => {
            if let (Some(x), Some(y)) = (
                object.get("x").and_then(Value::as_f64),
                object.get("y").and_then(Value::as_f64),
            ) {
                object.insert("x".into(), json!((x + dx).round() as i64));
                object.insert("y".into(), json!((y + dy).round() as i64));
            }
            for child in object.values_mut() {
                if child.is_object() || child.is_array() {
                    shift(child, (dx, dy));
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| shift(item, (dx, dy))),
        _ => {}
    }
}

/// The phone's screen: its native rows, the native editor's among them.
pub(crate) fn view(target: &Target) -> Result<View, String> {
    let Target::Native(platform, port, device) = target else {
        return Err("a native view is the phones'".into());
    };
    let state = call(target, "state", &json!({}))?;
    let screen = state.body["screen"].as_str().unwrap_or("").to_string();
    let editor = screen.starts_with("editor:") && state.body["sheet"].is_null();
    let native_editor = editor && state.body["editor"]["surface"] == "native";
    let read = || phone_tree(*platform, *port, device);
    let body = if *platform == NativePlatform::Ios {
        read_ios_tree(
            read,
            || ios_accessibility::enabled(device),
            |on| ios_accessibility::set_enabled(device, on),
            device,
        )?
    } else {
        read()?
    };
    let tree = native::from_tree(&body);
    let rows = with_refs(*platform, |refs| refs.rows(&tree.nodes));
    let scroll = tree.scroll;
    let moving = tree.moving;
    Ok(View {
        screen,
        size: tree.screen,
        scale: tree.scale,
        platform: *platform,
        rows,
        scroll,
        native_editor,
        moving,
        ready: state.body["editor"]["ready"] == json!(true),
    })
}

/// The iOS app's tree. An empty one with the simulator's accessibility setting off is read
/// again once the setting is back on: the running app builds its tree again as soon as it is,
/// with no relaunch. Something switches it off now and then (seen a minute after a relaunch
/// and after a UI test run; what is unknown), and every read until a relaunch failed. An app
/// launched while it was off stays empty after the switch: the setting then goes back off, or
/// the next read would find it on and answer an empty screen as if that were the screen.
fn read_ios_tree(
    read: impl Fn() -> Result<Value, String>,
    setting: impl FnOnce() -> Result<bool, String>,
    set: impl Fn(bool) -> Result<(), String>,
    udid: &str,
) -> Result<Value, String> {
    let reported = |body: &Value| {
        body["nodes"]
            .as_array()
            .is_some_and(|nodes| !nodes.is_empty())
    };
    let body = read()?;
    if reported(&body) {
        return Ok(body);
    }
    let setting = setting();
    if setting != Ok(false) || set(true).is_err() {
        return match empty_read_error(udid, setting) {
            Some(error) => Err(error),
            None => Ok(body),
        };
    }
    let started = Instant::now();
    let failure = loop {
        let body = match read() {
            Ok(body) => body,
            Err(error) => break error,
        };
        if reported(&body) {
            return Ok(body);
        }
        if started.elapsed() > ACCESSIBILITY_RESTORED_WITHIN {
            break format!(
                "the iOS app cannot read its own screen: accessibility was switched OFF on \
                 simulator {udid}, and its screen still reads empty {}s after switching it back on.\n\
                 Fix: FUTO_PUPPET_TARGET=ios just puppet relaunch",
                ACCESSIBILITY_RESTORED_WITHIN.as_secs()
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    // Every way out but a tree that came back puts the setting back off, a failed read too:
    // left on, the next empty read would answer an empty screen as if that were the screen.
    match set(false) {
        Ok(()) => Err(failure),
        Err(why) => Err(format!(
            "{failure}\nAccessibility could not be switched back off on simulator {udid} \
             either ({why}), so the next empty read may pass as an empty screen. \
             Fix: FUTO_PUPPET_TARGET=ios just puppet relaunch"
        )),
    }
}

/// How long a tree takes to come back once accessibility is switched on again.
const ACCESSIBILITY_RESTORED_WITHIN: Duration = Duration::from_secs(2);

/// Why an iOS read came back empty, given the simulator's application accessibility setting.
/// The iOS reader walks the app's accessibility tree, which iOS builds only while it is on, so
/// every read is empty — an empty screen that looks like an answer. Asked only when a read came
/// back empty (a `simctl` round trip costs about 0.25 s). On: the screen really is empty. Off:
/// relaunch restores it. Unreadable: say so, since relaunch cannot fix a `simctl` that cannot run;
/// it is the fix only for a setting never written (a new or erased simulator), named second.
fn empty_read_error(udid: &str, setting: Result<bool, String>) -> Option<String> {
    match setting {
        Ok(true) => None,
        Ok(false) => Some(accessibility_off_error(udid)),
        Err(reason) => Some(accessibility_unreadable_error(udid, &reason)),
    }
}

fn accessibility_off_error(udid: &str) -> String {
    format!(
        "the iOS app cannot read its own screen: accessibility is switched OFF on simulator {udid}.\n\
         The screen reader walks the app's accessibility tree, and iOS builds that tree only while \
         the simulator's ApplicationAccessibilityEnabled setting is on, so every read is empty.\n\
         A raw `axe` run outside this CLI switches it off and leaves it off; screens already shown \
         keep reading, so it shows on the next new screen.\n\
         Fix: FUTO_PUPPET_TARGET=ios just puppet relaunch\n\
         (restores accessibility and relaunches this worktree's claimed debug app)."
    )
}

fn accessibility_unreadable_error(udid: &str, reason: &str) -> String {
    format!(
        "the iOS app read an empty screen, and simulator {udid}'s accessibility setting could \
         not be read to say why: {reason}.\n\
         The setting is read with `xcrun simctl`. If simctl cannot run (for example DEVELOPER_DIR \
         is unset while xcode-select points at the Command Line Tools), point it at Xcode, e.g. \
         export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer, and read again. If simctl \
         ran and the reason says the setting does not exist, it was never written, and a new or \
         erased simulator starts with it off: FUTO_PUPPET_TARGET=ios just puppet relaunch writes it."
    )
}

/// Native refs outlive the call that made them, per phone, in `.puppet/`. One call at a time
/// reads and rewrites them (two at once each numbered from where the file left off and handed
/// one ref to two elements), and the file is replaced whole, so a reader never sees half of it.
fn with_refs(
    platform: NativePlatform,
    assign: impl FnOnce(&mut native::Refs) -> Vec<Value>,
) -> Vec<Value> {
    let path = repo_root().join(NATIVE_REFS_FILE);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    // Held until it drops, at the end of this call.
    let lock = std::fs::File::create(path.with_extension("lock"));
    if let Ok(lock) = &lock {
        lock.lock().ok();
    }
    let mut stored: Value = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    let key = platform.name();
    let mut refs = native::Refs::from_json(&stored[key]);
    let rows = assign(&mut refs);
    stored[key] = refs.to_json();
    let written = path.with_extension("json.tmp");
    if std::fs::write(&written, stored.to_string()).is_ok() {
        std::fs::rename(&written, &path).ok();
    }
    rows
}

/// Read the screen until it has held still for the phone's settle window: a push, a
/// sheet's slide and a fling's momentum all end there. A read costs tens of milliseconds,
/// and a touch is injected on the device's own schedule, so a read or two right after it
/// can still show the screen before it (measured: a GoBack's sheet still sliding away).
/// `quick`: an editor verb whose page already settled — one read, and the wait only when
/// that read shows the screen moved, so typing does not pay the window every keystroke.
pub(crate) fn settle(target: &Target, before: &View, quick: bool) -> Result<View, String> {
    let started = Instant::now();
    let mut last = view(target)?;
    if quick && !last.moving && last.same_as(before) {
        return Ok(last);
    }
    let mut still_since = Instant::now();
    loop {
        std::thread::sleep(SETTLE_POLL_PHONE);
        let next = view(target)?;
        // A note that just opened is still loading until its editor says it is ready.
        let loading = next.has_editor() && !next.ready;
        if !next.same_as(&last) || loading || next.moving {
            still_since = Instant::now();
        }
        last = next;
        if still_since.elapsed() >= SETTLE_QUIET_PHONE || started.elapsed() > SETTLE_CEILING {
            return Ok(last);
        }
    }
}

/// What an action changed: the rows that came, went or changed on a screen that stayed,
/// or, on a new screen, everything it now shows (`now`).
pub(crate) fn change(before: &View, after: &View) -> Value {
    if after.screen == before.screen {
        let mut change = json!({ "elements": native::diff(&before.rows, &after.rows) });
        let scrolled = scrolled(before, after);
        if !scrolled.is_empty() {
            change["scrolled"] = json!(scrolled);
        }
        change
    } else {
        json!({ "screen": [before.screen, after.screen], "now": after.rows })
    }
}

/// The scrolling sections that moved, each as where it was and where it is now: a swipe that
/// scrolls one long text (a dialog's report) leaves every row's clipped rect as it was.
fn scrolled(before: &View, after: &View) -> Vec<Value> {
    let place = |entry: &Value, scale: f64| {
        let at = entry["offset"]
            .as_f64()
            .map(|offset| format!("{} dp", (offset / scale).round()));
        [at, Some(outline::scroll_summary(entry))]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
    };
    before
        .scroll
        .iter()
        .zip(&after.scroll)
        .filter(|(was, now)| was["section"] == now["section"] && was != now)
        .map(|(was, now)| {
            json!({
                "section": now["section"],
                "from": place(was, before.scale),
                "to": place(now, after.scale),
            })
        })
        .collect()
}

/// Put the whole screen's change into a page receipt, in place of the page's own element
/// diff (CSS pixels, page rows only): the document, selection and shell keys stay.
pub(crate) fn merge_change(receipt: &mut Value, before: &View, after: &View) {
    // Native traces snapshot source/selection, without a DOM trace header. Their
    // gesture receipt names the settled screen we just observed after delivery.
    if before.native_editor && !receipt["screen"].is_string() {
        receipt["screen"] = json!(after.screen);
    }
    if let (Some(diff), Value::Object(whole)) = (app::receipt_diff(receipt), change(before, after))
    {
        diff.remove("elements");
        diff.extend(whole);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_points_and_rects_shift_into_screen_units_and_nothing_else_moves() {
        let mut reply = json!({
            "elements": [{"ref": "e1", "rect": {"x": 10, "y": 20, "w": 100, "h": 30}}],
            "events": [{"type": "click", "x": 5, "y": 6}],
            "doc": {"from": 3, "to": 9},
        });
        shift(&mut reply, (0.0, 258.0));
        assert_eq!(
            reply["elements"][0]["rect"],
            json!({"x": 10, "y": 278, "w": 100, "h": 30})
        );
        assert_eq!(reply["events"][0]["y"], json!(264));
        assert_eq!(reply["doc"], json!({"from": 3, "to": 9}));
    }

    #[test]
    fn an_empty_ios_read_with_accessibility_off_switches_it_on_and_reads_again() {
        use std::cell::Cell;
        let on = Cell::new(false);
        let reads = Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            Ok(if on.get() {
                json!({"nodes": [{"role": "button", "text": "Settings"}]})
            } else {
                json!({"nodes": []})
            })
        };
        let body = read_ios_tree(
            read,
            || Ok(on.get()),
            |value| {
                on.set(value);
                Ok(())
            },
            "SIM",
        )
        .unwrap();
        assert_eq!(body["nodes"][0]["text"], "Settings");
        assert!(on.get());
        assert_eq!(reads.get(), 2);
        // On already: the screen really is empty, and nothing is written.
        let empty = read_ios_tree(
            || Ok(json!({"nodes": []})),
            || Ok(true),
            |_| panic!("the setting was on"),
            "SIM",
        )
        .unwrap();
        assert_eq!(empty["nodes"], json!([]));
        // A restore that does not bring the tree back ends in the relaunch fix, with the
        // setting off again: left on, the next read answered an empty screen with no error.
        let left = Cell::new(false);
        let error = read_ios_tree(
            || Ok(json!({"nodes": []})),
            || Ok(false),
            |value| {
                left.set(value);
                Ok(())
            },
            "SIM",
        )
        .unwrap_err();
        assert!(error.contains("just puppet relaunch"), "{error}");
        assert!(!left.get(), "the next read must fail the same way");
        // A read that fails once the setting is back on also puts it back off.
        let (left, reads) = (Cell::new(false), Cell::new(0));
        let failed = read_ios_tree(
            || {
                reads.set(reads.get() + 1);
                match reads.get() {
                    1 => Ok(json!({"nodes": []})),
                    _ => Err("listener gone".to_owned()),
                }
            },
            || Ok(false),
            |value| {
                left.set(value);
                Ok(())
            },
            "SIM",
        );
        assert_eq!(failed.unwrap_err(), "listener gone");
        assert!(!left.get(), "an error must not leave accessibility on");
        // Codex round 4 #9: a restore the simulator refuses is said, not dropped: the setting
        // stays on, and the next empty read would pass as an empty screen.
        let refused = read_ios_tree(
            || Ok(json!({"nodes": []})),
            || Ok(false),
            |value| {
                if value {
                    Ok(())
                } else {
                    Err("simctl refused".to_owned())
                }
            },
            "SIM",
        )
        .unwrap_err();
        assert!(refused.contains("just puppet relaunch"), "{refused}");
        assert!(refused.contains("simctl refused"), "{refused}");
    }

    #[test]
    fn an_empty_ios_read_blames_accessibility_only_when_the_setting_reads_off() {
        assert_eq!(empty_read_error("SIM", Ok(true)), None);
        let off = empty_read_error("SIM", Ok(false)).unwrap();
        assert!(off.contains("switched OFF"), "{off}");
        // pc_abc94a1bf94a: the cause read as unknown; a raw `axe` run is the one measured.
        assert!(off.contains("raw `axe`"), "{off}");
        let unreadable = empty_read_error(
            "SIM",
            Err("xcrun: error: unable to find utility \"simctl\"".into()),
        )
        .unwrap();
        assert!(!unreadable.contains("switched OFF"), "{unreadable}");
        assert!(
            unreadable.contains("unable to find utility"),
            "{unreadable}"
        );
        assert!(unreadable.contains("DEVELOPER_DIR"), "{unreadable}");
    }
}
