//! Agent pairing end to end: an app-side `SyncSession` creates invites on a
//! real server, and the CLI redeems them, syncs, is refused once removed, and
//! refuses writes under a read-only pairing.
//!
//! Needs a server that speaks pairing v1. `FUTO_NOTES_PAIRING_SERVER_BIN`
//! names one (a local futo-notes-server build); otherwise the pinned
//! `FUTO_NOTES_E2EE_SERVER_BIN` is used, and when that release cannot pair the
//! test says so on stderr and passes without running — the pin predates
//! pairing. Move the pin to a pairing release and this runs in `just test-cli`.

mod common;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use common::{Env, Server, SERVER_PASSWORD};
use futo_notes_sync::{PairingAccess, SessionKind, SyncSession};

fn pairing_server() -> Option<Server> {
    let binary = std::env::var("FUTO_NOTES_PAIRING_SERVER_BIN")
        .or_else(|_| std::env::var("FUTO_NOTES_E2EE_SERVER_BIN"))
        .expect("set FUTO_NOTES_PAIRING_SERVER_BIN, or run `just test-cli`");
    let server = Server::start_binary(&binary);
    let info = runtime()
        .block_on(futo_notes_sync::server_info(&server.url))
        .expect("server info");
    if info.pairing {
        Some(server)
    } else {
        eprintln!(
            "SKIPPED: {binary} ({}) does not speak pairing v1; set FUTO_NOTES_PAIRING_SERVER_BIN",
            info.version
        );
        None
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// The person's app: a password-mode session on its own scratch vault.
struct App {
    root: PathBuf,
    session: SyncSession,
    runtime: tokio::runtime::Runtime,
    _env: Env,
}

impl App {
    fn connect(server: &Server) -> Self {
        let env = Env::new("app");
        let root = env.vault();
        fs::create_dir_all(&root).unwrap();
        let runtime = runtime();
        let session = SyncSession::new();
        runtime
            .block_on(session.connect(&root, &server.url, SERVER_PASSWORD))
            .expect("app connects");
        Self {
            root,
            session,
            runtime,
            _env: env,
        }
    }

    fn sync(&self) {
        let summary = self
            .runtime
            .block_on(self.session.sync(&self.root, &|_| {}, &|_| {}))
            .expect("app syncs");
        assert!(
            summary.failures.is_empty(),
            "{:?}",
            summary.failure_message()
        );
    }

    fn invite(&self, access: PairingAccess) -> String {
        self.runtime
            .block_on(self.session.create_invite(access))
            .expect("invite")
            .link
    }
}

#[test]
#[ignore = "needs a pairing-capable sync server; run `just test-cli`"]
fn a_paired_cli_syncs_both_ways_until_its_access_is_removed() {
    let Some(server) = pairing_server() else {
        return;
    };
    let app = App::connect(&server);
    fs::write(app.root.join("from the app.md"), "written in the app\n").unwrap();
    app.sync();
    let link = app.invite(PairingAccess::Write);

    let agent = Env::new("agent");
    agent.init();
    let paired = agent.run(&["--json", "auth", "pair", "--name", "test agent", &link]);
    paired.assert_ok();
    let data = &paired.json()["data"];
    assert_eq!(data["access"], "write");
    assert_eq!(data["server"], server.url.as_str());
    assert_eq!(data["downloaded"], 1);
    assert_eq!(
        agent.run(&["read", "from the app"]).assert_ok().stdout,
        "written in the app\n"
    );

    // The credential is private and the configuration holds no secret.
    let credential = fs::read_to_string(agent.credentials_file()).unwrap();
    let mode = fs::metadata(agent.credentials_file())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let config = fs::read_to_string(agent.config_file()).unwrap();
    let token = serde_json::from_str::<serde_json::Value>(&credential).unwrap()["token"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!config.contains(&token), "{config}");
    assert!(config.contains("\"auth\": \"paired\""), "{config}");
    assert!(agent
        .run(&["status"])
        .assert_ok()
        .stdout
        .contains("paired (read and write)"));

    // The agent's write reaches the app.
    agent
        .run(&["create", "from the agent", "--body", "written by the agent"])
        .assert_ok();
    agent.run(&["sync"]).assert_ok();
    app.sync();
    assert_eq!(
        fs::read_to_string(app.root.join("from the agent.md")).unwrap(),
        "written by the agent"
    );

    // The invite worked once.
    let second = Env::new("second");
    second.init();
    let reused = second.run(&["--json", "auth", "pair", &link]);
    assert_eq!(reused.error_code(), "invite_invalid");
    assert!(!second.credentials_file().exists());

    // The app sees the agent by name and removes it.
    let list = app.runtime.block_on(app.session.access_list()).unwrap();
    let removed = list
        .sessions
        .iter()
        .find(|session| session.kind == SessionKind::Agent)
        .expect("the agent is listed");
    assert_eq!(removed.device_name.as_deref(), Some("test agent"));
    app.runtime
        .block_on(app.session.remove_access(&removed.id))
        .unwrap();
    let refused = agent.run(&["--json", "sync"]);
    refused.assert_status(1);
    assert_eq!(refused.error_code(), "access_removed");
}

#[test]
#[ignore = "needs a pairing-capable sync server; run `just test-cli`"]
fn a_read_only_pairing_downloads_and_refuses_writes() {
    let Some(server) = pairing_server() else {
        return;
    };
    let app = App::connect(&server);
    fs::write(app.root.join("shared.md"), "read me\n").unwrap();
    app.sync();

    let reader = Env::new("reader");
    reader.init();
    let paired = reader.run(&["--json", "auth", "pair", &app.invite(PairingAccess::Read)]);
    paired.assert_ok();
    assert_eq!(paired.json()["data"]["access"], "read");
    assert_eq!(
        reader.run(&["read", "shared"]).assert_ok().stdout,
        "read me\n"
    );

    let refused = reader.run(&["--json", "create", "nope", "--body", "x"]);
    assert_eq!(refused.error_code(), "read_only");
    assert!(!reader.note("nope").exists());

    fs::write(app.root.join("later.md"), "more\n").unwrap();
    app.sync();
    reader.run(&["sync"]).assert_ok();
    assert_eq!(reader.run(&["read", "later"]).assert_ok().stdout, "more\n");

    reader.run(&["auth", "logout"]).assert_ok();
    assert!(!reader.credentials_file().exists());
}

/// Two `auth pair` runs started together on one unconnected vault: the
/// configuration lock lets exactly one bind it, and the other, seeing the
/// binding once it gets the lock, refuses before redeeming — its invite stays
/// unspent instead of replacing the first one's credential.
#[test]
#[ignore = "needs a pairing-capable sync server; run `just test-cli`"]
fn two_concurrent_pairs_bind_the_vault_once() {
    let Some(server) = pairing_server() else {
        return;
    };
    let app = App::connect(&server);
    let agent = Env::new("racer");
    agent.init();
    let links = [
        app.invite(PairingAccess::Read),
        app.invite(PairingAccess::Write),
    ];
    let runs: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = links
            .iter()
            .map(|link| scope.spawn(|| agent.run(&["--json", "auth", "pair", link])))
            .collect();
        handles.into_iter().map(|run| run.join().unwrap()).collect()
    });

    let (won, lost): (Vec<_>, Vec<_>) = runs.iter().partition(|run| run.status == 0);
    assert_eq!(won.len(), 1, "{runs:?}");
    assert_eq!(lost[0].error_code(), "invalid_argument");
    let pending = app
        .runtime
        .block_on(app.session.access_list())
        .unwrap()
        .invites;
    assert_eq!(pending.len(), 1, "the losing invite was spent");
    let access = agent.run(&["--json", "status"]).json()["data"]["access"].clone();
    assert_eq!(access, won[0].json()["data"]["access"]);
}
