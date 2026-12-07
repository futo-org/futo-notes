package com.futo.notes.sync.hosted

import android.content.ActivityNotFoundException
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.futo.notes.BuildConfig
import com.futo.notes.localization.LocalizedMessage
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import uniffi.futo_notes_ffi.Account
import uniffi.futo_notes_ffi.BillingRails
import uniffi.futo_notes_ffi.BillingSource
import uniffi.futo_notes_ffi.BillingStatus
import uniffi.futo_notes_ffi.EntitlementOutcome
import uniffi.futo_notes_ffi.HostedException
import uniffi.futo_notes_ffi.HostedPortalSurface
import uniffi.futo_notes_ffi.HostedPurchaseSurface
import uniffi.futo_notes_ffi.HostedSetupClientInterface
import uniffi.futo_notes_ffi.PairingOutcome
import uniffi.futo_notes_ffi.Region
import uniffi.futo_notes_ffi.SetupStep
import uniffi.futo_notes_ffi.SignInFlow
import uniffi.futo_notes_ffi.WriteRefusal
import uniffi.futo_notes_ffi.hostedPortalSurface
import uniffi.futo_notes_ffi.hostedPurchaseSurface
import uniffi.futo_notes_ffi.hostedRedirectUri
import uniffi.futo_notes_ffi.hostedReturnUri
import uniffi.futo_notes_ffi.probeSignInFlow

/**
 * Everything the hosted sync screen renders from, and everything it can do.
 *
 * A direct counterpart of the desktop's `createHostedSyncSettings.svelte.ts`
 * and iOS's `HostedSetupModel.swift`, down to the order of the steps, because
 * the three shells render one state machine and should not have three shapes
 * for it.
 *
 * Every dependency is a parameter so a JVM unit test drives the whole wizard
 * against a stand-in with no Rust — and no native library — behind it.
 */
