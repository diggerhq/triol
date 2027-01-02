// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

private func render<V: View>(_ value: V) -> _ViewOutputs.Node {
    V._makeView(view: .init(value), inputs: .init(environment: EnvironmentValues())).node
}
private func fit(_ node: _ViewOutputs.Node, _ w: Double = 12, _ h: Double = 10) -> LayoutResult {
    LayoutResult.fit(node, width: w, height: h) { _, _, _ in nil }!
}

@main struct Tests {
    static func main() {
        var proxy: ScrollViewProxy!
        let root = ScrollViewReader { p in
            proxy = p
            return ScrollView(.vertical, showsIndicators: false) {
                VStack(spacing: 0) {
                    TupleView((Color.red.frame(height: 12).id("top"),
                               Color.blue.frame(height: 4).id("middle"),
                               Color.red.frame(height: 14).id("end")))
                }
            }
        }
        let node = render(root)
        let center = UnitPoint(x: 0.5, y: 0.5)
        func check(_ offset: Double) {
            let result = fit(node)
            precondition(result.width == 12 && result.height == 10)
            precondition(result.leaves.map(\.y) == [-offset, 12-offset, 16-offset])
            for leaf in result.leaves {
                for i in 0..<Int(leaf.height) {
                    let local = Double(i) + 0.5, y = leaf.y + local
                    precondition(leaf.visible(localX: 1, localY: local) == (y >= 0 && y < 10))
                    precondition(!leaf.visible(localX: 12, localY: local))
                }
            }
        }
        check(0)
        proxy.scrollTo("middle")
        check(6)
        proxy.scrollTo("middle", anchor: center)
        check(9)
        proxy.scrollTo("absent")
        proxy.scrollTo(12)
        check(9)
        proxy.scrollTo("middle", anchor: UnitPoint(x: 0, y: 0))
        check(12)
        proxy.scrollTo("end")
        check(16)
        proxy.scrollTo("end", anchor: UnitPoint(x: 1, y: 1))
        check(20)
        proxy.scrollTo("end")
        check(20)
        precondition(fit(node, 12, 27).leaves.first!.y == -3)
        proxy.scrollTo("top", anchor: UnitPoint(x: 0, y: 0))
        check(0)

        var other: ScrollViewProxy!
        let grid = render(ScrollViewReader { p in
            other = p
            return ScrollView([.horizontal, .vertical]) {
                Color.blue.frame(width: 4, height: 4).id("middle").padding(12)
            }
        })
        let first = fit(grid).leaves[0]
        precondition(first.x == 12 && first.y == 12 && !first.visible(localX: 0, localY: 0))
        other.scrollTo("middle", anchor: center)
        let next = fit(grid).leaves[0]
        precondition(next.x == 4 && next.y == 3 && next.visible(localX: 0, localY: 0))
        check(0)
        print("PASS scroll axes, clipping, anchors, minimum motion, oversized and missing targets, resize and isolation")
    }
}
