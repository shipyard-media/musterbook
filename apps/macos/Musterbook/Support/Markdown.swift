import SwiftUI

/// A small block-level Markdown renderer built from native SwiftUI text, so notes read like the rest of macOS.
/// Inline styles (bold, italic, code, links) come from Foundation's Markdown parser.
enum Markdown {
    enum Block: Hashable {
        case heading(Int, String)
        case paragraph(String)
        case bullets([ListItem])
        case numbered([ListItem])
        case code(String?, String)
        case quote(String)
        case rule
    }
    struct ListItem: Hashable { let text: String; let depth: Int; let checked: Bool? }

    static func blocks(_ source: String) -> [Block] {
        var blocks: [Block] = []
        var para: [String] = []
        var list: [ListItem] = []
        var listOrdered = false
        var quote: [String] = []
        let lines = source.components(separatedBy: "\n")
        var i = 0
        func flush() {
            if !para.isEmpty { blocks.append(.paragraph(para.joined(separator: " "))); para = [] }
            if !list.isEmpty { blocks.append(listOrdered ? .numbered(list) : .bullets(list)); list = [] }
            if !quote.isEmpty { blocks.append(.quote(quote.joined(separator: " "))); quote = [] }
        }
        while i < lines.count {
            let line = lines[i]
            let t = line.trimmingCharacters(in: .whitespaces)
            if t.hasPrefix("```") || t.hasPrefix("~~~") {
                flush()
                let fence = String(t.prefix(3))
                let lang = String(t.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                var code: [String] = []
                i += 1
                while i < lines.count, !lines[i].trimmingCharacters(in: .whitespaces).hasPrefix(fence) { code.append(lines[i]); i += 1 }
                blocks.append(.code(lang.isEmpty ? nil : lang, code.joined(separator: "\n")))
                i += 1; continue
            }
            if t.isEmpty { flush(); i += 1; continue }
            if let h = heading(t) { flush(); blocks.append(.heading(h.0, h.1)); i += 1; continue }
            if t == "---" || t == "***" || t == "___" { flush(); blocks.append(.rule); i += 1; continue }
            if t.hasPrefix(">") {
                if !para.isEmpty || !list.isEmpty { let q = quote; quote = []; flush(); quote = q }
                quote.append(String(t.drop(while: { $0 == ">" || $0 == " " }))); i += 1; continue
            }
            let indent = line.prefix(while: { $0 == " " || $0 == "\t" }).count
            if let item = listItem(t) {
                if !para.isEmpty || !quote.isEmpty || (!list.isEmpty && listOrdered != item.ordered) { flush() }
                listOrdered = item.ordered
                list.append(ListItem(text: item.text, depth: min(indent / 2, 3), checked: item.checked))
                i += 1; continue
            }
            if !list.isEmpty && indent >= 2, let last = list.popLast() {
                list.append(ListItem(text: last.text + " " + t, depth: last.depth, checked: last.checked)); i += 1; continue
            }
            if !list.isEmpty || !quote.isEmpty { flush() }
            para.append(t)
            i += 1
        }
        flush()
        return blocks
    }

    private static func heading(_ t: String) -> (Int, String)? {
        let hashes = t.prefix(while: { $0 == "#" }).count
        guard (1...6).contains(hashes), t.dropFirst(hashes).first == " " else { return nil }
        return (hashes, String(t.dropFirst(hashes + 1)).trimmingCharacters(in: CharacterSet(charactersIn: " #")))
    }

    private static func listItem(_ t: String) -> (text: String, ordered: Bool, checked: Bool?)? {
        var text: String?
        var ordered = false
        if t.hasPrefix("- ") || t.hasPrefix("* ") || t.hasPrefix("+ ") { text = String(t.dropFirst(2)) }
        else if let dot = t.firstIndex(where: { $0 == "." || $0 == ")" }), t[..<dot].allSatisfy(\.isNumber), !t[..<dot].isEmpty,
                t[t.index(after: dot)...].hasPrefix(" ") {
            text = String(t[t.index(dot, offsetBy: 2)...]); ordered = true
        }
        guard var s = text else { return nil }
        var checked: Bool?
        if s.hasPrefix("[ ] ") { checked = false; s = String(s.dropFirst(4)) }
        else if s.lowercased().hasPrefix("[x] ") { checked = true; s = String(s.dropFirst(4)) }
        return (s, ordered, checked)
    }

    static func inline(_ s: String) -> AttributedString {
        (try? AttributedString(markdown: s, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))) ?? AttributedString(s)
    }

