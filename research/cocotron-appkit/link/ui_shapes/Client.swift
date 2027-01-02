// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

func layout<V: View>(_ view: V, _ scheme: ColorScheme = .light) -> LayoutResult {
    var env = EnvironmentValues()
    env.colorScheme = scheme
    let node = V._makeView(view: .init(view), inputs: .init(environment: env)).node
    return LayoutResult.fit(node, width: 12, height: 8) { _, _, _ in nil }!
}

func sample(_ result: LayoutResult, _ x: Double = 6, _ y: Double = 4) -> Color.Components? {
    let leaf = result.leaves[0]
    guard case .layout(.shape(let paint), _) = leaf.node else { fatalError("expected shape") }
    return paint.sample(x: x, y: y, width: leaf.width, height: leaf.height)
}

public func accepts(_ shape: any Shape) -> Bool {
    shape.mask.contains(x: 6, y: 4, width: 12, height: 8)
}

public func exercise() {
    let rounded = RoundedRectangle(cornerRadius: 3)
    let capsule = Capsule()
    let uneven = UnevenRoundedRectangle(cornerRadii:
        .init(topLeft: 4, topRight: 0, bottomRight: 3, bottomLeft: 0))
    let shapes: [any Shape] = [rounded, rounded.inset(by: 1), capsule, uneven]
    precondition(shapes.allSatisfy(accepts))
    let ink = AnyShapeStyle(Color.red)
    precondition(sample(layout(rounded.fill(ink))) == Color.red.resolved(in: .light))
    precondition(sample(layout(rounded.inset(by: 1).fill(ink)), 0.5, 4)?.opacity == 0)
    precondition(sample(layout(Rectangle().inset(by: 5).fill(ink)))?.opacity == 0)
    precondition(sample(layout(capsule.inset(by: 1).fill(ink)), 1.5, 1.5)?.opacity == 0)
    precondition(sample(layout(capsule.fill(ink)), 1, 4)?.opacity == 1)
    precondition(sample(layout(Circle().fill(ink)), 1, 4)?.opacity == 0)
    let corners = layout(uneven.fill(ink))
    precondition(sample(corners, 0.5, 0.5)?.opacity == 0)
    precondition(sample(corners, 11.5, 0.5)?.opacity == 1)
    precondition(sample(corners, 11.5, 7.5)?.opacity == 0)
    precondition(sample(corners, 0.5, 7.5)?.opacity == 1)
    let background = Rectangle().fill(BackgroundStyle())
    precondition(sample(layout(background, .dark)) == Color.black.resolved(in: .dark))
    precondition(sample(layout(background.backgroundStyle(Color.red))) == Color.red.resolved(in: .light))
    let primary = Rectangle().fill(HierarchicalShapeStyle.primary)
    precondition(sample(layout(primary, .dark)) == Color.white.resolved(in: .dark))
    let relative = Circle().fill(HierarchicalShapeStyle.secondary)
        .foregroundStyle(HierarchicalShapeStyle.tertiary).foregroundStyle(Color.blue)
    precondition(sample(layout(relative)) == Color.blue.opacity(0.18).resolved(in: .light))
    let gradient = LinearGradient(gradient: Gradient(colors: [.black, .white]),
                                  startPoint: .init(x: 0, y: 0), endPoint: .init(x: 1, y: 0))
    let ramp = layout(Rectangle().fill(AnyShapeStyle(gradient)))
    precondition(abs(sample(ramp)!.red - 0.735357) < 0.00001)
    let empty = LinearGradient(gradient: Gradient(colors: []),
                               startPoint: .init(x: 0, y: 0), endPoint: .init(x: 1, y: 0))
    precondition(sample(layout(Rectangle().fill(empty))) == nil)
}
