// SPDX-License-Identifier: Apache-2.0
import SwiftUI

// Binds the stack item imports the way Ghostty's inlined view code does.
public struct ItemsDemand<V: View> {
    public var spacer: Spacer
    public var divider: Divider
    public var each: ForEach<[Int], Int, V>
    public var tagged: IDView<V, Int>
    public var maybe: V?

    public init(_ view: V) {
        spacer = Spacer()
        divider = Divider()
        each = ForEach([1, 2], id: \.self) { _ in view }
        tagged = IDView(view, id: 1)
        maybe = view
    }
    public mutating func replace(_ content: @escaping (Int) -> V) { each.content = content }
    public func layered(_ view: V) -> some View { view.zIndex(1) }
    public var erased: [any View] { [spacer, divider, each, tagged, maybe, layered(tagged.content)] }
}
