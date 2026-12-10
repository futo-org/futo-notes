//! A gesture's arguments: which each gesture takes, and how the phones' input tools take them —
//! a screen point, checked against the screen and scaled to device units, and the `axe` (iOS)
//! and `adb shell input` (Android) command lines for a `tap`, `drag`, `type` or `press`.

use super::*;

/// What each gesture takes, beside the CLI's own `json`. The phones' tools read only what they
/// know, so a misspelled `hold` sent a short tap: anything else is refused, as desktop's input
/// commands refuse it (`deny_unknown_fields`).
const GESTURE_ARGUMENTS: [(&str, &[&str]); 7] = [
    (
        "click",
        &["x", "y", "ref", "text", "hold", "button", "count", "shift"],
    ),
    ("tap", &["x", "y", "ref", "text", "hold", "count"]),
    (
        "drag",
        &[
            "x", "y", "x2", "y2", "ref", "text", "duration", "path", "count", "shift",
        ],
    ),
    ("scroll", &["x", "y", "ref", "dx", "dy"]),
    ("hover", &["x", "y", "ref", "text", "shift"]),
    ("type", &["text", "delay"]),
    ("press", &["key", "count"]),
];

/// A phone's swipe goes straight from start to end: a path, a multi-click drag and Shift are
/// a mouse's (desktop's `drag`).
fn desktop_drag_only(args: &Value) -> Result<(), String> {
    match ["path", "count", "shift"]
        .into_iter()
        .find(|key| args.get(*key).is_some())
    {
        Some(key) => Err(format!(
            "a phone's drag is one swipe: \"{key}\" is desktop's"
        )),
        None => Ok(()),
    }
}

/// What is wrong with a gesture's arguments before anything is asked: a key it does not take,
/// two aims at once, a hold or duration that is not a number of seconds.
pub(crate) fn gesture_argument_error(name: &str, args: &Value) -> Option<String> {
    let takes = GESTURE_ARGUMENTS
        .iter()
        .find(|(gesture, _)| *gesture == name)?
        .1;
    let given = args.as_object()?;
    let has = |key: &str| given.contains_key(key);
    if matches!(name, "type" | "press") && (has("ref") || has("x") || has("y")) {
        return Some(format!(
            "{name} goes to whatever has focus, not to a point: tap or click the field first, then {name}"
        ));
    }
    if let Some(unknown) = given
        .keys()
        .find(|key| *key != "json" && !takes.contains(&key.as_str()))
    {
        return Some(format!(
            "{name} takes {}, not \"{unknown}\"",
            takes.join(", ")
        ));
    }
    if has("text") && name != "type" && ["x", "y", "x2", "y2", "ref"].iter().any(|key| has(key)) {
        return Some(format!(
            "{name} aims at \"text\" or at \"ref\"/\"x\",\"y\", not both"
        ));
    }
    if has("ref") && (has("x") || has("y")) {
        return Some("give either \"ref\" or \"x\",\"y\", not both".into());
    }
    let seconds = ["hold", "duration"].into_iter().find(|key| {
        given
            .get(*key)
            .is_some_and(|value| !value.as_f64().is_some_and(|seconds| seconds > 0.0))
    })?;
    Some(format!(
        "{name}'s \"{seconds}\" is seconds, a number above 0, not {}",
        given[seconds]
    ))
}

pub(crate) fn number(args: &Value, key: &str) -> Result<f64, String> {
    args[key]
        .as_f64()
        .ok_or_else(|| format!("needs a numeric \"{key}\""))
}

/// A point in the screen units `elements` reports, as the device units a touch is sent in
/// (points on iOS, where the scale is 1; pixels on Android, at the display density).
///
/// Refuses a point off the screen: a coordinate read off a screenshot is in the image's
/// pixels, not the screen's units, and the touch it aims lands somewhere else or nowhere.
/// That failure is invisible — the gesture is delivered, the CLI exits 0, and the receipt
/// says `no change` (docs/rules.md M21) — so it is refused before anything is sent.
fn screen_point(args: &Value, frame: Frame, x: &str, y: &str) -> Result<(f64, f64), String> {
    let (screen_x, screen_y) = (number(args, x)?, number(args, y)?);
    if screen_x < 0.0 || screen_y < 0.0 || screen_x > frame.width || screen_y > frame.height {
        return Err(format!(
            "({screen_x}, {screen_y}) is off the screen, which is {}x{} in the units `elements` \
             reports (points on iOS, dp on Android), not a screenshot's pixels",
            frame.width, frame.height
        ));
    }
    Ok((screen_x * frame.scale, screen_y * frame.scale))
}

