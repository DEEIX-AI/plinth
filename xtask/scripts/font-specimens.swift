// Offline build helper. Run from the repo root on macOS with the verified private
// fonts directory as the argument. No font is installed into the system.
import AppKit
import CryptoKit

let folder = URL(fileURLWithPath: CommandLine.arguments[1])
let source = "crates/plinth-app/src/font_library/"
let catalog = try String(contentsOfFile: source + "catalog.rs", encoding: .utf8)
let entries = catalog.components(separatedBy: "    Package {").dropFirst()
let w = 80, h = 48
let context = CGContext(data: nil, width: w, height: entries.count * h, bitsPerComponent: 8,
                        bytesPerRow: w, space: CGColorSpaceCreateDeviceGray(), bitmapInfo: 0)!
context.setFillColor(gray: 1, alpha: 1)
for (i, entry) in entries.enumerated() {
    func field(_ key: String) -> String {
        String(entry.components(separatedBy: key + ": \"").last!.prefix(while: { $0 != "\"" }))
    }
    let path = folder.appendingPathComponent(field("id")).appendingPathComponent(field("filename"))
    let data = try Data(contentsOf: path)
    precondition(SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() == field("sha256"))
    let face = CGFont(CGDataProvider(data: data as CFData)!)!
    let font = CTFontCreateWithGraphicsFont(face, 44, nil, nil)
    let sample = entry.contains("Korean") ? "한" : entry.contains("Japanese") ? "あ" :
       entry.contains("Simplified") || entry.contains("Traditional") ? "字" : "Aa"
    let chars = Array(sample.utf16)
    var glyphs = [CGGlyph](repeating: 0, count: chars.count)
    precondition(CTFontGetGlyphsForCharacters(font, chars, &glyphs, chars.count), path.path)
    var advances = [CGSize](repeating: .zero, count: chars.count)
    CTFontGetAdvancesForGlyphs(font, .horizontal, glyphs, &advances, chars.count)
    var x: CGFloat = 0, bounds = CGRect.null
    var points = [CGPoint]()
    for (n, var g) in glyphs.enumerated() {
        let box = CTFontGetBoundingRectsForGlyphs(font, .horizontal, &g, nil, 1)
        bounds = bounds.union(box.offsetBy(dx: x, dy: 0))
        points.append(CGPoint(x: x, y: 0))
        x += advances[n].width
    }
    let mid = CGFloat((entries.count - 1 - i) * h + h/2)
    let scale = min(1, CGFloat(h-2) / bounds.height, CGFloat(w-2) / bounds.width)
    context.saveGState()
    context.translateBy(x: CGFloat(w/2), y: mid)
    context.scaleBy(x: scale, y: scale)
    context.translateBy(x: -bounds.midX, y: -bounds.midY)
    CTFontDrawGlyphs(font, glyphs, points, glyphs.count, context)
    context.restoreGState()
}
let png = NSBitmapImageRep(cgImage: context.makeImage()!).representation(using: .png, properties: [:])!
try png.write(to: URL(fileURLWithPath: source + "specimens.png"))
