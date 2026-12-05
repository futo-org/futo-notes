import Foundation

/// The five pairing calls a connected `SyncClient` makes. Every rule behind them
/// — the invite's crypto, which session may be removed, what each HTTP answer
/// means — is Rust's (`futo_notes_sync::pairing`); the screens only show what
/// these return. A protocol so the tests can stand in for a server.
protocol PairingService: AnyObject {
    func createInvite(access: PairingAccess) async throws -> Invite
    func inviteStatus(id: String) async throws -> InviteStatus
    /// The invite's status once cancelled: `.used` when someone got there first.
    func cancelInvite(id: String) async throws -> InviteStatus
    func accessList() async throws -> AccessList
    func removeAccess(sessionId: String) async throws
}

extension SyncClient: PairingService {}

/// The session pairing calls go through, self-hosted or hosted. A self-hosted
/// password session is a fixed 7 days, so `AccessRemoved` (which Rust raises
/// only for one) usually means it simply expired, not that anyone removed this
/// device: the call then signs in again with the stored password, the way a
/// 401 during sync heals, and is tried once more. A hosted session's refused
/// token is `SignInAgain`: the hosted sign-in-again state, never a retry.
struct PairingSession {
    /// The connected session, or nil.
    let service: () -> PairingService?
    var reauthenticate: () async -> Bool = { false }
    /// Hosted only: ends the refused session so the hosted screen lands on sign-in.
    var signInAgain: () async -> Void = {}
    /// Hosted only: removes a row through the hosted account (this device's own
    /// row signs it out). Answers false when this is not a hosted session.
    var removeHosted: (String) async throws -> Bool = { _ in false }
    /// Whether the connected session is the hosted account's.
    var hosted: () -> Bool = { false }

    var isAvailable: Bool { service() != nil }

    func call<T>(_ body: (PairingService) async throws -> T) async throws -> T {
        guard let current = service() else { throw PairingError.NotConnected }
        do {
            return try await body(current)
        } catch PairingError.AccessRemoved {
            guard await reauthenticate(), let fresh = service() else {
                throw PairingError.AccessRemoved
            }
            return try await body(fresh)
        } catch PairingError.SignInAgain {
            await signInAgain()
            throw PairingError.SignInAgain
        }
    }

    /// Removes one row: through the hosted account on hosted, else the
    /// connected client. Rust refuses a row that is not `removable`. The hosted
    /// route bypasses `call`, so its refused token ends the session here too.
    func remove(sessionId: String) async throws {
        do {
            if try await removeHosted(sessionId) { return }
        } catch HostedError.SignInAgain {
            await signInAgain()
            throw HostedError.SignInAgain
        }
        try await call { try await $0.removeAccess(sessionId: sessionId) }
    }

    /// The app's one sync session.
    @MainActor
    static func live(sync: SyncManager) -> PairingSession {
        PairingSession(
            service: { [weak sync] in
                guard let sync, sync.connected, sync.sessionMode != nil else { return nil }
                return sync.client
            },
            reauthenticate: { [weak sync] in await sync?.reauthenticateSelfHosted() ?? false },
            signInAgain: { [weak sync] in
                await sync?.endHostedSession()
                NotificationCenter.default.post(name: .hostedSessionChanged, object: nil)
            },
            removeHosted: { [weak sync] id in
                guard let sync, sync.sessionMode == .hosted, let root = sync.notesRoot else {
                    return false
                }
                let setup = try HostedSetupClient.forVault(notesRoot: root)
                let outcome = try await sync.revokeHosted(
                    notesRoot: root, setup: setup, sessionId: id)
                if case .signedOut = outcome {
                    NotificationCenter.default.post(name: .hostedSessionChanged, object: nil)
                }
                return true
            },
            hosted: { [weak sync] in sync?.sessionMode == .hosted })
    }
}

/// "Your server" and "Access" on the self-hosted Sync screen, and Devices &
/// access: the server's version and whether it can pair, and everything that
/// can reach the vault. Lives as long as the Sync sheet, so the count on the
/// Access row is the list a pushed screen last loaded.
@MainActor
final class PairingModel: ObservableObject {
    enum AccessLoad {
        case idle
        case loading
        case loaded(AccessList)
        case failed
    }

    /// Nil until the server answered (or when it could not be reached).
    @Published private(set) var info: ServerInfo?
    @Published private(set) var access: AccessLoad = .idle
    /// The removal or cancellation that failed last, as a catalog path.
    @Published var actionError: String?
    @Published private(set) var busy = false