/// The `axe` invocation for one gesture, aimed in screen points.
pub(crate) fn axe_arguments(
    gesture: &str,
    args: &Value,
    frame: Frame,
    udid: &str,
) -> Result<Vec<String>, String> {
    let point = |x: &str, y: &str| screen_point(args, frame, x, y);
    let s = |v: f64| format!("{v:.1}");
    let mut out: Vec<String> = match gesture {
        "tap" => {
            if tap_count(args)? > 1 {
                // Measured on iOS 27.2 with AXe 1.8.0: even inside one `axe batch` every touch
                // step re-bootstraps accessibility and probes the orientation, 0.4-0.7 s apart,
                // past UIKit's double-tap interval (pc_13eab06fbf3f).
                return Err(
                    "iOS's tap is one touch: axe lands taps 0.4 s or more apart, two single \
                     taps, so a double or triple tap (\"count\") is Android's. On iOS a double \
                     tap needs a UI test (XCUITest `doubleTap()`); `do Select` sets a selection"
                        .into(),
                );
            }
            let (x, y) = point("x", "y")?;
            // A person's tap lasts about a tenth of a second. `axe tap` lasts none, and
            // SwiftUI's Toggle ignores that: axe exits 0 and the switch stays as it was
            // (measured 2026-09-30, with and without the app's touch recorder).
            let hold = args["hold"].as_f64().unwrap_or(0.1);
            vec![
                "touch".into(),
                "-x".into(),
                s(x),
                "-y".into(),
                s(y),
                "--down".into(),
                "--up".into(),
                "--delay".into(),
                s(hold),
            ]
        }
        "drag" => {
            desktop_drag_only(args)?;
            let (x, y) = point("x", "y")?;
            let (x2, y2) = point("x2", "y2")?;
            let mut v = vec![
                "drag".into(),
                "--start-x".into(),
                s(x),
                "--start-y".into(),
                s(y),
                "--end-x".into(),
                s(x2),
                "--end-y".into(),
                s(y2),
            ];
            if let Some(duration) = args["duration"].as_f64() {
                v.extend(["--duration".into(), s(duration)]);
            }
            v
        }
        // After `--`, so text that starts with a dash is typed, not read as a flag.
        "type" => {
            return Ok(vec![
                "type".into(),
                "--udid".into(),
                udid.into(),
                "--".into(),
                typed_text(args, NativePlatform::Ios)?,
            ])
        }
        "press" => {
            if let Some((_, modifier, key)) = IOS_CHORDS
                .iter()
                .find(|(name, ..)| args["key"].as_str() == Some(*name))
            {
                // `key-combo` holds the modifier, presses the key and releases both.
                let combo = [
                    "key-combo",
                    "--modifiers",
                    &modifier.to_string(),
                    "--key",
                    &key.to_string(),
                ]
                .map(String::from);
                let mut v = match key_count(args)? {
                    1 => combo.to_vec(),
                    count => std::iter::once("batch".to_string())
                        .chain((0..count).flat_map(|_| ["--step".to_string(), combo.join(" ")]))
                        .collect(),
                };
                v.extend(["--udid".into(), udid.into()]);
                return Ok(v);
            }
            let code = key_code(args, NativePlatform::Ios)?.to_string();
            match key_count(args)? {
                1 => vec!["key".into(), code],
                count => vec![
                    "key-sequence".into(),
                    "--keycodes".into(),
                    vec![code; count].join(","),
                ],
            }
        }
        other => return Err(format!("no such gesture: {other}")),
    };
    out.extend(["--udid".into(), udid.into()]);
    Ok(out)
}

/// How many taps `tap` sends: `count`, 1 to 3 (a double tap selects a word, a triple the
/// line in the editor), once without one.
pub(crate) fn tap_count(args: &Value) -> Result<usize, String> {
    match &args["count"] {
        Value::Null => Ok(1),
        count => count
            .as_u64()
            .filter(|count| (1..=3).contains(count))
            .map(|count| count as usize)
            .ok_or_else(|| format!("tap's \"count\" is 1, 2 or 3 taps in one place, not {count}")),
    }
}

