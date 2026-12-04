import Combine
import SwiftUI
import UIKit

/// PROTOTYPE: live knobs for the table size picker's feel. Values persist in UserDefaults so a
/// setting survives relaunches; "Copy" puts the changed ones on the pasteboard to send back.
final class TableSizeTuning: ObservableObject {
    static let shared = TableSizeTuning()

    struct Knob: Identifiable {
        let id: String
        let label: String
        let range: ClosedRange<Double>
        let initial: Double
        var layout = false
        var step: Double? = nil
    }

    struct Group: Identifiable {
        let id: String
        let knobs: [Knob]
    }

    /// How a cell arrives: 0 unfold (stretches out from the edge it grows from), 1 slide
    /// (fades in, sliding from that edge), 2 fade (opacity only).
    static let appearStyles = ["Unfold", "Slide", "Fade"]

    static let groups: [Group] = [
        Group(
            id: "Global",
            knobs: [
                Knob(id: "speed", label: "Speed (slow-mo)", range: 0.05...1.5, initial: 1),
                Knob(id: "stiffness", label: "Spring stiffness", range: 40...1200, initial: 320),
                Knob(id: "edgeSpeed", label: "Edge scroll pt/s", range: 40...1500, initial: 220),
                Knob(id: "labelDuration", label: "Count roll s", range: 0...0.8, initial: 0.25),
            ]),
        Group(
            id: "Cells",
            knobs: [
                Knob(id: "appearStyle", label: "Appear style", range: 0...2, initial: 0, step: 1),
                Knob(id: "appearDamping", label: "Appear damping", range: 4...60, initial: 26),
                Knob(id: "slideDistance", label: "Slide distance", range: 0...60, initial: 16),
                Knob(id: "rippleStep", label: "Ripple step s", range: 0...0.1, initial: 0.015),
                Knob(id: "leaveDuration", label: "Leave s", range: 0.02...0.8, initial: 0.16),
                Knob(id: "colorFade", label: "Color fade s", range: 0...0.8, initial: 0.15),
            ]),
        Group(
            id: "Handle",
            knobs: [
                Knob(
                    id: "handleRadius", label: "Dot radius", range: 3...16, initial: 6, layout: true
                ),
                Knob(id: "dotInset", label: "Dot inset from corner", range: -4...20, initial: 10),
                Knob(id: "grabScale", label: "Grab scale", range: 1...2.5, initial: 1.4),
                Knob(id: "grabDamping", label: "Grab damping", range: 4...60, initial: 22),
                Knob(id: "snapDamping", label: "Follow damping", range: 4...60, initial: 36),
            ]),
        Group(
            id: "Entrance",
            knobs: [
                Knob(id: "entranceStep", label: "Deal step s", range: 0...0.2, initial: 0.035)
            ]),
        Group(
            id: "Add",
            knobs: [
                Knob(id: "commitStep", label: "Sweep step s", range: 0...0.15, initial: 0.03),
                Knob(id: "commitDuration", label: "Flash s", range: 0.05...1.2, initial: 0.35),
                Knob(id: "commitHold", label: "Hold before insert s", range: 0...1, initial: 0),
            ]),
        Group(
            id: "Layout",
            knobs: [
                Knob(
                    id: "cellWidth", label: "Cell width", range: 20...100, initial: 52, layout: true
                ),
                Knob(
                    id: "cellHeight", label: "Cell height", range: 16...70, initial: 34,
                    layout: true),
                Knob(id: "gap", label: "Gap", range: 0...16, initial: 4, layout: true),
                Knob(
                    id: "cornerRadius", label: "Corner radius", range: 0...20, initial: 6,
                    layout: true),
            ]),
    ]

    private static let knobsById = Dictionary(
        uniqueKeysWithValues: groups.flatMap(\.knobs).map { ($0.id, $0) })
    private static let prefix = "tableTuner2."

    @Published private(set) var values: [String: Double] = [:]
    /// Fires with the id of a layout knob that changed: the grid has to be rebuilt.
    let layoutChanged = PassthroughSubject<Void, Never>()

    private init() {
        let defaults = UserDefaults.standard
        for knob in Self.knobsById.values {
            values[knob.id] =
                defaults.object(forKey: Self.prefix + knob.id) as? Double ?? knob.initial
        }
    }

