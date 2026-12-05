package com.futo.notes.ui.hosted

import com.futo.notes.sync.hosted.debugSignIn
import com.futo.notes.sync.hosted.signIn
import com.futo.notes.sync.hosted.cancelWaiting
import com.futo.notes.sync.hosted.subscribe
import com.futo.notes.sync.hosted.HostedStoreBilling
import com.futo.notes.sync.hosted.HostedStoreEvents
import com.futo.notes.sync.hosted.mayOpenPortal
import com.futo.notes.sync.hosted.manageFutoAccount
import com.futo.notes.sync.hosted.manageSubscription
import com.futo.notes.sync.hosted.rereadAccount
import com.futo.notes.sync.hosted.managesInStore
import com.futo.notes.sync.hosted.deleteAccount
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.futo.notes.NotesStore
import com.futo.notes.SecureStore
import com.futo.notes.SyncManager
import com.futo.notes.puppet.PuppetVerb
import com.futo.notes.puppet.PuppetVerbRefusal
import com.futo.notes.puppet.PuppetVerbScope
import com.futo.notes.localization.LocalLocalization
import com.futo.notes.sync.hosted.HostedBanner
import com.futo.notes.sync.hosted.HostedScreen
import com.futo.notes.sync.hosted.HostedSignInRedirects
import com.futo.notes.sync.hosted.LiveHostedSetupShell
import com.futo.notes.sync.hosted.ScanPhase
import com.futo.notes.sync.hosted.completeSignIn
import com.futo.notes.sync.hosted.liveHostedSetupModel
import com.futo.notes.sync.hosted.signOut
import com.futo.notes.ui.SelfHostedSyncSections
import com.futo.notes.ui.theme.FutoRadius
import com.futo.notes.ui.theme.FutoTheme
import com.futo.notes.ui.theme.FutoType
import kotlinx.coroutines.launch
import com.futo.notes.testhook.DebugSignIn
import com.futo.notes.sync.hosted.backToAccount
import com.futo.notes.sync.hosted.beginChangeVaultPassword
import com.futo.notes.sync.hosted.cancelPairing
import com.futo.notes.sync.hosted.changeVaultPassword
import com.futo.notes.sync.hosted.chooseDoor
import com.futo.notes.sync.hosted.closeScanner
import com.futo.notes.sync.hosted.continueAfterRecoveryKey
import com.futo.notes.sync.hosted.copyRecoveryKey
import com.futo.notes.sync.hosted.createVault
import com.futo.notes.sync.hosted.newRecoveryKey
import com.futo.notes.sync.hosted.openScanner
import com.futo.notes.sync.hosted.shareRecoveryKey
import com.futo.notes.sync.hosted.showPairingCode
import com.futo.notes.sync.hosted.unlockWithPassword
import com.futo.notes.sync.hosted.unlockWithRecoveryKey

/**
 * The hosted sync surface on the Sync screen: the wizard, the account card and
 * its detours, the refused-write banner, and the "Use my own server"
 * disclosure.
 *
 * Which screen this shows comes from Rust's `currentStep` every time it loads.
 * Nothing here remembers a position, which is what makes quitting halfway
 * through setup and reopening land on the right step (ADR 0003, decision 3).
 */
