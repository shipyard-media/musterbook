import SwiftUI

struct PlanListView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav

    var body: some View {
        @Bindable var nav = nav
        List(selection: $nav.planID) {
            ForEach(model.plans) { plan in
                PlanRow(plan: plan).tag(plan.id)
            }
        }
        .listStyle(.inset)
        .solidListHeader()
        .overlay {
            if model.plans.isEmpty {
                ContentUnavailableView("No Staged Imports", systemImage: "tray",
                                       description: Text("Run `musterbook import claude-code ~/.claude` (or another adapter) to preview an import. Nothing is written until you apply it here."))
            }
        }
        .navigationTitle("Imports")
        .navigationSubtitle(model.pendingImportCount == 1 ? "1 item to review" : "\(model.pendingImportCount) items to review")
        .onAppear { if nav.planID == nil || !model.plans.contains(where: { $0.id == nav.planID }) { nav.planID = model.plans.first?.id } }
    }
}

struct PlanRow: View {
    let plan: ImportPlan
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline) {
                Text(plan.adapterTitle).font(.headline)
                Spacer()
                if let d = plan.madeAt { Text(RelativeDay.string(d)).font(.subheadline).foregroundStyle(.secondary) }
            }
            Text((plan.input as NSString).abbreviatingWithTildeInPath)
                .font(.subheadline).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
            HStack(spacing: 10) {
                ForEach(ImportClass.allCases, id: \.self) { c in
                    let n = plan.items.filter { $0.class == c }.count
                    if n > 0 {
                        Label("\(n)", systemImage: c.symbol).foregroundStyle(ClassStyle.color(c))
                            .help("\(n) \(c.title.lowercased())")
                    }
                }
                if !plan.applied.isEmpty { Text("\(plan.applied.count) applied").foregroundStyle(.tertiary) }
            }
            .font(.caption)
        }
        .padding(.vertical, 4)
    }
}

enum ClassStyle {
    static func color(_ c: ImportClass) -> Color {
        switch c {
        case .new: return .green
        case .duplicate: return .secondary
        case .nearDuplicate: return .blue
        case .conflict: return .orange
        case .refused, .invalid: return .red
        }
    }
}

struct ImportPlanView: View {
    @Environment(AppModel.self) private var model
    @Environment(Navigation.self) private var nav
    let plan: ImportPlan
    @State private var selected: Set<String> = []
    @State private var expanded: Set<String> = []
    @State private var confirming = false
    @State private var applying = false
    @State private var result: String?
    @State private var error: String?

