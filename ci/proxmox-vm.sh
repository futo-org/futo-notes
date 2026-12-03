#!/usr/bin/env bash
# Delete Proxmox VMs by NAME, and prove they are gone.
#
#   proxmox-vm.sh destroy <exact-name>           every VM with exactly this name
#   proxmox-vm.sh sweep <name-prefix> <seconds>  running VMs with this prefix
#                                                that have been up longer
#
# Used by test:rust:windows (ci/windows-test.yml), whose VM is named after its
# pipeline. By name, never by a remembered VMID: an ID is only a number Proxmox
# handed out, and it can belong to another pipeline's VM by the time cleanup
# runs (the provision script records the ID before the clone that claims it).
#
# Every step is checked (M11). A stop or delete request only queues a task, and
# `curl -s` reports an HTTP error as success, so this waits for the VM to stop,
# waits for the delete task to finish OK, and then lists the node again.
#
# Env: PROXMOX_HOST, PROXMOX_NODE, PROXMOX_USER, PROXMOX_TOKEN_ID,
#      PROXMOX_TOKEN_SECRET.
set -euo pipefail

: "${PROXMOX_HOST:?}" "${PROXMOX_NODE:?}" "${PROXMOX_USER:?}" "${PROXMOX_TOKEN_ID:?}" "${PROXMOX_TOKEN_SECRET:?}"
AUTH="PVEAPIToken=${PROXMOX_USER}!${PROXMOX_TOKEN_ID}=${PROXMOX_TOKEN_SECRET}"
API="https://${PROXMOX_HOST}:8006/api2/json"
NODE="/nodes/${PROXMOX_NODE}"

# pve METHOD PATH: prints the response body; non-zero, with the reason on
# stderr, on a transport error, a non-200, or a body that is not JSON.
pve() {
  local body code
  body=$(mktemp)
  code=$(curl -sS -k --max-time 60 -X "$1" -H "Authorization: ${AUTH}" \
    -o "$body" -w '%{http_code}' "${API}$2") || {
    echo "Proxmox $1 $2: request failed (transport)" >&2
    rm -f "$body"
    return 1
  }
  if [ "$code" != "200" ] || ! jq -e . "$body" >/dev/null 2>&1; then
    echo "Proxmox $1 $2: HTTP $code: $(cat "$body")" >&2
    rm -f "$body"
    return 1
  fi
  cat "$body"
  rm -f "$body"
}

# vmids_named NAME: the IDs of every VM whose name is exactly NAME.
vmids_named() {
  pve GET "${NODE}/qemu" | jq -r --arg name "$1" '.data[] | select(.name == $name) | .vmid'
}

destroy_vmid() {
  local vmid="$1" name="$2" current status upid upid_enc task i
  # The ID was looked up by name a moment ago; check it still carries it.
  current=$(pve GET "${NODE}/qemu/${vmid}/config" | jq -r '.data.name // empty')
  if [ "$current" != "$name" ]; then
    echo "ERROR: VM ${vmid} is named '${current}', not '${name}'; leaving it alone" >&2
    return 1
  fi
  status=$(pve GET "${NODE}/qemu/${vmid}/status/current" | jq -r '.data.status')
  if [ "$status" != "stopped" ]; then
    echo "Stopping VM ${vmid} (${name})..."
    pve POST "${NODE}/qemu/${vmid}/status/stop" >/dev/null
    for i in $(seq 1 36); do
      status=$(pve GET "${NODE}/qemu/${vmid}/status/current" | jq -r '.data.status')
      [ "$status" = "stopped" ] && break
      sleep 5
    done
    if [ "$status" != "stopped" ]; then
      echo "ERROR: VM ${vmid} (${name}) is still '${status}' 3 minutes after the stop request" >&2
      return 1
    fi
  fi
  upid=$(pve DELETE "${NODE}/qemu/${vmid}" | jq -r '.data // empty')
  if [ -z "$upid" ]; then
    echo "ERROR: the delete request for VM ${vmid} returned no task id" >&2
    return 1
  fi
  upid_enc=$(printf '%s' "$upid" | jq -sRr @uri)
  for i in $(seq 1 60); do
    task=$(pve GET "${NODE}/tasks/${upid_enc}/status")
    if [ "$(printf '%s' "$task" | jq -r '.data.status')" = "stopped" ]; then
      if [ "$(printf '%s' "$task" | jq -r '.data.exitstatus // empty')" = "OK" ]; then
        echo "VM ${vmid} (${name}) deleted"
        return 0
      fi
      echo "ERROR: deleting VM ${vmid} failed: $(printf '%s' "$task" | jq -r '.data.exitstatus')" >&2
      return 1
    fi
    sleep 5
  done
  echo "ERROR: the delete task for VM ${vmid} did not finish in 5 minutes" >&2
  return 1
}

destroy_named() {
  local name="$1" ids vmid left failed=0
  ids=$(vmids_named "$name") || return 1
  if [ -z "$ids" ]; then
    echo "No VM named ${name}; nothing to delete."
    return 0
  fi
  for vmid in $ids; do
    destroy_vmid "$vmid" "$name" || failed=1
  done
  left=$(vmids_named "$name") || return 1
  if [ "$failed" != 0 ] || [ -n "$left" ]; then
    echo "ERROR: VM(s) named ${name} are still on ${PROXMOX_NODE}: ${left:-<see errors above>}" >&2
    return 1
  fi
}

case "${1:-}" in
  destroy)
    [ $# -eq 2 ] && [ -n "$2" ] || { echo "usage: proxmox-vm.sh destroy <exact-name>" >&2; exit 2; }
    destroy_named "$2"
    ;;
  sweep)
    [ $# -eq 3 ] && [ -n "$2" ] && [ "$3" -gt 0 ] ||
      { echo "usage: proxmox-vm.sh sweep <name-prefix> <seconds>" >&2; exit 2; }
    # Running and up longer than any job that could own it. A stopped VM has no
    # age to read, and one that was cloned a second ago is stopped too.
    names=$(pve GET "${NODE}/qemu" | jq -r --arg prefix "$2" --argjson age "$3" \
      '.data[] | select((.name // "") | startswith($prefix)) | select(.status == "running" and (.uptime // 0) > $age) | .name' | sort -u)
    if [ -z "$names" ]; then
      echo "No ${2}* VM has been running longer than ${3}s."
      exit 0
    fi
    failed=0
    for name in $names; do
      echo "Leftover VM ${name}: up longer than ${3}s, deleting"
      destroy_named "$name" || failed=1
    done
    exit "$failed"
    ;;
  *)
    echo "usage: proxmox-vm.sh destroy <exact-name> | sweep <name-prefix> <seconds>" >&2
    exit 2
    ;;
esac
