// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
#if os(macOS)
import HostingKit
import ColorKit
#endif

func scene<V: View>(_ view: V, backdrop: ((Double, Double) -> Color?)? = nil) -> LayoutResult {
    var env = EnvironmentValues()
    if let backdrop { env.backdrop(backdrop) }
    let node = V._makeView(view: .init(view), inputs: .init(environment: env)).node
    return LayoutResult.fit(node, width: 12, height: 8) { _, _, _ in nil }!
}


public func effects() {
    precondition(MemoryLayout<HierarchicalShapeStyle>.size == 4 && MemoryLayout<HierarchicalShapeStyle>.stride == 4)
    precondition(MemoryLayout<StrokeStyle>.size == 40 && MemoryLayout<FillStyle>.size == 2)
    let view = Rectangle().fill(Color.blue)
    withUnsafeBytes(of: view.fillStyle) { bytes in precondition(bytes[0] == 0 && bytes[1] == 1) }
    let clipped = scene(view.clipShape(Circle())).leaves[0]
    let interactive = scene(view.contentShape(Circle())).leaves[0]
    precondition(clipped.hitTest(x: 1, y: 4) && !clipped.visible(localX: 1, localY: 4))
    precondition(!interactive.hitTest(x: 1, y: 4) && interactive.visible(localX: 1, localY: 4))
    precondition(interactive.hitTest(x: 6, y: 4))
    let moved = scene(view.contentShape(Circle()).offset(x: 3)).leaves[0]
    precondition(!moved.hitTest(x: 4, y: 4) && moved.hitTest(x: 12, y: 4))
    let fixed = scene(view.offset(x: 3).contentShape(Circle())).leaves[0]
    precondition(fixed.hitTest(x: 4, y: 4) && !fixed.hitTest(x: 12, y: 4))

    let rect = Rectangle().inset(by: 2)
    let quarter = rect.trim(from: 0, to: 0.25)
    func covers<M: ShapeMask>(_ mask: M, _ x: Double, _ y: Double) -> Bool {
        mask.contains(x: x, y: y, width: 12, height: 8)
    }
    let line = StrokeStyle(lineWidth: 2, lineCap: .butt, lineJoin: .miter, miterLimit: 10, dash: [], dashPhase: 0)
    let cut = quarter.stroke(style: line)
    precondition(covers(cut, 7.9, 2) && !covers(cut, 8.1, 2))
    precondition(!covers(rect.trim(from: 0.7, to: 0.3).stroke(style: line), 6, 2))
    let round = quarter.stroke(style: StrokeStyle(lineWidth: 2, lineCap: .round))
    let square = quarter.stroke(style: StrokeStyle(lineWidth: 2, lineCap: .square))
    precondition(covers(round, 8.5, 2) && !covers(round, 8.9, 2.9) && covers(square, 8.9, 2.9))
    precondition(covers(rect.stroke(style: line), 1.2, 1.2))
    for join in [LineJoin.bevel, .round] {
        precondition(!covers(rect.stroke(style: .init(lineWidth: 2, lineJoin: join)), 1.2, 1.2))
    }
    precondition(!covers(rect.stroke(style: .init(lineWidth: 2, miterLimit: 1)), 1.2, 1.2))
    precondition(!covers(rect.stroke(style: .init(dash: [0, 1])), 2.1, 2))
    let dashed = rect.stroke(style: StrokeStyle(dash: [2,2], dashPhase: -1))
    precondition(!covers(dashed, 2.5, 2) && covers(dashed, 3.5, 2))
    let semi = Circle().trim(from: 0, to: 0.5)
    precondition(covers(semi, 6, 6) && !covers(semi, 6, 2))
    precondition(covers(rounded(.continuous), 0.9, 0.9) && !covers(rounded(.circular), 0.9, 0.9))
    let styles = [Material.regular, Material.ultraThin]
    for material in styles {
        let paint = material.resolve(in: EnvironmentValues())
        precondition(paint.color(x: 1, y: 2, width: 12, height: 8) == nil)
    }
}

private func rounded(_ style: RoundedCornerStyle) -> some ShapeMask {
    RoundedRectangle(cornerRadius: 4, style: style).mask
}
