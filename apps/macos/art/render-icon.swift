// Renders the Almanac app icon in Hashmark's style: a white paper squircle with a flat navy glyph.
// Almanac's glyph is a navy book with a brass compass rose. Usage: swift art/render-icon.swift <out-dir>
import AppKit
import CoreGraphics

let out = CommandLine.arguments.count > 1 ? CommandLine.arguments[1] : "."
let navy = CGColor(srgbRed: 0x13/255, green: 0x28/255, blue: 0x4B/255, alpha: 1)
let navyDark = CGColor(srgbRed: 0x0C/255, green: 0x1B/255, blue: 0x34/255, alpha: 1)
let brass = CGColor(srgbRed: 0xC8/255, green: 0x9B/255, blue: 0x4A/255, alpha: 1)
let paperTop = CGColor(srgbRed: 1, green: 1, blue: 1, alpha: 1)
let paperBottom = CGColor(srgbRed: 0xF1/255, green: 0xF3/255, blue: 0xF7/255, alpha: 1)

func squircle(_ rect: CGRect, n: Double = 5) -> CGPath {
    let p = CGMutablePath()
    let cx = rect.midX, cy = rect.midY, a = rect.width / 2, b = rect.height / 2
    for i in 0...720 {
        let t = Double(i) / 720 * 2 * .pi
        let c = cos(t), s = sin(t)
        let x = cx + a * (c < 0 ? -1 : 1) * pow(abs(c), 2 / n)
        let y = cy + b * (s < 0 ? -1 : 1) * pow(abs(s), 2 / n)
        i == 0 ? p.move(to: CGPoint(x: x, y: y)) : p.addLine(to: CGPoint(x: x, y: y))
    }
    p.closeSubpath()
    return p
}

