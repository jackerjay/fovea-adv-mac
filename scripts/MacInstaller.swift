// Draw Finder's drag-install window and the app icon from the existing Fovea artwork.
import AppKit

let work = URL(fileURLWithPath: CommandLine.arguments[1])
let brand = URL(fileURLWithPath: CommandLine.arguments[2])
let mascot = NSImage(contentsOf: brand.appendingPathComponent("fovea.png"))!
let wordmark = NSImage(contentsOf: brand.appendingPathComponent("fovea-wordmark.png"))!
let ink = NSColor(srgbRed: 0.09, green: 0.08, blue: 0.07, alpha: 1)
let detail = NSColor(srgbRed: 0.36, green: 0.35, blue: 0.32, alpha: 1)
let gold = NSColor(srgbRed: 1, green: 0.78, blue: 0, alpha: 1)

func render(_ name: String, _ width: Int, _ height: Int, _ scale: Int, draw: () -> Void) throws {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: width * scale,
        pixelsHigh: height * scale, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
        isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    bitmap.size = NSSize(width: width, height: height)
    NSGraphicsContext.saveGraphicsState()
    let context = NSGraphicsContext(bitmapImageRep: bitmap)!
    NSGraphicsContext.current = context
    context.imageInterpolation = .high
    draw()
    NSGraphicsContext.restoreGraphicsState()
    try bitmap.representation(using: .png, properties: [:])!.write(to: work.appendingPathComponent(name))
}

func label(_ text: String, _ rect: NSRect, _ size: CGFloat, _ weight: NSFont.Weight,
           _ color: NSColor, _ alignment: NSTextAlignment = .center) {
    let p = NSMutableParagraphStyle()
    p.alignment = alignment
    (text as NSString).draw(in: rect, withAttributes: [
        .font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color, .paragraphStyle: p])
}

func rgb(_ hex: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(hex >> 16) / 255, green: CGFloat((hex >> 8) & 255) / 255,
            blue: CGFloat(hex & 255) / 255, alpha: 1)
}

@discardableResult
func panel(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: CGFloat,
           _ color: NSColor) -> NSBezierPath {
    let path = NSBezierPath(roundedRect: NSRect(x: x, y: y, width: w, height: h), xRadius: r, yRadius: r)
    color.setFill()
    path.fill()
    return path
}

// A face-on Cardputer ADV. Keep the display, Stamp module and keyboard separated
// even in Finder's small list icons, where individual key legends would merge.
func cardputer(_ pixels: Int) {
    let small = pixels <= 64
    let tiny = pixels <= 32
    let orange = rgb(0xff6424)
    NSGraphicsContext.saveGraphicsState()
    let ctx = NSGraphicsContext.current!.cgContext
    ctx.translateBy(x: 256, y: 176)
    ctx.rotate(by: tiny ? 0 : 0.065)
    ctx.translateBy(x: -256, y: -176)

    ctx.saveGState()
    let scale = CGFloat(pixels) / 512
    ctx.setShadow(offset: CGSize(width: 0, height: -9 * scale), blur: 14 * scale,
                  color: NSColor.black.withAlphaComponent(0.21).cgColor)
    panel(87, 81, 338, 198, 27, rgb(0x938879))
    ctx.restoreGState()
    let body = panel(87, 90, 338, 192, 26, .white)
    NSGradient(starting: rgb(0xfffef9), ending: rgb(0xdedbd6))!.draw(in: body, angle: -90)
    let display = tiny ? NSRect(x: 112, y: 195, width: 288, height: 68)
                       : NSRect(x: 174, y: 196, width: 146, height: 72)
    panel(display.minX, display.minY, display.width, display.height, 10, ink)
    let wave: [CGFloat] = tiny ? [21, 46, 21] : [9, 23, 39, 19, 32, 13, 8]
    let pitch: CGFloat = tiny ? 42 : 16
    let width: CGFloat = tiny ? 24 : 9
    for (i, h) in wave.enumerated() {
        let x = display.midX + CGFloat(i - wave.count / 2) * pitch
        panel(x - width / 2, display.midY - h / 2, width, h, width / 2, gold)
    }
    if !tiny {
        if !small {
            label("ADV", NSRect(x: 94, y: 218, width: 78, height: 42), 28, .black, ink)
            panel(127, 208, 12, 16, 6, orange)
            let mic = NSBezierPath()
            mic.appendArc(withCenter: NSPoint(x: 133, y: 213), radius: 11, startAngle: 188, endAngle: 352)
            mic.lineWidth = 4
            mic.lineCapStyle = .round
            ink.setStroke()
            mic.stroke()
            panel(131, 196, 4, 7, 2, ink)
        } else {
            panel(111, 216, 36, 36, 18, orange)
        }
        panel(335, 196, 73, 72, 10, ink)
        panel(341, 202, 61, 60, 5, rgb(0xfffbf1))
        panel(348, 212, 19, 40, 4, orange)
        for row in 0..<3 {
            panel(375, 212 + 15 * CGFloat(row), 19, 9, 3, ink)
        }
    }
    if !tiny { panel(96, 184, 320, 3, 1, rgb(0xc1bdb6)) }
    let cols = tiny ? 5 : (small ? 8 : 14)
    let rows = tiny ? 2 : (small ? 3 : 4)
    let dx = 315 / CGFloat(cols), dy = 80 / CGFloat(rows)
    let w = dx * 0.76, h = dy * 0.66
    for row in 0..<rows {
        for col in 0..<cols {
            let x = 256 + (CGFloat(col) - CGFloat(cols - 1) / 2) * dx
            let y = 142 + (CGFloat(row) - CGFloat(rows - 1) / 2) * dy
            panel(x - w / 2, y - h / 2, w, h, h * 0.37, col == 0 && row == 1 ? orange : ink)
        }
    }
    NSGraphicsContext.restoreGraphicsState()
}

