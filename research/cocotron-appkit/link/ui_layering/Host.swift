// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
import struct Foundation.CGPoint
import struct Foundation.CGSize

private func node<V: View>(_ view: V) -> _ViewOutputs.Node {
    V._makeView(view: .init(view), inputs: .init(environment: EnvironmentValues())).node
}

// Each text run string maps to a solid plane two pixels per character wide.
private func measure(_ runs: [Text.Run], _: Double?, _: Double?) -> (Double, Double)? {
    (Double(2 * runs.map(\.string).joined().count), 4)
}

private func fit<V: View>(_ view: V, _ w: Double? = nil, _ h: Double? = nil) -> LayoutResult? {
    LayoutResult.fit(node(view), width: w, height: h, text: measure)
}

private func boxes(_ r: LayoutResult) -> [[Double]] {
    r.leaves.map { [$0.x, $0.y, $0.width, $0.height] }
}

private func plane(_ runs: [Text.Run]) -> ImagePlane? {
    let s = runs.map(\.string).joined()
    let rgb: [UInt8] = s == "g" ? [0, 255, 0] : [0, 0, 255]
    return ImagePlane(width: 2 * s.count, height: 4,
                      bytes: Array(repeating: rgb + [255], count: 8 * s.count).flatMap { $0 })
}

private func pixels<V: View>(_ view: V, _ w: Double, _ h: Double) -> [[UInt8]] {
    let p = ImageRenderer(content: view).raster(width: w, height: h, text: plane)!
    return stride(from: 0, to: p.bytes.count, by: 4).map { Array(p.bytes[$0..<$0 + 4]) }
}

