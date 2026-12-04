package com.futo.notes.license

import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.futo.notes.BuildConfig
import com.futo.notes.localization.LocalizedMessage
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.futo_notes_ffi.BuySource
import uniffi.futo_notes_ffi.LicenseAcceptance
import uniffi.futo_notes_ffi.LicenseAction
import uniffi.futo_notes_ffi.LicenseDistribution
import uniffi.futo_notes_ffi.LicenseException
import uniffi.futo_notes_ffi.LicenseInclusion
import uniffi.futo_notes_ffi.LicenseLinkOutcome
import uniffi.futo_notes_ffi.LicenseLinks
import uniffi.futo_notes_ffi.LicensePlatform
import uniffi.futo_notes_ffi.LicensePurchaseSurface
import uniffi.futo_notes_ffi.LicenseView
import uniffi.futo_notes_ffi.licenseEnterKey
import uniffi.futo_notes_ffi.licenseEvaluate
import uniffi.futo_notes_ffi.licenseHandleDeepLink
import uniffi.futo_notes_ffi.licenseIncludes
import uniffi.futo_notes_ffi.licenseLinks
import uniffi.futo_notes_ffi.licensePurchaseSurface
import uniffi.futo_notes_ffi.licenseSurfaceRowActions

/**
 * The Android shell's license state.
 *
 * Read once at startup and updated from the result of each action — never
 * re-verified per render and never per keystroke (M5). Every rule behind it
 * lives in `futo-notes-license` and reaches here through the UniFFI
 * projection: this object owns only storage, the toast path, and the fact that
 * this build is Android. Mirrors iOS `LicenseModel.swift` and the desktop
 * projection's `src/features/license/license.svelte.ts`.
 */
