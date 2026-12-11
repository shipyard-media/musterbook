import SwiftUI

struct NoteListView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav
    let item: SidebarItem

    var body: some View {
        @Bindable var nav = nav
        let notes = model.notes(for: item)
        List(selection: $nav.notePath) {
            ForEach(notes) { note in
                NoteRow(note: note).tag(note.path)
                    .contextMenu { NoteContextMenu(note: note) }
            }
        }
        .listStyle(.inset)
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
        case .corpus(.skills): return "Add one with `almanac add skill <name>`."
        case .corpus(.routines): return "Add one with `almanac add routine <name>`."
        default: return ""
        }
    }
}

struct NoteRow: View {
    let note: Note
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline) {
                Text(note.title).font(.headline).lineLimit(1)
                Spacer(minLength: 6)
                Text(RelativeDay.string(note.updated)).font(.subheadline).foregroundStyle(.secondary).monospacedDigit()
            }
            Text(note.summary.isEmpty ? " " : note.summary)
                .font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
            HStack(spacing: 6) {
                if let kind = note.kind {
                    Label(kind.capitalized, systemImage: KindStyle.symbol(kind))
                }
                if let agent = note.agent { Text("·"); Text(agent) }
            }
            .font(.caption).foregroundStyle(.tertiary).labelStyle(.titleAndIcon)
        }
        .padding(.vertical, 4)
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
