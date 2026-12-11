import CoreGraphics
import Foundation
// Prints "<id> <w>x<h> <title>" for on-screen windows owned by the named app.
let owner = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "Musterbook"
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
for w in list where (w[kCGWindowOwnerName as String] as? String) == owner && (w[kCGWindowLayer as String] as? Int) == 0 {
    let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
    print(w[kCGWindowNumber as String] ?? 0, "\(b["Width"] ?? 0)x\(b["Height"] ?? 0)", w[kCGWindowName as String] ?? "")
}