class LicenseModel(
    private val storage: LicenseStorage,
    private val bundleId: String,
    /**
     * Where this build is installed from, per flavor in `app/build.gradle.kts`.
     * What it means for buying is Rust's answer ([surface]). A constructor
     * parameter rather than a direct read of the constant so both flavors'
     * values are exercised by tests without a build flip.
     */
    distribution: LicenseDistribution = BuildConfig.LICENSE_DISTRIBUTION,
    private val enterLicenseKey: suspend (String, String) -> LicenseAcceptance = { input, id ->
        licenseEnterKey(input, id)
    },
) {
    /**
     * What the card and the app icon ask may do about buying
     * (docs/spec/license.md § Store posture): `direct` links out, `play` names
     * the website in plain text. Android has no storefront country to report.
     */
    val surface: LicensePurchaseSurface by lazy { licensePurchaseSurface(distribution, null) }

    /**
     * `null` until [load] has read the stored pair and Rust has judged it.
     *
     * The shell renders before that (M1): reading preferences is disk, so it
     * happens off the main thread and lands reactively. A row that does not yet
     * know says nothing, rather than flashing "Unlicensed" at a licensed user
     * and correcting itself — the same loading-is-not-empty distinction
     * `hasBootstrapped` draws for the note list.
     */
    var view: LicenseView?
        get() = evaluated
        private set(value) {
            evaluated = value
            // The one place `includes` is derived, so it can never disagree
            // with the state it came from: load, apply, remove and Full reset
            // all assign `view`. One FFI call per change, never per render.
            includes = value?.let { licenseIncludes(it.status).toSet() } ?: emptySet()
        }
    private var evaluated by mutableStateOf<LicenseView?>(null)

    /**
     * What the current license includes beyond the card (cosmetic only —
     * docs/spec/license.md § What a license includes). Rust's answer; this
     * shell only asks. Empty until the license has been evaluated.
     */
    var includes by mutableStateOf(emptySet<LicenseInclusion>())
        private set

    /**
     * Set when an activation succeeds, the new license includes the app icon,
     * and the purchase was started from the picker's Buy ([buyStarted]): the
     * shell should land on the picker (settings.md § Native app icons). The
     * License card's Buy, or a link with no Buy before it, gets the toast
     * alone. One-shot and never persisted — whoever takes it, or decides there
     * is nowhere to land, calls [consumeLanding].
     */
    var pendingLanding by mutableStateOf(false)
        private set

    /** True only while the one activation request is in flight. */
    var busy by mutableStateOf(false)
        private set

    /**
     * The Buy / Renew and "Lost your key?" destinations, from Rust, so no shell
     * hardcodes a URL and all three platforms agree.
     *
     * `by lazy` so constructing the model touches no FFI: the activity builds
     * it during `onCreate`, and the first native call would load the shared
     * library on the main thread there (M1). Settings is where these are read.
     */
    val links: LicenseLinks by lazy { licenseLinks(LicensePlatform.ANDROID, bundleId, BuySource.LICENSE_CARD) }

    /** The same destinations with Buy attributed to the App icon picker's ask (`from=app-icon`). */
    val appIconLinks: LicenseLinks by lazy {
        licenseLinks(LicensePlatform.ANDROID, bundleId, BuySource.APP_ICON_PICKER)
    }

    /**
     * How a message reaches the user. Assigned by the activity so the license
     * module never has to know which toast is on screen; the strings are
     * catalog paths, because copy is `languages/en.json`'s (§5).
     *
     * Unlike iOS — where SwiftUI can deliver a launch URL before the banner
     * exists, so the message has to be parked — the activity assigns this in
     * `onCreate` and only applies a link after the first composition, so there
     * is always somewhere to deliver to. [announce] still refuses to lose a
     * message silently if that order is ever broken (M11).
     */
    var showMessage: ((LocalizedMessage) -> Unit)? = null

    /**
     * Whether an outcome has already replaced the launch state. A link can be
     * applied before [load]'s disk read comes back, and the stored pair must
     * not then overwrite the license the user just activated.
     */
    private var settled = false
    private var stateRevision = 0

    /**
     * Reads the stored license and evaluates it. Call it un-awaited from the
     * activity: the disk read is on IO and the answer lands reactively, so
     * nothing about the shell waits for it (M1).
     */
    suspend fun load() = applyEvaluated(
        // The read AND the signature check are both off the main thread: one is
        // disk, the other is JNI plus an RSA verify, and neither belongs on the
        // thread that is painting the shell (M1).
        withContext(Dispatchers.IO) { licenseEvaluate(storage.read(), bundleId) },
    )

    /**
     * What [load] does once the disk has answered, as its own step so the
     * ordering hazard can be tested without racing a real read: what was on
     * disk must NOT overwrite a license that arrived while that read was in
     * flight, or a cold-start link would be applied and then silently undone by
     * whatever it replaced.
     */
    internal fun applyEvaluated(evaluated: LicenseView) {
        if (settled) return
        view = evaluated
    }

    /** Which controls the row offers, in the order Rust puts them in. */
    fun actions(): List<LicenseAction> =
        view?.let { licenseSurfaceRowActions(it.status, surface) } ?: emptyList()

    /**
     * Recognize the input, activate it if it was a bare key, verify, and store
     * — one Rust call. The shell never sequences activate-then-verify (§4.6).
     * Answers whether a license was accepted, so the field can close itself.
     */
    suspend fun enterKey(input: String): Boolean {
        if (busy) return false
        busy = true
        val startingRevision = stateRevision
        try {
            val acceptance = enterLicenseKey(input, bundleId)
            if (startingRevision != stateRevision) return false
            apply(acceptance)
            return true
        } catch (error: LicenseException) {
            // One outcome, one message. A key the endpoint does not know and a
            // pair that does not verify share "isn't valid": the user is never
            // told which (docs/spec/license.md § Entering a key).
            announce(
                when (error) {
                    is LicenseException.Invalid -> LocalizedMessage("license.keyInvalid")
                    is LicenseException.Offline -> LocalizedMessage("license.offline")
                },
            )
            return false
        } catch (cancellation: kotlinx.coroutines.CancellationException) {
            // The caller's scope went away (the screen left). Not a failure of
            // the key, and never a message — rethrow so the coroutine machinery
            // sees the cancellation it is waiting for.
            throw cancellation
        } catch (unexpected: Exception) {
            // Not one of the two specified failures — a bug, not a bad key. The
            // user still gets the fail-safe message (nothing was stored), but it
            // must not vanish silently (M11).
            Log.w(LICENSE_LOG_TAG, "unexpected failure entering a key", unexpected)
            announce(LocalizedMessage("license.keyInvalid"))
            return false
        } finally {
            busy = false
        }
    }

    /**
     * One delivered `futonotes://` URL, from a cold start or a running app.
     *
     * A URL at any other host or path is ignored **silently** — that verdict is
     * Rust's, so this method cannot accidentally toast for someone else's link.
     */
    fun handle(url: String) {
        when (val outcome = licenseHandleDeepLink(url, bundleId)) {
            is LicenseLinkOutcome.Ignored -> return
            is LicenseLinkOutcome.Accepted -> apply(outcome.acceptance)
            // A link that fails says so as a *link*: the user never typed a key.
            is LicenseLinkOutcome.Rejected -> announce(LocalizedMessage("license.linkInvalid"))
        }
    }

    /**
     * Every Buy calls this as it leaves for checkout. Only the App icon
     * picker's makes the activation that follows land on the picker; a later
     * Buy from the card replaces it.
     */
    fun buyStarted(source: BuySource) {
        storage.buyStartedInIconPicker = source == BuySource.APP_ICON_PICKER
    }

    /** One activation lands exactly once. */
    fun consumeLanding() {
        pendingLanding = false
    }

    /**
     * Returns the device to Unlicensed. No confirmation — it is reversible by
     * re-entering the key — and idempotent.
     */
    fun remove() {
        storage.clear()
        settled = true
        stateRevision += 1
        pendingLanding = false
        view = licenseEvaluate(null, bundleId)
    }

    /**
     * Debug builds only (Settings → Debug): enters [TEST_LICENSE] through the
     * path a pasted key takes, so a dev build can be switched to Licensed offline.
     */
    suspend fun activateTestLicense() {
        enterKey(TEST_LICENSE)
    }

    /**
     * Wiped by Full reset like every other preference (settings.md, Danger
     * zone). Deliberately silent: the user is already looking at a reset.
     */
    fun clearForFullReset() = remove()

    private fun announce(message: LocalizedMessage) {
        val destination = showMessage
        if (destination == null) {
            // The activity wires a destination in onCreate and applies links
            // only after the first composition, so this cannot happen in the
            // shipping order — which is exactly why it must be loud rather than
            // a silently swallowed toast if that order ever changes (M11).
            Log.w(LICENSE_LOG_TAG, "no destination for ${message.path}; the message was dropped")
            return
        }
        destination(message)
    }

    private fun apply(acceptance: LicenseAcceptance) {
        // Storing is the shell's half of the atomic workflow: what Rust
        // accepted is persisted verbatim, and the state it returned is what the
        // row renders — no re-read, no second verdict.
        storage.write(acceptance.pair)
        settled = true
        stateRevision += 1
        view = acceptance.view
        pendingLanding = storage.buyStartedInIconPicker && LicenseInclusion.APP_ICON in includes
        storage.buyStartedInIconPicker = false
        announce(LocalizedMessage("license.activated"))
        if (BuildConfig.DEBUG) Log.i(LICENSE_LOG_TAG, "license applied: ${acceptance.view.status}")
    }
}

