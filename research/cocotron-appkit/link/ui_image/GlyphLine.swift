// SPDX-License-Identifier: Apache-2.0
// Shared by the standalone AppKit probe and the SwiftUI renderer.
import LeafRaster

struct GlyphSpan {
    let path: String
    let size: Int32
    let text: [UInt32]
    let ink: LeafColor
}

struct GlyphLine {
    let width, height: Int
    let rgba: [UInt8]

    init?(_ spans: [GlyphSpan]) {
        guard let scratch = leaf_create(1, 1) else { return nil }
        defer { leaf_free(scratch) }
        var w: Int32 = 0, ascent: Int32 = 0, descent: Int32 = 0
        var advances: [Int32] = []
        for span in spans {
            var m = LeafMetrics()
            guard !span.path.utf8.contains(0), span.text.count <= 65536,
                  leaf_run(scratch, span.path, span.size, span.text, Int32(span.text.count),
                           0, 0, nil, &m) != 0,
                  m.width >= 0, m.width <= 4096 - w,
                  m.ascent >= 0, m.ascent <= 4096, m.descent >= 0, m.descent <= 4096 else { return nil }
            advances.append(m.width)
            w += m.width
            ascent = max(ascent, m.ascent)
            descent = max(descent, m.descent)
        }
        let h = ascent + descent
        guard let canvas = leaf_create(w, h) else { return nil }
        defer { leaf_free(canvas) }
        var x: Int32 = 0
        for (i, span) in spans.enumerated() {
            var ink = span.ink, measured = LeafMetrics()
            guard leaf_run(canvas, span.path, span.size, span.text, Int32(span.text.count),
                           x, ascent, &ink, &measured) != 0,
                  measured.width == advances[i] else { return nil }
            x += measured.width
        }
        width = Int(w)
        height = Int(h)
        // LeafRaster blends premultiplied bytes. ImagePlane and TirolImage
        // both consume straight RGBA, including at partially covered edges.
        var bytes = Array(UnsafeBufferPointer(start: leaf_pixels(canvas), count: Int(w*h*4)))
        for k in stride(from: 0, to: bytes.count, by: 4) {
            let a = Int(bytes[k+3])
            if a == 0 || a == 255 { continue }
            for j in k..<(k+3) {
                bytes[j] = UInt8(min(255, (Int(bytes[j])*255 + a/2)/a))
            }
        }
        rgba = bytes
    }
}
