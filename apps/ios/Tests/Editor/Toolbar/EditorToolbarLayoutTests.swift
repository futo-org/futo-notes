import SwiftUI
import Testing
import UIKit

@testable import FutoNotesNative

@MainActor
@Suite("Formatting toolbar scroll layout", .serialized)
struct EditorToolbarLayoutTests {
    @Test(
        "Crossing scroll edges preserves the viewport", arguments: [375.0, 402.0], [false, true])
    func scrollEdgesPreserveViewport(screenWidth: Double, onListLine: Bool) async throws {
        let windowScene = try #require(
            UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        )
        let window = UIWindow(windowScene: windowScene)
        let container = UIViewController()
        let state = EditorToolbarState()
        state.onListLine = onListLine
        let toolbar = UIHostingController(
            rootView: EditorToolbarView(
                state: state,
                toolbarLocalization: EditorToolbarLocalization(
                    Localization.system(requestedLanguageTags: ["en"], regionalLanguageTag: "en-US")
                ),
                perform: { _ in }
            ).environment(\.displayScale, 3)
        )
        toolbar.safeAreaRegions = []
        window.rootViewController = container
        container.addChild(toolbar)
        container.view.addSubview(toolbar.view)
        toolbar.view.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            toolbar.view.leadingAnchor.constraint(equalTo: container.view.leadingAnchor),
            toolbar.view.topAnchor.constraint(
                equalTo: container.view.safeAreaLayoutGuide.topAnchor),
            toolbar.view.widthAnchor.constraint(equalToConstant: screenWidth),
            toolbar.view.heightAnchor.constraint(equalToConstant: ToolbarMetrics.barHeight),
        ])
        toolbar.didMove(toParent: container)
        window.isHidden = false
        defer {
            window.isHidden = true
            window.rootViewController = nil
        }
        container.view.layoutIfNeeded()

        let deadline = ContinuousClock.now + .seconds(3)
        var scrollView: UIScrollView?
        var stableSamples = 0
        var viewportWidth: CGFloat = 0
        while ContinuousClock.now < deadline && stableSamples < 20 {
            try await Task.sleep(for: .milliseconds(10))
            scrollView = findToolbarScrollView(in: toolbar.view)
            guard let scrollView, scrollView.contentSize.width > scrollView.bounds.width else {
                continue
            }
            let measuredWidth = scrollView.bounds.width
            stableSamples =
                measuredWidth > 0 && measuredWidth == viewportWidth ? stableSamples + 1 : 0
            viewportWidth = measuredWidth
        }
        let scrollingToolbar = try #require(scrollView)
        try #require(stableSamples == 20)
        let maximumOffset = scrollingToolbar.contentSize.width - viewportWidth
        try #require(maximumOffset > 0)
        #expect(scrollingToolbar.bounces)

        for offset in [30, maximumOffset + 20, -20, maximumOffset + 30] {
            scrollingToolbar.setContentOffset(CGPoint(x: offset, y: 0), animated: false)
            var observedWidths: Set<CGFloat> = []
            for _ in 0..<40 {
                try await Task.sleep(for: .milliseconds(10))
                observedWidths.insert(scrollingToolbar.bounds.width)
            }
            #expect(observedWidths == [viewportWidth])
        }
    }

    /// The table picker's Cancel, "40 rows × 20 columns" and Add, in every catalog, at every
    /// text size: none overlaps another, is squeezed below its own size, or leaves the picker
    /// (text-size.md: at the accessibility sizes side-by-side rows stack and nothing is cut).
    @Test(
        "Table picker footer fits at every text size",
        arguments: [
            UIContentSizeCategory.large, .extraExtraLarge, .extraExtraExtraLarge,
            .accessibilityMedium, .accessibilityLarge, .accessibilityExtraLarge,
            .accessibilityExtraExtraLarge, .accessibilityExtraExtraExtraLarge,
        ])
    func tablePickerFooterFits(category: UIContentSizeCategory) async throws {
        let windowScene = try #require(
            UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
        )
        let languages = Localization.system().availableLanguages
        #expect(languages.count >= 6)
        for language in languages {
            let window = UIWindow(windowScene: windowScene)
            window.frame = CGRect(x: 0, y: 0, width: 375, height: 800)
            // Open at the default size, then change it, as a person does with the picker up.
            window.traitOverrides.preferredContentSizeCategory = .large
            let picker = TableSizePickerView(
                localization: Localization.system(
                    requestedLanguageTags: [language.tag], regionalLanguageTag: language.tag))
            picker.translatesAutoresizingMaskIntoConstraints = false
            window.addSubview(picker)
            NSLayoutConstraint.activate([
                picker.leadingAnchor.constraint(equalTo: window.leadingAnchor),
                picker.topAnchor.constraint(equalTo: window.topAnchor),
                picker.widthAnchor.constraint(equalTo: window.widthAnchor),
            ])
            window.isHidden = false
            picker.setSize(
                rows: TableSizePickerView.maxRows, columns: TableSizePickerView.maxColumns)
            try await Task.sleep(for: .milliseconds(100))
            window.layoutIfNeeded()
            window.traitOverrides.preferredContentSizeCategory = category
            // The label rolls to its new size: wait until the layout stops changing.
            var layout: [CGRect] = []
            var stable = 0
            let deadline = ContinuousClock.now + .seconds(3)
            while stable < 10 && ContinuousClock.now < deadline {
                try await Task.sleep(for: .milliseconds(20))
                window.layoutIfNeeded()
                let items = footerItems(in: picker)
                let now =
                    items.map { $0.convert($0.bounds, to: picker) }
                    + items.map { CGRect(origin: .zero, size: $0.intrinsicContentSize) }
                stable = now == layout ? stable + 1 : 0
                layout = now
            }
            let items = footerItems(in: picker)
            #expect(items.count == 3, "\(language.tag)")
            let frames = items.map { $0.convert($0.bounds, to: picker) }
            // A button's title on one line: its intrinsic size is the wrapped title once it is
            // squeezed.
            let unbounded = CGSize(
                width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
            let sizes = items.map {
                ($0 as? UIButton)?.sizeThatFits(unbounded) ?? $0.intrinsicContentSize
            }
            let context = "\(language.tag) at \(category.rawValue): \(frames) wanting \(sizes)"
            for (wanted, frame) in zip(sizes, frames) {
                #expect(
                    frame.width >= wanted.width - 0.5 && frame.height >= wanted.height - 0.5,
                    "\(context)")
                #expect(picker.bounds.contains(frame.insetBy(dx: 0.5, dy: 0.5)), "\(context)")
            }
            for i in frames.indices {
                for j in frames.indices where j > i {
                    #expect(
                        !frames[i].insetBy(dx: 0.5, dy: 0.5).intersects(frames[j]), "\(context)")
                }
            }
            window.isHidden = true
        }
    }

    /// The footer's controls: the visible views its stack views lay out.
    private func footerItems(in picker: UIView) -> [UIView] {
        picker.subviews.compactMap { $0 as? UIStackView }.flatMap(arranged)
    }

    private func arranged(_ stack: UIStackView) -> [UIView] {
        stack.arrangedSubviews.filter { !$0.isHidden }.flatMap {
            ($0 as? UIStackView).map(arranged) ?? [$0]
        }
    }

    private func findToolbarScrollView(in view: UIView) -> UIScrollView? {
        if let scrollView = view as? UIScrollView { return scrollView }
        return view.subviews.lazy.compactMap { findToolbarScrollView(in: $0) }.first
    }
}
