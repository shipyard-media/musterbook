import AppKit
import Observation
import SwiftUI

enum SidebarItem: Hashable {
    case corpus(Corpus)
    case imports
    case sync
    case kind(String)
    case tag(String)
    case agent(String)
    case repo(String)

    var title: String {
        switch self {
        case .corpus(let c): return c.title
        case .imports: return "Imports"
        case .sync: return "Sync"
        case .kind(let k): return k.capitalized
        case .tag(let t): return t
        case .agent(let a): return a
        case .repo(let r): return r.split(separator: "/").last.map(String.init) ?? r
        }
    }
}

enum Defaults {
    static let root = "storeRoot"
    static let cliPath = "cliPath"
    static let syncRepo = "syncRepo"
    static let syncScope = "syncScope"
}

/// The app's state: the store as read from disk, staged import plans and sync status.
@MainActor @Observable
final class AppModel {
    var notes: [Note] = []
    var plans: [ImportPlan] = []
    var syncStatus: SyncStatus?
    var syncError: String?
    var cliURL: URL?
    var cachePath: String?
    var lastError: String?
    var isLoading = false

    var searchText = "" { didSet { scheduleSearch() } }
    var searchHits: [SearchHit] = []
    var searchError: String?
    var isSearching = false

    var rootPath: String {
        didSet { UserDefaults.standard.set(rootPath, forKey: Defaults.root); reload(restartWatcher: true) }
    }
    var cliPathSetting: String {
        didSet { UserDefaults.standard.set(cliPathSetting, forKey: Defaults.cliPath); locateCLI(); reload(restartWatcher: true) }
    }
    var syncRepo: String {
        didSet { UserDefaults.standard.set(syncRepo, forKey: Defaults.syncRepo); Task { await refreshSync() } }
    }

    @ObservationIgnored private var watcher: FolderWatcher?
    @ObservationIgnored private var searchTask: Task<Void, Never>?
    @ObservationIgnored private var reloadTask: Task<Void, Never>?

    init() {
        let env = ProcessInfo.processInfo.environment
        let d = UserDefaults.standard
        rootPath = env["MUSTERBOOK_HOME"].flatMap { $0.isEmpty ? nil : $0 } ?? d.string(forKey: Defaults.root) ?? "~/Musterbook"
        cliPathSetting = d.string(forKey: Defaults.cliPath) ?? ""
        syncRepo = env["MUSTERBOOK_SYNC_REPO"] ?? d.string(forKey: Defaults.syncRepo) ?? ""
        locateCLI()
        reload(restartWatcher: true)
    }

    var rootURL: URL { URL(fileURLWithPath: (rootPath as NSString).expandingTildeInPath).resolvingSymlinksInPath().standardizedFileURL }
    var cli: CLI? { cliURL.map { CLI(executable: $0, root: rootURL.path) } }

    func locateCLI() { cliURL = CLI.locate(preferred: cliPathSetting) }

    // MARK: Loading

    func reload(restartWatcher: Bool = false) {
        if restartWatcher { startWatching() }
        reloadTask?.cancel()
        reloadTask = Task {
            isLoading = true
            let root = rootURL
            let loaded = await Task.detached(priority: .userInitiated) { StoreReader.read(root: root) }.value
            if Task.isCancelled { return }
            notes = loaded
            await refreshPaths()
            refreshPlans()
            await refreshSync()
            if !searchText.isEmpty { scheduleSearch(immediate: true) }
            isLoading = false
        }
    }

    private func startWatching() {
        watcher = FolderWatcher(paths: [rootURL.path]) { [weak self] in
            self?.reloadSoon()
        }
    }

