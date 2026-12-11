import SwiftUI

struct SettingsView: View {
    var body: some View {
        TabView {
            GeneralSettings().tabItem { Label("General", systemImage: "gearshape") }
        }
        .frame(width: 520)
    }
}

struct GeneralSettings: View {
    @Environment(AppModel.self) private var model
    @State private var rootDraft = ""
    @State private var cliDraft = ""

    var body: some View {
        Form {
            Section {
                LabeledContent("Store Folder") {
                    HStack {
                        TextField("Store Folder", text: $rootDraft, prompt: Text("~/Musterbook"))
                            .labelsHidden()
                            .onSubmit { model.rootPath = rootDraft }
                        Button("Choose…") { choose(directory: true) { model.rootPath = $0; rootDraft = $0 } }
                    }
                }
                Text("Plain Markdown, by default ~/Musterbook. The MUSTERBOOK_HOME environment variable overrides this.")
                    .font(.caption).foregroundStyle(.secondary)
            }
            Section {
                LabeledContent("Command Line Tool") {
                    HStack {
                        TextField("Command Line Tool", text: $cliDraft, prompt: Text("Find automatically"))
                            .labelsHidden()
                            .onSubmit { model.cliPathSetting = cliDraft }
                        Button("Choose…") { choose(directory: false) { model.cliPathSetting = $0; cliDraft = $0 } }
                    }
                }
                if let url = model.cliURL {
                    Label("Using \((url.path as NSString).abbreviatingWithTildeInPath)", systemImage: "checkmark.circle.fill")
                        .font(.caption).foregroundStyle(.secondary)
                        .symbolRenderingMode(.multicolor)
                } else {
                    Label("Not found. Install musterbook or choose the binary (for example target/release/musterbook).", systemImage: "exclamationmark.triangle.fill")
                        .font(.caption).foregroundStyle(.secondary)
                        .symbolRenderingMode(.multicolor)
                }
                Text("Search, imports and sync run through musterbook, so every write is atomic and checked for secrets.")
                    .font(.caption).foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .frame(minHeight: 260)
        .onAppear { rootDraft = model.rootPath; cliDraft = model.cliPathSetting }
    }

    private func choose(directory: Bool, _ done: (String) -> Void) {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = directory
        panel.canChooseFiles = !directory
        panel.showsHiddenFiles = !directory
        if panel.runModal() == .OK, let url = panel.url { done((url.path as NSString).abbreviatingWithTildeInPath) }
    }
}

struct NewMemorySheet: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    @State private var title = ""
    @State private var kind = "fact"
    @State private var tags = ""
    @State private var body_ = ""
    @State private var error: String?
    @State private var saving = false

    static let kinds = ["fact", "preference", "decision", "project", "rule", "handoff", "person"]

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Form {
                TextField("Title", text: $title, prompt: Text("Prefers short answers"))
                Picker("Kind", selection: $kind) {
                    ForEach(Self.kinds, id: \.self) { Label($0.capitalized, systemImage: KindStyle.symbol($0)).tag($0) }
                }
                TextField("Tags", text: $tags, prompt: Text("Comma separated"))
                LabeledContent("Note") {
                    TextEditor(text: $body_)
                        .font(.body)
                        .frame(minHeight: 120)
                        .scrollContentBackground(.hidden)
                }
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .symbolRenderingMode(.multicolor).font(.callout)
                }
            }
            .formStyle(.grouped)
            HStack {
                Text("Saved through musterbook, so text that looks like a key is refused.")
                    .font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Add") { Task { await save() } }
                    .keyboardShortcut(.defaultAction)
                    .disabled(title.trimmingCharacters(in: .whitespaces).isEmpty || saving)
            }
            .padding([.horizontal, .bottom], 20)
        }
        .frame(width: 480)
    }

    private func save() async {
        saving = true; defer { saving = false }
        if let e = await model.addMemory(title: title, kind: kind, tags: tags, body: body_) { error = e } else { dismiss() }
    }
}