/**
 * A real staging license — the pair the instrumented tests' `LicenseFixture`
 * carries. A release build would reject it: it verifies against the production
 * key (M3), and the only caller sits behind `BuildConfig.DEBUG`.
 */
private const val TEST_LICENSE =
    "FN-AB12-CD34-EF56-GH78-JK12-MN34-PQ56-RS78/" +
        "v2.eyJrZXkiOiJGTi1BQjEyLUNEMzQtRUY1Ni1HSDc4LUpLMTItTU4zNC1QUTU2LVJTNzgiLCJwcm9kdWN0IjoiZ" +
        "nV0by1ub3RlcyIsImlzc3VlZF9hdCI6IjIwMjYtMDEtMTVUMTA6MzA6MDBaIiwiZXhwaXJlc19hdCI6IjIwMjktM" +
        "DEtMTVUMTA6MzA6MDBaIn0.FGk9lAe8Bh-RumaXsq5guBjWK_CnwZK1UI2qwyiA7_P1j5T-XnX9FJmPZGgaxbALE" +
        "5vAJO4wqLbJwPduYQMJwQekUfHnh_wo5i4leOzaspS2NlUltCc7kDmB0--BVuWuxU5TWqHfmBop49MFfIZ4zysQ9" +
        "WSvh8DQ77cJeOv8QI5Sg1y1ThMEeColOxM8QSITNMr3Zo1vAhZxYv4chJw1YQYjop_EAD18L-_oqrlk48v_9EeS-" +
        "OoQar46Q0hoGR-TKP03TgZs18dVZIeJOZ_k9eQTHaE2vkNXvG59lTDvKyZSKouOJ2rgiyoZV0a65BujEN-rNOyat" +
        "iauydFjCb2FSw"