    let session: PairingSession
    private let fetchInfo: (String) async throws -> ServerInfo

    init(
        session: PairingSession,
        fetchInfo: @escaping (String) async throws -> ServerInfo = { url in
            try await serverInfo(serverUrl: url)
        }
    ) {
        self.session = session
        self.fetchInfo = fetchInfo
    }

    /// The live model for the app's one sync session.
    static func live(sync: SyncManager) -> PairingModel {
        PairingModel(session: .live(sync: sync))
    }

    /// Whether the server speaks pairing v1. On self-hosted, unknown until
    /// `GET /` answers, and an unknown server is not offered a button that may
    /// fail. On hosted, `ServerInfo` is not the gate: the access list says
    /// (`pairing`), and pairing is offered until it says otherwise.
    var canPair: Bool {
        if session.hosted() { return accessPairing != false }
        return info?.pairing == true
    }

    /// Hosted only: the pair row and the invites are hidden for a server from
    /// before pairing.
    var pairRowShown: Bool { !session.hosted() || accessPairing != false }

    private var accessPairing: Bool? {
        guard case .loaded(let list) = access else { return nil }
        return list.pairing
    }

    /// Sessions plus unused invites, for the Devices & access row.
    var accessCount: Int? {
        guard case .loaded(let list) = access else { return nil }
        return list.sessions.count + list.invites.count
    }

    func session(id: String) -> AccessSession? {
        guard case .loaded(let list) = access else { return nil }
        return list.sessions.first { $0.id == id }
    }

    /// The server's version and the access list, for the Sync screen.
    func refresh(serverURL: String) async {
        guard session.isAvailable else { return }
        info = try? await fetchInfo(serverURL.trimmingCharacters(in: .whitespacesAndNewlines))
        await loadAccess()
    }

    func loadAccess() async {
        guard session.isAvailable else { return }
        if case .loaded = access {} else { access = .loading }
        do {
            access = .loaded(try await session.call { try await $0.accessList() })
        } catch {
            access = .failed
        }
    }

    /// Removes one row. Rust refuses one that is not `removable`; the screens
    /// never offer it.
    @discardableResult
    func remove(sessionId: String) async -> Bool {
        await act("sync.access.removeFailed") { try await $0.remove(sessionId: sessionId) }
    }

    @discardableResult
    func cancel(inviteId: String) async -> Bool {
        await act("sync.pairing.errorGeneric") {
            _ = try await $0.call { try await $0.cancelInvite(id: inviteId) }
        }
    }

    private func act(
        _ failure: String, _ call: (PairingSession) async throws -> Void
    ) async -> Bool {
        guard session.isAvailable, !busy else { return false }
        busy = true
        defer { busy = false }
        actionError = nil
        do {
            try await call(session)
        } catch {
            actionError = failure
            return false
        }
        await loadAccess()
        return true
    }
}

/// One trip through "Pair a device or agent": choose access, create the invite,
/// wait for it to be used or to expire. Leaving the screen stops the polling and
/// nothing else — the invite stays usable (the contract's "leaving does NOT
/// cancel").
@MainActor
final class InviteFlow: ObservableObject {
    enum Phase {
        case choosing
        case creating
        case waiting(Invite)
        /// The invite was used; the session it made, while it still exists.
        case connected(Invite, AccessSession?)
        case expired
        /// Cancelled here or elsewhere: the screen closes.
        case cancelled
    }

    @Published var access: PairingAccess = .write
    @Published private(set) var phase: Phase = .choosing
    /// Why creating the invite failed, as a catalog path.
    @Published private(set) var error: String?

    let session: PairingSession
    private let pollInterval: Duration

    init(session: PairingSession, pollInterval: Duration = .seconds(2)) {
        self.session = session
        self.pollInterval = pollInterval
    }

    var invite: Invite? {
        switch phase {
        case .waiting(let invite), .connected(let invite, _): invite
        default: nil
        }
    }

    /// Identifies the wait the screen polls for, so a new invite restarts it.
    var waitingID: String? {
        if case .waiting(let invite) = phase { return invite.id }
        return nil
    }

    func create() async {
        switch phase {
        case .choosing, .expired: break
        default: return
        }
        guard session.isAvailable else {
            error = "sync.pairing.errorGeneric"
            return
        }
        error = nil
        phase = .creating
        let access = access
        do {
            phase = .waiting(try await session.call { try await $0.createInvite(access: access) })
        } catch {
            self.error = Self.createFailure(error)
            phase = .choosing
        }
    }

