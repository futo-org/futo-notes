import Foundation
import Testing

@testable import FutoNotesNative

/// A server's pairing answers, scripted. Every rule behind them is Rust's; these
/// tests hold the shell to showing what Rust returns.
private final class StandInPairingService: PairingService {
    var created: [PairingAccess] = []
    var createError: Error?
    var statuses: [InviteStatus] = []
    var cancelled: [String] = []
    /// What cancelling answers, or fails with.
    var cancelAnswer: InviteStatus = .cancelled
    var cancelError: Error?
    var removed: [String] = []
    var list = AccessList(sessions: [], invites: [], pairing: true)
    /// The server answers 401 to this session (its 7 days ran out).
    var expired = false
    /// What a refused session answers with: a self-hosted password session's
    /// `AccessRemoved`, or a hosted one's `SignInAgain`.
    var expiredError: PairingError = .AccessRemoved

    func createInvite(access: PairingAccess) async throws -> Invite {
        if let createError { throw createError }
        created.append(access)
        return invite(access: access)
    }

    func inviteStatus(id: String) async throws -> InviteStatus {
        statuses.isEmpty ? .pending : statuses.removeFirst()
    }

    func cancelInvite(id: String) async throws -> InviteStatus {
        if let cancelError { throw cancelError }
        cancelled.append(id)
        return cancelAnswer
    }

    func accessList() async throws -> AccessList {
        if expired { throw expiredError }
        return list
    }

    func removeAccess(sessionId: String) async throws {
        removed.append(sessionId)
        list = AccessList(
            sessions: list.sessions.filter { $0.id != sessionId }, invites: list.invites,
            pairing: list.pairing)
    }
}

private func invite(access: PairingAccess = .write) -> Invite {
    Invite(
        id: "inv-1", link: "https://notes.example.com/pair/TOKEN#SECRET", access: access,
        createdAt: "2026-11-19T20:14:00Z", expiresAt: "2026-11-19T20:44:00Z")
}

private func session(
    _ id: String, kind: SessionKind, access: SessionAccess = .full, name: String? = nil,
    current: Bool = false, removable: Bool? = nil
) -> AccessSession {
    AccessSession(
        id: id, kind: kind, access: access, deviceName: name,
        createdAt: "2026-11-19T20:14:00Z", lastUsedAt: "2026-11-19T20:15:00Z",
        expiresAt: "2026-11-26T20:14:00Z", ip: "203.0.113.24", userAgent: "",
        current: current, removable: removable ?? (kind == .agent))
}

@MainActor
@Suite("Agent pairing on a self-hosted server")
struct PairingModelTests {
    private let english = Localization.system(
        requestedLanguageTags: ["en"], regionalLanguageTag: "en-US")

    @Test("write is chosen up front, and creating the invite shows it")
    func createsTheChosenInvite() async {
        let server = StandInPairingService()
        let flow = InviteFlow(session: PairingSession(service: { server }))
        #expect(flow.access == .write)
        flow.access = .read
        await flow.create()
        #expect(server.created == [.read])
        #expect(flow.waitingID == "inv-1")
    }

