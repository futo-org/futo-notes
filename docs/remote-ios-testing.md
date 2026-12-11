# Native iOS previews and checks from Linux

## Live simulator window

On the Mac, set up Xcode, an iOS simulator runtime, the repo dependencies, and SSH.
Use its Tailscale hostname or any SSH hostname reachable from Linux. On Linux,
the window uses Python with PySide6 Qt WebEngine. The Mac runs
`serve-sim` from the workspace lockfile.

```bash
FUTO_IOS_REMOTE_HOST=my-macbook just ios-preview
```

`--host` also works. Set `FUTO_IOS_REMOTE_USER` or `FUTO_IOS_REMOTE_REPO` when
your Mac username or checkout path differs from the defaults in `just ios-remote --help`.
Preview startup requires an explicit host. Use `--headless` for a loopback stream URL
without opening a Qt window.

Once the app answers, the preview prints a `just puppet look` command with
`FUTO_PUPPET_TARGET=ios` and `FUTO_PUPPET_SESSION`. Use those values with the normal
Puppet commands from the same Linux checkout. Requests execute on the Mac's claimed
simulator. `just puppet screenshot` returns a PNG path on Linux.

The preview holds the Mac worktree lock and simulator claim. Close the window or
press Ctrl+C in its terminal to close the tunnel, shut down the simulator, and
release the claim. To preview newer source, stop the session and start the command
again. The remote checkout and build caches are reused. On Xcode 27, if Puppet
can read the screen but physical taps fail, see [the DeviceHub note](../.claude/skills/verify/references/ios.md#known-gotchas).

## Native checks

Use `just ios-remote` to run current source on a Mac without manually creating a checkout,
copying changed files, or constructing Xcode filters:

```bash
just ios-remote lint-swift
just ios-remote test-ios-native ThemeModeTests
just ios-remote test-ios-native-ui AppLaunchTests/testShellRendersWithoutWaitingForVaultBootstrap
just ios-remote test-ios-native-full
```

`just ios-remote --help` lists supported recipes, host/user/repository defaults and overrides.
The Mac needs noninteractive SSH and the checkout's pinned Node and pnpm (a Homebrew pnpm of
another version rewrites `pnpm-lock.yaml`: see CONTRIBUTING.md); the runner adds its fnm or nvm,
Homebrew, Cargo and user-bin paths, and checks prerequisites before copying source.
Use `tailscale status` and `ssh user@host true` for connectivity; portable checks stay on
[the Linux runner](remote-testing.md).

## Source and device isolation

Each local host/checkout gets one dedicated managed Mac worktree, created by
`just wt new <name> --no-target --share-slot`, with its own cold Cargo cache. Its name is derived
from the local checkout, so it may share a port slot with another Mac worktree (`just orient` there says so).
Its path, local HEAD and immutable snapshot SHA-256 are printed. Unpublished commits travel
in a Git bundle. Tracked and untracked source files are captured; ignored outputs, caches
and local credentials are excluded. Edits after capture are for the next invocation.

A worktree-specific OS lock is held before source application and through builds, tests,
diagnostic collection and simulator release. A concurrent invocation exits 75 before
changing the source. Git metadata is updated with a mixed reset; source changes are applied
from an allowlisted archive, preserving generated caches and unrelated untracked files.
Only source files copied by earlier runs or present in the registered Git tree can be pruned.
Do not edit this managed checkout by hand; edit the Linux source and invoke the command again.

Tests claim a pooled simulator for that remote worktree and release the claim after the real
process exits. The local `SIM`, production paths and credentials are never forwarded.
`FUTO_IOS_FFI_PROFILE`, `FUTO_IOS_TEST_DIAGNOSTICS`, `IOS_TEXT_INPUT`, `IOS_STORY_FILTER`, and
`IOS_STORY_NO_RESTART` are forwarded literally. Cargo uses the remote worktree's own cache.
A green footer names the executed recipe and snapshot; a failed command keeps its exit code.

## Storage preflight

Native Rust builds inspect the actual target volume before compiling, using its closest
existing ancestor in a fresh worktree. Locally the default minimum is 20 GiB for a cold build
(no simulator library for the profile yet) and 2 GiB otherwise. `just ios-remote` applies 2 GiB
unless a positive `FUTO_IOS_MIN_FREE_GIB` is set for the planned workload; a cold remote
worktree can need 20. The same preflight runs before creating the remote worktree.

A low-space error names the checked volume and target and points to `just wt gc --sizes`
for a dry-run inventory. Choose cleanup only after inspecting it. Shared Cargo caches,
production vaults and unrelated worktrees are never deleted by this command; expensive
cleanup still needs the approval required by the operating manual.
