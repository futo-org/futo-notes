# Drop the vault passphrase: save, unlock and the start-after-unlock gap

Part of the design in [`../drop-vault-passphrase.md`](../drop-vault-passphrase.md). The
product-owner amendments there override this part where they disagree.

## 5. Hard-to-skip recovery key save

### Flow (identical on all three platforms)

1. **Create vault screen** (`SetupStep::CreateVault`): title, one paragraph, one button
   "Create vault". No fields. Press → `create_vault()` → read the step.
2. **Key screen** (`SetupStep::SaveRecoveryKey`, phase "show"): the shell calls
   `recovery_key_to_save()` and shows `recovery_key` large and monospaced, Copy, and Save file
   (desktop) / Share (iOS, Android); the warning that FUTO cannot recover the vault without it; the
   "replaced" line when `replaces_old`. One button, **Continue**, always enabled. No skip, no
   close, no back to the account card.
3. **Confirm screen** (phase "confirm"): "Type group {group} of your recovery key", a single
   4-character field (auto-uppercase, no autocorrect, no autofill), **Confirm** and **Show the key
   again**. The key is not visible on this screen. Confirm →
   `confirm_recovery_key_saved(typed)`; on `RecoveryKeyConfirmMismatch` stay with the error line;
   on success read the step → `Ready` → the existing connect-on-ready starts the first sync.

The show/confirm phase is the only shell-held state, and it is pure view state: losing it lands
back on phase "show", which is correct. Everything else — whether a key is unsaved, which key,
which group, whether it replaced an older one, whether the typed group is right — is Rust.

