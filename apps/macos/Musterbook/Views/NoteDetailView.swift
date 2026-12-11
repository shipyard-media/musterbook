import SwiftUI

struct NoteDetailView: View {
    @Environment(AppModel.self) private var model
    let note: Note
    var searchTerms: String?
    @AppStorage("detail.showAllFields") private var showAll = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(note.title)
                        .font(.system(size: 26, weight: .bold))
                        .textSelection(.enabled)
                    if note.corpus != .memory, let d = note.fields["description"]?.text {
                        Text(d).font(.title3).foregroundStyle(.secondary).textSelection(.enabled)
                    }
                }
                FrontMatterTable(note: note, showAll: $showAll)
                MarkdownView(source: note.body)
            }
            .padding(.horizontal, 32)
            .padding(.vertical, 24)
            .frame(maxWidth: 760, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
        .navigationTitle(note.title)
        .navigationSubtitle(note.path)
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                Button { model.openInHashmark(note.url) } label: {
                    Label("Open in Hashmark", systemImage: "square.and.pencil.circle")
                }
                .help("Open in Hashmark (⌘O)")
                Button { model.revealInFinder(note.url) } label: {
                    Label("Reveal in Finder", systemImage: "folder")
                }
                .help("Reveal in Finder (⇧⌘R)")
                ShareLink(item: note.url)
            }
        }
    }
}

/// The compact front matter table: the fields people scan for, then a disclosure for the rest.
struct FrontMatterTable: View {
    let note: Note
    @Binding var showAll: Bool

    private var primaryKeys: [String] {
        switch note.corpus {
        case .memory: return ["kind", "tags", "agent", "repo", "source", "updated"]
        case .skills: return ["version", "tools", "approvals", "policy"]
        case .routines: return ["schedule", "enabled", "skill", "agent", "approval"]
        }
    }

    private var otherKeys: [String] {
        note.keys.filter { !primaryKeys.contains($0) && !["title", "name", "description"].contains($0) }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 14, verticalSpacing: 7) {
                ForEach(primaryKeys.filter { note.fields[$0] != nil || $0 == "updated" }, id: \.self) { key in
                    row(key)
                }
                if showAll {
                    ForEach(otherKeys, id: \.self) { key in row(key) }
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 12)
            .padding(.bottom, otherKeys.isEmpty ? 12 : 6)

            if !otherKeys.isEmpty {
                Button {
                    withAnimation(.snappy(duration: 0.2)) { showAll.toggle() }
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.bold))
                            .rotationEffect(.degrees(showAll ? 90 : 0))
                        Text(showAll ? "Fewer Fields" : "\(otherKeys.count) More Fields")
                    }
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .padding(.horizontal, 14)
                .padding(.bottom, 10)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.fill.quinary, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
    }

    @ViewBuilder private func row(_ key: String) -> some View {
        GridRow {
            Text(label(key))
                .font(.callout)
                .foregroundStyle(.secondary)
                .gridColumnAlignment(.trailing)
            value(key)
                .font(.callout)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func label(_ key: String) -> String {
        switch key {
        case "last_source": return "Last Source"
        case "id": return "ID"
        default: return key.replacingOccurrences(of: "_", with: " ").capitalized
        }
    }

    @ViewBuilder private func value(_ key: String) -> some View {
        let v = note.fields[key]
        switch key {
        case "kind":
            Label((v?.text ?? "").capitalized, systemImage: KindStyle.symbol(v?.text))
        case "tags", "tools", "approvals", "links", "supersedes", "policy":
            let items = v?.items ?? []
            if items.isEmpty { Text("None").foregroundStyle(.tertiary) } else { TokenFlow(items: items, mono: key != "tags") }
        case "updated", "created":
            if let s = v?.text, let d = Dates.parse(s) {
                Text(d.formatted(date: .abbreviated, time: .shortened))
            } else if key == "updated" {
                Text(note.modified.formatted(date: .abbreviated, time: .shortened)).foregroundStyle(.secondary)
                    .help("No updated field; this is the file's modification date")
            } else { Text(v?.text ?? "") }
        case "enabled":
            Text(v?.text == "false" ? "No" : "Yes")
        case "schedule", "id", "source", "last_source", "repo":
            Text(v?.text ?? "").font(.system(.callout, design: .monospaced))
        default:
            Text(v?.text ?? "")
        }
    }
}

/// Wrapping row of capsule tokens (filled, no outline).
struct TokenFlow: View {
    let items: [String]
    var mono = false
    var body: some View {
        FlowLayout(spacing: 5) {
            ForEach(items, id: \.self) { t in
                Text(t)
                    .font(mono ? .system(.caption, design: .monospaced) : .caption)
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(.fill.tertiary, in: Capsule())
            }
        }
    }
}

struct FlowLayout: Layout {
    var spacing: CGFloat = 6
    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, rowH: CGFloat = 0, maxX: CGFloat = 0
        for s in subviews {
            let size = s.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > width { x = 0; y += rowH + spacing; rowH = 0 }
            x += size.width + spacing; rowH = max(rowH, size.height); maxX = max(maxX, x - spacing)
        }
        return CGSize(width: maxX, height: y + rowH)
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, rowH: CGFloat = 0
        for s in subviews {
            let size = s.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > bounds.maxX { x = bounds.minX; y += rowH + spacing; rowH = 0 }
            s.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing; rowH = max(rowH, size.height)
        }
    }
}