    @ObservationIgnored private var pendingReload: DispatchWorkItem?
    private func reloadSoon() {
        pendingReload?.cancel()
        let item = DispatchWorkItem { [weak self] in self?.reload() }
        pendingReload = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25, execute: item)
    }

    private func refreshPaths() async {
        guard let cli else { cachePath = nil; return }
        if let p = try? await cli.json(PathsInfo.self, ["paths", "--json"]) {
            cachePath = p.cache
            lastError = nil
        }
    }

    /// Staged plans live in `<cache>/import/imp_*.json`; reading them for display is fine, applying goes through the CLI.
    func refreshPlans() {
        guard let cachePath else { plans = []; return }
        let dir = URL(fileURLWithPath: cachePath).appendingPathComponent("import")
        let files = (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
        plans = files.filter { $0.lastPathComponent.hasPrefix("imp_") && $0.pathExtension == "json" }
            .compactMap { try? JSONDecoder().decode(ImportPlan.self, from: Data(contentsOf: $0)) }
            .sorted { $0.made_at > $1.made_at }
    }

    var syncRepoPath: String? {
        let p = (syncRepo as NSString).expandingTildeInPath
        guard !p.isEmpty else { return nil }
        // realpath, not resolvingSymlinksInPath: the CLI reports /private/tmp/..., which that strips.
        guard let r = realpath(p, nil) else { return p }
        defer { free(r) }
        return String(cString: r)
    }

    /// The scope chosen in the Sync view: repo (default), global or both.
    var syncScopeValue: String {
        let v = UserDefaults.standard.string(forKey: Defaults.syncScope) ?? "repo"
        return ["repo", "global", "both"].contains(v) ? v : "repo"
    }

    func refreshSync() async {
        guard let cli else { syncStatus = nil; syncError = "The musterbook command line tool wasn't found."; return }
        var args = ["sync", "--status", "--json"]
        if let repo = syncRepoPath { args += ["--repo", repo, "--scope", syncScopeValue] } else { args += ["--scope", "global"] }
        do {
            // `sync --status` exits 1 when a file needs attention but still prints the JSON.
            syncStatus = try await cli.json(SyncStatus.self, args, cwd: syncRepoPath, allowFailure: true)
            syncError = nil
        } catch {
            syncStatus = nil
            syncError = error.localizedDescription
        }
    }

    // MARK: Derived collections

    func notes(in corpus: Corpus) -> [Note] { notes.filter { $0.corpus == corpus } }

    func notes(for item: SidebarItem) -> [Note] {
        let list: [Note]
        switch item {
        case .corpus(let c): list = notes(in: c)
        case .kind(let k): list = notes.filter { $0.corpus == .memory && $0.kind == k }
        case .tag(let t): list = notes.filter { $0.tags.contains(t) }
        case .agent(let a): list = notes.filter { $0.agent == a }
        case .repo(let r): list = notes.filter { $0.repo == r }
        case .imports, .sync: list = []
        }
        return list.sorted { $0.updated > $1.updated }
    }

    func facet(_ key: (Note) -> [String]) -> [(String, Int)] {
        var counts: [String: Int] = [:]
        for n in notes { for v in key(n) { counts[v, default: 0] += 1 } }
        return counts.sorted { $0.value == $1.value ? $0.key < $1.key : $0.value > $1.value }
    }
    var kinds: [(String, Int)] { facet { $0.corpus == .memory ? [$0.kind].compactMap { $0 } : [] } }
    var tags: [(String, Int)] { facet { $0.tags } }
    var agents: [(String, Int)] { facet { [$0.agent].compactMap { $0 } } }
    var repos: [(String, Int)] { facet { [$0.repo].compactMap { $0 } } }
    var pendingImportCount: Int { plans.reduce(0) { $0 + $1.pending.count } }
    var syncAttentionCount: Int { syncStatus?.targets.filter { $0.state == "out-of-date" || $0.state == "drifted" }.count ?? 0 }

    func note(atPath path: String) -> Note? { notes.first { $0.path == path } }

    // MARK: Search

    private func scheduleSearch(immediate: Bool = false) {
        searchTask?.cancel()
        let q = searchText.trimmingCharacters(in: .whitespaces)
        guard !q.isEmpty else { searchHits = []; searchError = nil; isSearching = false; return }
        searchTask = Task {
            if !immediate { try? await Task.sleep(for: .milliseconds(120)) }
            if Task.isCancelled { return }
            guard let cli else { searchError = "The musterbook command line tool wasn't found. Set its path in Settings."; return }
            isSearching = true
            defer { isSearching = false }
            do {
                let terms = q.split(separator: " ").map(String.init)
                let r = try await cli.json(SearchResponse.self, ["search"] + terms + ["--scope", "all", "--limit", "50", "--json"])
                if Task.isCancelled { return }
                searchHits = r.results
                searchError = nil
            } catch {
                if Task.isCancelled { return }
                searchHits = []
                searchError = error.localizedDescription
            }
        }
    }

    // MARK: Actions (all writes go through the CLI)

    func applyImport(plan: ImportPlan, items: [ImportItem], replace: Bool = false) async -> String? {
        guard let cli else { return "The musterbook command line tool wasn't found." }
        let ids = items.map(\.id).joined(separator: ",")
        var args = ["import", "apply", plan.id, "--only", ids, "--yes", "--json"]
        if items.contains(where: { $0.class != .new }) { args += ["--resolve", replace ? "replace" : "new-file"] }
        do {
            let o = try await cli.run(args)
            refreshPlans()
            reload()
            if o.status != 0 { return o.stderr.trimmingCharacters(in: .whitespacesAndNewlines) }
            return nil
        } catch { return error.localizedDescription }
    }

    func syncDryRun(scope: String) async throws -> [SyncDryRun.Outcome] {
        guard let cli else { throw CLI.Failure(message: "The musterbook command line tool wasn't found.") }
        var args = ["sync", "--dry-run", "--json", "--scope", syncRepoPath == nil ? "global" : scope]
        if let repo = syncRepoPath { args += ["--repo", repo] }
        return try await cli.json(SyncDryRun.self, args, cwd: syncRepoPath, allowFailure: true).report.outcomes
    }

    func syncNow(scope: String) async -> String? {
        guard let cli else { return "The musterbook command line tool wasn't found." }
        var args = ["sync", "--json", "--scope", syncRepoPath == nil ? "global" : scope]
        if let repo = syncRepoPath { args += ["--repo", repo] }
        do {
            let o = try await cli.run(args, cwd: syncRepoPath)
            await refreshSync()
            return o.status == 0 ? nil : o.stderr.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
        } catch { return error.localizedDescription }
    }

    func importDrift() async -> String? {
        guard let cli else { return "The musterbook command line tool wasn't found." }
        var args = ["sync", "--import-drift"]
        if let repo = syncRepoPath { args += ["--repo", repo, "--scope", syncScopeValue] } else { args += ["--scope", "global"] }
        do {
            let o = try await cli.run(args, cwd: syncRepoPath)
            refreshPlans()
            await refreshSync()
            return o.status == 0 ? nil : o.stderr.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
        } catch { return error.localizedDescription }
    }

    func addMemory(title: String, kind: String, tags: String, body: String) async -> String? {
        guard let cli else { return "The musterbook command line tool wasn't found." }
        var args = ["add", "memory", title, "--kind", kind, "--stdin", "--source", "user"]
        let t = tags.split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        if !t.isEmpty { args += ["--tags", t.joined(separator: ",")] }
        do {
            let o = try await cli.run(args, stdin: body)
            reload()
            return o.status == 0 ? nil : o.stderr.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "musterbook: ", with: "")
        } catch { return error.localizedDescription }
    }

    // MARK: Finder and Hashmark

    static let hashmarkBundleID = "com.toddw.Hashmark"

    func openInHashmark(_ url: URL) {
        let ws = NSWorkspace.shared
        if let app = ws.urlForApplication(withBundleIdentifier: Self.hashmarkBundleID) {
            ws.open([url], withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration())
        } else {
            ws.open(url)
        }
    }

    func revealInFinder(_ url: URL) { NSWorkspace.shared.activateFileViewerSelecting([url]) }
}

