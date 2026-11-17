import Foundation
import UIKit

/// The live wiring behind the hosted wizard: the iOS auth sheet, the
/// pasteboard, the share sheet, and the app's transient banner. Every one of these is a thing
/// Rust cannot do; nothing here decides anything.
@MainActor
final class LiveHostedSetupShell: HostedSetupShell {
    private let authSheet = AuthSheet()
    private weak var store: NotesStore?

    init(store: NotesStore) {
        self.store = store
    }

    /// What iOS says this device is called. On a physical device since iOS 16
    /// an unentitled app is given the model name ("iPhone") rather than the
    /// name in Settings — a simulator still reports its own. Either is an
    /// honest answer for the other device's confirmation sheet, and asking for
    /// the user-assigned-device-name entitlement to make it prettier is not
    /// worth a review conversation.
    ///
    /// The OS follows in brackets ("iPhone (iOS)"), as on every platform, so a
    /// devices list holding a phone, a tablet and two laptops tells them apart.
    var deviceName: String {
        "\(UIDevice.current.name) (\(UIDevice.current.systemName))"
    }

    func openSignInSheet(
        _ url: URL, callbackScheme: String, onFinish: @escaping (URL?) -> Void
    ) {
        PuppetVerbs.shared.recordOpen(url.absoluteString)
        authSheet.open(url, callbackScheme: callbackScheme) { outcome in
            switch outcome {
            case .redirected(let redirect): onFinish(redirect)
            case .dismissed: onFinish(nil)
            }
        }
    }

    func openAuthSheet(_ url: URL, onDismiss: @escaping () -> Void) {
        PuppetVerbs.shared.recordOpen(url.absoluteString)
        authSheet.open(url, callbackScheme: nil) { _ in onDismiss() }
    }

    func closeAuthSheet() {
        authSheet.close()
    }

    func copyToPasteboard(_ text: String) {
        UIPasteboard.general.string = text
        PuppetVerbs.shared.recordCopy(text)
    }

    /// The system share sheet with the text alone, so what gets shared pastes
    /// straight back into the unlock field. Presented from whatever is on top —
    /// the Sync sheet — since the sheet's own `Form` cannot present a second one.
    func share(_ text: String) {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        var top = scenes.compactMap(\.keyWindow).first?.rootViewController
        while let presented = top?.presentedViewController { top = presented }
        guard let presenter = top else { return }
        let sheet = UIActivityViewController(activityItems: [text], applicationActivities: nil)
        // An iPad presents it as a popover, which UIKit refuses to show without an anchor.
        if let popover = sheet.popoverPresentationController {
            popover.sourceView = presenter.view
            popover.sourceRect = CGRect(
                x: presenter.view.bounds.midX, y: presenter.view.bounds.midY, width: 0, height: 0)
            popover.permittedArrowDirections = []
        }
        presenter.present(sheet, animated: true)
    }

    func announce(_ message: LocalizedMessage) {
        store?.showTransient(message)
    }
}

extension HostedSetupModel {
    /// The wizard as the app runs it: Rust's state machine over this vault's
    /// Keychain entries, the iOS auth sheet, and the app's one `SyncManager`
    /// for the two things that are sessions rather than screens — starting one
    /// when the wizard finishes, and revoking the live one on sign out.
    static func live(notesRoot: String, store: NotesStore, sync: SyncManager) -> HostedSetupModel {
        HostedSetupModel(
            makeSetup: { try HostedSetupClient.forVault(notesRoot: notesRoot) },
            shell: LiveHostedSetupShell(store: store),
            // Through the manager, so Rust revokes the session that is actually
            // running: handed a throwaway client, `stop_live` would leave the
            // live loop alive after the session it belongs to was gone.
            signOutEffect: { setup in
                try await sync.signOutHosted(notesRoot: notesRoot, setup: setup)
            },
            forgetEffect: { setup in
                try await sync.forgetHosted(notesRoot: notesRoot, setup: setup)
            },
            connectEffect: { setup in
                await sync.connectHosted(notesRoot: notesRoot, setup: setup)
            },
            revokeEffect: { setup, sessionId in
                try await sync.revokeHosted(
                    notesRoot: notesRoot, setup: setup, sessionId: sessionId)
            },
            suspendEffect: { await sync.suspendHosted() },
            sessionEndedEffect: { await sync.endHostedSession() },
            storePurchase: AppStoreHostedPurchase.live
        )
    }
}
