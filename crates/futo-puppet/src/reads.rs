//! Reads: one query, which on a phone answers `elements` and `show` from the whole screen, and
//! `look`, every read at once.

use super::*;

/// A read. On a phone `elements` and `show` answer from the whole screen, and the editor's
/// reads, which exist only while the editor is up, speak the screen's units there.
pub(crate) fn query(target: &Target, command: &str, args: &Value) -> Result<Reply, String> {
    if command == "system-elements" {
        return system_elements(target);
    }
    const EDITOR_ONLY: [&str; 5] = ["doc", "at", "events", "diff", "show"];
    if command == "file" {
        return file(target, args);
    }
    let Target::Native(..) = target else {
        return call(target, command, args);
    };
    if command != "elements" && !EDITOR_ONLY.contains(&command) {
        return call(target, command, args);
    }
    let view = screen::view(target)?;
    if command == "elements" {
        return Ok(Reply {
            status: 200,
            body: view.body(),
        });
    }
    let reference = args["ref"].as_str();
    // `show {"text"}` is the editor's: where text shows in the note.
    if command == "show"
        && args["text"].is_null()
        && !reference.is_some_and(|reference| reference.starts_with('e'))
    {
        return Ok(
            match view
                .rows
                .iter()
                .find(|row| row["ref"].as_str() == reference)
            {
                Some(row) => Reply {
                    status: 200,
                    body: whole_row(row),
                },
                None => Reply::refusal(
                    404,
                    format!(
                        "{} is not on this screen ({}); `elements` lists what is",
                        reference.unwrap_or("that ref"),
                        view.screen
                    ),
                ),
            },
        );
    }
    // Android's native editor answers `doc` alone of these, with no coordinates to shift.
    let android_doc = command == "doc"
        && view.platform == NativePlatform::Android
        && view.screen.starts_with("editor:");
    let Some(offset) = view
        .editor_offset()
        .or_else(|| android_doc.then_some((0.0, 0.0)))
    else {
        return Ok(Reply::refusal(
            409,
            format!(
                "{command} reads the editor, and this screen ({}) has none: `elements` lists \
                 what is on it, `state` says where you are",
                view.screen
            ),
        ));
    };
    let mut args = args.clone();
    screen::shift(&mut args, (-offset.0, -offset.1));
    let mut reply = call(target, command, &args)?;
    screen::shift(&mut reply.body, offset);
    Ok(reply)
}

/// A native row as `show {"ref"}` answers it: its whole text, where `elements` cuts a long one.
pub(crate) fn whole_row(row: &Value) -> Value {
    let mut row = row.clone();
    if let Some(fields) = row.as_object_mut() {
        if let Some(text) = fields.remove("fullText") {
            fields.insert("text".into(), text);
        }
    }
    row
}

/// Read-only platform accessibility description for keyboard/candidate rows hosted
/// outside the app process. Ownership and listener identity are checked before asking
/// AX for this worktree's simulator. All input still uses the ordinary puppet gestures.
fn system_elements(target: &Target) -> Result<Reply, String> {
    let Target::Native(NativePlatform::Ios, _, device) = target else {
        return Ok(Reply::refusal(
            400,
            "system-elements currently requires an owned iOS simulator",
        ));
    };
    let identity = call_once(target, "state", &json!({}))?;
    if identity.status != 200 {
        return Ok(identity);
    }
    let output = ios_accessibility::preserve(device, || {
        Command::new("axe")
            .args(["describe-ui", "--udid", device])
            .output()
            .map_err(|error| format!("system accessibility description failed: {error}"))
    })?;
    if !output.status.success() {
        return Err(format!(
            "system accessibility description failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let description: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("invalid system accessibility description: {error}"))?;
    Ok(Reply {
        status: 200,
        body: json!({ "udid": device, "description": description }),
    })
}

/// `look`: the whole screen in one read, from the queries and renderers `state`, `elements`,
/// `actions`, `notes` and `doc` use, for the start of a session, after `relaunch`, or when
/// lost. After an action its receipt says what changed; this is everything there is.
pub(crate) fn look(target: &Target) -> Result<String, String> {
    let read = |command: &str| -> Result<Value, String> {
        let reply = query(target, command, &json!({}))?;
        if reply.status == 200 {
            Ok(reply.body)
        } else {
            Err(format!("{command}: {}", compact(&reply.body)))
        }
    };
    let mut state = read("state")?;
    let editing = state["screen"]
        .as_str()
        .is_some_and(|screen| screen.starts_with("editor:"));
    // Every stored setting is `state`'s to show, and with no note open so is the editor's
    // selection and history; here they would be most of the read.
    if let Some(fields) = state.as_object_mut() {
        fields.remove("settings");
        if !editing {
            fields.remove("editor");
        }
    }
    let elements = read("elements")?;
    let mut out = render_query("state", &state);
    out.push_str(&render_query("elements", &elements));
    out.push_str(&look_verbs(&elements, &read("actions")?));
    match read("notes") {
        Ok(body) => out.push_str(render_notes(&body).lines().next().unwrap_or_default()),
        Err(error) => out.push_str(&error),
    }
    out.push('\n');
    if editing {
        match read("doc") {
            Ok(body) => out.push_str(&render_query("doc", &body)),
            Err(error) => out.push_str(&format!("{error}\n")),
        }
    }
    Ok(out)
}

/// The screen's verbs for `look`. A row already names the verb that does what touching it
/// does (`→ Verb`), so those are one line with what they take; the rest, and any with a
/// shortcut, as `actions` lists them.
pub(crate) fn look_verbs(elements: &Value, actions: &Value) -> String {
    let on_rows: Vec<&str> = elements["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row["verb"].as_str())
        .collect();
    let (on_a_row, others): (Vec<Value>, Vec<Value>) = actions["actions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        // A shortcut needs its line saying what it stands for, so its verb stays listed.
        .partition(|action| {
            action["shortcuts"].as_object().is_none_or(Map::is_empty)
                && action["name"]
                    .as_str()
                    .is_some_and(|name| on_rows.contains(&name))
        });
    let mut others_body = actions.clone();
    others_body["actions"] = Value::Array(others);
    // `actions` opens with the screen's name, which `state` just gave.
    let listed = render_actions(&others_body);
    let mut out = format!(
        "verbs no row shows:\n{}",
        listed.split_once('\n').map_or("", |(_, rest)| rest)
    );
    if !on_a_row.is_empty() {
        let named: Vec<String> = on_a_row
            .iter()
            .map(|action| {
                format!(
                    "{} {}",
                    action["name"].as_str().unwrap_or("?"),
                    parameters(&action["schema"])
                )
                .trim_end()
                .to_string()
            })
            .collect();
        out.push_str(&format!("verbs on rows: {}\n", named.join(" · ")));
    }
    out
}
