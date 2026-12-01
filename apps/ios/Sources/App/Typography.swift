import SwiftUI
import UIKit

/// Every text size, weight and size-linked metric of the native app comes from here, so Dynamic
/// Type and Bold Text have one owner (docs/plan/ios-dynamic-type.md). Each style keeps the size
/// the app has always drawn at the default text size (L) and names the Apple text style whose
/// growth curve it follows from there, so nothing changes at L and the rest scales.
///
/// Fonts and metrics are computed on every read: they follow the system's current size and
/// Bold Text setting, and the editor re-reads them when either changes (`Typography.changes`).
enum Typography {
    // MARK: Bold Text

    /// Whether Bold Text is on: the window scene's legibility weight, which is what SwiftUI and
    /// the system's own text follow, or the documented flag. Debug builds also take
    /// `FUTO_DEBUG_BOLD_TEXT=1` in the environment, since the simulator cannot switch Bold Text
    /// on. Fonts are only built on the main thread.
    static var boldText: Bool {
        #if FUTO_DEBUG_BUILD
            if ProcessInfo.processInfo.environment["FUTO_DEBUG_BOLD_TEXT"] == "1" { return true }
        #endif
        return MainActor.assumeIsolated {
            let scene =
                UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
            return (scene?.traitCollection.legibilityWeight ?? .unspecified) == .bold
                || UIAccessibility.isBoldTextEnabled
        }
    }

    /// `weight`, one step heavier when Bold Text is on: regular and medium become semibold,
    /// semibold bold, bold heavy. Plain and bold text stay visibly different.
    static func weight(_ weight: UIFont.Weight) -> UIFont.Weight {
        guard boldText else { return weight }
        switch weight {
        case .ultraLight: return .thin
        case .thin: return .light
        case .light: return .regular
        case .regular, .medium: return .semibold
        case .semibold: return .bold
        case .bold: return .heavy
        default: return .black
        }
    }

    /// The weight a font was made with.
    static func weight(of font: UIFont) -> UIFont.Weight {
        let traits =
            font.fontDescriptor.object(forKey: .traits) as? [UIFontDescriptor.TraitKey: Any]
        return UIFont.Weight((traits?[.weight] as? CGFloat) ?? 0)
    }

    /// `old` with an inline span's formatting. Without Bold Text this is the system's own bold
    /// and italic traits, as the editor always drew them. With it, bold takes the weight bold
    /// has (one step up) unless `old` is already heavier, and italic keeps the weight.
    /// `codeSize` makes it the monospaced face at that size.
    static func inline(_ old: UIFont, bold: Bool, italic: Bool, codeSize: CGFloat?) -> UIFont {
        MainActor.assumeIsolated {
            let key = InlineKey(old: old, bold: bold, italic: italic, codeSize: codeSize)
            let cache = caches
            if let font = cache.inlines[key] { return font }
            let font = makeInline(old, bold: bold, italic: italic, codeSize: codeSize)
            cache.inlines[key] = font
            return font
        }
    }

    private static func makeInline(
        _ old: UIFont, bold: Bool, italic: Bool, codeSize: CGFloat?
    ) -> UIFont {
        guard boldText else {
            var traits = old.fontDescriptor.symbolicTraits
            if bold { traits.insert(.traitBold) }
            if italic { traits.insert(.traitItalic) }
            var face = old
            if let codeSize { face = .monospacedSystemFont(ofSize: codeSize, weight: .regular) }
            let descriptor = face.fontDescriptor.withSymbolicTraits(traits) ?? face.fontDescriptor
            return UIFont(descriptor: descriptor, size: face.pointSize)
        }
        var weight = Self.weight(of: old)
        if bold { weight = UIFont.Weight(max(weight.rawValue, Self.weight(.bold).rawValue)) }
        var face = old
        if let codeSize {
            face = .monospacedSystemFont(ofSize: codeSize, weight: weight)
        } else if bold {
            face = upright(old, weight: weight)
        }
        if italic,
            let descriptor = face.fontDescriptor.withSymbolicTraits(
                face.fontDescriptor.symbolicTraits.union(.traitItalic))
        {
            face = UIFont(descriptor: descriptor, size: face.pointSize)
        }
        return face
    }

