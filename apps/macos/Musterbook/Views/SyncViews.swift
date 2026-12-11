import SwiftUI

enum SyncTool: String, CaseIterable, Identifiable, Hashable {
    case claudeCode = "claude-code", codex, cursor, grokBuild = "grok-build"
    var id: String { rawValue }
    var title: String {
        switch self {
        case .claudeCode: return "Claude Code"
        case .codex: return "Codex and T3 Code"
        case .cursor: return "Cursor"
        case .grokBuild: return "Grok Build"
        }
    }
    var symbol: String {
        switch self {
        case .claudeCode: return "asterisk"
        case .codex: return "terminal"
        case .cursor: return "cursorarrow.rays"
        case .grokBuild: return "hammer"
        }
    }
    var reads: String {
        switch self {
        case .claudeCode: return "Reads CLAUDE.md in the repository and ~/.claude/CLAUDE.md."
        case .codex: return "Reads AGENTS.md in the repository and ~/.codex/AGENTS.md. T3 Code drives Codex and Claude Code, so it follows both."
        case .cursor: return "Reads .cursor/rules/musterbook.mdc (always applied), which carries global rules too."
        case .grokBuild: return "Reads AGENTS.md in the repository and ~/.grok/rules/musterbook.md."
        }
    }
}

enum SyncState {
    static func title(_ s: String) -> String {
        switch s {
        case "in-sync": return "In Sync"
        case "out-of-date": return "Out of Date"
        case "drifted": return "Edited by Hand"
        case "missing": return "Not Set Up"
        case "empty": return "No Rules"
        default: return s.replacingOccurrences(of: "-", with: " ").capitalized
        }
    }
    static func symbol(_ s: String) -> String {
        switch s {
        case "in-sync": return "checkmark.circle.fill"
        case "out-of-date": return "arrow.clockwise.circle.fill"
        case "drifted": return "pencil.circle.fill"
        case "missing": return "circle.dashed"
        case "empty": return "minus.circle"
        default: return "questionmark.circle"
        }
    }
    static func color(_ s: String) -> Color {
        switch s {
        case "in-sync": return .green
        case "out-of-date": return .orange
        case "drifted": return .yellow
        default: return .secondary
        }
    }
    static func rank(_ s: String) -> Int {
        switch s {
        case "drifted": return 4
        case "out-of-date": return 3
        case "missing": return 2
        case "empty": return 1
        default: return 0
        }
    }
    static func explanation(_ s: String) -> String {
        switch s {
        case "in-sync": return "The file has your current rules."
        case "out-of-date": return "Your rules changed since the last sync. Sync Now writes the new copy."
        case "drifted": return "Someone edited Musterbook's block in this file by hand. Import Changes keeps those edits as notes for review; Sync skips this file until then."
        case "missing": return "The file doesn't exist yet. Sync Now creates it."
        case "empty": return "There are no rules for this scope, so there's nothing to write."
        default: return ""
        }
    }
}

extension AppModel {
    func files(for tool: SyncTool) -> [SyncFile] {
        (syncStatus?.targets ?? []).filter { $0.targets.contains(tool.rawValue) }
            .sorted { $0.scope > $1.scope }
    }
    func state(for tool: SyncTool) -> String? {
        files(for: tool).max { SyncState.rank($0.state) < SyncState.rank($1.state) }?.state
    }
}

struct SyncToolListView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav

    var body: some View {
        @Bindable var nav = nav
        List(selection: $nav.tool) {
            Section {
                ForEach(SyncTool.allCases) { tool in
                    SyncToolRow(tool: tool).tag(tool)
                }
            } header: {
                VStack(alignment: .leading, spacing: 2) {
                    if let s = model.syncStatus {
                        Text(s.repo ?? "Global rules only")
                        Text("\(s.global_rules) global \(s.global_rules == 1 ? "rule" : "rules") · \(s.repo_rules) for this repository")
                            .font(.caption).foregroundStyle(.secondary).textCase(nil)
                    }
                }
            }
        }
        .listStyle(.inset)
        .solidListHeader()
        .navigationTitle("Sync")
        .navigationSubtitle(model.syncRepo.isEmpty ? "Global" : (model.syncRepo as NSString).abbreviatingWithTildeInPath)
    }
}

