//! `relaunch`: close the phone app and open it again, then `look`.
//! `background`: send it to the home screen and bring the same app back, then `look`.

use super::*;

/// The debug app on the phones, as `apps/ios/run.sh` and `apps/android/run.sh` install it.
const PHONE_BUNDLE: &str = "com.futo.notes.dev";

const ANDROID_ACTIVITY: &str = "com.futo.notes.dev/com.futo.notes.MainActivity";

/// How long a relaunched app has to answer again.
const RELAUNCH_CEILING: Duration = Duration::from_secs(30);

/// One device-tool command, and what it printed when it failed: `adb shell` tools such as `am`
/// report on stdout, so a failure with nothing on stderr says what stdout did.
fn run(command: &mut Command) -> Result<(), String> {
    let output = command.output().map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(failure_text(&output.stdout, &output.stderr))
}

pub(crate) fn failure_text(stdout: &[u8], stderr: &[u8]) -> String {
    let stderr = String::from_utf8_lossy(stderr).trim().to_string();
    if !stderr.is_empty() {
        return stderr;
    }
    String::from_utf8_lossy(stdout).trim().to_string()
}

/// `am start` of the debug app failed. An instrumentation run (`connectedDebugAndroidTest`)
/// uninstalls the app when it ends, and `am` then names an Activity class that does not exist.
pub(crate) fn am_start_failed(device: &str, error: &str) -> String {
    if error.contains("does not exist") {
        return format!(
            "adb am start: {error}\n{PHONE_BUNDLE} is not installed on {device} (an \
             instrumentation run uninstalls it): install and launch it with `{}`",
            NativePlatform::Android.launch_command(device)
        );
    }
    format!("adb am start: {error}")
}

/// The `am start` extra that points a debug app's hosted sync at `FUTO_HOSTED_SERVER`, as
/// `apps/android/run.sh` passes it: an Android app inherits no environment, so a launch
/// without it goes back to the built-in server (DebugHostedServer.kt).
pub(crate) fn hosted_server_extra(server: Option<String>) -> Vec<String> {
    match server.filter(|url| !url.trim().is_empty()) {
        Some(url) => vec!["--es".into(), "futo_hosted_server".into(), url],
        None => Vec::new(),
    }
}

