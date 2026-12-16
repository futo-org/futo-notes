import SwiftUI

@MainActor
final class EditorToolbarState: ObservableObject {
    @Published var onListLine = false
    @Published var inContainer: Bool?
    @Published var activeFormats: Set<String> = []
    @Published var disabledFormats: Set<String> = []
    /// The Table button's frame in the toolbar's own bounds (`EditorToolbarAccessory`), which
    /// the iPad's table picker popover points at. Not published: nothing redraws for it.
    var tableButtonFrame: CGRect?
}

@MainActor
final class EditorToolbarLocalization: ObservableObject {
    @Published var localization: Localization

    init(_ localization: Localization) {
        self.localization = localization
    }

    func update(_ localization: Localization) {
        guard self.localization !== localization else { return }
        self.localization = localization
    }
}
