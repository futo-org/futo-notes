import SwiftUI

final class TableSizeLabelModel: ObservableObject {
    @Published var size = TableSizePickerView.Size(rows: 2, columns: 2)
}

/// "3 rows × 4 columns", each number rolling to its new value.
struct TableSizeLabel: View {
    @ObservedObject var model: TableSizeLabelModel
    let localization: Localization

    var body: some View {
        HStack(spacing: 4) {
            Text("\(model.size.rows)")
                .contentTransition(.numericText(value: Double(model.size.rows)))
                .foregroundStyle(Theme.primary)
            Text(
                localization.localizedText(
                    "editor.tablePicker.rows", arguments: ["count": model.size.rows]))
            Text("×").foregroundStyle(.secondary)
            Text("\(model.size.columns)")
                .contentTransition(.numericText(value: Double(model.size.columns)))
                .foregroundStyle(Theme.primary)
            Text(
                localization.localizedText(
                    "editor.tablePicker.columns", arguments: ["count": model.size.columns]))
        }
        .font(.headline.monospacedDigit())
        .lineLimit(1)
        .fixedSize()
    }
}