struct SyncToolRow: View {
    @Environment(AppModel.self) private var model
    let tool: SyncTool
    var body: some View {
        let files = model.files(for: tool)
        let state = model.state(for: tool)
        HStack(spacing: 10) {
            Image(systemName: tool.symbol)
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(.white)
                .frame(width: 28, height: 28)
                .background(Color.accentColor.gradient, in: RoundedRectangle(cornerRadius: 7, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {
                Text(tool.title).font(.headline)
                Text(files.map { short($0.path) }.joined(separator: ", ").nilIfEmpty ?? "No files")
                    .font(.caption.monospaced()).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
            }
            Spacer()
            if let state {
                Label(SyncState.title(state), systemImage: SyncState.symbol(state))
                    .labelStyle(.iconOnly)
                    .foregroundStyle(SyncState.color(state))
                    .font(.title3)
                    .help(SyncState.title(state))
            }
        }
        .padding(.vertical, 4)
    }
    private func short(_ p: String) -> String {
        if let repo = model.syncRepoPath, p.hasPrefix(repo + "/") { return String(p.dropFirst(repo.count + 1)) }
        return (p as NSString).abbreviatingWithTildeInPath
    }
}

struct SyncDetailView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav
    // Repository files by default; global files (~/.claude/CLAUDE.md and friends) only when chosen.
    @AppStorage(Defaults.syncScope) private var scope = "repo"
    @State private var preview: [SyncDryRun.Outcome]?
    @State private var busy = false
    @State private var message: String?
    @State private var error: String?

    var body: some View {
        let tool = nav.tool ?? .claudeCode
        Form {
            Section {
                LabeledContent("Repository") {
                    HStack {
                        Text(model.syncRepo.isEmpty ? "None (global rules only)" : (model.syncRepo as NSString).abbreviatingWithTildeInPath)
                            .foregroundStyle(model.syncRepoPath == nil ? .secondary : .primary)
                            .lineLimit(1).truncationMode(.middle)
                        Button("Choose…") { chooseRepo() }
                    }
                }
                Picker("Sync", selection: $scope) {
                    Text("Repository").tag("repo")
                    Text("Global").tag("global")
                    Text("Both").tag("both")
                }
                .pickerStyle(.segmented)
                .disabled(model.syncRepoPath == nil)
                if model.syncRepoPath != nil && scope == "repo" {
                    Text("Global files (~/.claude/CLAUDE.md, ~/.codex/AGENTS.md, ~/.grok/rules/musterbook.md) change only when you choose Global or Both.")
                        .font(.caption).foregroundStyle(.secondary)
                }
            }

            Section {
                ForEach(model.files(for: tool)) { f in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack(alignment: .firstTextBaseline) {
                            Label {
                                Text(SyncState.title(f.state))
                            } icon: {
                                Image(systemName: SyncState.symbol(f.state)).foregroundStyle(SyncState.color(f.state))
                            }
                            .font(.headline)
                            Spacer()
                            Text(f.scope == "repo" ? "Repository" : "Global").font(.caption).foregroundStyle(.secondary)
                        }
                        Text(displayPath(f.path))
                            .font(.callout.monospaced()).textSelection(.enabled)
                        Text(f.detail ?? SyncState.explanation(f.state))
                            .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                        HStack(spacing: 12) {
                            Text("\(f.rules) \(f.rules == 1 ? "rule" : "rules")").font(.caption).foregroundStyle(.secondary)
                            if f.targets.count > 1 {
                                Text("Shared with \(f.targets.filter { $0 != tool.rawValue }.compactMap { SyncTool(rawValue: $0)?.title }.joined(separator: ", "))")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            if FileManager.default.fileExists(atPath: f.path) {
                                Button("Open in Hashmark") { model.openInHashmark(URL(fileURLWithPath: f.path)) }.controlSize(.small)
                                Button("Reveal") { model.revealInFinder(URL(fileURLWithPath: f.path)) }.controlSize(.small)
                            }
                        }
                    }
                    .padding(.vertical, 4)
                }
                if model.files(for: tool).isEmpty {
                    Text(model.syncError ?? "No files for this tool in the chosen scope.").foregroundStyle(.secondary)
                }
            } header: {
                Label(tool.title, systemImage: tool.symbol)
            } footer: {
                Text(tool.reads).font(.caption).foregroundStyle(.secondary)
            }

            if let notes = model.syncStatus?.notes, !notes.isEmpty {
                Section("Notes") {
                    ForEach(notes, id: \.self) { Text($0).font(.callout).foregroundStyle(.secondary) }
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(tool.title)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button { Task { await importChanges() } } label: {
                    Label("Import Changes", systemImage: "square.and.arrow.down")
                }
                .help("Stage hand edits from drifted files as an import for review")
                .disabled(busy || !(model.syncStatus?.targets.contains { $0.state == "drifted" } ?? false))
                Button { Task { await loadPreview() } } label: {
                    Label("Sync Now", systemImage: "arrow.triangle.2.circlepath")
                        .labelStyle(.titleAndIcon)
                }
                .help("Preview the changes, then write your rules into each tool's file")
                .disabled(busy || model.cliURL == nil)
            }
        }
        .sheet(item: Binding(get: { preview.map { SyncPreview(outcomes: $0) } }, set: { if $0 == nil { preview = nil } })) { p in
            SyncConfirmSheet(outcomes: p.outcomes, display: displayPath) {
                preview = nil
                Task { await sync() }
            }
        }
        .alert("Sync", isPresented: Binding(get: { error != nil || message != nil }, set: { if !$0 { error = nil; message = nil } })) {
            Button("OK") {}
        } message: { Text(error ?? message ?? "") }
        .task { await model.refreshSync() }
        .onChange(of: scope) { _, _ in Task { await model.refreshSync() } }
        .onChange(of: nav.debugSheet) { _, v in if v == "sync" { nav.debugSheet = nil; Task { await loadPreview() } } }
    }

    private func displayPath(_ p: String) -> String {
        if let repo = model.syncRepoPath, p.hasPrefix(repo + "/") {
            return ((model.syncRepo as NSString).abbreviatingWithTildeInPath as NSString).appendingPathComponent(String(p.dropFirst(repo.count + 1)))
        }
        return (p as NSString).abbreviatingWithTildeInPath
    }

    private func chooseRepo() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.prompt = "Choose"
        panel.message = "Choose the repository whose CLAUDE.md, AGENTS.md and Cursor rules Musterbook keeps in sync."
        if panel.runModal() == .OK, let url = panel.url { model.syncRepo = url.path }
    }

    private func loadPreview() async {
        busy = true; defer { busy = false }
        do {
            let outcomes = try await model.syncDryRun(scope: scope)
            if outcomes.allSatisfy({ !$0.action.hasPrefix("would") }) {
                message = "Everything is already in sync." + (outcomes.contains { $0.action == "skipped" } ? " Files edited by hand were skipped; use Import Changes first." : "")
            } else {
                preview = outcomes
            }
        } catch { self.error = error.localizedDescription }
    }

    private func sync() async {
        busy = true; defer { busy = false }
        if let e = await model.syncNow(scope: scope) { error = e }
    }

    private func importChanges() async {
        busy = true; defer { busy = false }
        if let e = await model.importDrift() { error = e } else {
            nav.sidebar = .imports
            nav.planID = model.plans.first?.id
        }
    }
}

struct SyncPreview: Identifiable { let id = UUID(); let outcomes: [SyncDryRun.Outcome] }

struct SyncConfirmSheet: View {
    @Environment(\.dismiss) private var dismiss
    let outcomes: [SyncDryRun.Outcome]
    let display: (String) -> String
    let onSync: () -> Void
    @State private var shown: String?

