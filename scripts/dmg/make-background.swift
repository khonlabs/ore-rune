// Draws the DMG window background (an arrow from the app to the Applications link, and a hint) at 1x and 2x,
// then combines them into background.tiff for create-dmg. Positions match the create-dmg call in
// scripts/release/macos.sh: a 660×400 window with icons centred at (170, 180) and (490, 180).
//
// Usage: swift scripts/dmg/make-background.swift scripts/dmg
import AppKit

let size = CGSize(width: 660, height: 400)
let appIcon = CGPoint(x: 170, y: 180)
let applicationsIcon = CGPoint(x: 490, y: 180)
let outputDirectory = URL(fileURLWithPath: CommandLine.arguments.dropFirst().first ?? ".")

func render(scale: CGFloat) -> Data {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: Int(size.width * scale), pixelsHigh: Int(size.height * scale),
        bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
        colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    rep.size = size
    NSGraphicsContext.saveGraphicsState()
    let context = NSGraphicsContext(bitmapImageRep: rep)!
    NSGraphicsContext.current = context
    // Finder positions icons from the top-left, so draw in a flipped space.
    let cg = context.cgContext
    cg.translateBy(x: 0, y: size.height)
    cg.scaleBy(x: 1, y: -1)

    NSGradient(starting: NSColor(srgbRed: 0.976, green: 0.980, blue: 0.988, alpha: 1),
               ending: NSColor(srgbRed: 0.918, green: 0.929, blue: 0.949, alpha: 1))!
        .draw(in: CGRect(origin: .zero, size: size), angle: 90)

    // Arrow between the icons, clear of their 128pt artwork.
    let arrowColor = NSColor(srgbRed: 0.58, green: 0.62, blue: 0.69, alpha: 1)
    let start = CGPoint(x: appIcon.x + 88, y: appIcon.y)
    let end = CGPoint(x: applicationsIcon.x - 88, y: applicationsIcon.y)
    let shaft = NSBezierPath()
    shaft.move(to: start)
    shaft.line(to: CGPoint(x: end.x - 6, y: end.y))
    shaft.lineWidth = 5
    shaft.lineCapStyle = .round
    arrowColor.setStroke()
    shaft.stroke()
    let head = NSBezierPath()
    head.move(to: CGPoint(x: end.x - 22, y: end.y - 16))
    head.line(to: end)
    head.line(to: CGPoint(x: end.x - 22, y: end.y + 16))
    head.lineWidth = 5
    head.lineCapStyle = .round
    head.lineJoinStyle = .round
    head.stroke()

    // Hint under the icon labels, flipped back so text draws upright.
    let hint = NSAttributedString(string: "Drag Ore to Applications to install", attributes: [
        .font: NSFont.systemFont(ofSize: 14, weight: .medium),
        .foregroundColor: NSColor(srgbRed: 0.42, green: 0.45, blue: 0.50, alpha: 1),
    ])
    let hintSize = hint.size()
    cg.saveGState()
    cg.translateBy(x: 0, y: size.height)
    cg.scaleBy(x: 1, y: -1)
    hint.draw(at: CGPoint(x: (size.width - hintSize.width) / 2, y: size.height - 318))
    cg.restoreGState()

    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

let oneX = outputDirectory.appendingPathComponent("background.png")
let twoX = outputDirectory.appendingPathComponent("background@2x.png")
try render(scale: 1).write(to: oneX)
try render(scale: 2).write(to: twoX)

let tiffutil = Process()
tiffutil.executableURL = URL(fileURLWithPath: "/usr/bin/tiffutil")
tiffutil.arguments = ["-cathidpicheck", oneX.path, twoX.path, "-out",
                      outputDirectory.appendingPathComponent("background.tiff").path]
try tiffutil.run()
tiffutil.waitUntilExit()
try FileManager.default.removeItem(at: oneX)
try FileManager.default.removeItem(at: twoX)