/// Reads every note from disk off the main thread.
enum StoreReader {
    static func read(root: URL) -> [Note] {
        var out: [Note] = []
        let fm = FileManager.default
        let rootPath = root.resolvingSymlinksInPath().standardizedFileURL.path
        func walk(_ dir: URL, corpus: Corpus, only: ((URL) -> Bool)? = nil) {
            guard let e = fm.enumerator(at: dir, includingPropertiesForKeys: [.contentModificationDateKey, .isRegularFileKey], options: [.skipsHiddenFiles]) else { return }
            for case let url as URL in e {
                guard url.pathExtension.lowercased() == "md" else { continue }
                if let only, !only(url) { continue }
                guard let text = try? String(contentsOf: url, encoding: .utf8) else { continue }
                let fmParsed = FrontMatter.parse(text)
                let mod = (try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
                let rel = String(url.resolvingSymlinksInPath().standardizedFileURL.path.dropFirst(rootPath.count + 1))
                out.append(Note(path: rel, url: url, corpus: corpus, keys: fmParsed.keys, fields: fmParsed.values, body: fmParsed.body, modified: mod))
            }
        }
        walk(root.appendingPathComponent("memory"), corpus: .memory)
        walk(root.appendingPathComponent("skills"), corpus: .skills) { $0.lastPathComponent == "SKILL.md" }
        walk(root.appendingPathComponent("routines"), corpus: .routines)
        return out
    }
}
