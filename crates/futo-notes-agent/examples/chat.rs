//! The Mac command-line runner (dev tool): chat with a scratch folder of notes.
//!
//! `cargo run -p futo-notes-agent --example chat -- --notes <dir> [--model <id>] [--conversation <file.json>] [--searxng <url>]`
//! The key is read from `OPENROUTER_API_KEY`. The real vault is refused. `--searxng` (or
//! `FUTO_CHAT_SEARXNG_URL`) turns on web_search and fetch_page against that SearXNG instance.
#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use futo_notes_agent::{
    fetch_models, http_client, AgentConfig, AgentEvent, AgentListener, AgentSession, Conversation,
    DiffKind, OperationKind, ProposalView, DEFAULT_BASE_URL,
};
use futo_notes_store::LocalNoteStore;
use tokio::runtime::Handle;

macro_rules! say {
    ($($arg:tt)*) => {{
        let _ = writeln!(std::io::stdout().lock(), $($arg)*);
    }};
}

macro_rules! put {
    ($($arg:tt)*) => {{
        let mut out = std::io::stdout().lock();
        let _ = write!(out, $($arg)*);
        let _ = out.flush();
    }};
}

fn die(code: i32, message: &str) -> ! {
    let _ = writeln!(std::io::stderr().lock(), "{message}");
    std::process::exit(code);
}