    var body: some View {
        List {
            Section {
                VStack(alignment: .leading, spacing: 4) {
                    Text("\(plan.adapterTitle) Import").font(.system(size: 22, weight: .bold))
                    Text((plan.input as NSString).abbreviatingWithTildeInPath)
                        .font(.callout.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
                    if let d = plan.madeAt {
                        Text("Previewed \(d.formatted(date: .abbreviated, time: .shortened)) · \(plan.items.count) items")
                            .font(.callout).foregroundStyle(.secondary)
                    }
                }
                .padding(.vertical, 6)
            }
            ForEach(ImportClass.allCases, id: \.self) { c in
                let items = plan.items.filter { $0.class == c }
                if !items.isEmpty {
                    Section {
                        ForEach(items) { item in
                            ImportItemRow(item: item, applied: plan.appliedIDs.contains(item.id),
                                          isOn: binding(item), expanded: expandedBinding(item))
                        }
                    } header: {
                        HStack {
                            Label(c.title, systemImage: c.symbol).foregroundStyle(ClassStyle.color(c))
                            Text("\(items.count)").foregroundStyle(.secondary)
                            Spacer()
                            Text(c.explanation).font(.caption).foregroundStyle(.secondary).textCase(nil)
                        }
                    }
                }
            }
        }
        .listStyle(.inset)
        .solidListHeader()
        .navigationTitle("\(plan.adapterTitle) Import")
        .navigationSubtitle(selected.isEmpty ? "Nothing selected" : "\(selected.count) selected")
        .toolbar {
            ToolbarItem(placement: .primaryAction) {
                Button {
                    confirming = true
                } label: {
                    Label(selected.isEmpty ? "Apply" : "Apply \(selected.count)…", systemImage: "square.and.arrow.down.on.square")
                        .labelStyle(.titleAndIcon)
                }
                .disabled(selected.isEmpty || applying)
                .help("Write the selected items to your memory")
            }
        }
        .onAppear {
            selected = Set(plan.items.filter { $0.class == .new && !plan.appliedIDs.contains($0.id) }.map(\.id))
            expanded = Set(plan.items.filter { $0.class == .conflict }.map(\.id))
        }
        .onChange(of: nav.debugSheet) { _, v in
            if v == "apply" {
                selected.formUnion(plan.items.filter { $0.class == .conflict || $0.class == .nearDuplicate }.map(\.id))
                confirming = true; nav.debugSheet = nil
            }
        }
        .sheet(isPresented: $confirming) {
            ApplyConfirmSheet(plan: plan, items: plan.items.filter { selected.contains($0.id) }) { replace in
                confirming = false
                Task { await apply(replace: replace) }
            }
        }
        .alert("Couldn't Apply the Import", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
            Button("OK") {}
        } message: { Text(error ?? "") }
    }

    private func apply(replace: Bool) async {
        applying = true
        let items = plan.items.filter { selected.contains($0.id) }
        if let e = await model.applyImport(plan: plan, items: items, replace: replace) { error = e } else { selected = [] }
        applying = false
    }

    private func binding(_ item: ImportItem) -> Binding<Bool> {
        Binding(get: { selected.contains(item.id) }, set: { on in if on { selected.insert(item.id) } else { selected.remove(item.id) } })
    }
    private func expandedBinding(_ item: ImportItem) -> Binding<Bool> {
        Binding(get: { expanded.contains(item.id) }, set: { on in if on { expanded.insert(item.id) } else { expanded.remove(item.id) } })
    }
}

struct ImportItemRow: View {
    @Environment(AppModel.self) private var model
    let item: ImportItem
    let applied: Bool
    @Binding var isOn: Bool
    @Binding var expanded: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 10) {
                if item.isActionable && !applied {
                    Toggle("", isOn: $isOn).toggleStyle(.checkbox).labelsHidden()
                } else {
                    Image(systemName: applied ? "checkmark.circle.fill" : "minus.circle")
                        .foregroundStyle(applied ? Color.green : Color.secondary)
                        .frame(width: 14)
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(item.title).lineLimit(2)
                    detailLine.font(.caption).foregroundStyle(.secondary)
                }
                Spacer()
                if hasBody {
                    Button {
                        withAnimation(.snappy(duration: 0.2)) { expanded.toggle() }
                    } label: {
                        Image(systemName: "chevron.right").rotationEffect(.degrees(expanded ? 90 : 0))
                    }
                    .buttonStyle(.borderless)
                    .help(expanded ? "Hide" : "Show text")
                }
            }
            if expanded && hasBody {
                if (item.class == .conflict || item.class == .nearDuplicate), let m = item.matched, !m.in_batch {
                    SideBySideDiff(old: existingBody(m.path), new: item.candidate?.body ?? "",
                                   oldTitle: "In Your Memory", newTitle: "From Import")
                } else if let body = item.candidate?.body {
                    Text(body).font(.callout).textSelection(.enabled)
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.fill.quinary, in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                }
            }
        }
        .padding(.vertical, 6)
        .opacity(applied ? 0.6 : 1)
    }

    private var hasBody: Bool { item.candidate?.body.isEmpty == false }

    @ViewBuilder private var detailLine: some View {
        switch item.class {
        case .new:
            Text(applied ? "Applied" : "→ \(item.target ?? "")").font(.caption.monospaced())
        case .duplicate:
            Text("Same as \(item.matched?.path ?? "an existing note")").font(.caption.monospaced())
        case .nearDuplicate, .conflict:
            if let m = item.matched {
                Text("\(Int((m.similarity * 100).rounded()))% like \(m.path) · \(m.reason)")
            }
        case .refused:
            Text(item.note ?? "Refused") + Text(item.findings.isEmpty ? "" : " (\(Set(item.findings.map(\.kind)).sorted().joined(separator: ", ")))")
        case .invalid:
            Text(item.note ?? "Invalid")
        }
    }

    private func existingBody(_ path: String) -> String {
        model.note(atPath: path)?.body.trimmingCharacters(in: .whitespacesAndNewlines)
            ?? (try? String(contentsOf: model.rootURL.appendingPathComponent(path), encoding: .utf8)).map { FrontMatter.parse($0).body } ?? ""
    }
}

/// Two columns, existing text on the left and imported text on the right, with changed lines tinted.
struct SideBySideDiff: View {
    let old: String
    let new: String
    var oldTitle = "Before"
    var newTitle = "After"

    var body: some View {
        let rows = LineDiff.rows(old: old, new: new)
        Grid(alignment: .topLeading, horizontalSpacing: 1, verticalSpacing: 0) {
            GridRow {
                header(oldTitle, "doc.text")
                header(newTitle, "tray.and.arrow.down")
            }
            ForEach(Array(rows.enumerated()), id: \.offset) { _, r in
                GridRow {
                    cell(r.left, tint: r.kind == .changed || r.kind == .removed ? .red : nil)
                    cell(r.right, tint: r.kind == .changed || r.kind == .added ? .green : nil)
                }
            }
        }
        .background(.separator)
        .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
    }