class HostedSetupModel(
    /**
     * The state machine this wizard renders. Deferred to the first step so a
     * secret store that refuses becomes an on-screen sentence like any other
     * failure, rather than a screen that cannot be built.
     */
    private val makeSetup: () -> HostedSetupClientInterface,
    internal val shell: HostedSetupShell,
    /**
     * Signing out needs a handle on this vault to demote what is on disk,
     * exactly as disconnect does. Building that handle is shell work — the
     * engine is handed one, it does not make one.
     */
    internal val signOutEffect: suspend (HostedSetupClientInterface) -> Unit,
    /**
     * "Forget this vault", through the same manager as signing out and for the
     * same reason: Rust demotes this vault, and the manager must stop
     * believing it holds a session.
     */
    internal val forgetEffect: suspend (HostedSetupClientInterface) -> Unit,
    /**
     * Started the moment this wizard reaches `READY`: the vault is unlocked, so
     * a sync can run. Every door ends here — a created vault once its recovery
     * key is saved, a recovery key, or a paired device — because all three end
     * with the same two secrets in the same place.
     *
     * Run outside the step, because it is a whole sync cycle and the account
     * card must not wait behind one. Fired once per reached session (see
     * `connectStarted`), and idempotent beyond that anyway: Rust rebuilds the
     * same session from the same facts.
     */
    private val connectEffect: suspend (HostedSetupClientInterface) -> Unit,
    /**
     * Stops the running sync without demoting anything: a pending deletion
     * refuses every sync request until it is restored, so retrying is noise.
     */
    private val suspendEffect: () -> Unit = {},
    /**
     * Ends the session the app still runs once Rust says this device is signed
     * out — revoked from another device, or its account deleted there. Left
     * running, the manager still counts itself connected to it, so the next
     * `READY` skipped its connect: a phone signed out elsewhere and signed back
     * in to the same account sat on "Not connected" until it was relaunched.
     */
    private val sessionEndedEffect: () -> Unit = {},
    /**
     * Play's purchase, restore and subscription screen: the `play` flavor's
     * [HostedStoreBilling.purchase], null on `direct` and in tests that buy
     * nothing.
     */
    internal val storePurchase: HostedStorePurchase? = null,
    /**
     * Rust's purchase rule. A parameter only because a JVM test has no native
     * library; the build's own distribution is [HostedSyncBuild.distribution].
     */
    internal val purchaseSurfaceOf: (BillingRails) -> HostedPurchaseSurface = { rails ->
        hostedPurchaseSurface(HostedSyncBuild.distribution, rails)
    },
    /**
     * Rust's portal rule: how Manage subscription may reach the web portal.
     * Its own rule, never read from the checkout flag; a parameter for the
     * same reason as [purchaseSurfaceOf].
     */
    internal val portalSurface: () -> HostedPortalSurface = {
        hostedPortalSurface(HostedSyncBuild.distribution)
    },
    /**
     * Where the connect and the account re-read run. The screen's own scope in
     * the app; a test hands it one it can drain.
     */
    internal val effectScope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate),
    /**
     * Reads the server's capability document. A parameter only because it is
     * the one thing [load] does that talks to the network before there is a
     * state machine to talk through.
     */
    private val probe: suspend (String) -> SignInFlow = { probeSignInFlow(it) },
    /**
     * Reads what the camera returned. A parameter because a JVM test has
     * neither a camera nor a native library, so the string has to be
     * injectable — everything downstream of it is the same code either way
     * (ADR 0003, decision 12). The live one is Rust's `complete_pairing`,
     * which parses and nothing else.
     */
    internal val parseScanned: (HostedSetupClientInterface, String) -> ScannedPairing =
        { setup, code -> RustScannedPairing(setup.completePairing(code), setup) },
    /**
     * The redirect this build signs in through, from the engine's rule. A
     * parameter because a JVM test has no native library to ask.
     */
    internal val redirectUri: () -> String = { hostedRedirectUri(BuildConfig.HOSTED_DEV_REDIRECT) },
    /**
     * Where an account page hands the browser back (`hostedReturnUri`), which
     * pops its tab and completes nothing. A parameter for the same reason.
     */
    internal val returnUri: () -> String = { hostedReturnUri(BuildConfig.HOSTED_DEV_REDIRECT) },
    internal val log: (String) -> Unit = { android.util.Log.e("FutoHosted", it) },
) {
    var screen by mutableStateOf(HostedScreen.LOADING)
        internal set
    var busy by mutableStateOf(false)
        private set
    /** A browser tab is open on a sign-in; its redirect finishes it. */
    var signingIn by mutableStateOf(false)
        internal set

    /** The web checkout is open and `awaitEntitled` is waiting on it. */
    var checkingOut by mutableStateOf(false)
        internal set
    var errorMessage by mutableStateOf<LocalizedMessage?>(null)
        internal set

    /** Where sign-in will happen, so a debug override is never invisible. */
    var serverUrl by mutableStateOf("")
        private set
    var email by mutableStateOf("")
        private set
    var billing by mutableStateOf<BillingStatus?>(null)
        internal set

    /**
     * The subscription as Play sells it, once its product loaded: the store
     * button stands only beside its price.
     */
    var storeOffer by mutableStateOf<HostedStoreOffer?>(null)
        internal set

    /** The account as `GET /api/account` last read it: its region, a scheduled deletion. */
    var account by mutableStateOf<Account?>(null)
        internal set

    /** The regions this deployment offers, read when the region step opens. */
    var regions by mutableStateOf<List<Region>>(emptyList())
        internal set

    /** When a scheduled deletion becomes final (RFC 3339). */
    var purgeAt by mutableStateOf<String?>(null)
        private set

    /**
     * On the sign-in screen: this device still holds part of a hosted vault (a
     * revoked one keeps its key), so "Forget this vault" is offered.
     */
    var holdsVault by mutableStateOf(false)
        private set

    /**
     * Non-null only while the save screen is up: Rust's `recoveryKeyToSave`,
     * read each time the step lands there. Rust keeps the key in the secret
     * store until [confirmRecoveryKeySaved], and forgets it then, so this is a
     * view of Rust's record and never the only copy.
     */
    var recoveryKey by mutableStateOf<String?>(null)
        internal set

    /** True when the key on that screen replaced one a person already had. */
    var recoveryKeyReplaced by mutableStateOf(false)
        internal set

    /**
     * The "I saved my recovery key" box, which alone enables Continue. View
     * state: losing it only unticks the box.
     */
    var recoveryKeySaved by mutableStateOf(false)

    /**
     * False when the vault has no recovery-key wrapping (one set up by an
     * earlier test version with a password only): the unlock screen then
     * offers only the scan door.
     */
    var hasRecoveryKey by mutableStateOf(true)
        internal set

    /**
     * The show side of pairing: this device is the new one, drawing a code for
     * an unlocked device to read.
     */
    var pairing by mutableStateOf(PairingState.IDLE)
        internal set

    /**
     * The payload to draw, straight from Rust. Non-null only while a live code
     * is on screen.
     */
    var pairingPayload by mutableStateOf<String?>(null)
        internal set

    /** RFC 3339, the relay's own deadline — what the countdown describes. */
    var pairingExpiresAt by mutableStateOf<String?>(null)
        internal set

    /** The scan side: this device is the unlocked one, reading someone else's code. */
    var scanPhase by mutableStateOf(ScanPhase.CLOSED)
        internal set

    /**
     * The parsed code waiting on a confirmation. Holding one is what makes Send
     * possible at all; nothing else in this shell can produce one.
     */
    var scannedPairing by mutableStateOf<ScannedPairing?>(null)
        internal set

    /**
     * Which door the unlock screen is showing. Set through [chooseDoor] rather
     * than written directly, because leaving the scan door has to stop a live
     * pairing wait — which only this object can do.
     */
    var unlockDoor by mutableStateOf(UnlockDoor.SCAN)
        internal set

    var selfHostedOpen by mutableStateOf(false)

    internal var setup: HostedSetupClientInterface? = null

    /**
     * Whether the LAST completed cycle's writes were refused, and which way.
     *
     * Rust decides it (`futo_notes_sync::WriteRefusal`, projected onto
     * `SyncSummary.writeRefusal`); [com.futo.notes.SyncManager] holds the newest
     * answer because it outlives this screen, and `HostedSyncSections` hands it
     * over. Never a latch: every completed cycle writes its own answer here,
     * null included.
     */
    var writeRefusal by mutableStateOf<WriteRefusal?>(null)

    /**
     * Whether the connect for the session this wizard is looking at has been
     * started. Reset when it observes a signed-out device, so signing back in
     * starts the next session's sync.
     */
    private var connectStarted = false

    /**
     * A delete that answered `ReauthenticationRequired` and is waiting for the
     * sign-in it asked for; the delete runs again once that completes.
     */
    internal var deleteAfterSignIn = false

    /**
     * "Sync paused, subscribe" once a write has been refused for want of a
     * subscription, and nothing before that.
     *
     * [writeRefusal] is the last cycle's own answer — the 402 the server
     * actually returned — which arrives the moment the refused cycle ends. It is
     * the only input on purpose: a lapsed account with a vault unlocks and reads
     * first, and is told about the subscription when it actually tries to write
     * (ADR 0014, decision 3). It is not a latch either: the next cycle replaces
     * it, so subscribing clears the banner on its own.
     *
     * Nothing shows before the wizard has finished — which is also what keeps
     * one account's refusal off the sign-in screen of the next.
     *
     * The twin of `hostedBanner.ts` and iOS `HostedSetupModel.banner`
     * (`hosted-sync-banner-rule` in scripts/drift-registry.json).
     */
    val banner: HostedBanner
        get() = if (screen == HostedScreen.ACCOUNT && writeRefusal == WriteRefusal.SUBSCRIPTION_REQUIRED) {
            HostedBanner.SYNC_PAUSED
        } else {
            HostedBanner.NONE
        }

    suspend fun load() = step { setup ->
        serverUrl = setup.serverUrl()
        if (probe(serverUrl) !is SignInFlow.Hosted) {
            // An old deployment, or the hosted name not pointed at one yet.
            // Saying so beats opening a tab onto a route that is not there.
            screen = HostedScreen.UNAVAILABLE
            return@step
        }
        readStep(setup)
    }

    /**
     * Whether hosted sync is still being set up, which is when "Use my own
     * server" is offered. The account card is past that, and so is the save
     * screen: the vault exists by then, and that screen offers no way off it
     * but Continue.
     */
    val settingUp: Boolean
        get() = when (screen) {
            HostedScreen.ACCOUNT, HostedScreen.RECOVERY_KEY,
            HostedScreen.PENDING_DELETION -> false
            else -> true
        }

    /**
     * Asks Rust which screen we are on, and reads what that screen needs.
     *
     * This is the ONLY thing that decides the wizard's position. Nothing here
     * remembers a step, which is what makes quitting halfway and reopening land
     * on the right screen rather than on a saved cursor that can disagree with
     * the server (ADR 0003, decision 3).
     */
    internal suspend fun readStep(setup: HostedSetupClientInterface) {
        val current = setup.currentStep()
        if (current !is SetupStep.SaveRecoveryKey) forgetShownRecoveryKey()
        when (current) {
            is SetupStep.SignIn -> {
                // Nothing below applies before there is a session, and asking
                // for it would be a round trip that answers "not signed in". A
                // signed-out device also has no session to sync: the next one
                // that reaches READY is a new one and starts its own.
                connectStarted = false
                sessionEndedEffect()
                email = ""
                billing = null
                account = null
                purgeAt = null
                holdsVault = setup.holdsVault()
                screen = HostedScreen.SIGN_IN
                return
            }
            is SetupStep.PendingDeletion -> {
                // Every sync request is refused until the account is restored,
                // so the running session stops rather than retrying into a
                // 403. The next READY starts a fresh one.
                purgeAt = current.purgeAt
                email = setup.session()?.email ?: ""
                billing = null
                screen = HostedScreen.PENDING_DELETION
                connectStarted = false
                suspendEffect()
                return
            }
            is SetupStep.ChooseRegion -> {
                email = setup.session()?.email ?: ""
                regions = setup.regions()
                screen = HostedScreen.CHOOSE_REGION
                return
            }
            is SetupStep.Subscribe -> screen = HostedScreen.SUBSCRIBE
            is SetupStep.CreateVault -> screen = HostedScreen.CREATE_VAULT
            is SetupStep.SaveRecoveryKey -> {
                // Rust answered this step because it holds the record, so a
                // missing one is a race with another device, not a state.
                val toSave = setup.recoveryKeyToSave()
                    ?: throw IllegalStateException("SaveRecoveryKey with no recovery key to save")
                if (toSave.recoveryKey != recoveryKey) recoveryKeySaved = false
                recoveryKey = toSave.recoveryKey
                recoveryKeyReplaced = toSave.replacesOld
                screen = HostedScreen.RECOVERY_KEY
            }
            is SetupStep.Unlock -> {
                hasRecoveryKey = current.hasRecoveryKey
                if (!hasRecoveryKey && unlockDoor == UnlockDoor.RECOVERY_KEY) unlockDoor = UnlockDoor.SCAN
                screen = HostedScreen.UNLOCK
            }
            is SetupStep.Ready -> screen = HostedScreen.ACCOUNT
        }
        email = setup.session()?.email ?: ""
        billing = setup.billingStatus()
        // The subscribe step and the paused-sync banner sell with the price
        // beside the button.
        loadStoreOffer()
        if (screen == HostedScreen.ACCOUNT) {
            account = runCatching { setup.account() }.getOrNull()
            startConnect(setup)
        }
    }

    /** Drops the key this screen showed, once Rust's step has moved past it. */
    private fun forgetShownRecoveryKey() {
        recoveryKey = null
        recoveryKeyReplaced = false
        recoveryKeySaved = false
    }

    /**
     * The end of the wizard is a running sync, not a set-up vault that sits
     * there. Started once per reached session — the first read that lands on
     * `READY`, which is also the read every door ends with — and left to run on
     * its own, because a sync cycle is not something the account card should
     * wait behind.
     */
    private fun startConnect(setup: HostedSetupClientInterface) {
        if (connectStarted) return
        connectStarted = true
        effectScope.launch {
            runCatching { connectEffect(setup) }.onFailure { log("connect failed: $it") }
            refreshBilling()
        }
    }

    /**
     * Re-reads the account after that first cycle, so the usage on the card is
     * what this vault now weighs rather than what it weighed before anything
     * had been uploaded. A read that fails leaves the card as it was: the figure
     * on it is stale, not wrong, and blanking it would say less.
     */
    private suspend fun refreshBilling() {
        val current = setup ?: return
        if (screen != HostedScreen.ACCOUNT) return
        runCatching { current.billingStatus() }.getOrNull()?.let { billing = it }
    }

    /**
     * Runs one step, reporting whatever it fails with as a sentence. Nothing
     * else here catches, so no failure can leave the screen busy forever.
     */
    internal suspend fun step(work: suspend (HostedSetupClientInterface) -> Unit) {
        if (busy) return
        busy = true
        errorMessage = null
        try {
            val client = setup ?: makeSetup().also { setup = it }
            work(client)
        } catch (e: CancellationException) {
            // The screen went away mid-step: nothing failed, so nothing is reported.
            throw e
        } catch (e: ActivityNotFoundException) {
            // No Custom Tabs provider AND no browser at all. Named here rather
            // than in `hostedErrorMessage`, which is a per-shell mirror of one
            // vocabulary and must not grow an Android-only variant.
            log("no browser to open: $e")
            errorMessage = LocalizedMessage("sync.hosted.errors.noBrowser")
        } catch (e: Exception) {
            log("step failed: $e")
            errorMessage = hostedErrorMessage(e)
        } finally {
            busy = false
        }
    }
}
