import Foundation

enum Corpus: String, CaseIterable, Identifiable, Sendable {
    case memory, skills, routines
    var id: String { rawValue }
    var title: String {
        switch self {
        case .memory: return "Memory"
        case .skills: return "Skills"
        case .routines: return "Routines"
        }
    }
    var symbol: String {
        switch self {
        case .memory: return "brain"
        case .skills: return "wand.and.stars"
        case .routines: return "clock.arrow.circlepath"
        }
    }
}

/// One memory note, skill or routine, read straight from disk for display.
struct Note: Identifiable, Hashable, Sendable {
    var id: String { path }
    let path: String          // relative to the root, e.g. memory/projects/orbit.md
    let url: URL
    let corpus: Corpus
    let keys: [String]
    let fields: [String: FMValue]
    let body: String
    let modified: Date

    var title: String {
        if let t = fields["title"]?.text, !t.isEmpty { return t }
        if let n = fields["name"]?.text, !n.isEmpty { return n }
        return url.deletingPathExtension().lastPathComponent
    }
    var kind: String? {
        switch corpus {
        case .memory: return fields["kind"]?.text
        case .skills: return "skill"
        case .routines: return "routine"
        }
    }
    var tags: [String] { fields["tags"]?.items ?? [] }
    var agent: String? { fields["agent"]?.text.nilIfEmpty }
    var repo: String? { fields["repo"]?.text.nilIfEmpty }
    var source: String? { fields["source"]?.text.nilIfEmpty }
    var updatedText: String? { fields["updated"]?.text.nilIfEmpty }
    var updated: Date { updatedText.flatMap(Dates.parse) ?? modified }
    var summary: String {
        if let d = fields["description"]?.text, !d.isEmpty { return d }
        if corpus == .routines, let s = fields["schedule"]?.text {
            let first = Markdown.plainSummary(body)
            return first.isEmpty ? "Runs \(s)" : first
        }
        return Markdown.plainSummary(body)
    }
}

extension String {
    var nilIfEmpty: String? { isEmpty ? nil : self }
}

enum Dates {
    nonisolated(unsafe) private static let iso: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter(); f.formatOptions = [.withInternetDateTime]; return f
    }()
    nonisolated(unsafe) private static let isoFrac: ISO8601DateFormatter = {
        let f = ISO8601DateFormatter(); f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]; return f
    }()
    static func parse(_ s: String) -> Date? { iso.date(from: s) ?? isoFrac.date(from: s) }
}

// MARK: - CLI JSON

struct SearchResponse: Decodable { let results: [SearchHit] }

struct SearchHit: Decodable, Identifiable, Hashable {
    var id: String { path + "#" + (heading ?? "") }
    let corpus: String
    let heading: String?
    let path: String
    let score: Double?
    let snippet: String
    let title: String
    let kind: String?
    let updated: String?
}

struct PathsInfo: Decodable {
    let root: String
    let cache: String
    let index: String
}

struct ImportPlan: Decodable, Identifiable, Hashable {
    let id: String
    let adapter: String
    let input: String
    let made_at: String
    let items: [ImportItem]
    let applied: [Applied]

    struct Applied: Decodable, Hashable { let item: String; let path: String; let mode: String; let at: String }

    var madeAt: Date? { Dates.parse(made_at) }
    var appliedIDs: Set<String> { Set(applied.map(\.item)) }
    var pending: [ImportItem] { items.filter { !appliedIDs.contains($0.id) && $0.isActionable } }
    var isSyncDrift: Bool { input.contains("/sync/drift-") }
    var adapterTitle: String {
        if isSyncDrift { return "Sync Edits" }
        switch adapter {
        case "claude-code": return "Claude Code"
        case "agents-md": return "AGENTS.md"
        case "cursor": return "Cursor"
        case "mem0": return "Mem0"
        case "markdown": return "Markdown"
        case "sync-drift", "drift": return "Sync edits"
        default: return adapter.capitalized
        }
    }
}

struct ImportItem: Decodable, Identifiable, Hashable {
    let id: String
    let `class`: ImportClass
    let title: String
    let origin: String
    let candidate: Candidate?
    let matched: Match?
    let diff: String?
    let note: String?
    let target: String?
    let findings: [Finding]

    struct Candidate: Decodable, Hashable {
        let body: String
        let kind: String?
        let tags: [String]?
        let path: String?
        let repo: String?
    }
    struct Match: Decodable, Hashable {
        let path: String
        let title: String
        let similarity: Double
        let reason: String
        let in_batch: Bool
    }
    struct Finding: Decodable, Hashable { let kind: String; let field: String; let line: Int }

    var isActionable: Bool { [.new, .nearDuplicate, .conflict].contains(`class`) }
}

enum ImportClass: String, Decodable, CaseIterable, Hashable {
    case new
    case duplicate
    case nearDuplicate = "near_duplicate"
    case conflict
    case refused
    case invalid

    var title: String {
        switch self {
        case .new: return "New"
        case .duplicate: return "Duplicates"
        case .nearDuplicate: return "Near Duplicates"
        case .conflict: return "Conflicts"
        case .refused: return "Refused"
        case .invalid: return "Invalid"
        }
    }
    var symbol: String {
        switch self {
        case .new: return "plus.circle.fill"
        case .duplicate: return "equal.circle.fill"
        case .nearDuplicate: return "square.on.square.fill"
        case .conflict: return "exclamationmark.triangle.fill"
        case .refused: return "hand.raised.fill"
        case .invalid: return "xmark.octagon.fill"
        }
    }
    var explanation: String {
        switch self {
        case .new: return "Not in your memory yet. Selected by default."
        case .duplicate: return "Already in your memory word for word. Nothing to do."
        case .nearDuplicate: return "Very close to a note you have. Imported as a separate note if selected."
        case .conflict: return "Disagrees with a note you have. Compare before you choose."
        case .refused: return "Looks like a key or credential. Never stored or written."
        case .invalid: return "Could not be read."
        }
    }
}

struct SyncStatus: Decodable {
    let repo: String?
    let global_rules: Int
    let repo_rules: Int
    let targets: [SyncFile]
    let notes: [String]
}

struct SyncFile: Decodable, Hashable, Identifiable {
    var id: String { path }
    let path: String
    let scope: String
    let state: String
    let rules: Int
    let detected: Bool
    let detail: String?
    let targets: [String]
}

struct SyncDryRun: Decodable {
    struct Report: Decodable {
        let outcomes: [Outcome]
    }
    struct Outcome: Decodable, Hashable, Identifiable {
        var id: String { path }
        let action: String
        let detail: String?
        let diff: String?
        let path: String
        let targets: [String]
    }
    let report: Report
}

struct ApplyReport: Decodable {
    struct Written: Decodable { let item: String; let path: String }
    let written: [Written]
    let skipped: [[String]]
    let failed: [[String]]
}