/// `relaunch`: close the app and open it again, as a person does, on this worktree's device,
/// and answer once the new process has drawn its first screen, with `look`. A launch is a fresh
/// state, so nothing is compared with the app that was closed.
pub(crate) fn relaunch(target: &Target) -> Result<String, String> {
    let Target::Native(platform, port, device) = target else {
        return Err(
            "relaunch is the phones' for now: on desktop, stop `just tauri-dev` and start it again"
                .into(),
        );
    };
    let started = Instant::now();
    match platform {
        NativePlatform::Android => {
            run(Command::new("adb").args([
                "-s",
                device,
                "shell",
                "am",
                "force-stop",
                PHONE_BUNDLE,
            ]))
            .map_err(|e| format!("adb am force-stop: {e}"))?;
            run(Command::new("adb")
                .args([
                    "-s",
                    device,
                    "shell",
                    "am",
                    "start",
                    "-W",
                    "-n",
                    ANDROID_ACTIVITY,
                ])
                .args(hosted_server_extra(
                    std::env::var("FUTO_HOSTED_SERVER").ok(),
                )))
            .map_err(|e| am_start_failed(device, &e))?;
        }
        NativePlatform::Ios => {
            // An app that is not running has nothing to close.
            let _ = run(Command::new("xcrun").args(["simctl", "terminate", device, PHONE_BUNDLE]));
            // The app reads this at launch and the screen reader needs it; XCUITest leaves it
            // off. `apps/ios/run.sh` sets it before every launch too.
            run(Command::new("xcrun").args([
                "simctl",
                "spawn",
                device,
                "defaults",
                "write",
                "com.apple.Accessibility",
                "ApplicationAccessibilityEnabled",
                "-bool",
                "true",
            ]))
            .map_err(|e| format!("simctl spawn defaults write: {e}"))?;
            // A simulator app inherits no environment but SIMCTL_CHILD_*: without its port the
            // listener does not start (apps/ios/run.sh).
            run(Command::new("xcrun")
                .args(["simctl", "launch", device, PHONE_BUNDLE])
                .env("SIMCTL_CHILD_FUTO_PUPPET_PORT", port.to_string()))
            .map_err(|e| format!("simctl launch: {e}"))?;
        }
    }
    // The listener comes up with the new process; its first screen is the one it settles on.
    while !matches!(call(target, "state", &json!({})), Ok(reply) if reply.status == 200) {
        if started.elapsed() > RELAUNCH_CEILING {
            return Err(format!(
                "the app did not answer within {}s of relaunching",
                RELAUNCH_CEILING.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    screen::settle(target, &screen::view(target)?, false)?;
    Ok(format!(
        "OK relaunch · {:.1} s\n{}",
        started.elapsed().as_secs_f64(),
        look(target)?
    ))
}

/// How long `background` leaves the app away when not told.
const BACKGROUND_DEFAULT: Duration = Duration::from_secs(3);
/// The longest `background` leaves it: past this, use `relaunch` or wait yourself.
const BACKGROUND_CEILING: Duration = Duration::from_secs(120);

/// The seconds `background` takes: `{"seconds":N}`, 0 < N <= 120, or nothing for the default.
pub(crate) fn background_duration(args: &Value) -> Result<Duration, String> {
    if let Some(extra) = args
        .as_object()
        .and_then(|object| object.keys().find(|key| *key != "seconds"))
    {
        return Err(format!(
            "background takes only \"seconds\"; `{extra}` is not one"
        ));
    }
    let Some(seconds) = args.get("seconds") else {
        return Ok(BACKGROUND_DEFAULT);
    };
    let seconds = seconds
        .as_f64()
        .filter(|seconds| *seconds > 0.0)
        .ok_or("background takes {\"seconds\":N}, a number above 0")?;
    // Checked before the conversion, which panics on a value too large for a Duration.
    if seconds > BACKGROUND_CEILING.as_secs_f64() {
        return Err(format!(
            "background leaves the app away at most {}s",
            BACKGROUND_CEILING.as_secs()
        ));
    }
    Ok(Duration::from_secs_f64(seconds))
}

/// The running debug app's process, if any: what says whether coming back resumed it or the OS
/// had ended it while it was away.
fn phone_pid(platform: NativePlatform, device: &str) -> Option<String> {
    let output = match platform {
        NativePlatform::Android => Command::new("adb")
            .args(["-s", device, "shell", "pidof", PHONE_BUNDLE])
            .output()
            .ok()?,
        NativePlatform::Ios => Command::new("xcrun")
            .args(["simctl", "spawn", device, "launchctl", "list"])
            .output()
            .ok()?,
    };
    let text = String::from_utf8_lossy(&output.stdout);
    match platform {
        NativePlatform::Android => Some(text.trim().to_string()).filter(|pid| !pid.is_empty()),
        NativePlatform::Ios => text
            .lines()
            .find(|line| line.contains(&format!("UIKitApplication:{PHONE_BUNDLE}[")))
            .and_then(|line| line.split_whitespace().next())
            .filter(|pid| *pid != "-")
            .map(str::to_string),
    }
}

/// `background`: go to the home screen as a person does, stay away `seconds`, then open the
/// app again from the launcher — the same process when the OS kept it, which the receipt says —
/// and answer with `look` once it answers. What an app does on leaving and returning (live sync
/// paused and resumed, a save on the way out) runs exactly as it does for a person.
pub(crate) fn background(target: &Target, args: &Value) -> Result<String, String> {
    let Target::Native(platform, port, device) = target else {
        return Err("background is the phones' for now".into());
    };
    let away = background_duration(args)?;
    let started = Instant::now();
    let before = phone_pid(*platform, device)
        .ok_or("the app is not running: launch it first (or `relaunch`)")?;
    match platform {
        NativePlatform::Android => {
            run(Command::new("adb").args([
                "-s",
                device,
                "shell",
                "am",
                "start",
                "-W",
                "-a",
                "android.intent.action.MAIN",
                "-c",
                "android.intent.category.HOME",
            ]))
            .map_err(|e| format!("adb am start HOME: {e}"))?;
            std::thread::sleep(away);
            // What tapping the launcher icon sends: the app's existing task comes to the front.
            // An app the OS ended while away starts again here, and needs the extra too.
            run(Command::new("adb")
                .args([
                    "-s",
                    device,
                    "shell",
                    "am",
                    "start",
                    "-W",
                    "-a",
                    "android.intent.action.MAIN",
                    "-c",
                    "android.intent.category.LAUNCHER",
                    "-f",
                    "0x10200000",
                    "-n",
                    ANDROID_ACTIVITY,
                ])
                .args(hosted_server_extra(
                    std::env::var("FUTO_HOSTED_SERVER").ok(),
                )))
            .map_err(|e| am_start_failed(device, &e))?;
        }
        NativePlatform::Ios => {
            // Opening another app is how a person leaves one on a phone.
            run(Command::new("xcrun").args(["simctl", "launch", device, "com.apple.Preferences"]))
                .map_err(|e| format!("simctl launch Settings: {e}"))?;
            std::thread::sleep(away);
            // Brings the running app to the front; only an app the OS ended starts again,
            // and that one needs its listener's port (apps/ios/run.sh).
            run(Command::new("xcrun")
                .args(["simctl", "launch", device, PHONE_BUNDLE])
                .env("SIMCTL_CHILD_FUTO_PUPPET_PORT", port.to_string()))
            .map_err(|e| format!("simctl launch: {e}"))?;
        }
    }
    while !matches!(call(target, "state", &json!({})), Ok(reply) if reply.status == 200) {
        if started.elapsed() > away + RELAUNCH_CEILING {
            return Err(format!(
                "the app did not answer within {}s of coming back",
                RELAUNCH_CEILING.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    screen::settle(target, &screen::view(target)?, false)?;
    let after = phone_pid(*platform, device);
    let process = match after {
        Some(after) if after == before => format!("the same process came back (pid {after})"),
        Some(after) => format!("the OS had ended it: a new process (pid {before} → {after})"),
        None => "the app is not running after coming back".to_string(),
    };
    Ok(format!(
        "OK background · away {:.1} s · {process}\n{}",
        away.as_secs_f64(),
        look(target)?
    ))
}
