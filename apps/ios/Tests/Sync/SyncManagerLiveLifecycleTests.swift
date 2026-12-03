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
        manager.client = SyncClient(notesRoot: root, serverUrl: "http://127.0.0.1:1")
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

    private func yieldUntil(_ done: () -> Bool) async {
        for _ in 0..<200 where !done() {
            try? await Task.sleep(nanoseconds: 5_000_000)
        }
    }
}

/// The engine client, as far as the manager can tell: graceful stops wait until
/// released, a manual sync waits until finished and then fails, starts are counted.
private final class StandInSyncClient: SyncClient, @unchecked Sendable {
    private let lock = NSLock()
    private var startCount = 0
    private var stopsReleased = false
    private var stopWaiters: [CheckedContinuation<Void, Never>] = []
    private var syncWaiter: CheckedContinuation<Void, Never>?
    private var syncFinished = false

    init() { super.init(noHandle: SyncClient.NoHandle()) }
    required init(unsafeFromHandle handle: UInt64) { fatalError("not a Rust object") }

    var starts: Int { lock.withLock { startCount } }

    override func startLive(listener: SyncEventListener) async throws {
        lock.withLock { startCount += 1 }
    }

    override func stopLiveAndWait() async {
        await withCheckedContinuation { waiter in
            let released = lock.withLock {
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
