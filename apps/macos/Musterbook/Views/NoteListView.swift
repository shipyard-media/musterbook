import SwiftUI

struct NoteListView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav
    let item: SidebarItem

    var body: some View {
        @Bindable var nav = nav
        let notes = model.notes(for: item)
        List(selection: $nav.notePath) {
            ForEach(Array(notes.enumerated()), id: \.element.path) { index, note in
                NoteRow(note: note, isSelected: nav.notePath == note.path)
                    .tag(note.path)
                    .contextMenu { NoteContextMenu(note: note) }
                    .listRowInsets(EdgeInsets(top: 10, leading: 12, bottom: 10, trailing: 12))
                    // Mail-style: hide the separator above the selected row and the one below it.
                    .listRowSeparator(hidesTopSeparator(index, notes) ? .hidden : .automatic, edges: .top)
                    .listRowSeparator(nav.notePath == note.path ? .hidden : .automatic, edges: .bottom)
            }
        }
        .listStyle(.inset)
        .solidListHeader()
        .alternatingRowBackgrounds(.disabled)
        .overlay {
            if notes.isEmpty && !model.isLoading {
                ContentUnavailableView(emptyTitle, systemImage: emptySymbol, description: Text(emptyMessage))
            }
        }
        .navigationTitle(item.title)
        .navigationSubtitle(subtitle(notes.count))
        .toolbar {
            ToolbarItem {
                Button { nav.showNewMemory = true } label: { Label("New Memory", systemImage: "square.and.pencil") }
                    .help("New Memory (⌘N)")
                    .disabled(model.cliURL == nil)
            }
        }
        .onAppear { if nav.notePath == nil { nav.notePath = notes.first?.path } }
        .onChange(of: notes.map(\.path)) { _, paths in
            if nav.notePath == nil || !paths.contains(nav.notePath!) { nav.notePath = paths.first }
        }
        .onChange(of: item) { _, _ in nav.notePath = model.notes(for: item).first?.path }
    }

    private func hidesTopSeparator(_ index: Int, _ notes: [Note]) -> Bool {
        guard let selected = nav.notePath else { return false }
        if notes[index].path == selected { return true }
        return index > 0 && notes[index - 1].path == selected
    }

    private func subtitle(_ n: Int) -> String {
        switch item {
        case .corpus(.skills): return n == 1 ? "1 skill" : "\(n) skills"
        case .corpus(.routines): return n == 1 ? "1 routine" : "\(n) routines"
        default: return n == 1 ? "1 note" : "\(n) notes"
        }
    }
    private var emptyTitle: String { if case .corpus(let c) = item { return "No \(c.title)" }; return "No Notes" }
    private var emptySymbol: String { if case .corpus(let c) = item { return c.symbol }; return "doc.text" }
    private var emptyMessage: String {
        switch item {
        case .corpus(.memory): return "Add one with ⌘N, or let an agent save one through the MCP server."
        case .corpus(.skills): return "Add one with `musterbook add skill <name>`."
        case .corpus(.routines): return "Add one with `musterbook add routine <name>`."
        default: return ""
        }
    }
}

struct NoteRow: View {
    let note: Note
    var isSelected = false
    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(note.title)
                    .font(.headline).lineLimit(1).truncationMode(.tail)
                    .frame(maxWidth: .infinity, alignment: .leading)
                Text(RelativeDay.string(note.updated))
                    .font(.subheadline)
                    .foregroundStyle(isSelected ? AnyShapeStyle(.white.opacity(0.85)) : AnyShapeStyle(.secondary))
                    .monospacedDigit()
                    .lineLimit(1)
                    .fixedSize()
                    .layoutPriority(1)
            }
            Text(note.summary.isEmpty ? " " : note.summary)
                .font(.subheadline)
                .foregroundStyle(isSelected ? AnyShapeStyle(.white.opacity(0.9)) : AnyShapeStyle(.secondary))
                .lineLimit(2)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 6) {
                if let kind = note.kind {
                    Label(kind.capitalized, systemImage: KindStyle.symbol(kind))
                }
                if let agent = note.agent { Text("·"); Text(agent) }
            }
            .font(.caption)
            .foregroundStyle(isSelected ? AnyShapeStyle(.white.opacity(0.8)) : AnyShapeStyle(.tertiary))
            .labelStyle(.titleAndIcon)
            .padding(.top, 1)
        }
    }
}

struct NoteContextMenu: View {
    @Environment(AppModel.self) private var model
    let note: Note
    var body: some View {
        Button("Open in Hashmark") { model.openInHashmark(note.url) }
        Button("Reveal in Finder") { model.revealInFinder(note.url) }
        Divider()
        Button("Copy Path") { NSPasteboard.general.clearContents(); NSPasteboard.general.setString(note.url.path, forType: .string) }
        if let id = note.fields["id"]?.text {
            Button("Copy ID") { NSPasteboard.general.clearContents(); NSPasteboard.general.setString(id, forType: .string) }
        }
    }
}

enum RelativeDay {
    static func string(_ date: Date) -> String {
        let cal = Calendar.current
        if cal.isDateInToday(date) { return date.formatted(date: .omitted, time: .shortened) }
        if cal.isDateInYesterday(date) { return "Yesterday" }
        if let days = cal.dateComponents([.day], from: date, to: .now).day, days < 7 {
            return date.formatted(.dateTime.weekday(.wide))
        }
        return date.formatted(date: .numeric, time: .omitted)
    }
}
