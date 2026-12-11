import AppKit
import SwiftUI

/// Launch-time hooks for screenshots and UI checks, read from the environment:
///   MUSTERBOOK_SHOT=memory|skills|routines|imports|sync|search:<terms>|settings
///   MUSTERBOOK_SHOT_NOTE=<relative path>   MUSTERBOOK_SHOT_SHEET=apply|sync   MUSTERBOOK_APPEARANCE=light|dark
/// Nothing happens when they're unset.
enum ScreenshotHooks {
    static let env = ProcessInfo.processInfo.environment

    @MainActor static func applyAppearance() {
        switch env["MUSTERBOOK_APPEARANCE"] {
        case "dark": NSApp.appearance = NSAppearance(named: .darkAqua)
        case "light": NSApp.appearance = NSAppearance(named: .aqua)
        default: break
        }
    }

    @MainActor static func apply(model: AppModel, nav: Navigation, openSettings: OpenSettingsAction) {
        applyAppearance()
        let shot = env["MUSTERBOOK_SHOT"] ?? ""
        switch shot {
        case "": break
        case "skills": nav.sidebar = .corpus(.skills)
        case "routines": nav.sidebar = .corpus(.routines)
        case "imports": nav.sidebar = .imports
        case "sync": nav.sidebar = .sync
        case "settings": openSettings()
        default:
            if shot.hasPrefix("search:") { model.searchText = String(shot.dropFirst(7)) }
            else if shot.hasPrefix("kind:") { nav.sidebar = .kind(String(shot.dropFirst(5))) }
            else { nav.sidebar = .corpus(.memory) }
        }
        if let note = env["MUSTERBOOK_SHOT_NOTE"] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.6) { nav.notePath = note }
        }
        if let plan = env["MUSTERBOOK_SHOT_PLAN"] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { nav.planID = model.plans.first { $0.adapter == plan }?.id ?? nav.planID }
        }
        if let tool = env["MUSTERBOOK_SHOT_TOOL"], let t = SyncTool(rawValue: tool) { nav.tool = t }
        if let sheet = env["MUSTERBOOK_SHOT_SHEET"] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { nav.debugSheet = sheet }
        }
    }
}
