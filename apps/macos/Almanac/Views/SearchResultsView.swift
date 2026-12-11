import SwiftUI

struct SearchResultsView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav

    var body: some View {
        @Bindable var nav = nav
        // A flat list in rank order: rows inside List sections didn't size to their content on macOS 27.
        List(selection: $nav.notePath) {
            ForEach(Array(rankedHits.enumerated()), id: \.element.id) { index, hit in
                SearchHitRow(hit: hit, isSelected: nav.notePath == hit.path).tag(hit.path)
                    .contextMenu { if let n = model.note(atPath: hit.path) { NoteContextMenu(note: n) } }
                    .listRowInsets(EdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 12))
                    .listRowSeparator(index > 0 && rankedHits[index - 1].path == nav.notePath || nav.notePath == hit.path ? .hidden : .automatic, edges: .top)
                    .listRowSeparator(nav.notePath == hit.path ? .hidden : .automatic, edges: .bottom)
            }
        }
        .listStyle(.inset)
        .solidListHeader()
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
        VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(hit.title).font(.headline).lineLimit(1).truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let u = hit.updated.flatMap(Dates.parse) {
                    Text(RelativeDay.string(u)).font(.subheadline)
                        .foregroundStyle(isSelected ? AnyShapeStyle(.white.opacity(0.85)) : AnyShapeStyle(.secondary))
                        .monospacedDigit().lineLimit(1).fixedSize().layoutPriority(1)
                }
            }
            Text(Markdown.highlighted(snippet: hit.snippet, tint: !isSelected))
                .font(.subheadline)
                .foregroundStyle(isSelected ? AnyShapeStyle(.white.opacity(0.9)) : AnyShapeStyle(.secondary))
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 6) {
                let kind = hit.kind ?? (hit.corpus == "skills" ? "skill" : hit.corpus == "routines" ? "routine" : nil)
                if let kind { Label(kind.capitalized, systemImage: KindStyle.symbol(kind)) }
                if let h = hit.heading, !h.isEmpty, h != "description" { Text("·"); Text(h).lineLimit(1) }
            }
            .font(.caption)
            .foregroundStyle(isSelected ? AnyShapeStyle(.white.opacity(0.8)) : AnyShapeStyle(.tertiary))
            .padding(.top, 1)
        }
    }
}