    @Test("a failed create stays on the choice and names why")
    func failedCreate() async {
        let server = StandInPairingService()
        server.createError = PairingError.Network(reason: "offline")
        let flow = InviteFlow(session: PairingSession(service: { server }))
        await flow.create()
        #expect(flow.waitingID == nil)
        #expect(flow.error == "sync.pairing.errorNetwork")
        #expect(
            InviteFlow.createFailure(PairingError.ServerTooOld)
                == "sync.serverInfo.tooOldForPairing")
        #expect(InviteFlow.createFailure(PairingError.Forbidden) == "sync.pairing.errorGeneric")
    }

    @Test("polling carries on while pending and stops on the session the invite made")
    func pollsUntilUsed() async {
        let server = StandInPairingService()
        let agent = session("s-agent", kind: .agent, access: .write, name: "dots agent on jfedora")
        server.statuses = [.pending, .used(session: agent)]
        let flow = InviteFlow(
            session: PairingSession(service: { server }), pollInterval: .milliseconds(1))
        await flow.create()
        await flow.watch()
        guard case .connected(let used, let connected) = flow.phase else {
            Issue.record("expected the connected view, got \(flow.phase)")
            return
        }
        #expect(used.id == "inv-1")
        #expect(connected?.deviceName == "dots agent on jfedora")
        #expect(server.statuses.isEmpty)
    }

    @Test("an expired invite offers a new one; a cancelled one closes the screen")
    func expiredAndCancelled() async {
        let server = StandInPairingService()
        let flow = InviteFlow(session: PairingSession(service: { server }))
        await flow.create()
        flow.apply(.expired, to: invite())
        guard case .expired = flow.phase else {
            Issue.record("expected expired, got \(flow.phase)")
            return
        }
        flow.startOver()
        await flow.create()
        await flow.cancel()
        #expect(server.cancelled == ["inv-1"])
        guard case .cancelled = flow.phase else {
            Issue.record("expected cancelled, got \(flow.phase)")
            return
        }
    }

    @Test("an answer about another invite changes nothing")
    func staleAnswerIgnored() async {
        let server = StandInPairingService()
        let flow = InviteFlow(session: PairingSession(service: { server }))
        await flow.create()
        let other = Invite(
            id: "other", link: "", access: .read, createdAt: "", expiresAt: "")
        flow.apply(.expired, to: other)
        #expect(flow.waitingID == "inv-1")
    }

    @Test("the prompt carries the CLI page, the link and the invite's lifetime")
    func promptText() {
        let write = PairingText.prompt(for: invite(access: .write), localization: english)
        #expect(write.contains("https://notes.example.com/pair/TOKEN#SECRET"))
        #expect(write.contains(pairingCliInfoUrl()))
        #expect(write.contains("expires in 30 minutes"))
        #expect(write.contains("read and write access"))
        let read = PairingText.prompt(for: invite(access: .read), localization: english)
        #expect(read.contains("read-only access"))
    }

    @Test("Devices & access: this device first, agents apart, and the row counts invites too")
    func accessList() async {
        let server = StandInPairingService()
        server.list = AccessList(
            sessions: [
                session("s-mac", kind: .device, name: "MacBook Pro"),
                session("s-agent", kind: .agent, access: .read, name: nil),
                session("s-phone", kind: .device, name: "Justin's iPhone", current: true),
            ],
            invites: [
                PendingInvite(
                    id: "inv-2", access: .read, createdAt: "2026-11-19T20:14:00Z",
                    expiresAt: "2026-11-19T20:44:00Z")
            ], pairing: true)
        let model = PairingModel(
            session: PairingSession(service: { server }),
            fetchInfo: { _ in ServerInfo(version: "", authMode: "password", pairing: true) })
        await model.refresh(serverURL: " http://localhost:3005 ")
        #expect(model.canPair)
        #expect(model.info?.version == "")
        #expect(model.accessCount == 4)

        let split = PairingText.split(server.list.sessions)
        #expect(split.devices.map(\.id) == ["s-phone", "s-mac"])
        #expect(split.agents.map(\.id) == ["s-agent"])
        #expect(PairingText.name(split.agents[0], localization: english) == "Unnamed device")
        // An unused invite's minutes left: rounded up, never under one.
        let now = ISO8601DateFormatter().date(from: "2026-11-19T20:31:30Z")!
        #expect(PairingText.minutesLeft("2026-11-19T20:44:00Z", now: now) == 13)
        #expect(PairingText.minutesLeft("2026-11-19T20:00:00Z", now: now) == 1)
        #expect(
            english.localizedText("sync.access.inviteExpires", arguments: ["minutes": 13])
                == "Expires in 13 minutes")

        #expect(await model.remove(sessionId: "s-agent"))
        #expect(server.removed == ["s-agent"])
        #expect(model.accessCount == 3)
        #expect(model.session(id: "s-agent") == nil)
    }

    @Test("a server without pairing is not offered the button, and no session means no calls")
    func tooOldOrDisconnected() async {
        let model = PairingModel(
            session: PairingSession(service: { StandInPairingService() }),
            fetchInfo: { _ in ServerInfo(version: "0.7.1", authMode: "password", pairing: false) })
        await model.refresh(serverURL: "http://localhost:3005")
        #expect(!model.canPair)

        let disconnected = PairingModel(
            session: PairingSession(service: { nil }),
            fetchInfo: { _ in
                Issue.record("no server call without a self-hosted session")
                return ServerInfo(version: "", authMode: "", pairing: true)
            })
        await disconnected.refresh(serverURL: "http://localhost:3005")
        #expect(disconnected.info == nil)
        #expect(disconnected.accessCount == nil)
    }

    @Test("an expired app session signs in again and the call is tried once more")
    func expiredSessionReauthenticates() async {
        let stale = StandInPairingService()
        stale.expired = true
        let fresh = StandInPairingService()
        fresh.list = AccessList(
            sessions: [session("s-phone", kind: .device, current: true)], invites: [],
            pairing: true)
        var current = stale
        var signIns = 0
        let model = PairingModel(
            session: PairingSession(
                service: { current },
                reauthenticate: {
                    signIns += 1
                    current = fresh
                    return true
                }))
        await model.loadAccess()
        #expect(signIns == 1)
        #expect(model.accessCount == 1)

        // Signing in again did not help: the error shows, once.
        let refused = PairingModel(
            session: PairingSession(service: { stale }, reauthenticate: { false }))
        await refused.loadAccess()
        guard case .failed = refused.access else {
            Issue.record("expected the load to fail, got \(refused.access)")
            return
        }
    }

    @Test("a hosted session's refused token ends it for sign-in and is never retried")
    func hostedSignInAgain() async {
        let stale = StandInPairingService()
        stale.expired = true
        stale.expiredError = .SignInAgain
        var signIns = 0
        var endedHosted = 0
        let model = PairingModel(
            session: PairingSession(
                service: { stale },
                reauthenticate: {
                    signIns += 1
                    return true
                },
                signInAgain: { endedHosted += 1 }))
        await model.loadAccess()
        #expect(signIns == 0)
        #expect(endedHosted == 1)
        guard case .failed = model.access else {
            Issue.record("expected the load to fail, got \(model.access)")
            return
        }
    }

    @Test("on hosted a row is removed through the hosted account, not the sync client")
    func hostedRemovalGoesThroughTheAccount() async {
        let server = StandInPairingService()
        server.list = AccessList(
            sessions: [
                session("s-mac", kind: .device, name: "Mac", removable: true),
                session("s-agent", kind: .agent, name: "dots"),
            ], invites: [], pairing: true)
        var revoked: [String] = []
        let model = PairingModel(
            session: PairingSession(
                service: { server },
                removeHosted: { id in
                    revoked.append(id)
                    return true
                }))
        await model.loadAccess()
        let removed = await model.remove(sessionId: "s-mac")
        #expect(removed)
        #expect(revoked == ["s-mac"])
        #expect(server.removed.isEmpty)
    }

    @Test("a hosted removal refused with 401 ends the hosted session, like the pairing calls")
    func hostedRemovalSignInAgain() async {
        var endedHosted = 0
        let model = PairingModel(
            session: PairingSession(
                service: { StandInPairingService() },
                signInAgain: { endedHosted += 1 },
                removeHosted: { _ in throw HostedError.SignInAgain }))
        let removed = await model.remove(sessionId: "s-mac")
        #expect(!removed)
        #expect(endedHosted == 1)
        #expect(model.actionError == "sync.access.removeFailed")
    }

    @Test("cancelling closes the screen on cancelled or expired, shows used, and keeps it on error")
    func cancelAnswers() async {
        let server = StandInPairingService()
        let flow = InviteFlow(session: PairingSession(service: { server }))
        await flow.create()
        server.cancelAnswer = .expired
        await flow.cancel()
        guard case .cancelled = flow.phase else {
            Issue.record("expected the screen to close, got \(flow.phase)")
            return
        }

        flow.startOver()
        await flow.create()
        let agent = session("s-agent", kind: .agent, access: .write, name: "dots")
        server.cancelAnswer = .used(session: agent)
        await flow.cancel()
        guard case .connected(_, let used?) = flow.phase else {
            Issue.record("expected Invite used, got \(flow.phase)")
            return
        }
        #expect(used.id == "s-agent")

        flow.startOver()
        await flow.create()
        server.cancelError = PairingError.Network(reason: "offline")
        await flow.cancel()
        #expect(flow.waitingID == "inv-1")
        #expect(flow.error == "sync.pairing.errorNetwork")
    }

    @Test("on hosted, pairing is offered until the access list says the server predates it")
    func hostedPairingFlag() async {
        let server = StandInPairingService()
        let model = PairingModel(
            session: PairingSession(service: { server }, hosted: { true }),
            fetchInfo: { _ in throw PairingError.Network(reason: "no GET /") })
        #expect(model.canPair && model.pairRowShown)
        await model.refresh(serverURL: "https://hosted.example.com")
        #expect(model.canPair && model.pairRowShown)
        server.list = AccessList(sessions: [], invites: [], pairing: false)
        await model.loadAccess()
        #expect(!model.canPair && !model.pairRowShown)
    }
}