    /// The font the next character typed gets once the toolbar's bold and italic toggles are
    /// `bold` and `italic`; `keepsBold` is a heading, which is bold at every level.
    static func toggled(_ base: UIFont, bold: Bool, italic: Bool, keepsBold: Bool) -> UIFont {
        guard boldText else {
            var traits = base.fontDescriptor.symbolicTraits
            if bold {
                traits.insert(.traitBold)
            } else if !keepsBold {
                traits.remove(.traitBold)
            }
            if italic {
                traits.insert(.traitItalic)
            } else {
                traits.remove(.traitItalic)
            }
            guard let descriptor = base.fontDescriptor.withSymbolicTraits(traits) else {
                return base
            }
            return UIFont(descriptor: descriptor, size: base.pointSize)
        }
        let plain = upright(base, weight: weight(keepsBold ? .bold : .regular))
        return inline(plain, bold: bold, italic: italic, codeSize: nil)
    }
    /// `font` upright (no italic) at `weight`, keeping its size and monospacing.
    static func upright(_ font: UIFont, weight: UIFont.Weight) -> UIFont {
        font.fontDescriptor.symbolicTraits.contains(.traitMonoSpace)
            ? .monospacedSystemFont(ofSize: font.pointSize, weight: weight)
            : .systemFont(ofSize: font.pointSize, weight: weight)
    }

    // MARK: Scaling

    /// `value` points at the default size, scaled along `style`'s curve.
    static func scaled(_ value: CGFloat, _ style: UIFont.TextStyle = .body) -> CGFloat {
        UIFontMetrics(forTextStyle: style).scaledValue(for: value)
    }

    /// Like `scaled`, but stops growing at xxxL: for the controls that give the Large Content
    /// Viewer instead of growing further.
    @MainActor
    static func cappedScaled(_ value: CGFloat, _ style: UIFont.TextStyle = .body) -> CGFloat {
        UIFontMetrics(forTextStyle: style).scaledValue(for: value, compatibleWith: cappedTraits)
    }

    /// The current text size, held at xxxL.
    @MainActor static var cappedTraits: UITraitCollection {
        let current = UIApplication.shared.preferredContentSizeCategory
        return UITraitCollection(
            preferredContentSizeCategory: min(current, .extraExtraExtraLarge))
    }

    /// Whether the text size is in the accessibility range (AX1 and up).
    @MainActor static var isAccessibilitySize: Bool {
        UIApplication.shared.preferredContentSizeCategory.isAccessibilityCategory
    }

    // MARK: Font cache

    /// Scaled fonts per text size and Bold Text: styling a note reads the same few fonts for
    /// every span, and building one (metrics, descriptors) is the slowest part of a span.
    /// Keyed by the current size category and weight setting, so a change of either simply
    /// misses and fills afresh; the old entries are dropped with it.
    @MainActor private enum FontCache {
        struct Key: Hashable {
            let family: String
            let base: CGFloat
            let weight: CGFloat
            let style: UIFont.TextStyle
        }
        static var appearance: Appearance?
        static var fonts: [Key: UIFont] = [:]
        static var inlines: [InlineKey: UIFont] = [:]
    }

    /// What the fonts depend on: the text size and Bold Text. Two reads that agree need no
    /// restyle between them.
    struct Appearance: Equatable {
        let category: UIContentSizeCategory
        let bold: Bool

        @MainActor static var current: Appearance {
            Appearance(
                category: UIApplication.shared.preferredContentSizeCategory, bold: boldText)
        }
    }

    private struct InlineKey: Hashable {
        let old: UIFont
        let bold: Bool
        let italic: Bool
        let codeSize: CGFloat?
    }

    /// The caches, emptied if the size or Bold Text changed since they were filled.
    @MainActor private static var caches: FontCache.Type {
        let now = Appearance.current
        if FontCache.appearance != now {
            FontCache.appearance = now
            FontCache.fonts = [:]
            FontCache.inlines = [:]
        }
        return FontCache.self
    }

    private static func cachedFont(
        _ family: String, _ base: CGFloat, _ weight: UIFont.Weight, _ style: UIFont.TextStyle,
        make: () -> UIFont
    ) -> UIFont {
        MainActor.assumeIsolated {
            let key = FontCache.Key(
                family: family, base: base, weight: weight.rawValue, style: style)
            let cache = caches
            if let font = cache.fonts[key] { return font }
            let font = make()
            cache.fonts[key] = font
            return font
        }
    }

    private static func scale(_ font: UIFont, _ style: UIFont.TextStyle) -> UIFont {
        UIFontMetrics(forTextStyle: style).scaledFont(for: font)
    }

