#!/usr/bin/env bash
# Run a command inside a private headless KWin (Wayland) on its own D-Bus session,
# so a desktop test can ask a real window manager to close the app's window.
#
#   bash scripts/run-under-virtual-kwin.sh node tests/desktop-close-deadline.mjs
#
# Linux only; needs kwin_wayland and dbus-run-session (Xwayland too, for an X11
# client such as `just tauri-dev`). The command's output is
# relayed at the end, not streamed: the D-Bus-activated portal daemons outlive the
# session and would hold a pipe open for ever (ssh would never return).
set -u
[ "$#" -gt 0 ] || { echo "usage: $0 <command> [args...]" >&2; exit 2; }
log="$(mktemp "${TMPDIR:-/tmp}/virtual-kwin-XXXXXX.log")"
socket="wl-test-$$"
# KWin writes its config (kwinrc, kwinoutputconfig.json, kglobalshortcutsrc) under
# XDG_CONFIG_HOME: a private one keeps the virtual output out of the desktop's own.
kwin_config="$(mktemp -d "${TMPDIR:-/tmp}/virtual-kwin-config-XXXXXX")" ||
  { echo "$0: could not create a private KWin config home" >&2; exit 1; }
export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
dbus-run-session -- bash -c '
  socket=$1; kwin_config=$2; shift 2
  XDG_CONFIG_HOME="$kwin_config" kwin_wayland --virtual --socket "$socket" --width 1600 --height 1000 >/dev/null 2>&1 &
  kwin=$!
  for _ in $(seq 1 50); do [ -S "$XDG_RUNTIME_DIR/$socket" ] && break; sleep 0.2; done
  export WAYLAND_DISPLAY="$socket" GDK_BACKEND=wayland WINIT_UNIX_BACKEND=wayland
  # `just tauri-dev` forces X11 (GDK_BACKEND=x11), so give it an X server on this
  # compositor: a rootful Xwayland. The inherited DISPLAY would be the real desktop.
  unset DISPLAY
  xwayland=
  if command -v Xwayland >/dev/null 2>&1; then
    xdisplay="$(mktemp "${TMPDIR:-/tmp}/virtual-kwin-xdisplay-XXXXXX")"
    Xwayland -geometry 1600x1000 -displayfd 3 3>"$xdisplay" >/dev/null 2>&1 &
    xwayland=$!
    for _ in $(seq 1 50); do [ -s "$xdisplay" ] && break; sleep 0.2; done
    [ -s "$xdisplay" ] && export DISPLAY=":$(head -n1 "$xdisplay")"
    rm -f "$xdisplay"
  fi
  "$@"; status=$?
  [ -n "$xwayland" ] && kill "$xwayland" 2>/dev/null
  kill "$kwin" 2>/dev/null
  # KWin writes kwinoutputconfig.json again as it shuts down: wait for it to be gone
  # (10 s, then SIGKILL) so the caller removes a config home nothing recreates.
  for _ in $(seq 1 50); do kill -0 "$kwin" 2>/dev/null || break; sleep 0.2; done
  kill -9 "$kwin" 2>/dev/null
  wait "$kwin" 2>/dev/null
  exit $status
' bash "$socket" "$kwin_config" "$@" >"$log" 2>&1 </dev/null
status=$?
grep -v -E '^dbus-daemon\[|xdg-desktop-portal|^$|SpiRegistry' "$log"
rm -f "$log"
rm -rf "$kwin_config"
exit $status
