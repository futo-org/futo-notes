import Foundation

/// The things the hosted wizard needs from the shell, because Rust cannot do
/// them: put a URL in the platform auth sheet and hand back the redirect it
/// returns to, take that sheet down, put a recovery key on the pasteboard or in
/// the share sheet, and say what this device is called.
/// Everything else the wizard does is a step on the Rust state machine (ADR
/// 0003, decision 11).
///
/// `announce` is how the wizard says something happened without owning a piece
/// of chrome — today the app's transient banner.
///
/// `deviceName` is what the pairing code carries and what the other device's
/// confirmation sheet names. The engine has no way to know it, and neither does
/// a view — only UIKit does.
@MainActor
protocol HostedSetupShell: AnyObject {
    var deviceName: String { get }
    /// Opens a sign-in, or a FUTO account page that hands the browser back on
    /// the same scheme. `onFinish` gets the redirect to `callbackScheme`, or
    /// nil when the person closed the sheet. Whatever it gets goes to Rust
    /// unread: the shell decides nothing about a redirect.
    func openSignInSheet(
        _ url: URL, callbackScheme: String, onFinish: @escaping (URL?) -> Void)
    /// Opens a page that returns nothing — checkout, the portal.
    func openAuthSheet(_ url: URL, onDismiss: @escaping () -> Void)
    func closeAuthSheet()
    func copyToPasteboard(_ text: String)
    func share(_ text: String)
    func announce(_ message: LocalizedMessage)
}