    private var changes: [SyncDryRun.Outcome] { outcomes.filter { $0.action.hasPrefix("would") } }
    private var skipped: [SyncDryRun.Outcome] { outcomes.filter { $0.action == "skipped" } }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 14) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 56, height: 56)
                VStack(alignment: .leading, spacing: 6) {
                    Text("Update \(changes.count) \(changes.count == 1 ? "file" : "files")?").font(.headline)
                    Text("Musterbook writes only inside its own marked block in each file and leaves the rest untouched.")
                        .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
            }
            List(selection: $shown) {
                ForEach(changes) { o in
                    HStack {
                        Image(systemName: o.action.contains("create") ? "doc.badge.plus" : "doc.badge.arrow.up")
                            .foregroundStyle(Color.accentColor)
                        Text(display(o.path)).font(.callout.monospaced()).lineLimit(1).truncationMode(.middle)
                        Spacer()
                        Text(o.action.replacingOccurrences(of: "would ", with: "")).font(.caption).foregroundStyle(.secondary)
                    }
                    .tag(o.path)
                }
                ForEach(skipped) { o in
                    HStack {
                        Image(systemName: "pencil.circle.fill").foregroundStyle(.yellow)
                        Text(display(o.path)).font(.callout.monospaced()).lineLimit(1).truncationMode(.middle)
                        Spacer()
                        Text("skipped, edited by hand").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            .listStyle(.bordered)
            .frame(height: min(CGFloat(outcomes.count) * 28 + 10, 160))
            if let d = changes.first(where: { $0.path == (shown ?? changes.first?.path) })?.diff {
                ScrollView([.vertical, .horizontal]) {
                    DiffText(diff: d).padding(10)
                }
                .frame(height: 200)
                .background(.background, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Sync") { onSync() }.keyboardShortcut(.defaultAction).disabled(changes.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 600)
    }
}

/// A unified diff with added and removed lines tinted, in the system monospaced font.
struct DiffText: View {
    let diff: String
    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(diff.components(separatedBy: "\n").filter { !$0.hasPrefix("~") }.enumerated()), id: \.offset) { _, line in
                Text(line.isEmpty ? " " : line)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(line.hasPrefix("@@") ? Color.secondary : .primary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(line.hasPrefix("+") && !line.hasPrefix("+++") ? Color.green.opacity(0.15)
                                : line.hasPrefix("-") && !line.hasPrefix("---") ? Color.red.opacity(0.15) : Color.clear)
            }
        }
        .textSelection(.enabled)
        .fixedSize(horizontal: true, vertical: false)
    }
}