/// Days since 1970-01-01 to (year, month, day) in the civil calendar.
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn iso_date(unix_seconds: i64) -> String {
    let (y, m, d) = civil(unix_seconds.div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

/// "Thursday, 10 December 2026 (2026-12-10)", in UTC.
fn today_text(unix_seconds: i64) -> String {
    const DAYS: [&str; 7] = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let days = unix_seconds.div_euclid(86_400);
    let (y, m, d) = civil(days);
    let weekday = DAYS[days.rem_euclid(7) as usize];
    format!(
        "{weekday}, {d} {} {y} ({})",
        MONTHS[m as usize - 1],
        iso_date(unix_seconds)
    )
}

fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// M3: the runner never touches the real vault. Returns the canonical notes path.
fn checked_notes_dir(notes: &Path) -> Result<PathBuf, String> {
    let notes = notes
        .canonicalize()
        .map_err(|error| format!("--notes {}: {error}", notes.display()))?;
    let folded = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let notes_folded = folded(&notes);
    if let Some(home) = std::env::var_os("HOME") {
        let vault = Path::new(&home).join("Documents").join("futo-notes");
        if let Ok(vault) = vault.canonicalize() {
            let vault = folded(&vault);
            if notes_folded.starts_with(&vault) || vault.starts_with(&notes_folded) {
                return Err("refusing the real vault (equal, inside or above it)".to_owned());
            }
        }
    }
    let named_vault = notes.components().any(|component| {
        let name = component.as_os_str().to_string_lossy();
        name.trim_end_matches(['.', ' ']).to_lowercase() == "futo-notes"
    });
    if named_vault {
        return Err("refusing a path with a component named futo-notes".to_owned());
    }
    Ok(notes)
}

#[derive(PartialEq)]
enum Mode {
    Fresh,
    Text,
    Reasoning,
}

struct Printer {
    mode: Mutex<Mode>,
}

impl Printer {
    /// Ends an inline run of text or reasoning before a line-oriented event.
    fn break_line(&self) {
        let mut mode = self.mode.lock().unwrap();
        if *mode != Mode::Fresh {
            put!("\n");
        }
        *mode = Mode::Fresh;
    }
}

fn print_proposal(proposal: &ProposalView) {
    say!("Proposal {}: {}", proposal.id, proposal.summary);
    for (index, op) in proposal.operations.iter().enumerate() {
        let n = index + 1;
        match op.kind {
            OperationKind::Create => {
                say!("  {n}. create {}", op.id);
                for line in op.content.as_deref().unwrap_or("").lines() {
                    say!("+{line}");
                }
            }
            OperationKind::Edit => {
                say!("  {n}. edit {}", op.id);
                for line in &op.diff {
                    let mark = match line.kind {
                        DiffKind::Added => '+',
                        DiffKind::Removed => '-',
                        DiffKind::Context | DiffKind::Gap => ' ',
                    };
                    say!("{mark}{}", line.text);
                }
            }
            OperationKind::Delete => say!("  {n}. delete {}", op.id),
            OperationKind::Rename => say!(
                "  {n}. rename {} to {}",
                op.id,
                op.new_title.as_deref().unwrap_or("?")
            ),
            OperationKind::Move => say!(
                "  {n}. move {} to folder '{}'",
                op.id,
                op.new_folder.as_deref().unwrap_or("")
            ),
        }
    }
    say!("Type /approve or /reject <reason>");
}

impl AgentListener for Printer {
    fn on_event(&self, event: AgentEvent) {
        match event {
            AgentEvent::ReplyText { delta } => {
                let mut mode = self.mode.lock().unwrap();
                if *mode == Mode::Reasoning {
                    put!("\n");
                }
                *mode = Mode::Text;
                put!("{delta}");
            }
            AgentEvent::ReasoningText { delta } => {
                let mut mode = self.mode.lock().unwrap();
                if *mode != Mode::Reasoning {
                    put!("\n  [reasoning] ");
                }
                *mode = Mode::Reasoning;
                put!("{delta}");
            }
            other => {
                self.break_line();
                match other {
                    AgentEvent::ToolCallStarted {
                        name, arguments, ..
                    } => say!("-> {name} {arguments}"),
                    AgentEvent::ToolCallFinished { result, .. } => {
                        let head: String = result.chars().take(400).collect();
                        say!("<- {} chars\n{head}", result.chars().count());
                    }
                    AgentEvent::ProposalAwaitingApproval { proposal } => print_proposal(&proposal),
                    AgentEvent::ProposalApplied {
                        proposal_id,
                        applied,
                        total,
                        failure,
                        ..
                    } => say!(
                        "[{proposal_id} applied {applied}/{total}] {}",
                        failure.unwrap_or_default()
                    ),
                    AgentEvent::Usage(usage) => say!(
                        "[{} · {}/{} ({}) · {} · {:.1} s · {}]",
                        usage.model,
                        usage.prompt_tokens,
                        usage.completion_tokens,
                        usage.reasoning_tokens,
                        usage
                            .cost
                            .map_or("$?".to_owned(), |cost| format!("${cost}")),
                        usage.elapsed_ms as f64 / 1000.0,
                        usage.finish_reason.unwrap_or_default()
                    ),
                    AgentEvent::PausedAtCallLimit { calls } => {
                        say!("[paused after {calls} model calls; /continue to go on]");
                    }
                    AgentEvent::Error(failure) => {
                        let status = failure
                            .status
                            .map_or(String::new(), |status| format!(" HTTP {status}"));
                        say!("[error {:?}{status}] {}", failure.kind, failure.detail);
                    }
                    AgentEvent::Finished { end } => say!("[finished: {end:?}]"),
                    AgentEvent::ReplyText { .. } | AgentEvent::ReasoningText { .. } => {}
                }
            }
        }
    }

    /// The runner keeps no conversation file of its own; it writes one only on /save.
    fn save_before_apply(&self, _conversation_id: String, _conversation_json: String) {}
}

struct Args {
    notes: PathBuf,
    model: String,
    conversation: Option<PathBuf>,
    searxng: Option<String>,
}

fn parse_args() -> Args {
    let usage =
        "usage: chat --notes <dir> [--model <id>] [--conversation <file.json>] [--searxng <url>]";
    let (mut notes, mut model, mut conversation) = (None, String::new(), None);
    let mut searxng = std::env::var("FUTO_CHAT_SEARXNG_URL").ok();
    let mut args = std::env::args().skip(1);
    while let Some(flag) = args.next() {
        let value = args.next().unwrap_or_else(|| die(2, usage));
        match flag.as_str() {
            "--notes" => notes = Some(PathBuf::from(value)),
            "--model" => model = value,
            "--conversation" => conversation = Some(PathBuf::from(value)),
            "--searxng" => searxng = Some(value),
            _ => die(2, usage),
        }
    }
    Args {
        notes: notes.unwrap_or_else(|| die(2, usage)),
        model,
        conversation,
        searxng,
    }
}

async fn print_models(filter: &str) {
    let client = match http_client() {
        Ok(client) => client,
        Err(failure) => return say!("[error] {}", failure.detail),
    };
    let today = iso_date(now_seconds());
    match fetch_models(&client, DEFAULT_BASE_URL, &today).await {
        Ok(models) => {
            let filter = filter.to_lowercase();
            for model in models.iter().filter(|model| {
                model.id.to_lowercase().contains(&filter)
                    || model.name.to_lowercase().contains(&filter)
            }) {
                say!(
                    "{} | {} | {} | {} tokens",
                    model.name,
                    model.id,
                    iso_date(model.created),
                    model.context_length
                );
            }
        }
        Err(failure) => say!("[error {:?}] {}", failure.kind, failure.detail),
    }
}

async fn undo(session: &AgentSession, id: &str) {
    let (session, id) = (session.clone(), id.to_owned());
    match tokio::task::spawn_blocking(move || session.undo(&id)).await {
        Ok(Ok(report)) => {
            say!("[undone: {}]", report.undone.join(", "));
            for skipped in report.skipped {
                say!("[skipped {}: {}]", skipped.id, skipped.reason);
            }
        }
        Ok(Err(error)) => say!("[error] {error}"),
        Err(error) => say!("[error] {error}"),
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let args = parse_args();
    let notes = checked_notes_dir(&args.notes).unwrap_or_else(|reason| die(2, &reason));
    // Without a key the runner still starts, so /models (a public listing) works.
    let key = std::env::var("OPENROUTER_API_KEY").unwrap_or_default();
    if key.is_empty() {
        say!("No OPENROUTER_API_KEY: /models works, messages do not.");
    }

    let store = Arc::new(LocalNoteStore::new(notes.clone()));
    let digest = futo_notes_core::hash::hash_sha256(&notes.to_string_lossy());
    let index = std::env::temp_dir()
        .join("futo-notes-agent-index")
        .join(&digest[..16]);
    if let Err(error) = store.start_search(index, Arc::new(|_status| {})) {
        die(1, &format!("search could not start: {error}"));
    }
    let waiting = store.clone();
    let _ = tokio::task::spawn_blocking(move || waiting.wait_until_search_ready(60_000)).await;

    let conversation = match &args.conversation {
        Some(path) => std::fs::read_to_string(path)
            .map_err(|error| error.to_string())
            .and_then(|json| Conversation::from_json(&json).map_err(|error| error.to_string()))
            .unwrap_or_else(|error| die(1, &format!("--conversation: {error}"))),
        None => Conversation::new(now_seconds() * 1000),
    };
    let printer = Arc::new(Printer {
        mode: Mutex::new(Mode::Fresh),
    });
    let session = AgentSession::open(store, conversation, printer, Handle::current());
    let mut config = AgentConfig::new(key, args.model, today_text(now_seconds()));
    if let Some(url) = args.searxng {
        config.searxng_url = url;
    }
    if !config.searxng_url.is_empty() {
        say!("Web tools on: SearXNG at {}", config.searxng_url);
    }
    session.set_config(config.clone());
    say!("Notes: {}. Type a message, or /quit.", notes.display());

    let (lines, mut input) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if lines.send(line).is_err() {
                break;
            }
        }
    });

    while let Some(line) = input.recv().await {
        let line = line.trim().to_owned();
        let (command, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
        let rest = rest.trim();
        let outcome = match command {
            "" => Ok(()),
            "/quit" => break,
            "/approve" => session.approve(),
            "/reject" => session.reject((!rest.is_empty()).then(|| rest.to_owned())),
            "/continue" => session.resume(),
            "/stop" => {
                session.stop(false);
                Ok(())
            }
            "/undo" => {
                undo(&session, rest).await;
                Ok(())
            }
            "/models" => {
                print_models(rest).await;
                Ok(())
            }
            "/model" => {
                config.model = rest.to_owned();
                session.set_config(config.clone());
                Ok(())
            }
            "/save" => {
                if let Err(error) = std::fs::write(rest, session.export()) {
                    say!("[error] {error}");
                }
                Ok(())
            }
            _ => session.send(line.clone()),
        };
        if let Err(error) = outcome {
            say!("[error] {error}");
        }
    }
    // Returning would drop the store's search runtime inside this async context,
    // which tokio refuses with a panic.
    std::process::exit(0);
}
