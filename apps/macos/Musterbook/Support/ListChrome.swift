import SwiftUI

extension View {
    /// Keeps scrolled rows from showing through the column's title and toolbar: a solid header
    /// background where the OS supports it (macOS 26+), otherwise content that stays below the toolbar.
    @ViewBuilder func solidListHeader() -> some View {
        if #available(macOS 26.0, *) {
            self.scrollEdgeEffectStyle(.hard, for: .top)
        } else {
            self
        }
    }
}
