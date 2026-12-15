import Foundation
import Testing

@testable import FutoNotesNative

/// Live sync never starts while the app is in the background (live-sync.md).
///
/// A connect runs its first cycle before it goes live, so the app can be
/// backgrounded in between: `pauseLive` stops live sync first, and the
/// `startLive` that follows must not reopen the stream in the background —
/// Rust saw the stop first and cannot know the start was meant to stay
/// stopped. `startLive` is where every path converges (`afterConnect` and
/// `resumeLiveAsync`); a start that goes ahead adopts a live listener first.
@Suite("Live sync and the app lifecycle")
@MainActor
struct SyncManagerLiveLifecycleTests {
    private let root = NSTemporaryDirectory() + "sync-manager-live-lifecycle-tests"

    /// A session as `afterConnect` leaves it just before going live. The
    /// client reaches no server: these check only whether a start is made.
    private func aConnectedManager() -> SyncManager {
        let manager = SyncManager()
        let client = StandInSyncClient()
        client.releaseStops()
        manager.client = client
        manager.connected = true
        return manager
    }

    @Test("a live start that lands after the app went to the background does nothing")
    func noLiveStartInTheBackground() async {
        let manager = aConnectedManager()

        manager.pauseLive()
        await manager.startLive()

        #expect(manager.liveListener == nil, "live sync started in the background")
    }

    @Test("back in the foreground, live sync starts again")
    func liveStartsAgainInTheForeground() async {
        let manager = aConnectedManager()
        manager.pauseLive()

        manager.resumeLiveAsync()
        await manager.startLive()
        // Only the newest of the two starts goes ahead; wait for it too.
        await manager.waitUntilIdle()

        #expect(manager.liveListener != nil)
    }

    /// Two quick background → foreground bounces: the start queued behind the
    /// first pause is superseded, so only one start reaches the engine (a second
    /// would replace the first's live task and could cut off its upload).
    @Test("two quick background bounces make one live start")
    func twoBouncesMakeOneStart() async {
        let client = StandInSyncClient()
        let manager = SyncManager()
        manager.client = client
        manager.connected = true

        manager.pauseLive()
        manager.resumeLiveAsync()
        manager.pauseLive()
        manager.resumeLiveAsync()
        await yieldUntil { manager.liveStartsInFlight == 2 }
        client.releaseStops()
        await yieldUntil { manager.liveStartsInFlight == 0 }

        #expect(client.starts == 1)
    }

    /// A manual sync still busy when the app came back made the foreground skip
    /// its live start; finishing that sync starts live sync.
    @Test("a manual sync that finishes in the foreground restarts live sync")
    func manualSyncRestartsLive() async {
        let client = StandInSyncClient()
        client.releaseStops()
        let manager = SyncManager()
        manager.client = client
        manager.connected = true
        let sync = Task { await manager.syncNow() }
        await yieldUntil { manager.busy }

        manager.pauseLive()
        manager.resumeLiveAsync()
        #expect(client.starts == 0, "the foreground started live sync while busy")
        client.finishSync()
        await sync.value
        await yieldUntil { client.starts == 1 }

        #expect(client.starts == 1)
    }

    @Test("a vanished notes folder ends the session, and the folder is not recreated before")
    func missingFolderDropsTheSession() async {
        let client = StandInSyncClient()
        let manager = SyncManager()
        manager.client = client
        manager.connected = true

        manager.haltForMissingNotesFolder()
        await yieldUntil { client.stopCalls == 1 }
        #expect(manager.client != nil, "the session was dropped before live sync stopped")

        client.releaseStops()
        await manager.waitUntilHalted()
        #expect(manager.client == nil)
        #expect(!manager.connected)
    }

    @Test("while the notes folder is gone nothing connects, syncs or goes live")
    func missingFolderHaltsSync() async {
        let manager = aConnectedManager()
        manager.haltForMissingNotesFolder()
        await manager.waitUntilHalted()

        manager.client = SyncClient(notesRoot: root, serverUrl: "http://127.0.0.1:1")
        manager.connected = true
        await manager.startLive()
        await manager.syncNow()
        await manager.connectAndSync(notesRoot: root, password: "x")

        #expect(manager.liveListener == nil, "live sync started over a missing folder")
        #expect(!manager.busy)
        #expect(manager.statusMessage.path == "sync.status.notConnected")
    }

    @Test("when the folder is back, sync may start again")
    func resumesWhenTheFolderIsBack() async {
        let manager = aConnectedManager()
        manager.haltForMissingNotesFolder()
        await manager.waitUntilHalted()

        manager.finishMissingNotesFolderRecovery()
        manager.client = StandInSyncClient()
        manager.connected = true
        await manager.startLive()

        #expect(manager.liveListener != nil)
    }

