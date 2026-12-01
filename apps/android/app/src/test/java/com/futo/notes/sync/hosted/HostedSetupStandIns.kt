package com.futo.notes.sync.hosted

import com.futo.notes.localization.LocalizedMessage
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import uniffi.futo_notes_ffi.Account
import uniffi.futo_notes_ffi.BillingRails
import uniffi.futo_notes_ffi.BillingSource
import uniffi.futo_notes_ffi.BillingStatus
import uniffi.futo_notes_ffi.DeviceSession
import uniffi.futo_notes_ffi.EntitlementOutcome
import uniffi.futo_notes_ffi.AccountDeletion
import uniffi.futo_notes_ffi.AccountUsage
import uniffi.futo_notes_ffi.HostedException
import uniffi.futo_notes_ffi.HostedPortalSurface
import uniffi.futo_notes_ffi.HostedPurchaseSurface
import uniffi.futo_notes_ffi.HostedSession
import uniffi.futo_notes_ffi.HostedSetupClientInterface
import uniffi.futo_notes_ffi.PairingCode
import uniffi.futo_notes_ffi.PairingOutcome
import uniffi.futo_notes_ffi.PairingRequest
import uniffi.futo_notes_ffi.Region
import uniffi.futo_notes_ffi.RevokeOutcome
import uniffi.futo_notes_ffi.SetupStep
import uniffi.futo_notes_ffi.SignInFlow
import uniffi.futo_notes_ffi.SyncClient

// The stand-ins every HostedSetupModel test class drives the wizard against —
// see HostedSetupModelTest for why they derive the step from Rust's four facts.

// ── Stand-ins ────────────────────────────────────────────────────────

/** Rust's `HostedSetup`, as far as the wizard can tell. */
internal class StandInSetup : HostedSetupClientInterface {
    var signedIn = false
    var entitled = false
    var vaultHasKeyMaterial = false
    var deviceHoldsKey = false

    var signedInAs = HostedSession("user-1", "person@futo.org", "Person")
    var checkoutUrl = "https://pay.example/checkout"
    var entitlementOutcome: EntitlementOutcome? = null
    var status: String? = "active"
    var graceUntil: String? = null
    /** Where the subscription was bought; the web unless a test says otherwise. */
    var source: BillingSource = BillingSource.WEB
    var portalUrl = "https://pay.example/portal"
    var recoveryKey = "ABCD-EFGH-JKMN-PQRS-TVWX-YZ01-2345"

    var nextFailure: HostedException? = null
    var cancelWaitCount = 0
    val calls = mutableListOf<String>()

    override fun serverUrl() = "https://notes-sync.example"

    override fun session(): HostedSession? = if (signedIn) signedInAs else null

    override suspend fun beginSignIn(redirectUri: String, reauthenticate: Boolean): String {
        record("beginSignIn")
        reauthenticated.add(reauthenticate)
        return "https://accounts.example/authorize"
    }

    override suspend fun completeSignIn(callbackUrl: String, deviceName: String): HostedSession {
        record("completeSignIn")
        signedIn = true
        deleteNeedsReauth = false
        return signedInAs
    }

    override suspend fun cancelSignIn() {
        record("cancelSignIn")
    }

    // The account lifecycle, as the engine answers it.
    var regionList = listOf(Region("us-east", "US East", "", "https://us.example"))
    var region: Region? = regionList.first()
    var deletion: AccountDeletion? = null
    /** The server wants a recent sign-in before it deletes. */
    var deleteNeedsReauth = false
    val reauthenticated = mutableListOf<Boolean>()
    var devices = mutableListOf(
        DeviceSession("this", "", "", "", "ua", "Pixel 8", true),
        DeviceSession("other", "", "", "", "ua", "iPhone", false),
    )

    /** The identity provider's subject `GET /api/account` names. */
    var sub = "user_2abc"

    private fun accountNow() = Account(
        signedInAs.userId, sub, signedInAs.email, signedInAs.name, region, deletion,
        AccountUsage(0u, 0u, 0u),
    )

    override suspend fun regions(): List<Region> {
        record("regions")
        return regionList
    }

    override suspend fun account(): Account {
        record("account")
        return accountNow()
    }

    override suspend fun chooseRegion(regionId: String): Account {
        record("chooseRegion:$regionId")
        if (region == null) region = regionList.first { it.id == regionId }
        return accountNow()
    }

    override suspend fun deleteAccount(): Account {
        record("deleteAccount")
        if (deleteNeedsReauth) throw HostedException.ReauthenticationRequired()
        deletion = AccountDeletion("2099-01-01T00:00:00Z", "2099-01-31T00:00:00Z")
        return accountNow()
    }

