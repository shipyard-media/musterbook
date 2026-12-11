import AppKit
import SwiftUI

/// Launch-time hooks for screenshots and UI checks, read from the environment:
///   ALMANAC_SHOT=memory|skills|routines|imports|sync|search:<terms>|settings
///   ALMANAC_SHOT_NOTE=<relative path>   ALMANAC_SHOT_SHEET=apply|sync   ALMANAC_APPEARANCE=light|dark
/// Nothing happens when they're unset.
enum ScreenshotHooks {
    static let env = ProcessInfo.processInfo.environment

    @MainActor static func applyAppearance() {
        switch env["ALMANAC_APPEARANCE"] {
        case "dark": NSApp.appearance = NSAppearance(named: .darkAqua)
        case "light": NSApp.appearance = NSAppearance(named: .aqua)
        default: break
        }
    }

    @MainActor static func apply(model: AppModel, nav: Navigation, openSettings: OpenSettingsAction) {
        applyAppearance()
        let shot = env["ALMANAC_SHOT"] ?? ""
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
        if let note = env["ALMANAC_SHOT_NOTE"] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.6) { nav.notePath = note }
        }
        if let plan = env["ALMANAC_SHOT_PLAN"] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { nav.planID = model.plans.first { $0.adapter == plan }?.id ?? nav.planID }
        }
        if let tool = env["ALMANAC_SHOT_TOOL"], let t = SyncTool(rawValue: tool) { nav.tool = t }
        if let sheet = env["ALMANAC_SHOT_SHEET"] {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { nav.debugSheet = sheet }
        }
    }
}
