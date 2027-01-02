// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import LeafRaster

public struct Faces: Sendable {
    public let regular, bold, mono, monoBold: String
    public init(regular: String, bold: String, mono: String, monoBold: String) {
        self.regular = regular
        self.bold = bold
        self.mono = mono
        self.monoBold = monoBold
    }

    fileprivate func path(_ weight: Font.Weight, _ design: Font.Design, _ digits: Bool) -> String? {
        let heavy = weight == .bold || weight == .semibold
        switch design {
        case .default where !digits: return heavy ? bold : regular
        case .monospaced, .default: return heavy ? monoBold : mono
        default: return nil
        }
    }
}

private func pixel(_ value: Double) -> Int32? {
    guard value.isFinite, value >= -1e8, value <= 1e8 else { return nil }
    return Int32(value + (value < 0 ? -0.5 : 0.5))
}

private func rgba(_ c: Color.Components) -> LeafColor? {
    func byte(_ x: Double) -> UInt8 { UInt8(min(1, max(x, 0)) * 255 + 0.5) }
    guard c.red.isFinite, c.green.isFinite, c.blue.isFinite, c.opacity.isFinite else { return nil }
    return LeafColor(r: byte(c.red), g: byte(c.green), b: byte(c.blue), a: byte(c.opacity))
}

public final class PaintedFrame {
    fileprivate let canvas: OpaquePointer
    private let width, height: Int32
    private let faces: Faces
    private let scheme: ColorScheme

    private init?(_ w: Int32, _ h: Int32, _ faces: Faces, _ scheme: ColorScheme) {
        guard let pointer = leaf_create(w, h) else { return nil }
        canvas = pointer
        width = w
        height = h
        self.faces = faces
        self.scheme = scheme
    }

    deinit { leaf_free(canvas) }

    public var bytes: [UInt8] {
        Array(UnsafeBufferPointer(start: leaf_pixels(canvas), count: Int(width * height * 4)))
    }

    private struct Span {
        let path: String
        let size: Int32
        let text: [UInt32]
        var ink: LeafColor
        let advance: Int32
    }

    private struct Line {
        var spans: [Span] = []
        var width: Int32 = 0
        var ascent: Int32 = 0
        var descent: Int32 = 0
    }

    private func line(_ runs: [Text.Run]) -> Line? {
        var result = Line()
        for run in runs {
            let font = run.font.resolved(scale: 1)
            guard let path = faces.path(font.weight, font.design, run.tabularDigits),
                  !path.utf8.contains(0), let size = pixel(font.points),
                  let color = run.foreground.resolved(in: scheme), let ink = rgba(color),
                  run.string.unicodeScalars.count <= 65536 else { return nil }
            let text = run.string.unicodeScalars.map(\.value)
            var metrics = LeafMetrics()
            guard leaf_run(canvas, path, size, text, Int32(text.count), 0, 0, nil, &metrics) != 0,
                  metrics.width <= 100_000_000 - result.width else { return nil }
            result.width += metrics.width
            result.ascent = max(result.ascent, metrics.ascent)
            result.descent = max(result.descent, metrics.descent)
            result.spans.append(Span(path: path, size: size, text: text, ink: ink, advance: metrics.width))
        }
        return result
    }

    private func paint(_ node: _ViewOutputs.Node) -> Bool {
        // #726 measures leaves once in encounter order. Reuse each measured
        // line for painting and reject a change in traversal cardinality.
        var lines: [Line] = []
        guard let layout = LayoutResult.fit(node, width: Double(width), height: Double(height), text: {
            runs, _, _ in
            guard let measured = self.line(runs) else { return nil }
            lines.append(measured)
            return (Double(measured.width), Double(measured.ascent + measured.descent))
        }) else { return false }
        var pending = lines.makeIterator()
        for item in layout.leaves {
            guard var x = pixel(item.x), let y = pixel(item.y) else { return false }
            switch item.node {
            case .color(let color):
                guard let ink = rgba(color), let right = pixel(item.x + item.width),
                      let bottom = pixel(item.y + item.height) else { return false }
                leaf_fill(canvas, x, y, right, bottom, ink)
            case .text:
                guard let measured = pending.next() else { return false }
                for var span in measured.spans {
                    var metrics = LeafMetrics()
                    guard leaf_run(canvas, span.path, span.size, span.text, Int32(span.text.count),
                                   x, y + measured.ascent, &span.ink, &metrics) != 0,
                          metrics.width == span.advance else { return false }
                    x += span.advance
                }
            default: return false
            }
        }
        return pending.next() == nil
    }

    public static func render<V: View>(_ view: V, environment: EnvironmentValues,
                                       width: Int32, height: Int32, faces: Faces) -> PaintedFrame? {
        guard let frame = PaintedFrame(width, height, faces, environment.colorScheme) else { return nil }
        let root = V._makeView(view: _GraphValue(view), inputs: _ViewInputs(environment: environment))
        return frame.paint(root.node) ? frame : nil
    }
}

#if os(macOS)
import CoreGraphics
import HostingKit

public final class PaintHost<Content: View>: NSHostingView<Content> {
    public var faces: Faces? { didSet { needsDisplay = true } }
    public var environment = EnvironmentValues() { didSet { needsDisplay = true } }
    public private(set) var submitted = false

    public override func draw(_ dirtyRect: NSRect) {
        submitted = false
        let box = bounds
        guard let faces, let w = pixel(box.size.width.native), let h = pixel(box.size.height.native),
              let frame = PaintedFrame.render(rootView, environment: environment,
                                              width: w, height: h, faces: faces) else { return }
        submitted = leaf_display(frame.canvas, box.origin.x.native, box.origin.y.native) != 0
    }
}
#endif
