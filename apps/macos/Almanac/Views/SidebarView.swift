import SwiftUI

struct SidebarView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav
    @AppStorage("sidebar.kinds") private var showKinds = true
    @AppStorage("sidebar.tags") private var showTags = false
    @AppStorage("sidebar.agents") private var showAgents = true
    @AppStorage("sidebar.repos") private var showRepos = true

    var body: some View {
        @Bindable var nav = nav
        List(selection: $nav.sidebar) {
            Section("Library") {
                ForEach(Corpus.allCases) { c in
                    Label(c.title, systemImage: c.symbol)
                        .badge(model.notes(in: c).count)
                        .tag(SidebarItem.corpus(c))
                }
            }
            Section("Review") {
                Label("Imports", systemImage: "tray.and.arrow.down")
                    .badge(model.pendingImportCount)
                    .tag(SidebarItem.imports)
                Label("Sync", systemImage: "arrow.triangle.2.circlepath")
                    .badge(model.syncAttentionCount)
                    .tag(SidebarItem.sync)
            }
            facetSection("Kinds", isExpanded: $showKinds, model.kinds) { .kind($0) } icon: { KindStyle.symbol($0) }
            facetSection("Tags", isExpanded: $showTags, model.tags) { .tag($0) } icon: { _ in "number" }
            facetSection("Agents", isExpanded: $showAgents, model.agents) { .agent($0) } icon: { _ in "cpu" }
            facetSection("Repos", isExpanded: $showRepos, model.repos) { .repo($0) } icon: { _ in "arrow.triangle.branch" }
        }
        .listStyle(.sidebar)
        .overlay(alignment: .bottom) { if model.cliURL == nil { CLIMissingBanner() } }
    }

    @ViewBuilder
    private func facetSection(_ title: String, isExpanded: Binding<Bool>, _ values: [(String, Int)],
                              item: @escaping (String) -> SidebarItem, icon: @escaping (String) -> String) -> some View {
        if !values.isEmpty {
            Section(title, isExpanded: isExpanded) {
                ForEach(values, id: \.0) { value, count in
                    Label(item(value).title, systemImage: icon(value))
                        .badge(count)
                        .tag(item(value))
                        .help(value)
                }
            }
        }
    }
}

struct CLIMissingBanner: View {
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Label("Command line tool not found", systemImage: "exclamationmark.triangle.fill")
                .font(.callout.weight(.semibold))
                .symbolRenderingMode(.multicolor)
            Text("Search, imports and sync need `almanac`. Set its path in Settings.")
                .font(.caption).foregroundStyle(.secondary)
            SettingsLink { Text("Open Settings…") }.controlSize(.small)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
        .padding(10)
    }
}

enum KindStyle {
    static func symbol(_ kind: String?) -> String {
        switch kind {
        case "project": return "folder"
        case "decision": return "checkmark.seal"
        case "preference": return "slider.horizontal.3"
        case "rule": return "list.bullet.clipboard"
        case "handoff": return "arrow.left.arrow.right"
        case "fact": return "info.circle"
        case "person": return "person"
        case "skill": return "wand.and.stars"
        case "routine": return "clock.arrow.circlepath"
        default: return "doc.text"
        }
    }
}
