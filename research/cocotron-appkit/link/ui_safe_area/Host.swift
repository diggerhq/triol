// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

private func fit<V: View>(_ view: V) -> LayoutResult {
    var container = EdgeInsets(_all: 2)
    container.top = 10
    var keyboard = EdgeInsets(_all: 0)
    keyboard.bottom = 14
    let root = view.safeAreaRoot(container: container, keyboard: keyboard)!
    return LayoutResult.fit(root.node, width: 100, height: 80) { _, _, _ in nil }!
}

private func boxes(_ result: LayoutResult) -> [[Double]] {
    result.leaves.map { [$0.x, $0.y, $0.width, $0.height] }
}

private func red(_ node: _ViewOutputs.Node) -> Double {
    guard case .color(let color) = node else { fatalError("expected color leaf") }
    return color.red
}

private func list<V: View>(_ view: V) -> [_ViewOutputs] {
    V._makeViewList(view: .init(view), inputs: .init(.init(environment: .init()))).items
}

@main struct SafeAreaChecks {
    static func main() {
        typealias Layout = _SafeAreaRegionsIgnoringLayout
        typealias Writer = _EnvironmentKeyWritingModifier<Int>
        precondition(MemoryLayout<Layout>.size == 9 && MemoryLayout<Layout>.stride == 16)
        precondition(MemoryLayout<Layout>.offset(of: \.edges) == 8)
        precondition(MemoryLayout<Writer>.offset(of: \.keyPath) == 0)
        precondition(MemoryLayout<Writer>.offset(of: \.value) == 8)

        let inset = [[2.0, 10, 96, 56]]
        precondition(boxes(fit(Color.red)) == inset)
        precondition(boxes(fit(Color.red.ignoresSafeArea(.container, edges: []))) == inset)
        let terminal = Color.red.ignoresSafeArea(.container, edges: .top)
        precondition(red(list(terminal)[0].node) == 1)
        precondition(boxes(fit(terminal)) == [[2, 0, 96, 66]])
        precondition(boxes(fit(terminal.ignoresSafeArea(.container, edges: .top))) == [[2, 0, 96, 66]])
        precondition(boxes(fit(Color.red.ignoresSafeArea(.container))) == [[0, 0, 100, 66]])
        precondition(boxes(fit(Color.red.ignoresSafeArea(.keyboard))) == [[2, 10, 96, 68]])
        precondition(boxes(fit(Color.red.ignoresSafeArea(.keyboard).ignoresSafeArea(.container))) == [[0, 0, 100, 80]])
        let about = fit(Color.blue.background(Color.red.ignoresSafeArea()))
        precondition(about.width == 100 && about.height == 80)
        precondition(boxes(about) == [[0, 0, 100, 80], inset[0]])
        precondition(boxes(fit(Color.red.frame(width: 3, height: 4).ignoresSafeArea())) == [[2, 10, 3, 4]])
        precondition(Color.blue.safeAreaRoot(container: .init(_all: -1)) == nil)
        precondition(Color.red.safeAreaRoot(container: .init(_all: .nan)) == nil)

        let dark = Color.primary.environment(\.colorScheme, .dark)
        let siblings = fit(Color.primary.background(dark))
        precondition(siblings.leaves.map { red($0.node) } == [1, 0])
        precondition(red(list(dark.environment(\.colorScheme, .light))[0].node) == 1)
        precondition(red(list(Color.primary)[0].node) == 0)
        precondition(Layout._viewListCount(inputs: .init()) { _ in 3 } == 3)
        precondition(Writer._viewListCount(inputs: .init()) { _ in nil } == nil)
        let writer = _EnvironmentKeyWritingModifier(keyPath: \EnvironmentValues.lineLimit, value: nil)
        var outer = EnvironmentValues()
        outer.lineLimit = 8
        _ = _EnvironmentKeyWritingModifier._makeView(modifier: .init(writer), inputs: .init(environment: outer)) {
            precondition($0.environment.lineLimit == nil)
            return Color._makeView(view: .init(.red), inputs: $0)
        }
        precondition(outer.lineLimit == 8)
        print("PASS safe-area geometry, overlapping regions, background, scoped writes and frozen offsets")
    }
}