    /// The first paragraph as plain text, for list rows.
    static func plainSummary(_ body: String) -> String {
        for b in blocks(body) {
            switch b {
            case .paragraph(let s), .quote(let s): return String(inline(s).characters)
            case .bullets(let items), .numbered(let items):
                return items.map { String(inline($0.text).characters) }.joined(separator: " · ")
            default: continue
            }
        }
        return ""
    }

    /// Turns an FTS5 snippet with `[match]` markers into text with the matches highlighted.
    static func highlighted(snippet: String, tint: Bool = true) -> AttributedString {
        var out = AttributedString()
        var rest = Substring(snippet)
        while let open = rest.firstIndex(of: "[") {
            out += AttributedString(String(rest[..<open]))
            let after = rest[rest.index(after: open)...]
            guard let close = after.firstIndex(of: "]") else { out += AttributedString(String(rest[open...])); rest = ""; break }
            var hit = AttributedString(String(after[..<close]))
            hit.font = .body.weight(.semibold)
            if tint {
                hit.foregroundColor = .primary
                hit.backgroundColor = Color.yellow.opacity(0.35)
            }
            out += hit
            rest = after[after.index(after: close)...]
        }
        out += AttributedString(String(rest))
        return out
    }
}

struct MarkdownView: View {
    let source: String
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(Markdown.blocks(source).enumerated()), id: \.offset) { _, block in
                blockView(block)
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private func blockView(_ block: Markdown.Block) -> some View {
        switch block {
        case .heading(let level, let text):
            Text(Markdown.inline(text))
                .font(level == 1 ? .title2.weight(.semibold) : level == 2 ? .title3.weight(.semibold) : .headline)
                .padding(.top, level <= 2 ? 6 : 2)
        case .paragraph(let text):
            Text(Markdown.inline(text)).lineSpacing(3).fixedSize(horizontal: false, vertical: true)
        case .bullets(let items), .numbered(let items):
            let numbered: Bool = { if case .numbered = block { return true } else { return false } }()
            VStack(alignment: .leading, spacing: 5) {
                ForEach(Array(items.enumerated()), id: \.offset) { idx, item in
                    HStack(alignment: .firstTextBaseline, spacing: 7) {
                        Group {
                            if let checked = item.checked {
                                Image(systemName: checked ? "checkmark.square.fill" : "square")
                                    .foregroundStyle(checked ? Color.accentColor : .secondary)
                            } else if numbered {
                                Text("\(idx + 1).").monospacedDigit().foregroundStyle(.secondary)
                            } else {
                                Text("•").foregroundStyle(.secondary)
                            }
                        }
                        .frame(minWidth: 14, alignment: .trailing)
                        Text(Markdown.inline(item.text)).lineSpacing(3).fixedSize(horizontal: false, vertical: true)
                    }
                    .padding(.leading, CGFloat(item.depth) * 18)
                }
            }
        case .code(_, let code):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(code)
                    .font(.system(.callout, design: .monospaced))
                    .padding(10)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
        case .quote(let text):
            Text(Markdown.inline(text))
                .foregroundStyle(.secondary)
                .italic()
                .padding(.leading, 16)
                .fixedSize(horizontal: false, vertical: true)
        case .rule:
            Divider()
        }
    }
}
