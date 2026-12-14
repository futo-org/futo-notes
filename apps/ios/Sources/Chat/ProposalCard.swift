import SwiftUI

/// The proposed-changes card: diff, approve, reject, undo.
struct ProposalCard: View {
    let row: ChatProposalRow
    @ObservedObject var model: ChatModel
    @EnvironmentObject private var navigation: AppNavigation
    @State private var rejecting = false
    @State private var reason = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Proposed changes").font(.headline)
            if !row.proposal.summary.isEmpty {
                Text(row.proposal.summary)
            }
            ForEach(Array(row.proposal.operations.enumerated()), id: \.offset) { _, operation in
                ProposalOperationView(operation: operation)
            }
            status
            if let banner = model.banner, row.status == .pending || isApplied {
                Text(banner).font(.footnote).foregroundStyle(Theme.danger)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
        .puppetVerbs { puppetVerbs }
    }

    /// Approve and Reject, on the card that is waiting for them. Undo is a verb of the chat
    /// screen, which knows every applied card.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        guard row.status == .pending, !model.working, navigation.sheet == nil else { return [] }
        return [
            PuppetVerbs.Verb("ApproveProposal") { _ in
                await model.approve()
                if let banner = model.banner { throw PuppetVerbRefusal(409, banner) }
                return [:]
            },
            PuppetVerbs.Verb("RejectProposal", optional: ["reason"]) { arguments in
                model.reject(reason: arguments["reason"] as? String)
                rejecting = false
                if let banner = model.banner { throw PuppetVerbRefusal(409, banner) }
                return [:]
            },
            PuppetVerbs.Verb("DismissProposal") { model.stop() },
        ]
    }

    private var isApplied: Bool {
        if case .applied = row.status { return true }
        return false
    }

    @ViewBuilder
    private var status: some View {
        switch row.status {
        case .pending:
            pendingControls
        case .applied(let applied, let total, let failure):
            VStack(alignment: .leading, spacing: 6) {
                if let failure {
                    Text("Applied \(String(applied)) of \(String(total)) — failed: \(failure)")
                } else {
                    Text("Applied").foregroundStyle(.secondary)
                }
                Button("Undo") {
                    Task { await model.undo(proposalId: row.proposal.id) }
                }
                .buttonStyle(.bordered)
                .disabled(model.working || model.undoing.contains(row.proposal.id))
            }
        case .undone(let skipped):
            VStack(alignment: .leading, spacing: 4) {
                Text("Undone").foregroundStyle(.secondary)
                ForEach(skipped, id: \.id) { note in
                    Text("Skipped \(note.id): \(note.reason)").font(.footnote)
                }
            }
        case .recovered(let operations):
            // No Undo after a crash: nothing proves a note still holds only the agent's change.
            VStack(alignment: .leading, spacing: 4) {
                Text("Applying was cut off. Undo is not available.").foregroundStyle(.secondary)
                ForEach(Array(operations.enumerated()), id: \.offset) { _, operation in
                    Text("\(Self.outcome(operation.outcome)): \(operation.op) \(operation.id)")
                        .font(.footnote)
                }
            }
        case .rejected(let reason):
            Text(reason.map { "Rejected: \($0)" } ?? "Rejected").foregroundStyle(.secondary)
        case .dismissed:
            Text("Dismissed").foregroundStyle(.secondary)
        }
    }

    private static func outcome(_ outcome: ChatRecoveredOutcome) -> String {
        switch outcome {
        case .applied: return "Applied"
        case .notApplied: return "Not applied"
        case .uncertain: return "Could not tell"
        }
    }

    private var pendingControls: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Button("Approve all") {
                    Task { await model.approve() }
                }
                .buttonStyle(.borderedProminent)
                Button("Reject") { rejecting = true }
                    .buttonStyle(.bordered)
                    .disabled(rejecting)
                // Ends the run without an answer to the model, as Stop does while it streams.
                Button("Dismiss") { model.stop() }
                    .buttonStyle(.bordered)
            }
            .disabled(model.working)
            if rejecting {
                TextField("Reason (optional)", text: $reason)
                    .textFieldStyle(.roundedBorder)
                Button("Send rejection") {
                    model.reject(reason: reason)
                    rejecting = false
                }
                .buttonStyle(.bordered)
                .disabled(model.working)
            }
        }
    }
}

private struct ProposalOperationView: View {
    let operation: ChatOperation

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            switch operation.kind {
            case .create:
                Text("Create \(Text(operation.title).bold()) in \(folderName(operation.folder))")
                if let content = operation.content {
                    mono(content)
                }
            case .edit:
                Text("Edit \(Text(operation.title).bold()) in \(folderName(operation.folder))")
                diff
            case .delete:
                Text("Delete \(Text(operation.title).bold()) in \(folderName(operation.folder))")
                    .foregroundStyle(Theme.danger)
                if let content = operation.content {
                    mono(content.isEmpty ? "(empty note)" : content)
                }
            case .rename:
                let old = Text(operation.title).bold()
                let new = Text(operation.newTitle ?? operation.title).bold()
                Text("Rename \(old) → \(new) in \(folderName(operation.folder))")
            case .move:
                let title = Text(operation.title).bold()
                let from = folderName(operation.folder)
                let to = folderName(operation.newFolder ?? operation.folder)
                Text("Move \(title): \(from) → \(to)")
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func folderName(_ folder: String) -> String {
        folder.isEmpty ? "the top level" : folder
    }

    private func mono(_ text: String) -> some View {
        Text(text)
            .font(.system(.caption, design: .monospaced))
            .frame(maxWidth: .infinity, alignment: .leading)
            .textSelection(.enabled)
    }

    private var diff: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(operation.diff.enumerated()), id: \.offset) { _, line in
                Text(prefix(line.kind) + line.text)
                    .font(.system(.caption, design: .monospaced))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(tint(line.kind))
            }
        }
        .textSelection(.enabled)
    }

    private func prefix(_ kind: ChatDiffKind) -> String {
        switch kind {
        case .added: return "+ "
        case .removed: return "− "
        case .context: return "  "
        case .gap: return "⋯"
        }
    }

    private func tint(_ kind: ChatDiffKind) -> Color {
        switch kind {
        case .added: return Color.green.opacity(0.2)
        case .removed: return Color.red.opacity(0.2)
        case .context, .gap: return Color.clear
        }
    }
}
