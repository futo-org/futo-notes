# futo-notes — the FUTO Notes command-line client

`futo-notes` keeps one folder of Markdown notes on a machine with no screen, and syncs it with
your FUTO Notes account. It is one static file with no dependencies. Every FUTO Notes release
carries builds for Linux (x86_64, arm64) and macOS (Apple Silicon, Intel).

Do not point it at a folder that the FUTO Notes app also has open: the two do not coordinate
writes, so edits can be lost.

## 1. Install

Pick the file for your machine (`uname -sm` tells you):

| Machine                        | File                          |
| ------------------------------ | ----------------------------- |
| Linux x86_64                   | `futo-notes-cli-linux-x86_64` |
| Linux arm64 (aarch64)          | `futo-notes-cli-linux-arm64`  |
| macOS on Apple Silicon (arm64) | `futo-notes-cli-macos-arm64`  |
| macOS on Intel (x86_64)        | `futo-notes-cli-macos-x86_64` |

Download it and the checksum list from the latest release, check it, and put it on your `PATH`:

```sh
NAME=futo-notes-cli-linux-x86_64   # your file from the table
BASE=https://gitlab.futo.org/futo-notes/futo-notes/-/releases/permalink/latest/downloads
curl -fLO "$BASE/$NAME"
curl -fLO "$BASE/futo-notes-cli-SHA256SUMS"
grep " $NAME\$" futo-notes-cli-SHA256SUMS | sha256sum -c -     # macOS: | shasum -a 256 -c -
mkdir -p ~/.local/bin
install -m 0755 "$NAME" ~/.local/bin/futo-notes
futo-notes --version
```

The check must print `OK`; if it does not, delete the file and do not run it. If `futo-notes` is
not found, add `~/.local/bin` to your `PATH` (`export PATH="$HOME/.local/bin:$PATH"` in your
shell profile). Every release, with each file under its versioned name, is listed on the
[releases page](https://gitlab.futo.org/futo-notes/futo-notes/-/releases).

On macOS the binary is not notarized. `curl` downloads run as is; a file downloaded with a web
browser is blocked until you run `xattr -d com.apple.quarantine <file>`.

Linux needs the system's CA certificates for HTTPS sync (`ca-certificates` on Debian and Ubuntu).

## 2. Choose the notes folder

```sh
futo-notes init ~/futo-notes
```

The folder is created if missing; existing notes in it are kept as they are. Every command uses
this folder unless you pass `--vault <path>`.

## 3. Connect to your account

**With an invite from the app** (no password): in FUTO Notes, open Sync settings, choose
**Pair a device or agent**, pick what it may do, and **Create invite**. The prompt it copies
holds the link; run:

```sh
futo-notes auth pair --name "build server" '<invite link>'
```

The name is what the app's Devices & access list shows. The link works once and expires after
30 minutes. The invite decides whether this machine can only read notes or also change them.
A self-hosted server must be new enough to pair (the app says so if it is not).

**With a self-hosted server and its password:**

```sh
futo-notes auth login --server https://notes.example.com --password-command 'pass show futo-notes'
```

Without `--password-command` it asks for the password on the terminal each time it syncs.

Both run a first sync before they return.

## 4. Use it

```sh
futo-notes sync                        # one full sync, then exit
futo-notes list                        # note IDs: the path without .md, e.g. work/plan
futo-notes read "work/plan"
futo-notes search "invoice"
futo-notes create "inbox/idea" --body "text"     # or --stdin
futo-notes append "inbox/idea" --body " more"
futo-notes edit "work/plan"            # opens $VISUAL or $EDITOR
futo-notes status
futo-notes --help                      # every command; --json on any command for scripts
```

Writes land on disk at once and reach other devices at the next `sync`. To keep a machine in
sync, run `futo-notes sync` from a systemd timer or cron job, at most once a minute:

```cron
*/5 * * * * $HOME/.local/bin/futo-notes sync
```

`futo-notes auth logout` disconnects this machine and keeps the notes on disk.

## Where it keeps things

| What                                              | Linux                            | macOS                                                 |
| ------------------------------------------------- | -------------------------------- | ----------------------------------------------------- |
| Settings (`config.json`)                          | `~/.config/futo-notes-cli/`      | `~/Library/Application Support/futo-notes-cli/`       |
| Invite credential (`credentials.json`, mode 0600) | `~/.config/futo-notes-cli/`      | `~/Library/Application Support/futo-notes-cli/`       |
| Search index (safe to delete)                     | `~/.cache/futo-notes-cli/`       | `~/Library/Caches/futo-notes-cli/`                    |
| Lock files                                        | `~/.local/state/futo-notes-cli/` | `~/Library/Application Support/futo-notes-cli/locks/` |

Linux honors `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`, and `XDG_STATE_HOME`. The settings file never
holds a password. `credentials.json` holds the session token and the key to your notes: anyone
who can read it can read your notes, so keep it to your user.

## Build from source

From a checkout of this repository with Rust installed: `just build-cli` builds
`target/release/futo-notes` for this machine; on Linux, `just build-cli-static` builds a static
binary that runs on any distribution (needs `musl-tools`).

The full behavior is specified in [docs/spec/cli.md](../../docs/spec/cli.md). Contributors start
at [AGENTS.md](../../AGENTS.md).
