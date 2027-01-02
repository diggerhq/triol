// SPDX-License-Identifier: Apache-2.0
import SwiftUI

// Ghostty's form: the default attachment anchor `.rect(.bounds)` is built in
// the client, and the modifier itself stays out of line.
public struct PopoverDemand<V: View, C: View> {
    public let view: V
    public let content: () -> C
    public let shown: Binding<Bool>
    public let edge: Edge
    public init(_ view: V, _ shown: Binding<Bool>, _ edge: Edge, content: @escaping () -> C) {
        self.view = view
        self.shown = shown
        self.edge = edge
        self.content = content
    }
    public var body: some View { view.popover(isPresented: shown, arrowEdge: edge, content: content) }
}
