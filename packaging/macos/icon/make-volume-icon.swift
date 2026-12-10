// Draws the installer disk's icon (VolumeIcon.icns) from the source artwork:
// the artwork in an 824 × 824 rounded square (a superellipse, like Apple's
// continuous corners) on a transparent 1024 canvas, with a soft shadow.
//
//   swift packaging/macos/icon/make-volume-icon.swift <source image> <out.png>
//
// The app icon itself is the full-square artwork compiled by actool; see
// scripts/make-app-icon.sh, which runs this.
import AppKit
import CoreGraphics
import ImageIO

let arguments = CommandLine.arguments
guard arguments.count == 3 else {
    FileHandle.standardError.write("usage: make-volume-icon.swift <source image> <out.png>\n".data(using: .utf8)!)
    exit(2)
}
let sourceURL = URL(fileURLWithPath: arguments[1])
let outURL = URL(fileURLWithPath: arguments[2])

guard let source = CGImageSourceCreateWithURL(sourceURL as CFURL, nil),
      let artwork = CGImageSourceCreateImageAtIndex(source, 0, nil) else {
    FileHandle.standardError.write("can't read \(sourceURL.path)\n".data(using: .utf8)!)
    exit(1)
}

let canvas = 1024
let tile = CGRect(x: 100, y: 100, width: 824, height: 824)

/// Apple-style rounded square: a superellipse |x|^n + |y|^n = 1.
func superellipse(in rect: CGRect, exponent n: CGFloat = 5.0, steps: Int = 720) -> CGPath {
    let path = CGMutablePath()
    let a = rect.width / 2, b = rect.height / 2
    for step in 0...steps {
        let t = CGFloat(step) / CGFloat(steps) * 2 * .pi
        let c = cos(t), s = sin(t)
        let x = rect.midX + a * copysign(pow(abs(c), 2 / n), c)
        let y = rect.midY + b * copysign(pow(abs(s), 2 / n), s)
        if step == 0 { path.move(to: CGPoint(x: x, y: y)) } else { path.addLine(to: CGPoint(x: x, y: y)) }
    }
    path.closeSubpath()
    return path
}

let space = CGColorSpace(name: CGColorSpace.sRGB)!
guard let context = CGContext(data: nil, width: canvas, height: canvas, bitsPerComponent: 8, bytesPerRow: 0,
                              space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { exit(1) }
context.interpolationQuality = .high
let shape = superellipse(in: tile)

// Tile with Apple's template shadow (soft, slightly below).
context.saveGState()
context.setShadow(offset: CGSize(width: 0, height: -10), blur: 20,
                  color: CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.30))
context.addPath(shape)
context.setFillColor(CGColor(srgbRed: 254 / 255, green: 254 / 255, blue: 254 / 255, alpha: 1))
context.fillPath()
context.restoreGState()

// Artwork clipped to the tile; its light background fills the corners.
context.saveGState()
context.addPath(shape)
context.clip()
context.draw(artwork, in: tile)
context.restoreGState()

// A hairline edge so the light tile holds its shape on light backgrounds.
context.addPath(shape)
context.setStrokeColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.07))
context.setLineWidth(2)
context.strokePath()

guard let image = context.makeImage(),
      let destination = CGImageDestinationCreateWithURL(outURL as CFURL, "public.png" as CFString, 1, nil) else { exit(1) }
CGImageDestinationAddImage(destination, image, nil)
guard CGImageDestinationFinalize(destination) else { exit(1) }
print("Wrote \(outURL.path)")
