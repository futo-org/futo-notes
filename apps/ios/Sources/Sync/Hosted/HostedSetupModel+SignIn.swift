import Foundation

/// Signing in: the auth sheet opens on Rust's sign-in URL and hands the
/// redirect back to Rust (ADR 0014, decision 1). Nothing polls.
extension HostedSetupModel {
    func signIn() async {
        await beginSignIn(reauthenticate: false)
    }

    /// Starts a sign-in and opens it in the auth sheet. Rust keeps the sign-in
    /// in progress in the Keychain before it answers, so it is the redirect,
    /// not this process, that finishes it.
    ///
    /// A re-authentication is only ever asked for by a delete, and the delete
    /// belongs to that one sheet: it is armed once the sheet is open and taken
    /// by the redirect that answers it, so no later sign-in can run it.
    func beginSignIn(reauthenticate: Bool) async {
        deleteAfterSignIn = false
        await step { setup in
            let start = try await setup.beginSignIn(
                redirectUri: Self.redirectUri, reauthenticate: reauthenticate)
            guard let url = URL(string: start) else {
                self.errorMessage = LocalizedMessage("sync.hosted.errors.server")
                return
            }
            self.signingIn = true
            self.deleteAfterSignIn = reauthenticate
            self.shell.openSignInSheet(url, callbackScheme: Self.callbackScheme) {
                [weak self] redirect in
                Task { @MainActor in await self?.signInSheetFinished(redirect) }
            }
        }
    }

    private func signInSheetFinished(_ redirect: URL?) async {
        signingIn = false
        if let redirect {
            await completeSignIn(redirect.absoluteString)
        } else {
            // Closed without a redirect: nothing will finish this sign-in.
            deleteAfterSignIn = false
            if let setup { try? await setup.cancelSignIn() }
        }
    }

    /// Hands the redirect to Rust, which checks it is this device's and swaps
    /// its code for a session. Then a delete waiting on this sign-in runs.
    func completeSignIn(_ callback: String) async {
        let deleting = takeDeleteAfterSignIn()
        await step { setup in
            _ = try await setup.completeSignIn(
                callbackUrl: callback, deviceName: self.shell.deviceName)
            try await self.afterSignIn(setup, deleting: deleting)
        }
    }

    /// Whether the sign-in being completed is a delete's re-authentication,
    /// disarming it either way: whatever the redirect brings, it is spent.
    private func takeDeleteAfterSignIn() -> Bool {
        defer { deleteAfterSignIn = false }
        return deleteAfterSignIn
    }

    func afterSignIn(_ setup: HostedSetupClientProtocol, deleting: Bool) async throws {
        if deleting { _ = try await setup.deleteAccount() }
        try await readStep(setup)
    }

    #if DEBUG
        /// Finishes a sign-in as a test user without a browser: the mock
        /// identity provider's `/test/authorize?sub=` stands in for the sheet.
        /// Debug builds only — a release build compiles none of it.
        func debugSignIn(sub: String) async {
            shell.closeAuthSheet()
            signingIn = false
            let deleting = takeDeleteAfterSignIn()
            await step { setup in
                let start = try await setup.beginSignIn(
                    redirectUri: Self.redirectUri, reauthenticate: deleting)
                let redirect = try await DebugSignIn.redirect(from: start, sub: sub)
                _ = try await setup.completeSignIn(
                    callbackUrl: redirect, deviceName: self.shell.deviceName)
                try await self.afterSignIn(setup, deleting: deleting)
            }
        }
    #endif

    /// This build's redirect, from the engine's rule: dev builds sign in
    /// through `tech.futo.notes.dev`, so a dev and a release app installed side
    /// by side never claim each other's redirects.
    static var redirectUri: String { hostedRedirectUri(devBuild: devBuild) }

    /// Where the FUTO account pages hand the browser back: this build's scheme
    /// on a path that is no sign-in, so the sheet closes and nothing completes.
    static var returnUri: String { hostedReturnUri(devBuild: devBuild) }

    static var callbackScheme: String {
        String(redirectUri.prefix { $0 != ":" })
    }

    private static var devBuild: Bool {
        #if DEBUG
            true
        #else
            false
        #endif
    }

    /// The person pressed Cancel on the screen rather than closing the sheet.
    func cancelWaiting() {
        if signingIn, let setup { Task { try? await setup.cancelSignIn() } }
        setup?.cancelWait()
        shell.closeAuthSheet()
        signingIn = false
        deleteAfterSignIn = false
    }
}
