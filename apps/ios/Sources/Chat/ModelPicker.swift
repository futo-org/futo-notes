import SwiftUI

/// The model picker sheet.
struct ModelPicker: View {
    @EnvironmentObject private var chatHub: ChatHub
    @Environment(\.dismiss) private var dismiss
    @AppStorage(ChatSettings.modelKey) private var chosen = ""

    private enum Load {
        case loading
        case loaded([ChatModelInfo])
        case failed(String)
    }

    @State private var load = Load.loading
    @State private var sort = ChatSettings.modelSort
    /// Hugging Face id → "27.8B". Filled in after the list shows; a model without one shows none.
    @State private var sizes: [String: String] = [:]
    @State private var query = ""
    @State private var recents =
        UserDefaults.standard.stringArray(forKey: ChatSettings.recentModelsKey) ?? []

    private static let recentLimit = 5

    var body: some View {
        NavigationStack {
            content
                .navigationTitle("Choose model")
                .navigationBarTitleDisplayMode(.inline)
                .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always))
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .toolbar {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Done") { dismiss() }
                    }
                }
        }
        .task { await fetch(refresh: false) }
        .onChange(of: sort) { _, sort in
            ChatSettings.modelSort = sort
            if case .loaded(let models) = load {
                load = .loaded(chatSortModels(models: models, sort: shown(sort, models)))
            }
        }
        .puppetVerbs(modal: true) { puppetVerbs }
    }

    /// The sheet covers everything, so these are all a person can reach while it is up.
    private var puppetVerbs: [PuppetVerbs.Verb] {
        var verbs = [PuppetVerbs.Verb("DismissDialog") { dismiss() }]
        switch load {
        case .loading:
            break
        case .failed:
            verbs.append(PuppetVerbs.Verb("RetryModels") { await fetch(refresh: true) })
        case .loaded(let models):
            verbs.append(
                PuppetVerbs.Verb("ChooseChatModel", required: ["id"]) { arguments in
                    let id = (arguments["id"] as? String) ?? ""
                    guard let model = models.first(where: { $0.id == id && !isExpired($0) })
                    else { throw PuppetVerbRefusal(404, "no model \(id) in the list") }
                    choose(model)
                    return ["id": id]
                })
            verbs.append(
                PuppetVerbs.Verb("SetModelSort", required: ["sort"]) { arguments in
                    let name = (arguments["sort"] as? String) ?? ""
                    let agentic = ChatModelText.agenticShown(models)
                    guard let chosen = ChatSettings.modelSort(named: name),
                        agentic || chosen != .agentic
                    else {
                        let names = agentic ? "intelligence, agentic, " : "intelligence, "
                        throw PuppetVerbRefusal(
                            400, "sort is one of \(names)multilingual, newest")
                    }
                    sort = chosen
                    let order = chatSortModels(models: models, sort: chosen)
                    return ["sort": name, "first": order.prefix(5).map(\.id)]
                })
        }
        return verbs
    }

    @ViewBuilder
    private var content: some View {
        switch load {
        case .loading:
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        case .failed(let detail):
            VStack(spacing: 12) {
                Text(detail)
                    .font(.system(.footnote, design: .monospaced))
                    .textSelection(.enabled)
                Button("Retry") { Task { await fetch(refresh: true) } }
                    .buttonStyle(.borderedProminent)
            }
            .padding()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        case .loaded(let models):
            list(models)
        }
    }

    private func list(_ models: [ChatModelInfo]) -> some View {
        let live = models.filter { !isExpired($0) }
        let matching = live.filter(matchesQuery)
        // A recent model no longer in the list (closed weights, withdrawn) is skipped.
        let recentModels = recents.compactMap { id in matching.first { $0.id == id } }
        let recentIds = Set(recentModels.map(\.id))
        let rest = matching.filter { !recentIds.contains($0.id) }
        let agentic = ChatModelText.agenticShown(models)
        let selection = Binding(get: { shown(sort, models) }, set: { sort = $0 })
        return List {
            Section {
                Picker("Sort by", selection: selection) {
                    ForEach(Self.sorts.filter { agentic || $0.sort != .agentic }, id: \.sort) {
                        option in
                        Text(option.label).tag(option.sort)
                    }
                }
                .pickerStyle(.segmented)
            } footer: {
                Text(Self.footer(shown(sort, models)))
            }
            if !recentModels.isEmpty {
                Section("Recent") { ForEach(recentModels, id: \.id, content: button) }
            }
            Section(recentModels.isEmpty ? "Models" : "Other models") {
                ForEach(rest, id: \.id, content: button)
                if rest.isEmpty && recentModels.isEmpty {
                    Text("No models match.").foregroundStyle(.secondary)
                }
            }
        }
        .listStyle(.plain)
    }

    private func shown(_ sort: ChatModelSort, _ models: [ChatModelInfo]) -> ChatModelSort {
        ChatModelText.shownSort(sort, models: models)
    }

    private static let sorts: [(sort: ChatModelSort, label: String)] = [
        (.intelligence, "Intelligence"),
        (.agentic, "Agentic"),
        (.multilingual, "Multilingual"),
        (.newest, "Newest"),
    ]

    private static func footer(_ sort: ChatModelSort) -> String {
        let source = "Open-weight models. Scores: Artificial Analysis, via OpenRouter."
        switch sort {
        case .newest: return source
        case .agentic: return "Tool use. Unscored models last, newest first. " + source
        case .intelligence, .multilingual:
            return "Unscored models last, newest first. " + source
        }
    }

    private func button(_ model: ChatModelInfo) -> some View {
        Button {
            choose(model)
        } label: {
            row(model)
        }
        .buttonStyle(.plain)
    }

    private func choose(_ model: ChatModelInfo) {
        chosen = model.id
        ChatSettings.modelContext = Int(model.contextLength)
        recents = Array(([model.id] + recents.filter { $0 != model.id }).prefix(Self.recentLimit))
        UserDefaults.standard.set(recents, forKey: ChatSettings.recentModelsKey)
        dismiss()
    }

    private func matchesQuery(_ model: ChatModelInfo) -> Bool {
        let needle = query.trimmingCharacters(in: .whitespaces)
        if needle.isEmpty { return true }
        return model.name.localizedCaseInsensitiveContains(needle)
            || model.id.localizedCaseInsensitiveContains(needle)
    }

    /// The listing already drops expired models; this covers a list cached past midnight.
    private func isExpired(_ model: ChatModelInfo) -> Bool {
        guard let expiry = model.expirationDate, !expiry.isEmpty else { return false }
        return expiry < Date().formatted(.iso8601.year().month().day())
    }

    private func row(_ model: ChatModelInfo) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack {
                Text(model.name).font(.headline)
                if model.id == chosen {
                    Image(systemName: "checkmark").foregroundStyle(Theme.primary)
                }
            }
            Text(model.id).font(.footnote).foregroundStyle(.secondary)
            Text(details(model)).font(.caption).foregroundStyle(.secondary)
            let size = model.huggingFaceId.flatMap { sizes[$0] }
            Text(ChatModelText.scores(model, size: size, agentic: agenticShown))
                .font(.caption.monospacedDigit())
                .foregroundStyle(.secondary)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }

    private var agenticShown: Bool {
        guard case .loaded(let models) = load else { return false }
        return ChatModelText.agenticShown(models)
    }

    private func details(_ model: ChatModelInfo) -> String {
        var parts = [
            Date(timeIntervalSince1970: TimeInterval(model.created))
                .formatted(date: .abbreviated, time: .omitted),
            "\(model.contextLength / 1000)k context",
        ]
        if let input = model.promptUsdPerMtok, let output = model.completionUsdPerMtok {
            parts.append(String(format: "$%.2f in / $%.2f out per M", input, output))
        }
        return parts.joined(separator: " · ")
    }

    private func fetch(refresh: Bool) async {
        load = .loading
        let models: [ChatModelInfo]
        do {
            models = try await chatHub.models(refresh: refresh)
        } catch {
            load = .failed(chatErrorText(error))
            return
        }
        load = .loaded(chatSortModels(models: models, sort: shown(sort, models)))
        // Sizes never hold the list up: cached ones first, then the lookups.
        sizes = await chatHub.cachedModelSizes()
        sizes = await chatHub.modelSizes(for: models)
    }
}