    /// The catalog path for a failed create.
    static func createFailure(_ error: Error) -> String {
        switch error as? PairingError {
        case .Network: "sync.pairing.errorNetwork"
        case .ServerTooOld: "sync.serverInfo.tooOldForPairing"
        default: "sync.pairing.errorGeneric"
        }
    }

    /// Back to the access choice, after an expiry.
    func startOver() {
        phase = .choosing
        error = nil
    }

    /// Cancels the invite. The screen closes only when the server says it is
    /// cancelled or expired; an invite used meanwhile shows "Invite used", and
    /// a failed call keeps the invite on screen with the error.
    func cancel() async {
        guard let invite = invite, case .waiting = phase else { return }
        do {
            let status = try await session.call { try await $0.cancelInvite(id: invite.id) }
            error = nil
            if case .used(let used) = status {
                phase = .connected(invite, used)
            } else {
                phase = .cancelled
            }
        } catch {
            self.error = Self.createFailure(error)
        }
    }

    /// Polls the invite every `pollInterval` until it is no longer pending. Runs
    /// in the screen's `.task`, so it stops when the screen goes away.
    func watch() async {
        while case .waiting(let invite) = phase, !Task.isCancelled {
            try? await Task.sleep(for: pollInterval)
            guard !Task.isCancelled, case .waiting = phase, session.isAvailable else { return }
            // A failed poll (offline for a moment) is just tried again.
            guard let status = try? await session.call({ try await $0.inviteStatus(id: invite.id) })
            else { continue }
            apply(status, to: invite)
        }
    }

    func apply(_ status: InviteStatus, to invite: Invite) {
        guard case .waiting(let current) = phase, current.id == invite.id else { return }
        switch status {
        case .pending: break
        case .used(let session): phase = .connected(invite, session)
        case .expired: phase = .expired
        case .cancelled: phase = .cancelled
        }
    }
}

/// How the pairing screens word their data. The values are the server's — a
/// device name and an IP verbatim — and the sentences around them the catalog's.
enum PairingText {
    /// The prompt pasted to an agent: the catalog's sentence with the CLI's
    /// page, the link and the invite's lifetime filled in.
    static func prompt(for invite: Invite, localization: Localization) -> String {
        localization.localizedText(
            invite.access == .read ? "sync.pairing.promptRead" : "sync.pairing.promptWrite",
            arguments: [
                "cliUrl": pairingCliInfoUrl(),
                "link": invite.link,
                "minutes": Int(pairingInviteMinutes()),
            ])
    }

    /// "Read · all notes" / "Read and write · all notes".
    static func accessLabel(_ access: SessionAccess) -> String {
        access == .read ? "sync.access.accessRead" : "sync.access.accessWrite"
    }

    static func name(_ session: AccessSession, localization: Localization) -> String {
        session.deviceName ?? localization.localizedText("sync.access.unnamedDevice")
    }

    /// Devices (this one first) and agents, each in the server's most recently
    /// used order.
    static func split(_ sessions: [AccessSession]) -> (
        devices: [AccessSession], agents: [AccessSession]
    ) {
        let devices = sessions.filter { $0.kind == .device }
        return (
            devices.filter(\.current) + devices.filter { !$0.current },
            sessions.filter { $0.kind == .agent }
        )
    }

    private static let formats: [ISO8601DateFormatter] = {
        let fractional = ISO8601DateFormatter()
        fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let whole = ISO8601DateFormatter()
        whole.formatOptions = [.withInternetDateTime]
        return [fractional, whole]
    }()

    /// The server's RFC 3339 timestamp in milliseconds since 1970, or nil.
    static func millis(_ timestamp: String) -> Double? {
        formats.lazy.compactMap { $0.date(from: timestamp) }.first.map {
            $0.timeIntervalSince1970 * 1_000
        }
    }

    /// "5 minutes ago", "In 12 minutes"; the raw string if the server sent something else.
    static func relative(_ timestamp: String, localization: Localization) -> String {
        millis(timestamp).map(localization.localizedRelativeTime) ?? timestamp
    }

    /// Whole minutes until `expiresAt`, rounded up and never under one: an
    /// unused invite's "Expires in 12 minutes".
    static func minutesLeft(_ expiresAt: String, now: Date = Date()) -> Int {
        max(1, (pairingSecondsRemaining(until: expiresAt, now: now) + 59) / 60)
    }

    /// "Today 2:14 PM".
    static func dateTime(_ timestamp: String, localization: Localization) -> String {
        millis(timestamp).map(localization.localizedDateTime) ?? timestamp
    }
}