try FileManager.default.createDirectory(at: work.appendingPathComponent("FoveaADV.iconset"),
                                       withIntermediateDirectories: true)
for scale in [1, 2] {
    let suffix = scale == 1 ? ".png" : "@2x.png"
    for side in [16, 32, 128, 256, 512] {
        try render("FoveaADV.iconset/icon_\(side)x\(side)" + suffix, side, side, scale) {
            let s = CGFloat(side) / 512
            NSGraphicsContext.current!.cgContext.scaleBy(x: s, y: s)
            let box = NSBezierPath(roundedRect: NSRect(x: 49, y: 49, width: 414, height: 414),
                                   xRadius: 98, yRadius: 98)
            NSGraphicsContext.saveGraphicsState()
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.20)
            shadow.shadowBlurRadius = 14 * s
            shadow.shadowOffset = NSSize(width: 0, height: -6 * s)
            shadow.set()
            NSColor.white.setFill()
            box.fill()
            NSGraphicsContext.restoreGraphicsState()
            NSGradient(colors: [rgb(0xffe56b), gold, rgb(0xffa500)])!.draw(in: box, angle: -90)
            box.addClip()
            // White keyline keeps the brand dot visible on the yellow tile.
            panel(347, 394, 45, 45, 22.5, .white)
            mascot.draw(in: NSRect(x: 115, y: 218, width: 275, height: 219))
            cardputer(side * scale)
        }
    }
    guard (5...6).contains(CommandLine.arguments.count) else { continue }
    let version = CommandLine.arguments[3]
    let target = CommandLine.arguments[4]
    let appName = CommandLine.arguments.count == 6 ? CommandLine.arguments[5] : "Fovea ADV"
    try render("Install" + suffix, 624, 360, scale) {
        NSColor(srgbRed: 0.987, green: 0.98, blue: 0.96, alpha: 1).setFill()
        NSRect(x: 0, y: 0, width: 624, height: 360).fill()
        wordmark.draw(in: NSRect(x: 232, y: 299, width: 105, height: 28))
        gold.setFill()
        NSBezierPath(roundedRect: NSRect(x: 346, y: 301, width: 46, height: 24),
                     xRadius: 7, yRadius: 7).fill()
        label("ADV", NSRect(x: 346, y: 303, width: 46, height: 19), 14, .bold, ink)
        label("将 \(appName) 拖入「应用程序」", NSRect(x: 0, y: 249, width: 624, height: 32), 22, .semibold, ink)
        label("Drag \(appName) to Applications", NSRect(x: 0, y: 229, width: 624, height: 22), 15, .regular, detail)
        let arrow = NSBezierPath()
        arrow.lineWidth = 3
        arrow.lineCapStyle = .round
        arrow.lineJoinStyle = .round
        arrow.move(to: NSPoint(x: 270, y: 147))
        arrow.line(to: NSPoint(x: 358, y: 147))
        arrow.move(to: NSPoint(x: 346, y: 159))
        arrow.line(to: NSPoint(x: 358, y: 147))
        arrow.line(to: NSPoint(x: 346, y: 135))
        ink.setStroke()
        arrow.stroke()
        gold.setFill()
        NSBezierPath(ovalIn: NSRect(x: 259, y: 140, width: 14, height: 14)).fill()
        ink.withAlphaComponent(0.12).setFill()
        NSRect(x: 34, y: 47, width: 556, height: 1).fill()
        label("Apple silicon   ·   macOS \(target)+", NSRect(x: 34, y: 13, width: 300, height: 20),
              13, .medium, detail, .left)
        label(version, NSRect(x: 338, y: 13, width: 252, height: 20), 13, .medium, detail, .right)
    }
}