    func callAsFunction(_ id: String) -> Double { values[id] ?? Self.knobsById[id]?.initial ?? 0 }
    func cg(_ id: String) -> CGFloat { CGFloat(self(id)) }

    func set(_ id: String, _ value: Double) {
        values[id] = value
        UserDefaults.standard.set(value, forKey: Self.prefix + id)
        if Self.knobsById[id]?.layout == true { layoutChanged.send() }
    }

    func reset() {
        for knob in Self.knobsById.values {
            values[knob.id] = knob.initial
            UserDefaults.standard.removeObject(forKey: Self.prefix + knob.id)
        }
        layoutChanged.send()
    }

    /// The knobs moved off their defaults, as `id: value` lines.
    var changedSummary: String {
        let lines = Self.groups.flatMap(\.knobs).compactMap { knob -> String? in
            let value = self(knob.id)
            guard abs(value - knob.initial) > 0.0001 else { return nil }
            return "\(knob.id): \(Self.format(value)) (default \(Self.format(knob.initial)))"
        }
        return lines.isEmpty ? "table tuner: all defaults" : lines.joined(separator: "\n")
    }

    static func format(_ value: Double) -> String {
        abs(value) >= 100
            ? String(format: "%.0f", value)
            : abs(value) >= 10
                ? String(format: "%.1f", value)
                : String(format: "%.3g", value)
    }
}

/// The floating panel of sliders shown over the note while the picker is up.
struct TableSizeTunerPanel: View {
    @ObservedObject var tuning = TableSizeTuning.shared
    var replayEntrance: () -> Void
    var replayCommit: () -> Void
    @State private var collapsed = false
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 10) {
                Text("Table tuner").font(.subheadline.bold())
                Spacer()
                Button("Deal", action: replayEntrance)
                Button("Sweep", action: replayCommit)
                Button(copied ? "Copied" : "Copy") {
                    UIPasteboard.general.string = tuning.changedSummary
                    copied = true
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { copied = false }
                }
                Button("Reset", role: .destructive) { tuning.reset() }
                Button {
                    withAnimation(.snappy) { collapsed.toggle() }
                } label: {
                    Image(systemName: collapsed ? "chevron.down" : "chevron.up")
                }
            }
            .font(.caption.weight(.semibold))
            .buttonStyle(.borderless)
            if !collapsed {
                ScrollView {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(TableSizeTuning.groups) { group in
                            Text(group.id.uppercased())
                                .font(.caption2.bold())
                                .foregroundStyle(Color(uiColor: .secondaryLabel))
                                .padding(.top, 6)
                            ForEach(group.knobs) { knob in row(knob) }
                        }
                    }
                }
                .frame(maxHeight: 300)
            }
        }
        .padding(12)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
        .shadow(color: .black.opacity(0.15), radius: 12, y: 4)
        .padding(.horizontal, 10)
    }

    @ViewBuilder
    private func row(_ knob: TableSizeTuning.Knob) -> some View {
        if knob.id == "appearStyle" {
            Picker(
                knob.label,
                selection: Binding(
                    get: { Int(tuning(knob.id)) }, set: { tuning.set(knob.id, Double($0)) })
            ) {
                ForEach(Array(TableSizeTuning.appearStyles.enumerated()), id: \.offset) {
                    index, name in
                    Text(name).tag(index)
                }
            }
            .pickerStyle(.segmented)
            .padding(.vertical, 4)
        } else {
            sliderRow(knob)
        }
    }

    private func sliderRow(_ knob: TableSizeTuning.Knob) -> some View {
        HStack(spacing: 8) {
            Text(knob.label)
                .font(.caption)
                .lineLimit(1)
                .minimumScaleFactor(0.7)
                .frame(width: 118, alignment: .leading)
            Slider(
                value: Binding(get: { tuning(knob.id) }, set: { tuning.set(knob.id, $0) }),
                in: knob.range
            )
            .controlSize(.small)
            .tint(Theme.primary)
            Text(TableSizeTuning.format(tuning(knob.id)))
                .font(.caption.monospacedDigit())
                .foregroundStyle(
                    abs(tuning(knob.id) - knob.initial) > 0.0001
                        ? Theme.primary : Color(uiColor: .secondaryLabel)
                )
                .frame(width: 44, alignment: .trailing)
                .onTapGesture(count: 2) { tuning.set(knob.id, knob.initial) }
        }
    }
}
