// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public struct ValueDemand<Root, Content: View, Value: Equatable> {
    public let tree: _VariadicView.Tree<Root, Content>
    public let effect: _AnimationModifier<Value>
    public func apply() -> some View { tree.content.modifier(effect) }
}
