# Parallel QA isolation, agent worktree tooling, and simulator/emulator helpers. Imported by the root justfile.

# ── Parallel QA isolation (multiple worktrees, one machine; model: scripts/qa.mjs) ──

# Claim QA: --sim exact iOS pool; --erase owned iOS; --avd legacy Android; --serial physical Android (no reset).
qa-claim target="all" *flags:
  @node scripts/qa.mjs claim "$@"

# Show pooled/named QA devices + per-slot sync servers, and their owners.
qa-status:
  @node scripts/qa.mjs status

# Print this worktree's ports, shell exports (`env`), or one named port.
ports selector="json":
  @node scripts/lib/slot.mjs "$@"

# Bound a package presence/readiness probe and diagnose a blocked Package Manager.
qa-android-package *args:
  @node scripts/qa/android-package-probe.mjs "$@"

# Release this worktree's devices + server; `ios`/`android` releases that platform, server left up (--shutdown powers off).
qa-release *flags:
  @node scripts/qa.mjs release "$@"

# Reap pool devices/servers owned by worktrees that no longer exist.
qa-gc:
  @node scripts/qa.mjs gc

# Seed a QA worktree with a warm cargo build: run from the warm checkout; clones its target/ into dest (APFS/btrfs).
qa-clone-target dest:
  @node scripts/worktree.mjs clone-target "$1"

# Start this worktree's isolated sync server; --standin for hosted test mode.
qa-server *flags:
  @node scripts/qa.mjs server-start "$@"

# Stop it (add --drop to also delete its database and blobs).
qa-server-stop *flags:
  @node scripts/qa.mjs server-stop "$@"

# ── Agent developer experience (worktrees, orientation, waiting) ──

# Create with `just wt <name>` (or `new <name>`), list worktrees, or reap stale ones.
wt *args:
  #!/usr/bin/env bash
  exec node scripts/worktree.mjs "$@"

# Where am I: worktree, slot, ports, devices, dirty state, relevant papercuts.
orient *args:
  #!/usr/bin/env bash
  exec node scripts/agent-orient.mjs "$@"

# Block on a GitLab pipeline until it finishes or a blocking job fails; print failed traces.
ci-wait *args:
  #!/usr/bin/env bash
  exec node scripts/ci-wait.mjs wait "$@"

# Start a release pipeline on main's current commit (after a fix on top of the release commit).
release-build:
  @node scripts/ship.mjs release-build

# PUBLISH an approved, green release pipeline to every store; see docs/release/shipping.md.
ship pipeline:
  @node scripts/ship.mjs ship "{{pipeline}}"

# Open MRs oldest first: iid, draft/ready, created date, branch, title.
mr-status:
  @node scripts/ci-wait.mjs mr-status

# Run a long command detached with a durable log and exit file under .futo/runs/.
detached *args:
  #!/usr/bin/env bash
  exec node scripts/detached.mjs "$@"

# The weekly papercut sweep: a scheduled headless Opus session fixes tooling
# friction from .papercuts.jsonl; see scripts/papercut-sweep/README.md.
# Install the weekly papercut-sweep systemd user timer on this machine.
papercut-sweep-install:
  bash scripts/papercut-sweep/install-timer.sh

# One sweep now (`--dry-run` sets up the worktree and prints the prompt only).
papercut-sweep *args:
  #!/usr/bin/env bash
  exec node scripts/papercut-sweep/sweep.mjs "$@"

# ── Simulator / emulator QA helpers (mechanics; judgment lives in /verify's references/) ──

# Boot an iOS simulator by name (no-op if already booted) and wait for it. `small` is the
# 375 pt iPhone SE (3rd generation), made on first use, for text-size and layout checks.
sim-boot name="iPhone 17 Pro":
  #!/usr/bin/env bash
  set -euo pipefail
  name='{{name}}'
  if [ "$name" = small ]; then
    name=futo-small-se
    existing=$(xcrun simctl list devices)
    [[ "$existing" == *" $name ("* ]] \
      || xcrun simctl create "$name" com.apple.CoreSimulator.SimDeviceType.iPhone-SE-3rd-generation >/dev/null
  fi
  xcrun simctl boot "$name" 2>/dev/null || true  # "already booted" is fine
  # SHOW=1 foregrounds Simulator.app; headless by default. Xcode 27 ships no
  # Simulator.app — its replacement, DeviceHub, takes the touchscreen of EVERY
  # booted simulator while it runs, so refuse instead of opening it.
  if [ -n "${SHOW:-}" ] && ! open -a Simulator; then
    echo "SHOW=1: no Simulator.app (Xcode 27+). Not opening DeviceHub, which breaks scripted taps on every booted simulator; watch with: just sim-screenshot" >&2
    exit 1
  fi
  for i in $(seq 1 30); do
    xcrun simctl list devices booted | grep -q Booted && break; sleep 1
  done
  just sim-udid

# Print the target simulator UDID: $SIM when set, else the single booted one.
sim-udid:
  #!/usr/bin/env bash
  set -euo pipefail
  if [ -n "${SIM:-}" ]; then echo "$SIM"; exit 0; fi
  UDIDS=$(xcrun simctl list devices booted | sed -n 's/.*(\([0-9A-Fa-f-]\{36\}\)).*Booted.*/\1/p')
  COUNT=$(printf '%s' "$UDIDS" | grep -c . || true)
  [ "$COUNT" -ge 1 ] || { echo "No booted simulator. Boot one: just sim-boot (or just qa-claim ios)" >&2; exit 1; }
  [ "$COUNT" -eq 1 ] || { echo "Multiple booted simulators — set SIM=<udid> (just qa-claim ios prints it):" >&2; echo "$UDIDS" >&2; exit 1; }
  echo "$UDIDS"

