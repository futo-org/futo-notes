import AuthenticationServices
import UIKit

/// The platform auth sheet. Sign-in, checkout and the customer portal all open
/// here, over the app, rather than switching to a browser (ADR 0014, decision 1).
///
/// A sign-in opens with a callback scheme — this build's own, `tech.futo.notes`
/// or `tech.futo.notes.dev` — and the sheet itself catches the redirect to it
/// and hands it back as `.redirected`. The scheme is deliberately **not**
/// registered in `CFBundleURLTypes`: only the sheet this app opened can receive
/// it, so no other app or web page can push a redirect into the app, and a dev
/// and a release build installed side by side never see each other's.
///
/// Checkout and the portal open with no callback: nothing comes back through
/// them, and the only way they end on their own is the person closing them.
@MainActor
final class AuthSheet: NSObject, ASWebAuthenticationPresentationContextProviding {
    enum Outcome {
        /// The sheet reached the callback scheme; the URL is the redirect.
        case redirected(URL)
        /// The person closed the sheet, or it failed to present.
        case dismissed
    }

    private var session: ASWebAuthenticationSession?
    /// Bumped by every open and every close, so a cancel we asked for cannot
    /// be mistaken for the person dismissing the sheet we opened next.
    private var generation = 0

    /// - Parameter callbackScheme: the scheme whose redirect ends the sheet,
    ///   or nil for a page that returns nothing.
    func open(_ url: URL, callbackScheme: String?, onFinish: @escaping (Outcome) -> Void) {
        close()
        generation += 1
        let opened = generation
        let finish: (URL?, Error?) -> Void = { [weak self] callback, _ in
            MainActor.assumeIsolated {
                guard let self, self.generation == opened else { return }
                self.session = nil
                onFinish(callback.map(Outcome.redirected) ?? .dismissed)
            }
        }
        let session =
            if let callbackScheme {
                ASWebAuthenticationSession(
                    url: url, callback: .customScheme(callbackScheme), completionHandler: finish)
            } else {
                ASWebAuthenticationSession(
                    url: url, callbackURLScheme: nil, completionHandler: finish)
            }
        session.presentationContextProvider = self
        // Deliberately not ephemeral: an existing FUTO session in the shared
        // web credential store is what makes a second sign-in one tap.
        session.prefersEphemeralWebBrowserSession = false
        self.session = session
        if !session.start() {
            self.session = nil
            onFinish(.dismissed)
        }
    }

    /// Takes the sheet down because the outcome already arrived, or the person
    /// cancelled from the screen behind it.
    func close() {
        guard let session else { return }
        generation += 1
        self.session = nil
        session.cancel()
    }

    func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let window =
            scenes.first(where: { $0.activationState == .foregroundActive })?.keyWindow
            ?? scenes.compactMap(\.keyWindow).first
        return window ?? ASPresentationAnchor()
    }
}