/// The `adb` invocation for one gesture. `input` aims in device pixels and takes
/// whole numbers; a hold is a zero-length swipe, which is how Android spells a
/// long press. The caller names the device, this worktree's claim.
pub(crate) fn adb_arguments(
    gesture: &str,
    args: &Value,
    frame: Frame,
) -> Result<Vec<String>, String> {
    let point = |x: &str, y: &str| screen_point(args, frame, x, y);
    let s = |v: f64| format!("{}", v.round() as i64);
    let ms = |seconds: f64| format!("{}", (seconds * 1000.0).round() as i64);
    let mut out: Vec<String> = vec!["shell".into(), "input".into()];
    match gesture {
        "tap" => {
            let (x, y) = point("x", "y")?;
            match (args["hold"].as_f64(), tap_count(args)?) {
                (Some(_), count) if count > 1 => {
                    return Err("a held tap is one touch: give \"hold\" or \"count\"".into())
                }
                (Some(hold), _) => out.extend(["swipe".into(), s(x), s(y), s(x), s(y), ms(hold)]),
                (None, count) => {
                    out.extend(["tap".into(), s(x), s(y)]);
                    // One shell runs them all, so the taps come 50 ms plus one `input` apart
                    // (~50 ms on an API 36 emulator): inside the platform's 300 ms double-tap
                    // window and past its 40 ms minimum.
                    for _ in 1..count {
                        out.extend(
                            [";", "sleep", "0.05", ";", "input", "tap"]
                                .map(String::from)
                                .into_iter()
                                .chain([s(x), s(y)]),
                        );
                    }
                }
            }
        }
        "drag" => {
            desktop_drag_only(args)?;
            let (x, y) = point("x", "y")?;
            let (x2, y2) = point("x2", "y2")?;
            out.extend([
                "swipe".into(),
                s(x),
                s(y),
                s(x2),
                s(y2),
                ms(args["duration"].as_f64().unwrap_or(0.3)),
            ]);
        }
        "type" => {
            let text = typed_text(args, NativePlatform::Android)?;
            // `input text` reads `%s` as a space and has no way to type it as written.
            if text.contains("%s") {
                return Err(format!(
                    "Android's `input text` types \"%s\" as a space: send it as two types, the \
                     first ending in % and the next starting with s, or in the editor {}",
                    editor_call("type", args)
                ));
            }
            out.extend(["text".into(), adb_text(&text)]);
        }
        "press" => {
            let count = key_count(args)?;
            match android_chord(args)? {
                None => {
                    let code = key_code(args, NativePlatform::Android)?.to_string();
                    out.push("keyevent".into());
                    out.extend(vec![code; count]);
                }
                // One shell presses the chord `count` times.
                Some(codes) => {
                    for index in 0..count {
                        if index > 0 {
                            out.extend([";".into(), "input".into()]);
                        }
                        out.push("keycombination".into());
                        out.extend(codes.iter().map(u16::to_string));
                    }
                }
            }
        }
        other => return Err(format!("no such gesture: {other}")),
    }
    Ok(out)
}

/// A phone's screen as the box a touch is aimed into: its size in the units `elements`
/// reports, and how many device units one of them is.
#[derive(Clone, Copy)]
pub(crate) struct Frame {
    pub(crate) scale: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

#[cfg(test)]
mod frame_tests {
    use super::{screen_point, Frame};
    use serde_json::json;

    /// An Android phone: 360×800 dp at a density of 3.
    const SCREEN: Frame = Frame {
        scale: 3.0,
        width: 360.0,
        height: 800.0,
    };

    #[test]
    fn a_screen_point_becomes_device_units() {
        let point = screen_point(&json!({"x": 58, "y": 100}), SCREEN, "x", "y").expect("on screen");
        assert_eq!(point, (174.0, 300.0));
    }

    /// A coordinate read off a screenshot is in the image's pixels, so it aims somewhere
    /// else or off the screen, and the delivered touch reads as an app that ignored it.
    /// Refuse instead (docs/rules.md M21).
    #[test]
    fn a_point_off_the_screen_is_refused_with_its_size() {
        let error = match screen_point(&json!({"x": 1080, "y": 112}), SCREEN, "x", "y") {
            Err(error) => error,
            Ok(point) => panic!("expected a refusal, got {point:?}"),
        };
        assert!(error.contains("off the screen"), "{error}");
        assert!(error.contains("360"), "{error}");
        assert!(screen_point(&json!({"x": 10, "y": -1}), SCREEN, "x", "y").is_err());
    }
}