@Composable
fun ColumnScope.HostedSyncSections(
    store: NotesStore,
    sync: SyncManager,
    secure: SecureStore,
    onOpenPair: () -> Unit,
    onOpenAccess: () -> Unit,
) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    val scope = rememberCoroutineScope()
    val activity = requireNotNull(LocalContext.current.findActivity()) {
        "the hosted wizard needs an Activity to launch a browser tab from"
    }
    // The shell outlives a language change — the model holds it, and re-making
    // one would leave the model wired to a shell nothing observes — so it reads
    // the current localization through a function rather than keeping one.
    val currentLocalization = rememberUpdatedState(localization)
    val shell = remember(activity) {
        LiveHostedSetupShell(activity) { currentLocalization.value }
    }
    val model = remember(store.rootPath) {
        liveHostedSetupModel(store.rootPath, secure, shell, sync, HostedStoreBilling.purchase(activity)).also {
            // A connected self-hosted session opens with its rows showing, so
            // coming back from Pair or Devices & access lands where it left.
            if (sync.connected && sync.sessionMode == SyncManager.SessionMode.SELF_HOSTED) {
                it.selfHostedOpen = true
            }
        }
    }

    // A Custom Tab has no dismissal callback, so leaving and returning to the
    // app IS the signal. Observed here rather than in the shell so the observer
    // is removed with the screen.
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner, shell) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_PAUSE -> shell.onAppPaused()
                Lifecycle.Event.ON_RESUME -> shell.onAppResumed()
                else -> Unit
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    LaunchedEffect(model) { model.load() }

    // A store purchase reached the server on start, or as Play reported it:
    // read the account again.
    val storeChanges by HostedStoreEvents.changed.collectAsState()
    LaunchedEffect(model, storeChanges) {
        if (storeChanges > 0) model.rereadAccount()
    }

    // The sign-in redirect, whenever it arrives — over this screen, or into a
    // process the phone started fresh — and only once nothing else is
    // running, so the step that completes it is never skipped as busy.
    // The completion runs in the screen's scope, not this effect's: the step
    // sets `busy`, which restarts the effect, and a restart must not cancel
    // the exchange of a redirect already taken.
    val redirect = HostedSignInRedirects.pending
    LaunchedEffect(model, redirect, model.busy) {
        if (redirect == null || model.busy) return@LaunchedEffect
        HostedSignInRedirects.take()?.let { url ->
            scope.launch {
                // Another step may have started since: put it back for the next turn.
                if (model.busy) HostedSignInRedirects.deliver(url) else model.completeSignIn(url)
            }
        }
    }

    // The section's own controls; each step's are verbs in its composable. Signing in
    // and checkout wait on a browser for minutes and the listener answers one verb at a
    // time, so those two start the wait and answer, leaving Cancel reachable.
    val settingUp = model.settingUp
    PuppetVerbScope {
        buildList {
            if (model.screen == HostedScreen.SIGN_IN && !model.signingIn) {
                add(
                    PuppetVerb("StartSignIn", controls = listOf("sync.hosted.signIn.button")) {
                        refuseWhileBusy(model.busy)
                        scope.launch { model.signIn() }
                        mapOf("started" to true)
                    },
                )
            }
            // A Custom Tab is outside anything Puppet can drive, so a debug
            // build finishes a sign-in — a re-authentication too — as a test
            // user of the hosted test stack's mock identity provider.
            if (DebugSignIn.AVAILABLE && (model.screen == HostedScreen.SIGN_IN || model.signingIn)) {
                add(
                    PuppetVerb("DebugSignIn", required = listOf("sub")) { args ->
                        val sub = args.optString("sub")
                        if (sub.isEmpty()) throw PuppetVerbRefusal(400, "sub is required")
                        model.debugSignIn { start -> DebugSignIn.redirect(start, sub) }
                        mapOf("screen" to model.screen.name)
                    },
                )
            }
            if (model.signingIn || model.checkingOut) {
                add(
                    PuppetVerb("CancelWaitingForBrowser", controls = listOf("sync.hosted.cancel")) {
                        model.cancelWaiting()
                    },
                )
            }
            if (settingUp) {
                add(
                    PuppetVerb("ToggleOwnServer", controls = listOf("sync.hosted.useMyOwnServer")) {
                        model.selfHostedOpen = !model.selfHostedOpen
                        mapOf("open" to model.selfHostedOpen)
                    },
                )
            }
        }
    }

    // The refused cycle may have ended long before this screen opened, and may
    // end again while it is open; both must reach the banner. `sync` holds the
    // newest answer because it outlives every screen.
    LaunchedEffect(model, sync.lastWriteRefusal) {
        model.writeRefusal = sync.lastWriteRefusal
    }

    model.errorMessage?.let { error ->
        Text(
            localization.localizedText(error.path, error.arguments),
            style = FutoType.small,
            color = c.danger,
        )
    }

    if (model.banner == HostedBanner.SYNC_PAUSED) SyncPausedBanner(model, scope)

    when (model.screen) {
        HostedScreen.LOADING -> Text(
            localization.localizedText("sync.hosted.loading"),
            style = FutoType.small,
            color = c.textSecondary,
        )
        HostedScreen.UNAVAILABLE -> Text(
            localization.localizedText("sync.hosted.unavailable"),
            style = FutoType.small,
            color = c.textSecondary,
        )
        HostedScreen.SIGN_IN -> {
            HostedStepHeader("sync.hosted.signIn.title", "sync.hosted.signIn.body")
            Button(
                enabled = !model.busy,
                colors = ButtonDefaults.buttonColors(
                    containerColor = c.accent,
                    contentColor = Color.White,
                ),
                shape = RoundedCornerShape(FutoRadius.md),
                onClick = { scope.launch { model.signIn() } },
            ) { Text(localization.localizedText("sync.hosted.signIn.button")) }
            Text(
                localization.localizedText(
                    "sync.hosted.signIn.serverLine",
                    mapOf("server" to model.serverUrl),
                ),
                style = FutoType.caption,
                color = c.textSecondary,
            )
            if (model.holdsVault) ForgetVaultRow(model, scope)
        }
        HostedScreen.PENDING_DELETION -> PendingDeletionStep(model, scope)
        HostedScreen.CHOOSE_REGION -> RegionStep(model, scope)
        HostedScreen.SUBSCRIBE -> SubscribeStep(model, scope)
        HostedScreen.CREATE_VAULT -> VaultPasswordStep(
            purpose = VaultPasswordPurpose.CREATE,
            minimumLength = model.minimumVaultPasswordLength,
            busy = model.busy,
            scope = scope,
        ) { vaultPassword -> model.createVault(vaultPassword) }
        // The same screen, asking for no current secret: this device holds the
        // vault key, and one paired by QR never knew the old password.
        HostedScreen.CHANGE_VAULT_PASSWORD -> VaultPasswordStep(
            purpose = VaultPasswordPurpose.CHANGE,
            minimumLength = model.minimumVaultPasswordLength,
            busy = model.busy,
            scope = scope,
            onCancel = { model.backToAccount() },
        ) { newPassword -> model.changeVaultPassword(newPassword) }
        HostedScreen.RECOVERY_KEY -> model.recoveryKey?.let { key ->
            RecoveryKeyStep(
                recoveryKey = key,
                replaced = model.recoveryKeyReplaced,
                saved = model.recoveryKeySaved,
                busy = model.busy,
                onSavedChange = { model.recoveryKeySaved = it },
                onCopy = { model.copyRecoveryKey() },
                onShare = { model.shareRecoveryKey() },
                onContinue = { model.continueAfterRecoveryKey() },
                scope = scope,
            )
        }
        HostedScreen.UNLOCK -> UnlockStep(
            door = model.unlockDoor,
            busy = model.busy,
            pairing = model.pairing,
            pairingPayload = model.pairingPayload,
            pairingExpiresAt = model.pairingExpiresAt,
            onDoor = { model.chooseDoor(it) },
            onVaultPassword = { model.unlockWithPassword(it) },
            onRecoveryKey = { model.unlockWithRecoveryKey(it) },
            onShowPairingCode = { model.showPairingCode() },
            onCancelPairing = { model.cancelPairing() },
            scope = scope,
        )
        HostedScreen.ACCOUNT -> {
            // The access list says whether this server can pair at all.
            LaunchedEffect(Unit) { sync.pairing.loadAccess() }
            HostedAccountCard(
                email = model.email,
                regionName = model.account?.region?.name,
                billing = model.billing,
                manageLine = manageLine(model, localization),
                syncStatus = sync.localizedStatus(localization),
                busy = model.busy,
                onManage = if (model.mayOpenPortal || model.managesInStore) suspend { model.manageSubscription() } else null,
                onManageAccount = { model.manageFutoAccount() },
                onChangeVaultPassword = { model.beginChangeVaultPassword() },
                onNewRecoveryKey = { model.newRecoveryKey() },
                onScanAnotherDevice = { model.openScanner() },
                pairingAvailable = sync.pairing.pairingAvailable,
                onOpenPair = onOpenPair,
                onOpenAccess = onOpenAccess,
                onDeleteAccount = { model.deleteAccount() },
                onSignOut = { model.signOut() },
            )
        }
    }

    // The scanner fills the screen rather than sitting in this scrolling form:
    // a camera preview inside a vertical scroll is neither usable nor still.
    // A dialog window is how Compose gives one composable the whole screen from
    // inside another's layout, and its dismiss request is the system Back
    // button, which must end the scan rather than leave a camera running.
    if (model.scanPhase != ScanPhase.CLOSED) {
        Dialog(
            onDismissRequest = { model.closeScanner() },
            properties = DialogProperties(
                usePlatformDefaultWidth = false,
                decorFitsSystemWindows = false,
            ),
        ) {
            ScanAnotherDeviceScreen(model) { model.closeScanner() }
        }
    }

    if (model.checkingOut) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            CircularProgressIndicator(Modifier.size(18.dp), color = c.accent, strokeWidth = 2.dp)
            Spacer(Modifier.width(12.dp))
            Text(
                localization.localizedText("sync.hosted.subscribe.waiting"),
                style = FutoType.caption,
                color = c.textSecondary,
            )
        }
        TextButton(onClick = { model.cancelWaiting() }) {
            Text(localization.localizedText("sync.hosted.cancel"), color = c.textSecondary)
        }
    }

    // Self-hosting is unchanged and stays available. The disclosed panel is
    // literally the rows a flag-off build renders, not a copy of them (parent
    // spec user story 34). The offer goes away once hosted sync is set up.
    // "Use my own server" belongs to someone who has not set hosted sync up
    // (`settingUp`): the account card hides it, and so do the two detours off it —
    // changing the vault password, and the replacement recovery key.
    if (settingUp) {
        Surface(
            color = c.surface,
            shape = RoundedCornerShape(FutoRadius.md),
            border = BorderStroke(1.dp, c.border),
            modifier = Modifier.fillMaxWidth().clickable {
                model.selfHostedOpen = !model.selfHostedOpen
            },
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
            ) {
                Icon(
                    if (model.selfHostedOpen) Icons.Filled.ExpandLess else Icons.Filled.ExpandMore,
                    contentDescription = null,
                    tint = c.textSecondary,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(12.dp))
                Text(
                    localization.localizedText("sync.hosted.useMyOwnServer"),
                    style = FutoType.body,
                    color = c.textPrimary,
                )
            }
        }
        if (model.selfHostedOpen) {
            SelfHostedSyncSections(store, sync, onOpenPair, onOpenAccess)
        }
    }
}

/**
 * The Activity behind a Compose `LocalContext`, which may be a ContextWrapper
 * chain rather than the Activity itself.
 */
internal tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/** The title and explanation every wizard step opens with. */
@Composable
fun ColumnScope.HostedStepHeader(title: String, explanation: String) {
    val c = FutoTheme.colors
    val localization = LocalLocalization.current
    Text(localization.localizedText(title), style = FutoType.title, color = c.textPrimary)
    Text(
        localization.localizedText(explanation),
        style = FutoType.small,
        color = c.textSecondary,
    )
}

/** A hosted-sync verb refused while the model is working, as its disabled control is. */
internal fun refuseWhileBusy(busy: Boolean) {
    if (busy) throw PuppetVerbRefusal(409, "hosted sync is busy")
}
