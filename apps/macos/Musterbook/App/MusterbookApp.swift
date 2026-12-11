import SwiftUI

@main
struct MusterbookApp: App {
    @State private var model = AppModel()
    @State private var nav = Navigation()

    var body: some Scene {
        Window("Musterbook", id: "main") {
            ContentView()
                .environment(model)
                .environment(nav)
                .frame(minWidth: 860, minHeight: 520)
        }
        .defaultSize(width: 1180, height: 760)
        .windowToolbarStyle(.unified)
        .commands { MusterbookCommands(model: model, nav: nav) }

        Settings {
            SettingsView()
                .environment(model)
        }
    }
}

/// What's selected, shared with the menu commands.
@MainActor @Observable
final class Navigation {
    var sidebar: SidebarItem? = .corpus(.memory)
    var notePath: String?
    var planID: String?
    var tool: SyncTool? = .claudeCode
    var showNewMemory = false
    var focusSearch = false
    /// Set by ScreenshotHooks to open a sheet without clicking.
    var debugSheet: String?
}

struct MusterbookCommands: Commands {
    let model: AppModel
    let nav: Navigation

    var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("New Memory…") { nav.showNewMemory = true }
                .keyboardShortcut("n")
                .disabled(model.cliURL == nil)
        }
        CommandGroup(after: .newItem) {
            Divider()
            Button("Open in Hashmark") { if let n = selectedNote { model.openInHashmark(n.url) } }
                .keyboardShortcut("o")
                .disabled(selectedNote == nil)
            Button("Reveal in Finder") { if let n = selectedNote { model.revealInFinder(n.url) } }
                .keyboardShortcut("r", modifiers: [.command, .shift])
                .disabled(selectedNote == nil)
            Button("Reveal Store in Finder") { model.revealInFinder(model.rootURL) }
        }
        CommandGroup(after: .textEditing) {
            Button("Search Musterbook") { nav.focusSearch = true }
                .keyboardShortcut("f", modifiers: [.command, .option])
        }
        CommandGroup(after: .sidebar) {
            Button("Reload") { model.reload() }
                .keyboardShortcut("r")
            Divider()
        }
        CommandMenu("Go") {
            Button("Memory") { nav.sidebar = .corpus(.memory) }.keyboardShortcut("1")
            Button("Skills") { nav.sidebar = .corpus(.skills) }.keyboardShortcut("2")
            Button("Routines") { nav.sidebar = .corpus(.routines) }.keyboardShortcut("3")
            Button("Imports") { nav.sidebar = .imports }.keyboardShortcut("4")
            Button("Sync") { nav.sidebar = .sync }.keyboardShortcut("5")
        }
    }

    @MainActor private var selectedNote: Note? { nav.notePath.flatMap(model.note(atPath:)) }
}
