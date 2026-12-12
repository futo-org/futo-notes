import SwiftUI

final class TableSizeLabelModel: ObservableObject {
    @Published var size = TableSizePickerView.Size(rows: 2, columns: 2)
    /// The columns go on a second line: one line is too wide for the picker at this text size.
    @Published var twoLines = false
}

/// "3 rows × 4 columns", each number rolling to its new value.
struct TableSizeLabel: View {
    @ObservedObject var model: TableSizeLabelModel
    let localization: Localization

    var body: some View {
        Group {
            if model.twoLines {
                VStack(spacing: 0) {
                    HStack(spacing: 4) { rows }
                    HStack(spacing: 4) { columns }
                }
            } else {
                HStack(spacing: 4) {
                    rows
                    columns
                }
            }
        }
        .font(.headline.monospacedDigit())
        .lineLimit(1)
        .fixedSize()
    }

    @ViewBuilder private var rows: some View {
        Text("\(model.size.rows)")
            .contentTransition(.numericText(value: Double(model.size.rows)))
            .foregroundStyle(Theme.primary)
        Text(
            localization.localizedText(
                "editor.tablePicker.rows", arguments: ["count": model.size.rows]))
        Text("×").foregroundStyle(.secondary)
    }

    @ViewBuilder private var columns: some View {
        Text("\(model.size.columns)")
            .contentTransition(.numericText(value: Double(model.size.columns)))
            .foregroundStyle(Theme.primary)
        Text(
            localization.localizedText(
                "editor.tablePicker.columns", arguments: ["count": model.size.columns]))
    }
}
