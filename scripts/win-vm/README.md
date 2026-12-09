# Windows / WebView2 verification harness

A sudo-free Windows 11 VM for verifying **Windows-only behavior on real WebView2**
that the Linux/WebKit/Chromium test suites cannot exercise: native drag-and-drop
into folders (wry's `dragDropEnabled` swallows HTML5 DnD on WebView2), the NSIS
installer, clean-machine launch (VC++/WebView2 runtime), and any `#[cfg(windows)]`
path. Playwright/`agent-browser` run in WebKit/Chromium — **not** WebView2 — so a
green E2E does not prove Windows behavior. First used to verify the v1.5.1
drag-drop-into-folders fix (and it surfaced the missing-VC++-runtime bug).

The procedure is also written up in the `/verify` skill ("Windows (WebView2 — qemu VM)").

## Files (this dir = the tooling, version-controlled)

| File | What |
|---|---|
| `launch-vm.sh` | Boots the VM with raw qemu (UEFI + TPM + the drive layout). |
| `vmctl.py` | QMP driver: `shot` (PNG), `key`/`type`, `move`/`click`/`drag`. |
| `record_drag.py` | Records a drag as PNG frames (one QMP connection) for ffmpeg. |
| `unattended/` | The answer file and its first-logon OpenSSH setup, built into `unattended.iso` (F:). |

## Data dir (NOT in the repo)

Heavy artifacts live in `$WIN_VM_DIR` (default `~/Developer/win-vm`), kept out of git:
`Win11.iso`, `virtio-win.iso`, `windows-11-English-United-States/unattended.iso`, an optional
`app.iso`, and the generated `run/` (qcow2 disk, swtpm state, QMP socket, screenshots, frames).
Override with `WIN_VM_DIR=/path` (and `QMP_SOCK` / `OVMF_CODE` / `OVMF_VARS_SRC` as needed).

Host packages: qemu, OVMF, swtpm and xorriso (Fedora: `qemu-kvm edk2-ovmf swtpm xorriso`;
Arch: `qemu-desktop edk2-ovmf swtpm libisoburn`). `launch-vm.sh` finds either distro's OVMF.

## Tooling decisions (why it's built this way)

- **Raw qemu, not libvirt/virt-install/gnome-boxes.** `/dev/kvm` is world-writable
  and `swtpm`/OVMF are user-runnable, so the whole thing needs **no sudo**. QMP gives
  fully scriptable screenshot + keyboard + mouse/**drag** control — exactly what an
  automated GUI drag test needs. libvirt/gnome-boxes would need a package install
  (sudo) and don't expose scripted input as cleanly.
- **SATA system disk (not virtio).** Lets the unattended install proceed without
  depending on virtio storage-driver injection succeeding mid-install. `virtio-win.iso`
  is still attached (E:) for completeness but isn't on the critical path.
- **Drive order D:/E:/F:/G:** what `unattended/autounattend.xml` (modeled on quickemu's)
  expects: D=Win11 ISO, E=virtio, F=unattended ISO, G=`app.iso` with an installer, when
  present. The install auto-logs-in as **`Quickemu`/`quickemu`**.
- **Driven over ssh.** The first logon installs an OpenSSH server keyed to
  `unattended/authorized_keys`, and `launch-vm.sh` forwards `localhost:2222` to it, so
  copying a build in and running commands is `scp`/`ssh`, not typing over QMP. QMP stays
  for screenshots and real pointer input.
- **Win11 ISO fetched via a real browser.** Microsoft IP-blocks scripted ISO
  downloads (quickget's API hit gets refused), but serves the ISO fine to a real
  browser — `agent-browser` drives the download page and extracts the CDN link.
- **Video = QMP screendump frames → ffmpeg.** QMP has no native screen capture, so
  `record_drag.py` grabs a frame per mouse step over a single connection (avoids QMP
  contention from a parallel grabber) and ffmpeg stitches them.
- **Two app builds.** For the installer and clean-machine launch, the signed NSIS `.exe`
  CI builds only in release and prerelease tag pipelines (`windows:sign` in `ci/windows.yml`). For anything else, a
  debug build cross-compiled on the Linux host with `cargo xwin`. tauri-build's static
  VC runtime (`staticVCRuntime`, on by default) links the VC runtime into it and leaves the
  UCRT, part of Windows, dynamic, so a clean guest runs it without vc_redist.

## Quick start

```bash
export WIN_VM_DIR=~/Developer/win-vm        # data dir (default; override if you like)

# Once: the answer-file ISO, carrying the public keys that may ssh in.
cp -r scripts/win-vm/unattended "$WIN_VM_DIR/"
cat ~/.ssh/id_ed25519.pub > "$WIN_VM_DIR/unattended/authorized_keys"
mkdir -p "$WIN_VM_DIR/windows-11-English-United-States"
xorriso -as mkisofs -quiet -J -r -V UNATTEND -o "$WIN_VM_DIR/windows-11-English-United-States/unattended.iso" "$WIN_VM_DIR/unattended/"

# Boot (background). First boot only: tap Enter 2-3x in the first ~10s for "press any key
# to boot from CD"; the install then runs unattended (~10 min) and logs in.
scripts/win-vm/launch-vm.sh > "$WIN_VM_DIR/run/qemu.log" 2>&1 &
python3 scripts/win-vm/vmctl.py key ret
ssh -p 2222 Quickemu@localhost hostname     # remote shell is PowerShell

# A debug build: it embeds dist/, so build the web app first.
pnpm run build
cargo xwin build -p futo-notes-tauri --target x86_64-pc-windows-msvc
ssh -p 2222 Quickemu@localhost 'mkdir -Force C:\futo'
scp -P 2222 target/x86_64-pc-windows-msvc/debug/futo-notes-tauri.exe Quickemu@localhost:/C:/futo/
# A GUI app started over ssh runs in session 0, where nothing is shown: start it in the
# logged-in session through an interactive scheduled task instead.
ssh -p 2222 Quickemu@localhost 'schtasks /create /tn futo /tr C:\futo\futo-notes-tauri.exe /sc once /st 00:00 /it /f; schtasks /run /tn futo'

# Or a tag's signed installer (windows:sign artifact), staged as G: (restart the VM):
cp "FUTO Notes_<ver>_x64-setup.exe" "$WIN_VM_DIR/appiso/futo-setup.exe"
xorriso -as mkisofs -quiet -J -r -V FUTOAPP -o "$WIN_VM_DIR/app.iso" "$WIN_VM_DIR/appiso/"
ssh -p 2222 Quickemu@localhost 'G:\futo-setup.exe /S'   # silent NSIS install

# Drive (always screenshot first and read pixel coords off it).
# Watch: vlc vnc://localhost:5910 (VNC listens on localhost only; tunnel with ssh -L 5910:localhost:5910).
python3 scripts/win-vm/vmctl.py shot "$WIN_VM_DIR/run/shots/01.png"
python3 scripts/win-vm/vmctl.py drag 70 308 70 208            # note row -> folder row

# Record the drag to mp4:
python3 scripts/win-vm/record_drag.py 70 308 70 208
ffmpeg -y -framerate 10 -pattern_type glob -i "$WIN_VM_DIR/run/frames/*.png" \
  -vf "scale=1280:-2,format=yuv420p" "$WIN_VM_DIR/run/verify-drag.mp4"
```

## Developing inside the guest

For `just tauri-dev` and `just puppet` on Windows itself (real WebView2 input, the
`#[cfg(windows)]` branches and their tests), make the guest a developer machine. Boot it with
`WIN_VM_CPUS=16 WIN_VM_MEMORY_MB=32768`: the first debug build compiles ~625 crates.

```powershell
# In the guest (ssh -p 2222 Quickemu@localhost):
$a = '-e --silent --accept-package-agreements --accept-source-agreements --disable-interactivity'
'Git.Git','Casey.Just','Rustlang.Rustup' | % { iex "winget install --id $_ $a" }
iex "winget install --id Microsoft.VisualStudio.2022.BuildTools $a --override '--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended'"
# Node: the .nvmrc version's zip, unpacked to C:\tools and put on the user PATH; pnpm via Corepack.
git -c core.autocrlf=false clone <repo> C:\src\futo-notes; cd C:\src\futo-notes
pnpm install --frozen-lockfile; cargo install tauri-cli --version 2.11.4 --locked
```

Clone with `core.autocrlf=false`: Git for Windows defaults to `true`, the repo has no eol
rule, and `just` runs recipes with Git's `sh`, which fails on CRLF scripts. Start
`just tauri-dev` in the logged-in session: a `.cmd` doing
`cd /d C:\src\futo-notes && just tauri-dev > C:\src\tauri-dev.log 2>&1`, run through the
interactive scheduled task above. Then `just puppet …` runs over ssh from `C:\src\futo-notes`;
the app's vault is `%USERPROFILE%\Documents\fake-notes`. The ssh shell is Windows PowerShell,
which strips the quotes inside an argument it hands a program: write JSON there as
`'{\"x\":10,\"y\":20}'`, or run `just puppet` from Git's bash, where it goes as written.

## Gotchas / findings

- Do **not** press keys at the CD-boot prompt after the first boot: let it fall through
  to the installed disk. (The 25H2 setup once needed a click past "Select keyboard
  settings"; the answer file's WinPE language settings skip that screen.)
- A **clean Win11 lacks the MSVC runtime** — without the bundled vc_redist the app dies
  on launch with `MSVCP140_1.dll not found` (fix on branch `fix/windows-vcredist`).
  Win11 25H2 *does* ship the WebView2 runtime, so the editor renders.
- Do not add `+crt-static` to this build: `cargo xwin` then passes
  `-nodefaultlib:ucrt` while tauri-build passes `/NODEFAULTLIB:libucrt.lib`, so no UCRT
  links and `lld-link` fails with undefined `wcslen`, `strlen`, `roundf` and the like.
- `scp` into the guest takes `/C:/path`: a plain `C:/path` reported nothing and the file
  was not there.
- QEMU left-modifier qcodes are `shift`/`ctrl`/`alt` (not `shift_l`/`alt_l`); the
  Windows key is `meta_l`.