@main struct Tests {
    static func main() {
        // Overlay paints after, background before, both sized from the content.
        let small = Color.blue.frame(width: 4, height: 2)
        let over = fit(Color.red.frame(width: 10, height: 6).overlay(small, alignment: .bottomTrailing))!
        precondition(over.width == 10 && over.height == 6 && boxes(over) == [[0, 0, 10, 6], [6, 4, 4, 2]])
        let back = fit(Color.red.frame(width: 10, height: 6).background(small, alignment: .topLeading))!
        precondition(boxes(back) == [[0, 0, 4, 2], [0, 0, 10, 6]])
        let sized = fit(Color.red.frame(width: 10, height: 6).background(Color.blue))!
        precondition(boxes(sized) == [[0, 0, 10, 6], [0, 0, 10, 6]])
        let centered = fit(Text("abc").overlay(Color.blue.frame(width: 2, height: 2)))!
        precondition(centered.width == 6 && boxes(centered)[1] == [2, 1, 2, 2])
        precondition(fit(Text("abc").overlay(Text("abc").frame(width: 1)).frame(width: 9, height: 9), 9, 9) != nil)

        // Decoration order survives painting, including text measured out of order.
        let painted = pixels(Text("g").background(Color.red), 2, 4)
        precondition(painted.allSatisfy { $0 == [0, 255, 0, 255] })
        let covered = pixels(Text("g").overlay(Color.red), 2, 4)
        precondition(covered.allSatisfy { $0 == [255, 0, 0, 255] })
        let pair = pixels(Text("g").background(Text("bb").frame(width: 2, height: 4, alignment: .leading)), 2, 4)
        precondition(pair.allSatisfy { $0 == [0, 255, 0, 255] })

        // Opacity multiplies through nesting and composites over what is below.
        // Color has its own opacity(_:), so the effect is applied to a framed color.
        let dot = Color.red.frame(width: 1, height: 1)
        let half = pixels(dot.opacity(0.5).background(Color.white), 1, 1)
        precondition(half == [[255, 128, 128, 255]], "\(half)")
        let quarter = fit(dot.opacity(0.5).opacity(0.5))!
        precondition(quarter.leaves[0].opacity == 0.25)
        precondition(fit(dot.opacity(3))!.leaves[0].opacity == 1)
        precondition(fit(dot.opacity(-1))!.leaves[0].opacity == 0)
        precondition(pixels(dot.opacity(0).background(Color.blue), 1, 1) == [[0, 0, 255, 255]])
        precondition(fit(dot.opacity(.nan)) == nil && fit(dot.opacity(.infinity)) == nil)

        // Hidden keeps its extent in a stack but draws, hits and announces nothing.
        let row = fit(HStack(spacing: 0) { TupleView((Color.red.frame(width: 3).hidden(), Color.blue.frame(width: 2))) }, nil, 4)!
        precondition(row.width == 5 && boxes(row) == [[3, 0, 2, 4]])
        precondition(pixels(Color.blue.background(Color.red.hidden()), 1, 1) == [[0, 0, 255, 255]])
        precondition(node(Text("gone").hidden()).accessibleElements.isEmpty)
        precondition(node(Text("kept").opacity(0.5)).accessibleElements.map(\.label) == ["kept"])

        // Hit testing is disabled for the subtree and an outer true cannot restore it.
        let hits = fit(Color.red.frame(width: 4, height: 4).allowsHitTesting(false).allowsHitTesting(true))!
        precondition(!hits.leaves[0].hitTest(x: 1, y: 1))
        let shaped = fit(Color.red.frame(width: 4, height: 4).allowsHitTesting(false).contentShape(Rectangle()))!
        precondition(!shaped.leaves[0].hitTest(x: 1, y: 1))
        let live = fit(Color.red.frame(width: 4, height: 4).allowsHitTesting(true))!
        precondition(live.leaves[0].hitTest(x: 1, y: 1) && !live.leaves[0].hitTest(x: 5, y: 1))
        let mixed = fit(Color.red.frame(width: 4, height: 4).overlay(Color.blue.allowsHitTesting(false)))!
        precondition(mixed.leaves[0].hitTest(x: 1, y: 1) && !mixed.leaves[1].hitTest(x: 1, y: 1))
        precondition(pixels(Color.red.allowsHitTesting(false), 1, 1) == [[255, 0, 0, 255]])

        // Position centers the child on the point and fills the proposal.
        let placed = fit(Color.red.frame(width: 4, height: 2).position(CGPoint(x: 10, y: 5)), 30, 20)!
        precondition(placed.width == 30 && placed.height == 20 && boxes(placed) == [[8, 4, 4, 2]])
        let byAxis = fit(Color.red.frame(width: 4, height: 2).position(x: 2), 30, 20)!
        precondition(boxes(byAxis) == [[0, -1, 4, 2]])
        let unproposed = fit(Color.red.frame(width: 4, height: 2).position(x: 2, y: 1))!
        precondition(unproposed.width == 4 && unproposed.height == 2 && boxes(unproposed) == [[0, 0, 4, 2]])
        precondition(fit(Color.red.position(x: .nan), 4, 4) == nil)

        // Fixed size proposes nil on the fixed axes, so children take their ideal size.
        precondition(fit(Color.red.fixedSize(), 30, 20)!.width == 10)
        let wide = fit(Color.red.fixedSize(horizontal: true, vertical: false), 30, 20)!
        precondition(wide.width == 10 && wide.height == 20)
        precondition(fit(Text("abcd").fixedSize().frame(width: 3), 3, 9)!.leaves[0].width == 8)

        // Aspect ratio fits inside or fills the proposal; a nil ratio uses the ideal size.
        precondition(boxes(fit(Color.red.aspectRatio(2, contentMode: .fit), 30, 20)!) == [[0, 0, 30, 15]])
        precondition(boxes(fit(Color.red.aspectRatio(2, contentMode: .fill), 30, 20)!) == [[0, 0, 40, 20]])
        precondition(boxes(fit(Color.red.aspectRatio(CGSize(width: 1, height: 2), contentMode: .fit), 30, 20)!) == [[0, 0, 10, 20]])
        precondition(boxes(fit(Color.red.aspectRatio(2, contentMode: .fit), 30)!) == [[0, 0, 30, 15]])
        precondition(boxes(fit(Text("abc").aspectRatio(contentMode: .fit), 12, 12)!) == [[0, 0, 6, 4]])
        let ratio = fit(Color.red.modifier(_FlexFrameLayout(minWidth: nil, idealWidth: 8, maxWidth: nil, minHeight: nil, idealHeight: 2, maxHeight: nil, alignment: .center)).aspectRatio(contentMode: .fit), 20, 20)!
        precondition(ratio.width == 20 && ratio.height == 5, "\(boxes(ratio))")
        precondition(pixels(Text("g").aspectRatio(contentMode: .fit), 2, 4).allSatisfy { $0 == [0, 255, 0, 255] })
        precondition(fit(Color.red.aspectRatio(0, contentMode: .fit), 4, 4) == nil)
        precondition(fit(Color.red.aspectRatio(-1, contentMode: .fill), 4, 4) == nil)
        precondition(fit(Color.red.aspectRatio(.infinity, contentMode: .fit), 4, 4) == nil)
        precondition(ContentMode.allCases == [.fit, .fill])
        print("PASS layering decoration order, opacity, hidden, hit testing, position, fixed size and aspect ratio")
    }
}
