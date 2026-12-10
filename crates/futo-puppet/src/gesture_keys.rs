//! The keys a phone's `press` and `type` send: the key names and their `axe` and `adb` codes,
//! Android's chords, a press's count, a type's pace and the text a keyboard can type.

use super::*;

/// The keys `press` sends, by the names the editor's `Press` verb takes: the HID usage `axe
/// key` sends on iOS and the keycode `input keyevent` sends on Android. iOS takes only the keys
/// its editor handles (TextFirstTextView.pressesBegan takes Tab and forward Delete; Enter,
/// Backspace and the arrows are UIKit's text input): the rest do nothing in the app, so a press
/// of one would read as a bug that is not there. `Back` is Android's system Back.
const KEYS: [(&str, Option<u16>, u16); 15] = [
    ("Enter", Some(40), 66),
    ("Backspace", Some(42), 67),
    ("Delete", Some(76), 112),
    ("Tab", Some(43), 61),
    ("Escape", None, 111),
    ("Home", None, 122),
    ("End", None, 123),
    ("PageUp", None, 92),
    ("PageDown", None, 93),
    ("ArrowUp", Some(82), 19),
    ("ArrowDown", Some(81), 20),
    ("ArrowLeft", Some(80), 21),
    ("ArrowRight", Some(79), 22),
    ("Back", None, 4),
    ("Camera", None, 27),
];

/// Explicit modifier presses use AXe's ordinary down/up key action. They are
/// never inserted automatically around typing or advertised on Android.
const IOS_MODIFIERS: [(&str, u16); 1] = [("Shift", 225)];

/// The chords `press` sends on iOS, as modifier and key HID usages: the editor's
/// pressesBegan outdents on Shift-Tab (TextFirstTextView), the one chord it handles.
pub(crate) const IOS_CHORDS: [(&str, u16, u16); 1] = [("Shift-Tab", 225, 43)];

/// The keys `press` takes on `platform`, as a refusal lists them.
pub(crate) fn key_names(platform: NativePlatform) -> Vec<&'static str> {
    match platform {
        NativePlatform::Ios => KEYS
            .iter()
            .filter(|(_, ios, _)| ios.is_some())
            .map(|(key, ..)| *key)
            .chain(IOS_MODIFIERS.iter().map(|(key, _)| *key))
            .chain(IOS_CHORDS.iter().map(|(key, ..)| *key))
            .collect(),
        NativePlatform::Android => KEYS.iter().map(|(key, ..)| *key).collect(),
    }
}

pub(crate) fn key_code(args: &Value, platform: NativePlatform) -> Result<u16, String> {
    let name = args["key"]
        .as_str()
        .ok_or("press needs {\"key\":\"Enter\"}")?;
    if platform == NativePlatform::Ios {
        if let Some((_, code)) = IOS_MODIFIERS.iter().find(|(key, _)| *key == name) {
            return Ok(*code);
        }
    }
    let Some((_, ios, android)) = KEYS.iter().find(|(key, ..)| *key == name) else {
        let names = key_names(platform);
        let character = if matches!(name.as_bytes(), [b' '..=b'~']) {
            format!(
                " A character is typed: type {}.",
                shell_json(&json!({ "text": name }))
            )
        } else {
            String::new()
        };
        // Android's editor has no `Press` verb: its keys are `press`'s alone, chords too.
        let editor = match platform {
            NativePlatform::Ios => {
                format!(
                    " In the editor: {}",
                    editor_call_on(platform, "press", args)
                )
            }
            NativePlatform::Android => {
                " A chord is modifiers and a key: \"Mod-z\", \"Shift-ArrowLeft\".".into()
            }
        };
        return Err(format!(
            "no key named {name:?}; press knows {}.{character}{editor}",
            names.join(", "),
        ));
    };
    match platform {
        NativePlatform::Ios => ios.ok_or_else(|| {
            if name == "Back" {
                "iOS has no system Back key. The app's own Back is `do GoBack`: its top bar's back \
                 button, which the edge swipe also triggers"
                    .to_string()
            } else if name == "Camera" {
                format!("{name} is an Android-only key.")
            } else {
                format!(
                    "the iOS app handles no {name} key: press there takes {}",
                    key_names(platform).join(", ")
                )
            }
        }),
        NativePlatform::Android => Ok(*android),
    }
}

/// Android's chord modifiers, by the names desktop's keymap uses (`Mod` is Ctrl, as on Linux),
/// as the left-hand keycodes `input keycombination` holds down.
const ANDROID_MODIFIERS: [(&str, u16); 4] =
    [("Mod", 113), ("Ctrl", 113), ("Shift", 59), ("Alt", 57)];

