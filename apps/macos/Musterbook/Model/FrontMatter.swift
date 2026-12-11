import Foundation

/// A flat front matter value: Musterbook allows only scalars or lists of scalars.
enum FMValue: Hashable, Sendable {
    case string(String)
    case list([String])

    var text: String {
        switch self {
        case .string(let s): return s
        case .list(let l): return l.joined(separator: ", ")
        }
    }

    var items: [String] {
        switch self {
        case .string(let s): return s.isEmpty ? [] : [s]
        case .list(let l): return l
        }
    }
}

/// Splits a Markdown file into flat front matter and body, the way the `musterbook` readers do:
/// an opening `---`, then a closing `---` or `...` within 1,000 lines.
enum FrontMatter {
    struct Parsed: Sendable {
        var keys: [String] = []            // in file order
        var values: [String: FMValue] = [:]
        var body: String
        var hasFrontMatter: Bool
    }

    static func parse(_ text: String) -> Parsed {
        var lines = text.components(separatedBy: "\n")
        if lines.first?.hasSuffix("\r") == true { lines = lines.map { $0.hasSuffix("\r") ? String($0.dropLast()) : $0 } }
        guard lines.first?.trimmingCharacters(in: .whitespaces) == "---" else {
            return Parsed(body: text, hasFrontMatter: false)
        }
        var end: Int?
        for i in 1..<min(lines.count, 1001) {
            let t = lines[i].trimmingCharacters(in: .whitespaces)
            if t == "---" || t == "..." { end = i; break }
        }
        guard let end else { return Parsed(body: text, hasFrontMatter: false) }
        var parsed = Parsed(body: lines[(end + 1)...].joined(separator: "\n"), hasFrontMatter: true)
        var currentList: String?
        for raw in lines[1..<end] {
            let line = raw
            if line.trimmingCharacters(in: .whitespaces).isEmpty || line.trimmingCharacters(in: .whitespaces).hasPrefix("#") { continue }
            if let key = currentList, line.trimmingCharacters(in: .whitespaces).hasPrefix("- ") {
                let item = unquote(String(line.trimmingCharacters(in: .whitespaces).dropFirst(2)))
                if case .list(var l) = parsed.values[key] ?? .list([]) { l.append(item); parsed.values[key] = .list(l) }
                continue
            }
            currentList = nil
            guard let colon = line.firstIndex(of: ":"), !line.hasPrefix(" ") else { continue }
            let key = String(line[..<colon]).trimmingCharacters(in: .whitespaces)
            let rest = String(line[line.index(after: colon)...]).trimmingCharacters(in: .whitespaces)
            if !parsed.keys.contains(key) { parsed.keys.append(key) }
            if rest.isEmpty {
                parsed.values[key] = .list([]); currentList = key
            } else if rest.hasPrefix("[") && rest.hasSuffix("]") {
                let inner = rest.dropFirst().dropLast()
                parsed.values[key] = .list(splitFlow(String(inner)))
            } else {
                parsed.values[key] = .string(unquote(rest))
            }
        }
        return parsed
    }

    private static func splitFlow(_ s: String) -> [String] {
        var out: [String] = []; var cur = ""; var quote: Character?
        for ch in s {
            if let q = quote { if ch == q { quote = nil } else { cur.append(ch) }; continue }
            if ch == "\"" || ch == "'" { quote = ch; continue }
            if ch == "," { out.append(cur.trimmingCharacters(in: .whitespaces)); cur = ""; continue }
            cur.append(ch)
        }
        let last = cur.trimmingCharacters(in: .whitespaces)
        if !last.isEmpty { out.append(last) }
        return out.filter { !$0.isEmpty }
    }

    static func unquote(_ s: String) -> String {
        var v = s
        if let hash = v.range(of: " #"), !v.hasPrefix("\""), !v.hasPrefix("'") { v = String(v[..<hash.lowerBound]) }
        v = v.trimmingCharacters(in: .whitespaces)
        if v.count >= 2, (v.hasPrefix("\"") && v.hasSuffix("\"")) || (v.hasPrefix("'") && v.hasSuffix("'")) {
            v = String(v.dropFirst().dropLast())
            v = v.replacingOccurrences(of: "\\\"", with: "\"")
        }
        return v
    }
}
