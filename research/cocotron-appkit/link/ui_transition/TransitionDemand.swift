// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import CoreGraphics

public struct TransitionDemand<V: View> {
    public let view: V
    public let effect: AnyTransition
    public init(_ view: V, edge: Edge, factor: CGFloat) {
        self.view = view
        effect = AnyTransition.move(edge: edge).combined(with: .opacity)
            .combined(with: .scale(scale: factor, anchor: .center))
    }
    public var body: some View { view.transition(effect) }
}
