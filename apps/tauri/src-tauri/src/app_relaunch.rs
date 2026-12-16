//! Relaunches the app: after an update installs, and after the notes folder changes.

use std::sync::atomic::{AtomicBool, Ordering};

/// Set by the first relaunch. `app.exit(0)` only asks the run loop to stop, so
/// another call can arrive before it does, and each would open its own process.
static RELAUNCH_STARTED: AtomicBool = AtomicBool::new(false);

// macOS marks the pipe close-on-exec after creating it. Initialize it before
// the app can launch children, and keep the writer until kernel teardown.
#[cfg(target_os = "macos")]
static RELAUNCH_PIPE: std::sync::OnceLock<
    std::io::Result<(std::io::PipeReader, std::io::PipeWriter)>,
> = std::sync::OnceLock::new();

#[cfg(target_os = "macos")]
pub(crate) fn prepare_relaunch_pipe() {
    let _ = RELAUNCH_PIPE.get_or_init(std::io::pipe);
}

/// Ends this process and starts the app again; a second call does nothing.
///
/// _(macOS)_ The new process starts only once this one has exited, after a bounded,
/// best-effort wait for the Dock to see that. Tauri's restart opens it (`open -n`)
/// while this one still runs, and the Dock gives an instance that starts beside
/// another its own icon, apart from the pinned one, for its life.
/// If that wait cannot start, Tauri's restart runs anyway: the caller has already
/// committed what the relaunch applies (a new notes folder, an installed update), so
/// this process must end, and a second icon is the smaller harm.
#[tauri::command]
pub(crate) fn relaunch_app(app: tauri::AppHandle) {
    if RELAUNCH_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        let env = tauri::Manager::env(&app);
        if let Some(bundle) = tauri::process::current_binary(&env)
            .ok()
            .as_deref()
            .and_then(app_bundle_of)
        {
            match open_after_exit(bundle, env.args_os.iter().skip(1)) {
                Ok(()) => return app.exit(0),
                Err(error) => futo_notes_core::log_to_stderr!(
                    "[relaunch] cannot wait for exit, restarting beside it: {error}"
                ),
            }
        }
    }
    app.request_restart();
}

/// The `.app` bundle holding `executable`, or None for an unbundled binary
/// (`just tauri-dev`), which Tauri's restart starts again directly.
#[cfg(any(test, target_os = "macos"))]
fn app_bundle_of(executable: &std::path::Path) -> Option<&std::path::Path> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is_bundle = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()?.eq_ignore_ascii_case("app");
    is_bundle.then_some(bundle)
}

/// No bytes are written to this pipe. Bash's read returns at EOF, including if
/// the app exits before Bash starts. Ignore inherited shell options and startup
/// files so they cannot skip the read or the exec.
///
/// EOF is the kernel closing our descriptors. The Dock still counts us as running
/// until it handles our death, which nothing here can observe: LaunchServices drops
/// `pid` first (up to 360 ms after EOF on a loaded machine) and the Dock follows
/// (up to 71 ms later, measured the same way). The loop waits for the first, the
/// sleep covers the second. `lsappinfo` prints nothing for a process LaunchServices
/// does not list. The loop gives up after 500 lookups (a few seconds): reopening on
/// a second icon is the smaller harm than not reopening.
#[cfg(target_os = "macos")]
fn exec_after_exit(pid: u32) -> std::io::Result<std::process::Command> {
    const WAIT_FOR_DOCK: &str = r#"TMOUT=0 read -r _
lookups=500
while [ -n "$(/usr/bin/lsappinfo find "pid=$1")" ] && [ $((lookups -= 1)) -gt 0 ]; do :; done
/bin/sleep 0.25
shift; exec "$@""#;
    let (reader, _) = RELAUNCH_PIPE
        .get()
        .ok_or_else(|| std::io::Error::other("relaunch pipe missing at startup"))?
        .as_ref()
        .map_err(std::io::Error::other)?;
    let mut command = std::process::Command::new("/bin/bash");
    command
        .args(["--norc", "-p", "-c", WAIT_FOR_DOCK, "bash"])
        .arg(pid.to_string())
        .stdin(reader.try_clone()?);
    Ok(command)
}

/// A detached shell waits for this process to leave LaunchServices, then opens `bundle` through
/// LaunchServices with our `arguments`, as Tauri's restart does (a file to open
/// survives), and our environment (a test's `FUTO_NOTES_DATA_DIR`). `-n` starts a
/// new process even when another instance runs (`FUTO_NOTES_MULTI_INSTANCE`); the
/// overlap, not `-n`, is what costs the pinned icon. `-g` leaves the app the user
/// is in at the front, as Tauri's restart does; window_reveal.rs decides the focus.
/// A separate process group and detached output let it survive our terminal.
#[cfg(target_os = "macos")]
fn open_after_exit<'a>(
    bundle: &std::path::Path,
    arguments: impl Iterator<Item = &'a std::ffi::OsString>,
) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;
    exec_after_exit(std::process::id())?
        .args(["/usr/bin/open", "-n", "-g"])
        .arg(bundle)
        .arg("--args")
        .args(arguments)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests;