# Screenshot the target simulator ($SIM, else booted), isolated by worktree and device.
sim-screenshot name="sim":
  #!/usr/bin/env bash
  set -euo pipefail
  SLOT=$(node scripts/lib/slot.mjs slot)
  DEVICE="${SIM:-booted}"
  OUT="test-screenshots/ios/s${SLOT}/${DEVICE}/$1.png"
  mkdir -p "$(dirname "$OUT")"
  xcrun simctl io "$DEVICE" screenshot "$OUT"

# Flip the target simulator's system appearance (dark|light).
sim-appearance mode="dark":
  xcrun simctl ui "${SIM:-booted}" appearance {{mode}}

# Screenshot the connected Android device/emulator, isolated by worktree and device.
emu-screenshot name="emu":
  #!/usr/bin/env bash
  set -euo pipefail
  SLOT=$(node scripts/lib/slot.mjs slot)
  DEVICE="${ANDROID_SERIAL:-$(adb get-serialno)}"
  OUT="test-screenshots/android/s${SLOT}/${DEVICE}/$1.png"
  mkdir -p "$(dirname "$OUT")"
  adb -s "$DEVICE" exec-out screencap -p > "$OUT"

# Tag-scoped logcat for the native Android app's stable log tags.
emu-logs:
  # `adb logcat -c` first for a clean slate; crashes land under AndroidRuntime.
  adb logcat -s FutoStartup FutoSearch NotesStore FutoLicense SyncManager PlatformTrust FutoTestHook FutoPuppet TextFirst AndroidRuntime

# Drive the native Android app: read its state, tap labels, run debug hooks.
android-drive *args:
  @node scripts/android-drive.mjs "$@"

# Screenshot this worktree's desktop QA window WITHOUT activating it
#   just qa-shot list | pid <pid> | port <port> [--out <path>]
qa-shot *args:
  @node scripts/qa-shot.mjs "$@"

# Reserve/read/release an exact physical-fixture host lease; never selects or drives a device.
physical-fixture-lease operation manifest:
  bash scripts/dev-env.sh node scripts/qa/physical-fixture-lease.mjs "$1" --manifest "$2"

# Drive and read the running debug app (crates/futo-puppet)
#   just puppet   with no arguments, every command and its arguments
#   FUTO_PUPPET_TARGET=desktop (default) | ios | android
#   FUTO_PUPPET_SESSION selects a running remote iOS preview.
[unix]
puppet *args:
  @if [ -n "${FUTO_PUPPET_SESSION+x}" ]; then exec node scripts/ios-remote/puppet.mjs "$@"; fi; \
  bin=target/debug/futo-puppet stamp=target/debug/futo-puppet.stamp; \
  if [ -n "${CARGO_TARGET_DIR:-}" ]; then exec cargo run -q -p futo-puppet -- "$@"; fi; \
  if [ -x "$bin" ] && [ "$(cat "$stamp" 2>/dev/null)" = "$PWD" ] && [ -z "$(find crates/futo-puppet \
    Cargo.toml Cargo.lock rust-toolchain.toml .cargo -newer "$stamp" -print -quit)" ]; then \
    exec "$bin" "$@"; fi; \
  mkdir -p target/debug && next=$(mktemp "$stamp.XXXXXX") && echo "$PWD" > "$next" \
    && { cargo build -q -p futo-puppet || { status=$?; rm -f "$next"; exit "$status"; }; } \
    && mv "$next" "$stamp" && exec "$bin" "$@"

# Drive the debug app on Windows. Not through Git's sh, which runs recipes there: it re-parses
# its arguments Cygwin-style (`\"` is no escape, `{a,b}` expands), so every JSON argument came
# out empty. ponytail: `cargo run` costs ~0.2 s a call; port the stamp above if that matters.
[windows]
puppet *args:
  #!node
  if (process.env.FUTO_PUPPET_SESSION !== undefined) {
    console.error('Remote iOS previews require a Unix checkout.');
    process.exit(1);
  }
  const run = ['run', '-q', '-p', 'futo-puppet', '--', ...process.argv.slice(2)];
  const { status } = require('node:child_process').spawnSync('cargo', run, { stdio: 'inherit' });
  process.exit(status ?? 1);

# Resolve a desktop QA target safely — the ONLY sanctioned port/PID → process lookup.
#   just qa-target list | status | pid <pid> | port <port> | kill
qa-target *args:
  @node scripts/qa-target.mjs "$@"

# Generate a disposable CA/server TLS fixture (OpenSSL or macOS LibreSSL; never installs trust).
test-tls-fixture out *hosts: check-node-version
  @node scripts/test-tls-fixture.mjs "$@"
# Verify the selected Android AVD still belongs to this worktree.
qa-android-target:
  @node scripts/qa.mjs android-target

# Verify the installed dev APK matches this worktree (or the supplied APK).
qa-android-apk *args:
  @node scripts/qa.mjs android-apk "$@"

# Restart only the claimed Android emulator with a PNG camera poster and enter its image room.
emu-camera-poster png:
  @node scripts/qa.mjs camera-poster "$@"