    override suspend fun restoreAccount(): Account {
        record("restoreAccount")
        deletion = null
        return accountNow()
    }

    override suspend fun sessions(): List<DeviceSession> {
        record("sessions")
        return devices.toList()
    }

    override suspend fun revokeSession(sync: SyncClient, sessionId: String): RevokeOutcome =
        error("the wizard revokes through its revokeEffect")

    /** What `revoke_session` does, through the app's manager in the real shell. */
    fun revokeHere(sessionId: String): RevokeOutcome {
        record("revokeSession:$sessionId")
        val current = devices.first { it.id == sessionId }.current
        devices.removeAll { it.id == sessionId }
        if (!current) return RevokeOutcome.REVOKED
        signOutHere()
        return RevokeOutcome.SIGNED_OUT
    }

    override suspend fun submitAppStoreTransaction(signedTransaction: String): BillingStatus =
        error("the App Store is iOS's")

    /** What the server answers a Play submission with instead of 2xx. */
    var submitFailure: HostedException? = null
    val submittedPurchases = mutableListOf<Pair<String, String>>()
    override suspend fun submitPlayPurchase(productId: String, purchaseToken: String): BillingStatus {
        record("submitPlayPurchase")
        submittedPurchases += productId to purchaseToken
        submitFailure?.let { throw it }
        entitled = true
        source = BillingSource.PLAY
        return billingStatus()
    }

    override fun cancelWait() {
        cancelWaitCount += 1
    }

    override suspend fun currentStep(): SetupStep {
        record("currentStep")
        if (!signedIn) return SetupStep.SignIn
        deletion?.let { return SetupStep.PendingDeletion(it.purgeAt) }
        if (region == null) return SetupStep.ChooseRegion
        if (vaultHasKeyMaterial) {
            return if (deviceHoldsKey) SetupStep.Ready else SetupStep.Unlock
        }
        return if (entitled) SetupStep.CreateVault else SetupStep.Subscribe
    }

    override suspend fun billingStatus(): BillingStatus {
        record("billingStatus")
        return billing(entitled, status, graceUntil).copy(source = if (status == null) null else source)
    }

    override suspend fun billingPortal(): String {
        record("billingPortal")
        return portalUrl
    }

    override suspend fun beginCheckout(): String {
        record("beginCheckout")
        if (entitled) throw HostedException.AlreadySubscribed()
        return checkoutUrl
    }

    override suspend fun awaitEntitled(): EntitlementOutcome {
        record("awaitEntitled")
        entitlementOutcome?.let { return it }
        entitled = true
        return EntitlementOutcome.Entitled(billingStatus())
    }

    override suspend fun createVault(vaultPassword: String): String {
        record("createVault")
        if (vaultHasKeyMaterial) throw HostedException.VaultAlreadyExists()
        vaultHasKeyMaterial = true
        deviceHoldsKey = true
        return recoveryKey
    }

    override suspend fun unlockWithVaultPassword(vaultPassword: String) {
        record("unlockWithVaultPassword")
        deviceHoldsKey = true
    }

    override suspend fun unlockWithRecoveryKey(typed: String) {
        record("unlockWithRecoveryKey")
        deviceHoldsKey = true
    }

    /**
     * The two account-card re-wraps. Both hold the rule the engine holds: a
     * device that does not have the vault key has nothing to re-wrap, and
     * neither asks for a current secret.
     */
    var vaultPassword = "a long enough vault password"
    var replacementRecoveryKey = "ZYXW-VTSR-QPNM-KJHG-FEDC-BA98-7654"

    override suspend fun changeVaultPassword(newPassword: String) {
        record("changeVaultPassword")
        if (!deviceHoldsKey) throw HostedException.VaultLocked()
        vaultPassword = newPassword
    }

    override suspend fun newRecoveryKey(): String {
        record("newRecoveryKey")
        if (!deviceHoldsKey) throw HostedException.VaultLocked()
        return replacementRecoveryKey
    }

    /** The pairing this device would show, and how the wait ends. */
    var pairingCode = PairingCode(PAIRING_PAYLOAD, "2026-09-15T20:05:00Z")
    var pairingOutcome = PairingOutcome.PAIRED
    var pairingFailure: HostedException? = null
    var beganPairingAs: String? = null

    /** Set to hold `awaitPairing` open, so a live wait can be canceled. */
    var pairingGate: CompletableDeferred<Unit>? = null

