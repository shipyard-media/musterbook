import SwiftUI

struct SearchResultsView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav

    var body: some View {
        @Bindable var nav = nav
        // A flat list in rank order: rows inside List sections didn't size to their content on macOS 27.
        List(selection: $nav.notePath) {
            ForEach(rankedHits) { hit in
                SearchHitRow(hit: hit, isSelected: nav.notePath == hit.path).tag(hit.path)
                    .contextMenu { if let n = model.note(atPath: hit.path) { NoteContextMenu(note: n) } }
            }
        }
        .listStyle(.inset)
        .overlay {
            if let err = model.searchError {
                ContentUnavailableView("Search Unavailable", systemImage: "exclamationmark.magnifyingglass", description: Text(err))
            } else if model.searchHits.isEmpty && !model.isSearching {
                ContentUnavailableView.search(text: model.searchText)
            }
        }
        .navigationTitle("Search")
        .navigationSubtitle(rankedHits.count == 1 ? "1 result" : "\(rankedHits.count) results")
        .onChange(of: model.searchHits) { _, hits in
            if nav.notePath == nil || !hits.contains(where: { $0.path == nav.notePath }) { nav.notePath = hits.first?.path }
        }
    }

    /// One row per file: the best-scoring chunk.
    private var rankedHits: [SearchHit] {
        var seen = Set<String>()
        return model.searchHits.filter { seen.insert($0.path).inserted }
    }
}

struct SearchHitRow: View {
    @Environment(AppModel.self) private var model
    let hit: SearchHit
    var isSelected = false
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline) {
                Text(hit.title).font(.headline).lineLimit(1)
                Spacer(minLength: 6)
                if let u = hit.updated.flatMap(Dates.parse) {
                    Text(RelativeDay.string(u)).font(.subheadline).foregroundStyle(.secondary).monospacedDigit()
                }
            }
            Text(Markdown.highlighted(snippet: hit.snippet, tint: !isSelected))
                .font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 6) {
                let kind = hit.kind ?? (hit.corpus == "skills" ? "skill" : hit.corpus == "routines" ? "routine" : nil)
                if let kind { Label(kind.capitalized, systemImage: KindStyle.symbol(kind)) }
                if let h = hit.heading, !h.isEmpty, h != "description" { Text("·"); Text(h).lineLimit(1) }
            }
            .font(.caption).foregroundStyle(.tertiary)
        }
        .padding(.vertical, 4)
    }
}