Why type-back of one group: a checkbox (today's mechanism, ADR 0003 decision 6, "No type-back")
is clicked blindly; typing four characters that are no longer on screen needs the key to have been
written down or copied somewhere. One group, not the whole key, keeps it to a few seconds. The
group is chosen at random when the key is issued and stored with it, so a restart asks for the same
group. This reverses ADR 0003 decision 6's "No type-back", because the recovery key is now the only
server-side door.

### Where "confirmed" lives

There is no "confirmed" flag. The **presence** of the pending record in the device's OS secret
store means "not yet confirmed"; confirming deletes it. `current_step` returns `SaveRecoveryKey`
while it exists and still opens the vault's current material.

- **Killed before confirming:** the record survives in the secret store. At the next launch each
  shell asks `has_unsaved_recovery_key()` (local, no network) right after its existing hosted
  restore and, when true, opens the hosted sync screen, whose step read lands on
  `SaveRecoveryKey`. Hooks: desktop `resumeHostedSessionOnBoot`
  (`src/features/sync/hostedSession.ts:52`), iOS after `sync.restoreSession`
  (`apps/ios/Sources/App/FutoNotesApp.swift:132`, presenting via `navigation.isPresenting(.sync)`,
  `apps/ios/Sources/App/AppSheets.swift:26`), Android after `sync.restoreSession`
  (`apps/android/app/src/main/java/com/futo/notes/MainActivityVault.kt:69`, navigating to
  `Screen.Sync`, `MainActivityShell.kt:122`). Cold-start sync itself is not held back: `has_saved_vault`
  is true once the key is kept, and syncing does not depend on the key being saved.
- **Sign-out cannot strand it by accident:** sign-out lives on the account card, which is not shown
  while the step is `SaveRecoveryKey`. `forget_everything` deletes the record with the rest.
- **Another device issues a newer key meanwhile:** this device's record no longer opens the
  material, `current_step` drops it, and the step is `Ready`. Accepted: the person just replaced
  it on purpose elsewhere.

### Does the client keep the recovery key after confirmation? No.

While unconfirmed, the key sits in the same OS secret store as the vault key. That adds nothing an
attacker with that store does not already have: the vault key opens every note directly, which is
strictly more than the recovery key gives.

After confirmation the record is deleted and nothing can show the key again. Keeping it would let
the account card re-display it, and the reasons not to:

- A recovery key exists to be held **off** the device. Re-display on demand invites people to rely
  on the device and never write it down, which defeats its only purpose (every device lost).
- Anyone with a minute at an unlocked, unattended device could silently copy a credential that
  works from anywhere against the server, and the owner would never know. "New recovery key"
  makes that same minute visible: the old key stops working, so the owner notices.
- Stored, it would outlive the vault key in failure modes (a store wiped of one entry but not the
  other) and would need its own lifecycle rules. Not keeping it needs none.

So the account card offers **New recovery key** (issue a replacement, then steps 2–3), never "Show
recovery key".

---

## 6. Unlock screen

Two doors on one screen, in this order: **Scan from another device** (the default selection) and
**Recovery key**. Selecting Scan does not mint a code until the person presses its button, as the
desktop scan door already does. `sync.hosted.unlock.doors.vaultPassword`, the password field and
its submit branch go on every platform.

When the step is `Unlock { has_recovery_key: false }`: the Recovery key door is not offered; under
the Scan door show `sync.hosted.unlock.noRecoveryKey`:

> This vault was set up by an earlier test version and has no recovery key. Open it here by
> scanning from a device that already has your notes.

Camera fallbacks (iOS `ScanAnotherDeviceView.swift:136-138`, Android
`ScanAnotherDeviceScreen.kt:327-340`, both rendering `sync.hosted.pairing.scan.fallback`, en.json
`:865`). These appear on the **unlocked** device that cannot scan. New text:

> You can set the other device up without a camera: on that device choose “Recovery key” and type
> it. If you don't have it, choose “New recovery key” on this device first.

Behavior: unchanged apart from the text — the refused / restricted / no-camera states keep their
own titles and bodies (`sync.hosted.pairing.scan.noCamera.*`, `.permissionDenied.*`,
`.android.rationale.*`) and Open Settings. The no-camera desktop case (desktop is unlocked, the new
device is a phone or another desktop) is the same answer: the phone or desktop being set up uses
the recovery key, and the desktop can issue a new one from its account card.

Other wording that changes (en.json; every other catalog translated in the same change):

- `sync.hosted.recoveryKey.body` (`:776`): "This key is the only way back into your notes if you
  lose every device."
- `sync.hosted.recoveryKey.shownOnce` (`:778`): "Once you confirm it, you will not be shown this key
  again."
- `sync.hosted.signIn.forgetVault.confirmationBody` (`:724`): replace "unlock with the vault
  password, the recovery key or another device" with "unlock with the recovery key or another
  device".
- New `sync.hosted.createVault.title` "Create your vault", `.body` "Your notes are encrypted on
  this device before they leave it. Next you get a recovery key: with it, and only with it, you can
  open your notes on a new device when no other device is at hand.", `.button` "Create vault".
- New `sync.hosted.recoveryKey.confirm.title` "Check your recovery key",
  `.body` "Type group {group} of 7 from the recovery key you saved.", `.label` "Group {group}",
  `.button` "Confirm", `.back` "Show the key again".
- New `sync.hosted.errors.recoveryKeyConfirmMismatch`: "That doesn't match your recovery key. Check
  what you saved, or show the key again."
- New `sync.hosted.unlock.noRecoveryKey` (text above).

---

## 8. The "sync does not start after unlock" gap: not real today

The claim lives only in stale spec copy: `docs/spec/sync/hosted-sync/unlock-doors-and-qr-pairing.md:36-39`
(iOS) and `:72-75` (Android), pointing at "the gap under 'Reaching a set-up, unlocked vault starts
syncing'", a heading that no longer contains a gap. Both shells connect on every door:

- **iOS.** `HostedSetupModel.readStep` maps `.ready` to `.account` (`HostedSetupModel.swift:300`)
  and then calls `startConnect(setup)` (`:307-310`), which fires once per reached session
  (`connectStarted`, `:318-325`) and runs `connectEffect` = `sync.connectHosted(notesRoot:setup:)`
  (`LiveHostedSetupShell.swift:97-99`) → `setup.connectSync(sync:)` and `afterConnect` → `syncNow()`
  + `startLive()` (`SyncManager+Connect.swift:83-118`, `:55-70`). Recovery key:
  `unlockWithRecoveryKey` → `readStep` (`HostedSetupModel+VaultSecrets.swift:68-73`). Pairing:
  received → `readStep` (`HostedSetupModel+Pairing.swift:20-30`). Create: `continueAfterRecoveryKey`
  → `readStep` (`+VaultSecrets.swift:54-59`).
- **Android.** `readStep` maps `Ready` to `ACCOUNT` and calls `startConnect` (`HostedSetupModel.kt:374`,
  `:381-384`, `:394-401`); `connectEffect = { setup -> sync.connectHosted(notesRoot, setup) }`
  (`LiveHostedSetupShell.kt:98`) → `connectSync` (`SyncManagerConnect.kt:147`) → `afterConnect`
  → `syncNow()` + `startLive` (`:91-104`). Recovery key → `readStep` (`HostedSetupVault.kt:76`);
  pairing → `pairing = RECEIVED; readStep(setup)` (`HostedSetupPairing.kt:32-33`); create →
  `continueAfterRecoveryKey` (`HostedSetupVault.kt:64`). Added by commit `e6f7d313b`, guarded by
  `HostedSetupConnectTest.kt:40` and `:65`.

What to change: **no code for the gap itself.** The new flow keeps it closed by construction, because
every door — create (after confirm), recovery key, pairing — ends in a step read that lands on `Ready`,
and only `Ready` connects. Two things to do:

1. Each shell's new `confirmRecoveryKeySaved` must end with `readStep` (replacing
   `continueAfterRecoveryKey`'s), so the create door still connects. Android's
   `HostedSetupConnectTest` "creating a vault starts the sync only once the key is saved" (`:65`)
   becomes "…only once the recovery key is confirmed"; add the same assertion on iOS's stand-in if
   I adds a model test.
2. S deletes the stale sentences in `unlock-doors-and-qr-pairing.md:36-39` and `:72-75`. Optional
   copy cleanup: the iOS/Android-only `sync.hosted.pairing.ios.received.body` /
   `.android.received.body` ("Your vault is unlocked here.") exist only because of that claim; the
   shared `sync.hosted.pairing.received.body` is now accurate on all three. Left to S; not required.

---