func render(size: Int) -> CGImage {
    let s = CGFloat(size) / 1024
    let ctx = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                        space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    ctx.scaleBy(x: s, y: s)
    // CoreGraphics is y-up; draw in a y-down space like the SVG.
    ctx.translateBy(x: 0, y: 1024); ctx.scaleBy(x: 1, y: -1)

    let tile = squircle(CGRect(x: 100, y: 100, width: 824, height: 824))
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -10), blur: 24, color: CGColor(gray: 0, alpha: 0.28))
    ctx.addPath(tile); ctx.setFillColor(paperTop); ctx.fillPath()
    ctx.restoreGState()
    ctx.saveGState()
    ctx.addPath(tile); ctx.clip()
    let grad = CGGradient(colorsSpace: nil, colors: [paperTop, paperBottom] as CFArray, locations: [0, 1])!
    ctx.drawLinearGradient(grad, start: CGPoint(x: 0, y: 100), end: CGPoint(x: 0, y: 924), options: [])
    ctx.restoreGState()
    ctx.addPath(tile); ctx.setStrokeColor(CGColor(gray: 0, alpha: 0.08)); ctx.setLineWidth(2); ctx.strokePath()

    // Book: cover with rounded fore-edge corners, a darker spine, and page edges at the bottom.
    let cover = CGRect(x: 318, y: 238, width: 404, height: 520)
    let r: CGFloat = 30
    let book = CGMutablePath()
    book.move(to: CGPoint(x: cover.minX, y: cover.minY))
    book.addLine(to: CGPoint(x: cover.maxX - r, y: cover.minY))
    book.addArc(tangent1End: CGPoint(x: cover.maxX, y: cover.minY), tangent2End: CGPoint(x: cover.maxX, y: cover.minY + r), radius: r)
    book.addLine(to: CGPoint(x: cover.maxX, y: cover.maxY - r))
    book.addArc(tangent1End: CGPoint(x: cover.maxX, y: cover.maxY), tangent2End: CGPoint(x: cover.maxX - r, y: cover.maxY), radius: r)
    book.addLine(to: CGPoint(x: cover.minX, y: cover.maxY))
    book.closeSubpath()
    // pages peeking out under the cover
    let pages = CGPath(roundedRect: CGRect(x: cover.minX + 26, y: cover.maxY - 30, width: cover.width - 40, height: 58), cornerWidth: 14, cornerHeight: 14, transform: nil)
    ctx.addPath(pages); ctx.setFillColor(CGColor(srgbRed: 0xE4/255, green: 0xE8/255, blue: 0xEF/255, alpha: 1)); ctx.fillPath()
    for i in 0..<3 {
        let y = cover.maxY + 2 + CGFloat(i) * 8
        ctx.move(to: CGPoint(x: cover.minX + 40, y: y)); ctx.addLine(to: CGPoint(x: cover.maxX - 26, y: y))
    }
    ctx.setStrokeColor(CGColor(srgbRed: 0xC4/255, green: 0xCB/255, blue: 0xD6/255, alpha: 1)); ctx.setLineWidth(3); ctx.strokePath()
    ctx.addPath(book); ctx.setFillColor(navy); ctx.fillPath()
    ctx.setFillColor(navyDark); ctx.fill(CGRect(x: cover.minX, y: cover.minY, width: 46, height: cover.height))

    // Compass rose on the cover.
    let c = CGPoint(x: cover.minX + 46 + (cover.width - 46) / 2, y: cover.midY - 6)
    ctx.setStrokeColor(brass); ctx.setLineWidth(9)
    ctx.addEllipse(in: CGRect(x: c.x - 118, y: c.y - 118, width: 236, height: 236)); ctx.strokePath()
    func star(_ len: CGFloat, _ w: CGFloat, rotated: Bool) {
        let p = CGMutablePath()
        for k in 0..<4 {
            let a = CGFloat(k) * .pi / 2 + (rotated ? .pi / 4 : 0) - .pi / 2
            let tip = CGPoint(x: c.x + cos(a) * len, y: c.y + sin(a) * len)
            let l = CGPoint(x: c.x + cos(a - .pi / 2) * w, y: c.y + sin(a - .pi / 2) * w)
            let rr = CGPoint(x: c.x + cos(a + .pi / 2) * w, y: c.y + sin(a + .pi / 2) * w)
            p.move(to: c); p.addLine(to: l); p.addLine(to: tip); p.addLine(to: rr); p.closeSubpath()
        }
        ctx.addPath(p); ctx.fillPath()
    }
    ctx.setFillColor(brass.copy(alpha: 0.75)!); star(96, 22, rotated: true)
    ctx.setFillColor(brass); star(158, 34, rotated: false)
    ctx.setFillColor(navy); ctx.fillEllipse(in: CGRect(x: c.x - 13, y: c.y - 13, width: 26, height: 26))
    ctx.setFillColor(brass); ctx.fillEllipse(in: CGRect(x: c.x - 6, y: c.y - 6, width: 12, height: 12))
    return ctx.makeImage()!
}

func write(_ img: CGImage, _ name: String) {
    let rep = NSBitmapImageRep(cgImage: img)
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: out).appendingPathComponent(name))
}

var images: [[String: String]] = []
for (pt, scales) in [(16, [1, 2]), (32, [1, 2]), (128, [1, 2]), (256, [1, 2]), (512, [1, 2])] {
    for sc in scales {
        let name = "icon_\(pt)x\(pt)\(sc == 2 ? "@2x" : "").png"
        write(render(size: pt * sc), name)
        images.append(["idiom": "mac", "size": "\(pt)x\(pt)", "scale": "\(sc)x", "filename": name])
    }
}
let json = try! JSONSerialization.data(withJSONObject: ["images": images, "info": ["author": "xcode", "version": 1]], options: [.prettyPrinted, .sortedKeys])
try! json.write(to: URL(fileURLWithPath: out).appendingPathComponent("Contents.json"))
write(render(size: 1024), "../../../../art/almanac-icon-1024.png")
print("wrote icons to \(out)")
