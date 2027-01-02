// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public struct HoverDemand<V: View, Items: View> {
    public let region: _HoverRegionModifier
    public var erased: any ViewModifier { region }
    public func menu(_ view: V, _ items: Items) -> some View {
        view.contextMenu { return items }
    }
}