/// A chord's keycodes on Android, modifiers first, for `input keycombination` (API 33+):
/// `Mod-z`, `Shift-ArrowLeft`, `Mod-Shift-z`. None for a key alone.
pub(crate) fn android_chord(args: &Value) -> Result<Option<Vec<u16>>, String> {
    let name = args["key"]
        .as_str()
        .ok_or("press needs {\"key\":\"Enter\"}")?;
    let parts: Vec<&str> = name.split('-').collect();
    let Some((key, modifiers)) = parts
        .split_last()
        // A lone "-" is a character, not a chord with no names.
        .filter(|(key, modifiers)| !modifiers.is_empty() && !key.is_empty())
    else {
        return Ok(None);
    };
    let mut codes = modifiers
        .iter()
        .map(|modifier| {
            ANDROID_MODIFIERS
                .iter()
                .find(|(name, _)| name == modifier)
                .map(|(_, code)| *code)
                .ok_or_else(|| {
                    format!(
                        "{modifier:?} in {name:?} is no modifier: a chord is Mod, Ctrl, Shift or \
                         Alt and a key, \"Mod-z\" or \"Shift-ArrowLeft\""
                    )
                })
        })
        .collect::<Result<Vec<u16>, String>>()?;
    codes.push(match key.as_bytes() {
        [letter @ b'a'..=b'z'] => 29 + u16::from(letter - b'a'),
        [letter @ b'A'..=b'Z'] => 29 + u16::from(letter - b'A'),
        [digit @ b'0'..=b'9'] => 7 + u16::from(digit - b'0'),
        _ => key_code(&json!({ "key": key }), NativePlatform::Android)?,
    });
    Ok(Some(codes))
}

/// `type`'s `delay`: the milliseconds from one key press to the next, as a person types, to
/// reproduce what only shows at human speed. None sends the text at once.
pub(crate) fn key_delay(args: &Value) -> Result<Option<Duration>, String> {
    match &args["delay"] {
        Value::Null => Ok(None),
        delay => delay
            .as_u64()
            .filter(|ms| (1..=1000).contains(ms))
            .map(|ms| Some(Duration::from_millis(ms)))
            .ok_or_else(|| {
                format!(
                    "type's \"delay\" is the milliseconds between key presses, a whole number \
                     from 1 to 1000, not {delay}"
                )
            }),
    }
}

/// How many times `press` sends its key: `count`, once without one. One command sends them
/// all, so a run of Backspaces is one action with one receipt.
pub(crate) fn key_count(args: &Value) -> Result<usize, String> {
    match &args["count"] {
        Value::Null => Ok(1),
        count => count
            .as_u64()
            .filter(|count| *count >= 1)
            .map(|count| count as usize)
            .ok_or_else(|| {
                format!("press's \"count\" is how many times, a whole number from 1, not {count}")
            }),
    }
}

/// The lone Shift press iOS's `type` sends before text that holds a shifted character (a
/// capital, or a symbol like `*`). With the software keyboard up, as every claim leaves it,
/// the first key press hides it, and when that press is shifted the simulator keeps Shift
/// down for every later key until it reboots: `Y` then `8` typed `Y*` (pc_3ef405914f01,
/// measured on iOS 27.2 with AXe 1.8.0). A lone Shift first takes that first press and types
/// nothing.
pub(crate) fn ios_shift_first(args: &Value, udid: &str) -> Option<Vec<String>> {
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    let text = args["text"].as_str()?;
    text.chars()
        .any(|c| c.is_ascii_uppercase() || SHIFTED.contains(c))
        .then(|| {
            let (_, code) = IOS_MODIFIERS[0];
            vec!["key".into(), code.to_string(), "--udid".into(), udid.into()]
        })
}

/// `type`'s text: any but the empty string.
pub(crate) fn text_arg(args: &Value) -> Result<&str, String> {
    args["text"]
        .as_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(|| "type needs {\"text\":\"…\"}".to_string())
}

/// The text `type` sends as key presses. `axe` and `adb input` type what a US keyboard has
/// and nothing else, so anything outside printable ASCII is refused rather than dropped.
pub(crate) fn typed_text(args: &Value, platform: NativePlatform) -> Result<String, String> {
    let text = text_arg(args)?;
    if let Some(other) = text.chars().find(|c| !(' '..='~').contains(c)) {
        let editor = editor_call_on(platform, "type", args);
        return Err(if other == '\n' {
            format!(
                "type sends real key presses, and a line break is the Enter key: \
                 press '{{\"key\":\"Enter\"}}' between the lines, or in the editor {editor}"
            )
        } else {
            format!(
                "type sends real key presses, and the simulator's and emulator's keyboards type \
                 only US-keyboard characters, not {other:?}. In the editor: {editor}; another \
                 field has its own verb in `actions`"
            )
        });
    }
    Ok(text.to_string())
}

/// `input text` runs in the device's shell, which splits on spaces: quoted whole, a space
/// spelled `%s` the way `input` reads it.
pub(crate) fn adb_text(text: &str) -> String {
    format!("'{}'", text.replace(' ', "%s").replace('\'', r"'\''"))
}