    override suspend fun beginPairing(deviceName: String): PairingCode {
        record("beginPairing")
        beganPairingAs = deviceName
        return pairingCode
    }

    override suspend fun awaitPairing(): PairingOutcome {
        record("awaitPairing")
        pairingGate?.await()
        pairingFailure?.let {
            pairingFailure = null
            throw it
        }
        if (pairingOutcome == PairingOutcome.PAIRED) deviceHoldsKey = true
        return pairingOutcome
    }

    // Rust's PairingRequest is an opaque handle with no constructor a test
    // can reach — which is the point (a wrong scan has nothing to send). The
    // wizard reaches both of these through `parseScanned` / ScannedPairing,
    // so a test never needs one.
    override fun completePairing(scanned: String) =
        error("the shell parses through parseScanned")

    override suspend fun confirmPairing(request: PairingRequest) =
        error("the shell sends through ScannedPairing")

    override suspend fun signOut(sync: SyncClient) = error("the shell builds the target")

    /** What Rust's page rules answer; the address is the stand-in server's. */
    override fun signedOutPage(redirectUri: String?): String {
        record("signedOutPage")
        return "${serverUrl()}/account/sign-out?redirect_uri=$redirectUri"
    }

    override fun accountPage(sub: String, redirectUri: String?): String {
        record("accountPage:$sub")
        return "${serverUrl()}/account?sub=$sub&redirect_uri=$redirectUri"
    }

    override suspend fun connectSync(sync: SyncClient) =
        error("the shell builds the target")

    override suspend fun hasSavedVault(): Boolean {
        record("hasSavedVault")
        return signedIn && deviceHoldsKey
    }

    override suspend fun holdsVault(): Boolean {
        record("holdsVault")
        return deviceHoldsKey
    }

    override suspend fun forgetVault(sync: SyncClient) = error("the shell builds the target")

    fun signOutHere() {
        record("signOut")
        signedIn = false
        deviceHoldsKey = false
    }

    fun forgetHere() {
        record("forgetVault")
        signedIn = false
        deviceHoldsKey = false
    }

    private fun record(call: String) {
        calls.add(call)
        nextFailure?.let {
            nextFailure = null
            throw it
        }
    }
}

/** The shell, with the browser tab and clipboard replaced by a log. */
internal class StandInShell : HostedSetupShell {
    val openedUrls = mutableListOf<String>()
    var closes = 0
    var clipboard: String? = null
    var shared: String? = null
    val announcements = mutableListOf<String>()

    var reportedName = "Pixel 8"

    override fun deviceName() = reportedName

    /** Set to have the person "come back from the tab" the moment it opens. */
    var dismissImmediately = false
    private var onDismiss: (() -> Unit)? = null

    /** Set to have opening a tab fail, as on a device with no browser. */
    var openFailure: Exception? = null

    override fun openAuthTab(url: String, onDismiss: () -> Unit) {
        openFailure?.let { throw it }
        openedUrls.add(url)
        this.onDismiss = onDismiss
        if (dismissImmediately) onDismiss()
    }

    override fun closeAuthTab() {
        closes += 1
    }

    override fun copyToClipboard(text: String) {
        clipboard = text
    }

    override fun share(text: String) {
        shared = text
    }

    override fun announce(message: LocalizedMessage) {
        announcements.add(message.path)
    }

    /** The person leaving the tab mid-wait. */
    fun leaveTab() = onDismiss?.invoke()
}

/**
 * A code the engine has already parsed. The live one wraps Rust's opaque
 * `PairingRequest`; this one carries the same two facts and counts sends,
 * which is the whole question the confirmation dialog exists to answer.
 */
internal class StandInScannedPairing(
    override val deviceName: String = "MacBook Pro",
    override val platform: String = "desktop",
    var failure: Exception? = null,
) : ScannedPairing {
    var sends = 0

    override suspend fun send() {
        sends += 1
        failure?.let {
            failure = null
            throw it
        }
    }
}

/**
 * What the wizard hands the app when it finishes: the sync it starts, and
 * the sign out it routes through the same manager. Counted, because "once"
 * is the whole question — a second client would leave the first one's live
 * loop running.
 */
internal class StandInSession {
    var connects = 0
    var signOuts = 0
    var forgets = 0
    var suspends = 0
    var sessionEnds = 0
}

/**
 * Where the connect and the account re-read run. `Unconfined` runs them
 * inline as far as they get without really suspending, which is all the way
 * for these stand-ins — so a test reads a settled model rather than racing
 * one. The app uses the screen's own main-thread scope.
 */
