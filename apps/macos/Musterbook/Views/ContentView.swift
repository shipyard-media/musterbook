import SwiftUI

struct ContentView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav
    @State private var columns = NavigationSplitViewVisibility.all
    @FocusState private var searchFocused: Bool
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        @Bindable var model = model
        @Bindable var nav = nav
        NavigationSplitView(columnVisibility: $columns) {
            SidebarView()
                .navigationSplitViewColumnWidth(min: 190, ideal: 220, max: 300)
        } content: {
            content
                .navigationSplitViewColumnWidth(min: 260, ideal: 320, max: 460)
        } detail: {
            detail
        }
        .searchable(text: $model.searchText, placement: .toolbar, prompt: "Search Musterbook")
        .searchFocused($searchFocused)
        .onChange(of: nav.focusSearch) { _, v in if v { searchFocused = true; nav.focusSearch = false } }
        .sheet(isPresented: $nav.showNewMemory) { NewMemorySheet() }
        .onChange(of: nav.sidebar) { _, _ in nav.notePath = nil }
        .onAppear { ScreenshotHooks.apply(model: model, nav: nav, openSettings: openSettings) }
    }

    private var isSearching: Bool { !model.searchText.trimmingCharacters(in: .whitespaces).isEmpty }

    @ViewBuilder private var content: some View {
        if isSearching {
            SearchResultsView()
        } else {
            switch nav.sidebar {
            case .imports: PlanListView()
            case .sync: SyncToolListView()
            case .some(let item): NoteListView(item: item)
            case .none: ContentUnavailableView("Nothing Selected", systemImage: "sidebar.left")
            }
        }
    }

    @ViewBuilder private var detail: some View {
        if !isSearching && nav.sidebar == .imports {
            if let id = nav.planID, let plan = model.plans.first(where: { $0.id == id }) {
                ImportPlanView(plan: plan).id(plan.id)
            } else {
                ContentUnavailableView("No Import Selected", systemImage: "tray.and.arrow.down",
                                       description: Text("Preview an import with `musterbook import <tool> <path>`, then review it here."))
            }
        } else if !isSearching && nav.sidebar == .sync {
            SyncDetailView()
        } else if let path = nav.notePath, let note = model.note(atPath: path) {
            NoteDetailView(note: note, searchTerms: isSearching ? model.searchText : nil)
        } else {
            ContentUnavailableView("No Note Selected", systemImage: "doc.text")
        }
    }
}