    /// The system font at `base` points (the size at L), `weight` stepped for Bold Text.
    static func font(
        _ base: CGFloat, _ weight: UIFont.Weight = .regular, _ style: UIFont.TextStyle
    ) -> UIFont {
        cachedFont("system", base, weight, style) {
            scale(.systemFont(ofSize: base, weight: Self.weight(weight)), style)
        }
    }

    static func monoFont(
        _ base: CGFloat, _ weight: UIFont.Weight = .regular, _ style: UIFont.TextStyle
    ) -> UIFont {
        cachedFont("mono", base, weight, style) {
            scale(.monospacedSystemFont(ofSize: base, weight: Self.weight(weight)), style)
        }
    }

    // MARK: Editor text

    static var body: UIFont { font(17, .regular, .body) }
    private static let headingBases: [CGFloat] = [28, 24, 21, 19, 17, 16]
    private static let headingStyles: [UIFont.TextStyle] =
        [.title1, .title2, .title3, .headline, .headline, .headline]

    static func heading(level: Int) -> UIFont {
        let index = min(max(level, 1), 6) - 1
        return font(headingBases[index], .bold, headingStyles[index])
    }

    /// Code, a code block and metadata.
    static var code: UIFont { monoFont(15, .regular, .callout) }
    static var tableCell: UIFont { font(16, .regular, .callout) }
    static var tableHeader: UIFont { font(16, .semibold, .callout) }
    static var listNumber: UIFont {
        cachedFont("digits", 17, .regular, .body) {
            scale(.monospacedDigitSystemFont(ofSize: 17, weight: weight(.regular)), .body)
        }
    }
    static var codeHeader: UIFont { monoFont(11, .medium, .caption2) }
    static var embed: UIFont { font(13, .regular, .footnote) }
    /// The note's title field.
    static var noteTitle: UIFont { font(22, .semibold, .title2) }

    // MARK: Editor metrics (scaled from the body font)

    static var lineSpacing: CGFloat { scaled(4) }
    static func metric(_ value: CGFloat) -> CGFloat { scaled(value) }
    /// An indent or marker column: grows with the text to xxxL and stops there, so at the
    /// accessibility sizes the gutters do not take the text column (the text itself keeps growing).
    static func gutter(_ value: CGFloat) -> CGFloat {
        MainActor.assumeIsolated { cappedScaled(value) }
    }

    // MARK: Changes

    /// Posted on the main queue when the text size or Bold Text changes.
    static var changes: [Notification.Name] {
        [
            UIContentSizeCategory.didChangeNotification,
            UIAccessibility.boldTextStatusDidChangeNotification,
        ]
    }
}

// MARK: - SwiftUI

/// A system font at `size` points (the size at the default text size) that follows the text size
/// along `style`'s curve, for icons and labels that have no semantic style of their own.
private struct ScaledSystemFont: ViewModifier {
    @ScaledMetric private var size: CGFloat
    private let weight: Font.Weight
    private let design: Font.Design

    init(size: CGFloat, weight: Font.Weight, design: Font.Design, style: Font.TextStyle) {
        _size = ScaledMetric(wrappedValue: size, relativeTo: style)
        self.weight = weight
        self.design = design
    }

    func body(content: Content) -> some View {
        content.font(.system(size: size, weight: weight, design: design))
    }
}

/// A frame whose width and height follow the text size, for a symbol's well or a thumbnail.
private struct ScaledFrame: ViewModifier {
    @ScaledMetric private var width: CGFloat
    @ScaledMetric private var height: CGFloat
    private let alignment: Alignment

    init(width: CGFloat, height: CGFloat, style: Font.TextStyle, alignment: Alignment) {
        _width = ScaledMetric(wrappedValue: width, relativeTo: style)
        _height = ScaledMetric(wrappedValue: height, relativeTo: style)
        self.alignment = alignment
    }

    func body(content: Content) -> some View {
        content.frame(width: width, height: height, alignment: alignment)
    }
}

extension View {
    func scaledFont(
        size: CGFloat, weight: Font.Weight = .regular, design: Font.Design = .default,
        relativeTo style: Font.TextStyle = .body
    ) -> some View {
        modifier(ScaledSystemFont(size: size, weight: weight, design: design, style: style))
    }

    func scaledFrame(
        width: CGFloat, height: CGFloat, relativeTo style: Font.TextStyle = .body,
        alignment: Alignment = .center
    ) -> some View {
        modifier(ScaledFrame(width: width, height: height, style: style, alignment: alignment))
    }
}
