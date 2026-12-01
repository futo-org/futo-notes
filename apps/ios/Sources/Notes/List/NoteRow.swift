import SwiftUI

struct NoteRow: View {
    @Environment(\.localization) private var localization
    @Environment(\.compactNoteRows) private var compact
    @Environment(\.dropRepeatedPreviewTitle) private var dropRepeatedTitle
    @Environment(\.dynamicTypeSize) private var typeSize
    let note: NoteItem
    /// Whether to show the folder label (true in flat search results).
    var showFolder: Bool = false

    #if DEBUG
        /// The native list test counts construction, including rows never shown on screen.
        static var didInitializeForTesting: ((String) -> Void)?
    #endif

    init(note: NoteItem, showFolder: Bool = false) {
        self.note = note
        self.showFolder = showFolder
        #if DEBUG
            Self.didInitializeForTesting?(note.id)
        #endif
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            titleAndTime
            if showFolder && !note.folder.isEmpty {
                Label(note.folder, systemImage: "folder")
                    .font(.caption2)
                    .foregroundStyle(Theme.primary)
            }
            if !previewSource.isEmpty {
                Text(richPreview)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    // Duo surfaces are short or narrow: two preview lines.
                    // At accessibility sizes the title takes the room: one preview line.
                    .lineLimit(typeSize.isAccessibilitySize ? 1 : compact ? 2 : 3)
            }
        }
        .padding(.vertical, 2)
    }

    /// The title and when the note changed: side by side, and at accessibility sizes the
    /// time under a title that wraps to three lines instead of squeezing it.
    @ViewBuilder
    private var titleAndTime: some View {
        let title = Text(note.title).font(.headline)
        let time = Text(
            localization.localizedRelativeTime(note.modified.timeIntervalSince1970 * 1_000)
        )
        .font(.caption2)
        .foregroundStyle(.secondary)
        if typeSize.isAccessibilitySize {
            VStack(alignment: .leading, spacing: 2) {
                title.lineLimit(3)
                time
            }
        } else {
            HStack(spacing: 8) {
                title.lineLimit(1)
                Spacer()
                time
            }
        }
    }

    /// The preview text (see ``NotePreviewText``).
    private var previewSource: String {
        NotePreviewText.display(
            preview: note.richPreview, title: note.title, dropRepeatedTitle: dropRepeatedTitle)
    }

    /// The rich preview rendered as an `AttributedString`: inline `**bold**` /
    /// `*italic*` / `` `code` `` become real styling, and line breaks are kept
    /// (`.inlineOnlyPreservingWhitespace` parses only inline syntax — the block
    /// markdown was already rewritten into glyphs by `make_rich_preview`). Falls
    /// back to the raw string if markdown parsing ever fails. Link attributes
    /// the markdown parser auto-attaches to URL-shaped text are stripped —
    /// preview text sits inside a row wrapped in a NavigationLink, and an
    /// active `.link` run intercepts the tap, opening the URL instead of the
    /// note (list.md preview text must never be actionable).
    private var richPreview: AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace,
            failurePolicy: .returnPartiallyParsedIfPossible)
        let parsed =
            (try? AttributedString(markdown: previewSource, options: options))
            ?? AttributedString(previewSource)
        return NoteRow.stripLinkAttributes(from: parsed)
    }

    /// Removes the `.link` attribute from every run, leaving other inline
    /// styling (bold/italic/code/strikethrough) untouched. Pulled out as a
    /// static, testable helper — see `NoteRowPreviewLinksTests`.
    static func stripLinkAttributes(from attributed: AttributedString) -> AttributedString {
        var result = attributed
        for run in result.runs where run.link != nil {
            result[run.range].link = nil
        }
        return result
    }
}
