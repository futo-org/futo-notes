package com.futo.notes.sync.hosted

import uniffi.futo_notes_ffi.BillingStatus
import uniffi.futo_notes_ffi.HostedSetupClientInterface

/**
 * The Play purchase sheet for the hosted subscription — **the hook M5 fills
 * in.**
 *
 * Rust decides whether this build may sell through Play at all
 * (`hostedPurchaseSurface` over [HostedSyncBuild.distribution], ADR 0014
 * decision 8): only the `play` flavor does, and the `direct` flavor must stay
 * free of Play services (ADR 0007), so an implementation belongs in the `play`
 * source set. It runs Play Billing with
 * `setObfuscatedAccountId(storeAccountToken)`, hands the purchase to
 * `setup.submitPlayPurchase`, and answers the new status, or null when the
 * person backed out. [HostedSetupModel.purchaseInStore] calls it and re-reads
 * the step afterwards.
 *
 * Until M5 nothing implements it, [HostedSetupModel.storePurchase] is null,
 * and the subscribe step offers only what needs no store SDK: the web
 * checkout on `direct`, or the website named in plain text on `play`.
 */
interface HostedStorePurchase {
    suspend fun purchase(
        setup: HostedSetupClientInterface,
        storeAccountToken: String,
    ): BillingStatus?
}