    private func header(_ title: String, _ symbol: String) -> some View {
        Label(title, systemImage: symbol)
            .font(.caption.weight(.semibold))
            .foregroundStyle(.secondary)
            .padding(.horizontal, 10).padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.background.secondary)
    }

    private func cell(_ text: String?, tint: Color?) -> some View {
        Text(text ?? " ")
            .font(.callout)
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 10).padding(.vertical, 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background {
                ZStack {
                    Rectangle().fill(.background)
                    if let tint, text != nil { Rectangle().fill(tint.opacity(0.13)) }
                }
            }
    }
}

enum LineDiff {
    enum Kind { case same, changed, removed, added }
    struct Row { let left: String?; let right: String?; let kind: Kind }

    static func rows(old: String, new: String) -> [Row] {
        let a = lines(old), b = lines(new)
        let diff = b.difference(from: a)
        var removed = Set<Int>(), inserted = Set<Int>()
        for c in diff {
            switch c {
            case .remove(let o, _, _): removed.insert(o)
            case .insert(let o, _, _): inserted.insert(o)
            }
        }
        var rows: [Row] = []
        var i = 0, j = 0
        while i < a.count || j < b.count {
            // Gather a run of removed and inserted lines, then pair each removed line with its most similar insert.
            var dels: [String] = [], ins: [String] = []
            while i < a.count && removed.contains(i) { dels.append(a[i]); i += 1 }
            while j < b.count && inserted.contains(j) { ins.append(b[j]); j += 1 }
            if !dels.isEmpty || !ins.isEmpty {
                rows += pair(dels, ins)
                continue
            }
            if i < a.count && j < b.count { rows.append(Row(left: a[i], right: b[j], kind: .same)); i += 1; j += 1 }
            else if i < a.count { rows.append(Row(left: a[i], right: nil, kind: .removed)); i += 1 }
            else if j < b.count { rows.append(Row(left: nil, right: b[j], kind: .added)); j += 1 }
        }
        return rows
    }

    private static func lines(_ s: String) -> [String] {
        s.components(separatedBy: "\n").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
    }

    private static func words(_ s: String) -> Set<String> {
        Set(s.lowercased().split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init))
    }

    private static func similarity(_ x: String, _ y: String) -> Double {
        let a = words(x), b = words(y)
        guard !a.isEmpty || !b.isEmpty else { return 0 }
        return Double(a.intersection(b).count) / Double(a.union(b).count)
    }

    private static func pair(_ dels: [String], _ ins: [String]) -> [Row] {
        var rows: [Row] = []
        var next = 0
        for d in dels {
            let best = (next..<ins.count).max { similarity(d, ins[$0]) < similarity(d, ins[$1]) }
            if let k = best, similarity(d, ins[k]) >= 0.25 {
                for x in next..<k { rows.append(Row(left: nil, right: ins[x], kind: .added)) }
                rows.append(Row(left: d, right: ins[k], kind: .changed))
                next = k + 1
            } else {
                rows.append(Row(left: d, right: nil, kind: .removed))
            }
        }
        for x in next..<ins.count { rows.append(Row(left: nil, right: ins[x], kind: .added)) }
        return rows
    }
}

struct ApplyConfirmSheet: View {
    @Environment(\.dismiss) private var dismiss
    let plan: ImportPlan
    let items: [ImportItem]
    let onApply: (Bool) -> Void
    @State private var replace = false

    private var hasMatches: Bool { items.contains { $0.class == .conflict || $0.class == .nearDuplicate } }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(alignment: .top, spacing: 14) {
                Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 56, height: 56)
                VStack(alignment: .leading, spacing: 6) {
                    Text(replace ? "Apply \(items.count) \(items.count == 1 ? "item" : "items") to your memory?" : "Add \(items.count) \(items.count == 1 ? "note" : "notes") to your memory?").font(.headline)
                    Text(replace ? "New items are written as new files. Conflicts and near duplicates replace the text of the note they match; Musterbook checks that note hasn't changed since the preview." : "Each item is written as a new file under memory/imports/. Existing notes are not changed. You can edit or delete the new notes afterwards.")
                        .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
            }
            List(items) { item in
                HStack {
                    Image(systemName: item.class.symbol).foregroundStyle(ClassStyle.color(item.class))
                    Text(item.title).lineLimit(1)
                    Spacer()
                    Text(item.class.title.lowercased()).font(.caption).foregroundStyle(.secondary)
                }
            }
            .listStyle(.bordered)
            .alternatingRowBackgrounds()
            .frame(height: min(CGFloat(items.count) * 28 + 8, 200))
            if hasMatches {
                Picker("Conflicts and near duplicates:", selection: $replace) {
                    Text("Add as new notes").tag(false)
                    Text("Replace the matching note").tag(true)
                }
                .pickerStyle(.radioGroup)
            }
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                Button(replace ? "Apply" : "Add \(items.count) \(items.count == 1 ? "Note" : "Notes")") { onApply(replace) }
                    .keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 460)
    }
}
