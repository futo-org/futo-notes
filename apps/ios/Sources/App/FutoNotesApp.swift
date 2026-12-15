import SwiftUI

@main
struct FutoNotesApp: App {
    @StateObject private var store = NotesStore()
    @StateObject private var navigation = AppNavigation()
    @StateObject private var sync = SyncManager()
    @StateObject private var license = LicenseModel()
    @StateObject private var licenseStorefront = LicenseStorefront()
    @StateObject private var chatHub = ChatHub()
    @ObservedObject private var crash = CrashReporter.shared
    @Environment(\.scenePhase) private var scenePhase
    @State private var localization = Localization.system()
    private let launchConfiguration: AppLaunchConfiguration

    /// "light" | "dark" | "auto" — set from Settings (futo.themeMode), applied
    /// app-wide here by overriding the scene's windows, so an already-presented
    /// sheet follows a change too. The native editor follows automatically:
    /// TextFirstNoteScreen derives its theme from @Environment(\.colorScheme),
    /// which the window override drives.
    @AppStorage(ThemeMode.storageKey) private var themeMode = ThemeMode.auto.rawValue

    init() {
        launchConfiguration = AppLaunchConfiguration.resolve()
        // Install the crash hooks before ANY other work — a crash during app
        // init must still be captured for the next launch.
        CrashReporter.install()
        // Every later sync login names this device, so Devices & access can
        // tell "this iPhone" from the others and a re-login replaces its own
        // session instead of piling up a new one.
        setDeviceIdentity(
            name: UIDevice.current.name,
            id: UIDevice.current.identifierForVendor?.uuidString ?? "")
        // A dictation the app was killed during leaves its audio behind. Swept on every launch,
        // before anything can record, whether or not this build or install offers chat: an App
        // Store install can inherit a TestFlight install's temporary files. A failed sweep is
        // retried on the next launch; Full reset reports its own.
        _ = try? ChatDictationFiles.sweepLeftovers()
    }