internal fun effectScope() = CoroutineScope(Dispatchers.Unconfined)

/**
 * Signs in the way the app does: the tab opens on `beginSignIn`, the person
 * finishes in the browser, and the redirect the OS hands back goes to
 * `completeSignIn`, after which the wizard reads the step the engine reports.
 */
internal suspend fun HostedSetupModel.signInThroughTheBrowser(@Suppress("UNUSED_PARAMETER") setup: StandInSetup) {
    signIn()
    completeSignIn(REDIRECT)
}

internal const val REDIRECT = "tech.futo.notes.dev:/sign-in?code=c&state=s"

/** Where an account page hands the browser back in a dev build. */
internal const val RETURN = "tech.futo.notes.dev:/return"

/** Rust's purchase rule for the `direct` flavor: the web link, where the deployment has it. */
internal val directSurface: (BillingRails) -> HostedPurchaseSurface =
    { rails -> HostedPurchaseSurface(appStore = false, play = false, webCheckout = rails.web) }

/** Rust's purchase rule for the `play` flavor: Play, always and only. */
internal val playSurface: (BillingRails) -> HostedPurchaseSurface =
    { _ -> HostedPurchaseSurface(appStore = false, play = true, webCheckout = false) }

internal fun model(
    setup: StandInSetup,
    shell: StandInShell = StandInShell(),
    flow: SignInFlow = SignInFlow.Hosted(sellsSubscriptions = true),
    session: StandInSession = StandInSession(),
    surface: (BillingRails) -> HostedPurchaseSurface = directSurface,
    portal: () -> HostedPortalSurface = { HostedPortalSurface.LINK_OUT },
    storePurchase: HostedStorePurchase? = null,
) = HostedSetupModel(
    makeSetup = { setup },
    shell = shell,
    storePurchase = storePurchase,
    signOutEffect = {
        session.signOuts += 1
        setup.signOutHere()
    },
    forgetEffect = {
        session.forgets += 1
        setup.forgetHere()
    },
    portalSurface = portal,
    connectEffect = { session.connects += 1 },
    revokeEffect = { _, id -> setup.revokeHere(id) },
    suspendEffect = { session.suspends += 1 },
    sessionEndedEffect = { session.sessionEnds += 1 },
    purchaseSurfaceOf = surface,
    effectScope = effectScope(),
    probe = { flow },
    readMinimumVaultPasswordLength = { 12 },
    redirectUri = { "tech.futo.notes.dev:/sign-in" },
    returnUri = { RETURN },
    log = {},
)

internal fun model(
    setup: StandInSetup,
    shell: StandInShell,
    scanned: StandInScannedPairing,
    session: StandInSession = StandInSession(),
    parse: (String) -> ScannedPairing = { scanned },
) = HostedSetupModel(
    makeSetup = { setup },
    shell = shell,
    signOutEffect = {
        session.signOuts += 1
        setup.signOutHere()
    },
    forgetEffect = {
        session.forgets += 1
        setup.forgetHere()
    },
    connectEffect = { session.connects += 1 },
    purchaseSurfaceOf = directSurface,
    effectScope = effectScope(),
    probe = { SignInFlow.Hosted(sellsSubscriptions = true) },
    parseScanned = { _, code -> parse(code) },
    readMinimumVaultPasswordLength = { 12 },
    redirectUri = { "tech.futo.notes.dev:/sign-in" },
    returnUri = { RETURN },
    log = {},
)

/** A wizard sitting on an unlocked, set-up vault: the account card. */
internal fun unlockedSetup() = StandInSetup().apply {
    signedIn = true
    entitled = true
    vaultHasKeyMaterial = true
    deviceHoldsKey = true
}

/** A wizard on the unlock screen: signed in, vault exists, no key here. */
internal fun lockedSetup() = StandInSetup().apply {
    signedIn = true
    entitled = true
    vaultHasKeyMaterial = true
}

/** `GET /api/billing` as the engine projects it, web-sold. */
internal fun billing(
    entitled: Boolean,
    status: String? = if (entitled) "active" else null,
    graceUntil: String? = null,
) = BillingStatus(
    entitled = entitled,
    status = status,
    source = if (status == null) null else BillingSource.WEB,
    productId = null,
    expiresAt = null,
    graceUntil = graceUntil,
    willRenew = entitled,
    storeAccountToken = "token",
    rails = BillingRails(web = true, appStore = false, play = true),
)

private const val PAIRING_PAYLOAD =
    """{"futo_notes_pairing":1,"id":"pairing-1","name":"Pixel 8","platform":"android"}"""
