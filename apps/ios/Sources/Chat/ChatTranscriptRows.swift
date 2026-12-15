import SwiftUI

/// The transcript: one view per row kind.
struct ChatTranscriptRows: View {
    @ObservedObject var model: ChatModel

    var body: some View {
        ForEach(model.rows) { row in
            switch row {
            case .user(let user):
                ChatUserBubble(text: user.text)
            case .reply(let reply):
                ChatReplyView(
                    reply: reply, canRetry: row.id == model.rows.last?.id, model: model)
            case .tool(let tool):
                ChatToolRowView(tool: tool)
            case .proposal(let proposal):
                ProposalCard(row: proposal, model: model)
            case .failure(let failure):
                ChatFailureView(
                    failure: failure.failure, canRetry: row.id == model.rows.last?.id, model: model)
            case .paused(let paused):
                ChatPausedView(
                    calls: paused.calls, canContinue: row.id == model.continuableRowId,
                    model: model)
            case .notice(let notice):
                Text(notice.text)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }
}

struct ChatUserBubble: View {
    let text: String

    var body: some View {
        Text(text)
            .textSelection(.enabled)
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(Theme.surface, in: RoundedRectangle(cornerRadius: 14))
            .frame(maxWidth: .infinity, alignment: .trailing)
            .padding(.leading, 40)
    }
}

struct ChatReplyView: View {
    let reply: ChatReplyRow
    let canRetry: Bool
    @ObservedObject var model: ChatModel

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if !reply.reasoning.isEmpty {
                DisclosureGroup("Reasoning") {
                    Text(reply.reasoning)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .textSelection(.enabled)
                }
                .font(.footnote)
                .foregroundStyle(.secondary)
            }
            if !reply.text.isEmpty {
                ChatMarkdownText(text: reply.text)
            }
            if let label = endLabel {
                Text(label).font(.caption).foregroundStyle(.secondary)
            }
            if reply.end == .interrupted && canRetry && !model.working {
                Button("Retry") { model.resume() }.buttonStyle(.bordered)
            }
            if let usage = reply.usage {
                Text(Self.footer(usage)).font(.caption).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var endLabel: String? {
        switch reply.end {
        case .stopped: return "Stopped"
        case .interrupted: return "Interrupted"
        case .failed: return "Failed"
        case .streaming, .complete: return nil
        }
    }

    /// "model · 1,234 in · 56 out (12 reasoning) · $0.0012 · 3.4 s".
    static func footer(_ usage: ChatUsage) -> String {
        var out =
            "\(Int(usage.promptTokens).formatted()) in · \(Int(usage.completionTokens).formatted()) out"
        if usage.reasoningTokens > 0 {
            out += " (\(Int(usage.reasoningTokens).formatted()) reasoning)"
        }
        var parts = [usage.model, out]
        if let cost = usage.cost { parts.append(String(format: "$%.4f", cost)) }
        parts.append(String(format: "%.1f s", Double(usage.elapsedMs) / 1000))
        if let reason = usage.finishReason, reason != "stop", reason != "tool_calls" {
            parts.append(reason)
        }
        return parts.joined(separator: " · ")
    }
}

struct ChatToolRowView: View {
    let tool: ChatToolRow
    @State private var expanded = false

    var body: some View {
        DisclosureGroup(isExpanded: $expanded) {
            Text(tool.result ?? "Running…")
                .font(.system(.caption, design: .monospaced))
                .frame(maxWidth: .infinity, alignment: .leading)
                .textSelection(.enabled)
        } label: {
            Text(Self.label(for: tool))
                .font(.system(.caption, design: .monospaced))
                .lineLimit(2)
                .foregroundStyle(.secondary)
        }
        .padding(8)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 8))
    }

    /// fetch_page reads as what happened, from its result: "Reading host…" while it runs,
    /// "Read host" once a page came back, "Stopped reading host" when the user stopped
    /// it, and "Could not read host" for any other result (an error). Arguments without
    /// a URL host read as "page". Every other tool shows `name(args)`.
    static func label(for tool: ChatToolRow) -> String {
        guard tool.name == "fetch_page" else { return "\(tool.name)(\(tool.arguments))" }
        let url = jsonObject(tool.arguments)?["url"] as? String
        let host = url.flatMap(URL.init(string:))?.host.flatMap { $0.isEmpty ? nil : $0 } ?? "page"
        guard let result = tool.result else { return "Reading \(host)…" }
        let answer = jsonObject(result)
        if answer?["text"] is String { return "Read \(host)" }
        if answer?["status"] as? String == "cancelled" { return "Stopped reading \(host)" }
        return "Could not read \(host)"
    }

    private static func jsonObject(_ text: String) -> [String: Any]? {
        try? JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any]
    }
}

struct ChatFailureView: View {
    let failure: ChatFailure
    let canRetry: Bool
    @ObservedObject var model: ChatModel

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(headline).foregroundStyle(Theme.danger)
            if let status = failure.status {
                Text("HTTP \(String(status))")
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
            }
            if !failure.detail.isEmpty {
                Text(failure.detail)
                    .font(.system(.caption, design: .monospaced))
                    .textSelection(.enabled)
            }
            if canRetry && !model.working {
                Button("Retry") { model.resume() }.buttonStyle(.bordered)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
    }

    private var headline: String {
        switch failure.kind {
        case .auth: return "OpenRouter did not accept the key."
        case .credits: return "The OpenRouter account is out of credits."
        case .routingRefused: return "No provider with zero data retention can serve this model."
        case .contextFull: return "The conversation no longer fits the model's context."
        case .rateLimited: return "OpenRouter is rate limiting this request."
        case .provider: return "The model's provider failed."
        case .network: return "The network request failed."
        case .protocol: return "OpenRouter sent something unexpected."
        case .other: return "The request failed."
        }
    }
}

struct ChatPausedView: View {
    let calls: UInt32
    let canContinue: Bool
    @ObservedObject var model: ChatModel

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("Paused after \(String(calls)) model calls.").foregroundStyle(.secondary)
            if canContinue && !model.working {
                Button("Continue") { model.resume() }.buttonStyle(.bordered)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Theme.surface, in: RoundedRectangle(cornerRadius: 12))
    }
}

/// How full the model's context is: "12k / 128k tokens". Hidden until both numbers are known.
struct ChatContextMeter: View {
    let tokens: UInt64?
    let context: Int
    /// The conversation's total cost, `ChatCostText`; nil before any reply finished.
    let cost: String?

    var body: some View {
        let meter = tokens.flatMap { tokens in context > 0 ? tokens : nil }
        if meter != nil || cost != nil {
            VStack(alignment: .leading, spacing: 2) {
                if let meter {
                    ProgressView(value: Double(min(meter, UInt64(context))), total: Double(context))
                }
                HStack {
                    if let meter {
                        Text("\(Self.short(meter)) / \(Self.short(UInt64(context))) tokens")
                    }
                    Spacer()
                    if let cost { Text("Total \(cost)").accessibilityIdentifier("chat-cost") }
                }
                .font(.caption2)
                .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 4)
            .background(.bar)
        }
    }

    static func short(_ count: UInt64) -> String {
        if count < 1000 { return String(count) }
        let thousands = Double(count) / 1000
        if thousands >= 10 { return "\(Int(thousands.rounded()))k" }
        let text = String(format: "%.1f", thousands)
        return (text.hasSuffix(".0") ? String(text.dropLast(2)) : text) + "k"
    }
}