    var body: some Scene {
        WindowGroup {
            RootShell()
                // Over the shell and any open editor, not instead of them: the
                // open editor keeps its unsaved edit for Try again.
                .overlay {
                    if store.rootMissing { MissingNotesFolderView() }
                }
                .environmentObject(store)
                .environmentObject(navigation)
                .environmentObject(sync)
                .environmentObject(license)
                .environmentObject(licenseStorefront)
                .environmentObject(chatHub)
                .task { await licenseStorefront.observe() }
                // The App Store-only purchase (ADR-0009): transactions, refunds
                // and the product, for the life of the app.
                // Not while hosting the unit tests: StoreKit caches a product
                // lookup for the process, and the tests' SKTestSession has to
                // be in place before the first one.
                .task {
                    guard ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil
                    else { return }
                    await license.appStore.observe()
                }
                // The hosted subscription (plan M5): renewals, purchases made
                // elsewhere and any transaction left unfinished go to the
                // server from launch, whatever screen is open. Not under the
                // unit tests, for the same reason as above.
                .task {
                    guard HostedSyncBuild.isEnabled,
                        ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil
                    else { return }
                    await AppStoreHostedPurchase.live.listen(
                        makeSetup: { sync.makeHostedSetup(store.notesRoot.path) },
                        submitted: {
                            NotificationCenter.default.post(
                                name: .hostedBillingChanged, object: nil)
                        })
                }
                .environment(\.localization, localization)
                .tint(Theme.primary)
                .appearanceOverride(ThemeMode.resolve(themeMode))
                #if DEBUG
                    .modifier(NativeInputRecorderScope())
                    .modifier(
                        PuppetServerStart(navigation: navigation, store: store, sync: sync)
                    )
                    // Every `Link` and `openURL` below, sheets included, for `state`'s `opened`.
                    .environment(
                        \.openURL,
                        OpenURLAction { url in
                            MainActor.assumeIsolated {
                                PuppetVerbs.shared.recordOpen(url.absoluteString)
                            }
                            return .systemAction
                        })
                #endif
                // Crash Report sheet for reports found by the launch scan (only
                // when reporting is enabled and Always-send is off).
                .sheet(
                    isPresented: Binding(
                        get: { !crash.pendingReports.isEmpty },
                        set: { if !$0 { crash.pendingReports = [] } }
                    )
                ) {
                    CrashReportSheet(reporter: crash)
                }
                // A delivered `futonotes://license/{key}/{activation}` link.
                // SwiftUI hands a cold-start URL to this view once it exists,
                // so the shell has already rendered before a link is applied
                // (M1) and the toast lands on a screen that is on-screen.
                // Anything at another host or path is ignored silently — that
                // verdict is Rust's (`licenseHandleDeepLink`).
                .onOpenURL { url in
                    license.handle(url)
                }
                // Refresh the note list when a live pull brings in remote
                // changes (sync + note store are separate objects), then
                // cold-launch auto-reconnect from the stored password so live
                // sync resumes after a force-quit without re-entering it.
                .task {
                    // Preferences plus RSA verification stay off the main actor;
                    // this child task fills the row without gating the shell.
                    Task { await license.load() }
                    // Project exactly the ids a completed cycle changed, then
                    // hand the same lossless summary to the open editor.
                    sync.onLocalTreeChanged = { summary in
                        store.localTreeChanged(summary)
                    }
                    // Auto-push local edits: every NotesStore mutation signals
                    // the live loop, which debounces and pushes to peers (no-op
                    // when not connected). Mirrors Android's MainActivity wiring.
                    store.onLocalChange = { sync.noteChanged() }
                    // The store's folder state controls when sync can run.
                    store.onRootMissingChanged = { [launchConfiguration] missing in
                        if missing {
                            sync.haltForMissingNotesFolder()
                            return
                        }
                        sync.finishMissingNotesFolderRecovery()
                        if launchConfiguration.restoresSyncSession {
                            Task { await sync.restoreSession(notesRoot: store.notesRoot.path) }
                        }
                    }
                    if store.rootMissing { sync.haltForMissingNotesFolder() }
                    store.beforeReopeningNotesFolder = { await sync.waitUntilHalted() }
                    // The license module names a catalog entry; the app decides
                    // where a message appears. The transient banner is already
                    // mounted on both the note list and Settings, so a link
                    // handled at cold start is toasted wherever the user is.
                    license.showMessage = { message in store.showTransient(message) }
                    // Crash logs from the previous run — before restoreSession so
                    // a slow/offline server can't delay the crash dialog.
                    await crash.processPendingReports(vault: store.vault)
                    if launchConfiguration.restoresSyncSession {
                        await sync.restoreSession(notesRoot: store.notesRoot.path)
                        await presentUnsavedRecoveryKey()
                    }
                }
        }
        // Pause the SSE stream while backgrounded and re-open it on foreground —
        // a fresh `ready` then drives a catch-up pull. Mirrors Android's
        // onStart/onStop.
        .onChange(of: scenePhase) { _, newPhase in
            switch newPhase {
            case .active:
                let refreshedLocalization = Localization.system()
                localization = refreshedLocalization
                sync.resumeLiveAsync()
                Task { await store.refreshAfterForeground() }
            case .inactive:
                break
            case .background:
                sync.pauseLive()
            @unknown default:
                break
            }
        }
    }

    /// A recovery key not yet confirmed saved comes back at every launch: the
    /// Sync sheet opens and Rust's step there is the save screen. Asked after
    /// the restore, locally and without a request. Skipped when something is
    /// already over the list (the license landing, the crash report), since
    /// SwiftUI drops a sheet presented over another; the next launch, or
    /// opening Sync, shows it then.
    @MainActor
    private func presentUnsavedRecoveryKey() async {
        guard let setup = sync.makeHostedSetup(store.notesRoot.path),
            (try? await setup.hasUnsavedRecoveryKey()) == true,
            navigation.sheet == nil, !AppSheets.modalIsPresented
        else { return }
        navigation.sheet = .sync
    }
}
