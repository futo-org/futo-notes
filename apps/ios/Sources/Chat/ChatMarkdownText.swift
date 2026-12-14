import SwiftUI

/// Reply rendering: blocks by line, inline markdown by `AttributedString`. A `[[note]]` becomes
/// a `futo-chat-note:` link that the chat screen's `openURL` handler resolves in Rust.
struct ChatMarkdownText: View {
    static let noteScheme = "futo-chat-note:"

    let text: String

    private enum Block {
        case paragraph(String)
        case heading(Int, String)
        case item(marker: String, indent: Int, text: String)
        case code(String)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            ForEach(Array(Self.blocks(text).enumerated()), id: \.offset) { _, block in
                view(for: block)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .textSelection(.enabled)
    }

    @ViewBuilder
    private func view(for block: Block) -> some View {
        switch block {
        case .paragraph(let line):
            Text(Self.inline(line))
        case .heading(let level, let line):
            switch level {
            case 1: Text(Self.inline(line)).font(.headline)
            case 2: Text(Self.inline(line)).font(.subheadline.bold())
            default: Text(Self.inline(line)).font(.subheadline.italic().bold())
            }
        case .item(let marker, let indent, let line):
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(marker)
                Text(Self.inline(line))
            }
            .padding(.leading, CGFloat(indent) * 12)
        case .code(let code):
            Text(code)
                .font(.system(.footnote, design: .monospaced))
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Theme.surface, in: RoundedRectangle(cornerRadius: 8))
        }
    }

    private static func blocks(_ text: String) -> [Block] {
        var blocks: [Block] = []
        var paragraph: [String] = []
        var code: [String]?

        func flushParagraph() {
            if !paragraph.isEmpty { blocks.append(.paragraph(paragraph.joined(separator: "\n"))) }
            paragraph = []
        }

        for line in text.components(separatedBy: "\n") {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if let open = code {
                    blocks.append(.code(open.joined(separator: "\n")))
                    code = nil
                } else {
                    flushParagraph()
                    code = []
                }
            } else if code != nil {
                code?.append(line)
            } else if trimmed.isEmpty {
                flushParagraph()
            } else if let heading = heading(trimmed) {
                flushParagraph()
                blocks.append(heading)
            } else if let item = item(line) {
                flushParagraph()
                blocks.append(item)
            } else {
                paragraph.append(line)
            }
        }
        // A fence still open is a reply that is still streaming.
        if let open = code { blocks.append(.code(open.joined(separator: "\n"))) }
        flushParagraph()
        return blocks
    }

    private static func heading(_ line: String) -> Block? {
        for level in 1...3 where line.hasPrefix(String(repeating: "#", count: level) + " ") {
            return .heading(level, String(line.dropFirst(level + 1)))
        }
        return nil
    }

    private static func item(_ line: String) -> Block? {
        let spaces = line.prefix(while: { $0 == " " }).count
        let rest = line.dropFirst(spaces)
        if rest.hasPrefix("- ") || rest.hasPrefix("* ") {
            return .item(marker: "•", indent: spaces / 2, text: String(rest.dropFirst(2)))
        }
        let digits = rest.prefix(while: \.isNumber)
        if !digits.isEmpty, digits.count < 4, rest.dropFirst(digits.count).hasPrefix(". ") {
            return .item(
                marker: "\(digits).", indent: spaces / 2,
                text: String(rest.dropFirst(digits.count + 2)))
        }
        return nil
    }

    /// Inline markdown, with each `[[...]]` Rust finds (`chatReplyLinks`) made a link to
    /// `futo-chat-note:` whose text is Rust's label, shown literally: a title such as `_draft_`
    /// keeps its underscores. Markdown runs only between links.
    private static func inline(_ line: String) -> AttributedString {
        guard line.contains("[[") else { return markdown(line) }
        let source = line as NSString
        var result = AttributedString()
        var last = 0
        for link in chatReplyLinks(text: line) {
            let start = Int(link.start)
            let end = Int(link.end)
            guard start >= last, end <= source.length, start < end else { continue }
            let before = NSRange(location: last, length: start - last)
            result += markdown(source.substring(with: before))
            var label = AttributedString(link.label)
            let encoded =
                link.target.addingPercentEncoding(withAllowedCharacters: .alphanumerics)
                ?? link.target
            label.link = URL(string: noteScheme + encoded)
            result += label
            last = end
        }
        result += markdown(source.substring(from: last))
        return result
    }

    private static func markdown(_ text: String) -> AttributedString {
        guard !text.isEmpty else { return AttributedString() }
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace,
            failurePolicy: .returnPartiallyParsedIfPossible)
        return (try? AttributedString(markdown: text, options: options)) ?? AttributedString(text)
    }
}