    /// The saved password belongs to the server saved with it. A login to another server that
    /// failed must not leave that server's address behind: the next automatic restore would send
    /// the saved password there.
    @Test("a failed connect to another server leaves the saved server alone")
    func aFailedLoginKeepsTheSavedServer() async {
        let key = "futo.serverURL"
        let previousURL = UserDefaults.standard.object(forKey: key)
        let previousPassword = Keychain.syncPassword
        defer {
            UserDefaults.standard.set(previousURL, forKey: key)
            Keychain.syncPassword = previousPassword
        }
        UserDefaults.standard.set("http://server-a.invalid", forKey: key)
        Keychain.syncPassword = "password for server A"
        let manager = SyncManager()
        manager.makeClient = { _, _ in PasswordConnectClient() }

        await manager.connectAndSync(
            notesRoot: root, password: "wrong", url: "http://server-b.invalid")

        #expect(!manager.connected)
        #expect(UserDefaults.standard.string(forKey: key) == "http://server-a.invalid")
        #expect(Keychain.syncPassword == "password for server A")

        manager.makeClient = { _, _ in PasswordConnectClient(acceptsPassword: true) }
        await manager.connectAndSync(
            notesRoot: root, password: "right", url: "http://server-b.invalid")

        #expect(UserDefaults.standard.string(forKey: key) == "http://server-b.invalid")
        #expect(Keychain.syncPassword == "right")
    }

    private func yieldUntil(_ done: () -> Bool) async {
        for _ in 0..<200 where !done() {
            try? await Task.sleep(nanoseconds: 5_000_000)
        }
    }
}

private final class PasswordConnectClient: SyncClient, @unchecked Sendable {
    private let acceptsPassword: Bool

    init(acceptsPassword: Bool = false) {
        self.acceptsPassword = acceptsPassword
        super.init(noHandle: SyncClient.NoHandle())
    }

    required init(unsafeFromHandle handle: UInt64) { fatalError("not a Rust object") }

    override func connect(password: String) async throws -> ConnectInfo {
        guard acceptsPassword else { throw SyncError.Auth("wrong password") }
        return ConnectInfo(userId: "user", collectionId: "collection", authMode: "password")
    }

    override func syncNow() async throws -> SyncSummary {
        SyncSummary(
            uploaded: 0, downloaded: 0, deleted: 0, conflicts: 0, localWritesApplied: 0,
            failures: [], failureMessage: nil, updatedIds: [], deletedIds: [],
            peerUpdatedIds: [], peerDeletedIds: [], renamed: [], writeRefusal: nil)
    }

    override func startLive(listener: SyncEventListener) async throws {}
}

/// The engine client, as far as the manager can tell: graceful stops wait until
/// released, a manual sync waits until finished and then fails, starts are counted.
private final class StandInSyncClient: SyncClient, @unchecked Sendable {
    private let lock = NSLock()
    private var startCount = 0
    private var stopCount = 0
    private var stopsReleased = false
    private var stopWaiters: [CheckedContinuation<Void, Never>] = []
    private var syncWaiter: CheckedContinuation<Void, Never>?
    private var syncFinished = false

    init() { super.init(noHandle: SyncClient.NoHandle()) }
    required init(unsafeFromHandle handle: UInt64) { fatalError("not a Rust object") }

    var starts: Int { lock.withLock { startCount } }
    var stopCalls: Int { lock.withLock { stopCount } }

    override func startLive(listener: SyncEventListener) async throws {
        lock.withLock { startCount += 1 }
    }

    override func stopLiveAndWait() async {
        await withCheckedContinuation { waiter in
            let released = lock.withLock {
                stopCount += 1
                if !stopsReleased { stopWaiters.append(waiter) }
                return stopsReleased
            }
            if released { waiter.resume() }
        }
    }

    func releaseStops() {
        let waiters = lock.withLock {
            stopsReleased = true
            defer { stopWaiters.removeAll() }
            return stopWaiters
        }
        for waiter in waiters { waiter.resume() }
    }

    override func syncNow() async throws -> SyncSummary {
        await withCheckedContinuation { waiter in
            let finished = lock.withLock {
                if !syncFinished { syncWaiter = waiter }
                return syncFinished
            }
            if finished { waiter.resume() }
        }
        throw SyncError.Http("offline")
    }

    func finishSync() {
        let waiter = lock.withLock {
            syncFinished = true
            defer { syncWaiter = nil }
            return syncWaiter
        }
        waiter?.resume()
    }
}
