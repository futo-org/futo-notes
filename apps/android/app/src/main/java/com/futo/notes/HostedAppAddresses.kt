package com.futo.notes

import uniffi.futo_notes_ffi.hostedRedirectUri
import uniffi.futo_notes_ffi.hostedReturnUri

// The hosted addresses this build's VIEW intents are told apart by, from the
// engine's rules (see [intentRouteOf]).

/** This build's sign-in redirect scheme, from the engine's rule. */
internal val hostedRedirectScheme: String by lazy {
    hostedRedirectUri(BuildConfig.HOSTED_DEV_REDIRECT).substringBefore(':')
}

/** Where an account page hands the browser back, from the engine's rule. */
internal val hostedReturn: String by lazy { hostedReturnUri(BuildConfig.HOSTED_DEV_REDIRECT) }
