#if DEBUG
    import Testing
    import UIKit

    @testable import FutoNotesNative

    /// The sizes the editor and the chrome have always drawn at the default text size (L) are
    /// what `Typography` gives there, so only a different system size or Bold Text changes how
    /// the app looks (docs/spec/text-size.md).
    @Suite @MainActor
    struct TypographyTests {
        private var atDefaultSize: Bool {
            UIApplication.shared.preferredContentSizeCategory == .large && !Typography.boldText
        }

        /// Scaling re-creates a font with its own descriptor, so fonts are compared by what is
        /// drawn: size, weight and spacing.
        private func draws(
            _ font: UIFont, _ size: CGFloat, _ weight: UIFont.Weight = .regular,
            mono: Bool = false
        ) -> Bool {
            font.pointSize == size
                && abs(Typography.weight(of: font).rawValue - weight.rawValue) < 0.001
                && font.fontDescriptor.symbolicTraits.contains(.traitMonoSpace) == mono
        }

        @Test func fontsAtTheDefaultSizeAreTheOnesTheAppAlwaysDrew() throws {
            try #require(
                atDefaultSize, "run on a simulator at the default text size, Bold Text off")
            #expect(draws(Typography.body, 17))
            for (level, size) in [28, 24, 21, 19, 17, 16].enumerated() {
                #expect(
                    draws(Typography.heading(level: level + 1), CGFloat(size), .bold),
                    "h\(level + 1)")
            }
            #expect(draws(Typography.code, 15, mono: true))
            #expect(draws(Typography.tableCell, 16))
            #expect(draws(Typography.tableHeader, 16, .semibold))
            #expect(draws(Typography.listNumber, 17))
            #expect(draws(Typography.codeHeader, 11, .medium, mono: true))
            #expect(draws(Typography.embed, 13))
            #expect(draws(Typography.noteTitle, 22, .semibold))
            #expect(Typography.lineSpacing == 4)
        }

        @Test func boldTextMovesEveryWeightUpOneStepAndKeepsPlainAndBoldApart() {
            let steps: [(UIFont.Weight, UIFont.Weight)] = [
                (.regular, .semibold), (.medium, .semibold), (.semibold, .bold), (.bold, .heavy),
            ]
            for (plain, bolder) in steps {
                #expect(Typography.boldText || Typography.weight(plain) == plain)
                if Typography.boldText { #expect(Typography.weight(plain) == bolder) }
            }
            // Markdown bold stays heavier than the body under either setting.
            #expect(Typography.weight(.bold).rawValue > Typography.weight(.regular).rawValue)
        }

        @Test func inlineBoldIsHeavierThanTheLineAndKeepsItsSize() {
            let body = Typography.body
            let bold = Typography.inline(body, bold: true, italic: false, codeSize: nil)
            #expect(bold.pointSize == body.pointSize)
            #expect(Typography.weight(of: bold).rawValue > Typography.weight(of: body).rawValue)
            let heading = Typography.heading(level: 1)
            let inHeading = Typography.inline(heading, bold: true, italic: false, codeSize: nil)
            #expect(
                Typography.weight(of: inHeading).rawValue
                    >= Typography.weight(of: heading).rawValue)
        }

        @Test func scaledFontsAreBuiltOncePerSizeAndWeight() {
            #expect(Typography.body === Typography.body)
            #expect(Typography.heading(level: 2) === Typography.heading(level: 2))
            let body = Typography.body
            let bold = Typography.inline(body, bold: true, italic: false, codeSize: nil)
            #expect(bold === Typography.inline(body, bold: true, italic: false, codeSize: nil))
        }

        @Test func gutterStopsGrowingAtTheLargestStandardSize() {
            let capped = Typography.cappedScaled(24)
            #expect(Typography.gutter(24) == capped)
            #expect(Typography.gutter(24) <= Typography.metric(24))
        }
    }
#endif
