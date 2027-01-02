// SPDX-License-Identifier: Apache-2.0
import LeafRaster

struct FontFiles {
    #if os(macOS)
    var regular = "/sample/regular.ttf"
    var bold = "/sample/bold.ttf"
    #else
    var regular = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
    var bold = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
    #endif

    func render(_ runs: [Text.Run], in scheme: ColorScheme) -> ImagePlane? {
        func byte(_ channel: Double) -> UInt8 { UInt8(min(1, max(0, channel)) * 255 + 0.5) }
        var spans: [GlyphSpan] = []
        for run in runs where !run.string.isEmpty {
            let font = run.font.resolved(scale: 1)
            guard font.design == .default, !run.tabularDigits,
                  font.points.isFinite, font.points >= 1, font.points <= 512,
                  run.string.unicodeScalars.count <= 65536,
                  let c = run.foreground.resolved(in: scheme),
                  c.red.isFinite, c.green.isFinite, c.blue.isFinite, c.opacity.isFinite else { return nil }
            let heavy = font.weight == .semibold || font.weight == .bold
            let ink = LeafColor(r: byte(c.red), g: byte(c.green), b: byte(c.blue), a: byte(c.opacity))
            spans.append(GlyphSpan(path: heavy ? bold : regular, size: Int32(font.points + 0.5),
                                   text: run.string.unicodeScalars.map(\.value), ink: ink))
        }
        guard let line = GlyphLine(spans) else { return nil }
        return ImagePlane(width: line.width, height: line.height, bytes: line.rgba)
    }
}
