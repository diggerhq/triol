// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public struct ScrollDemand<V: View> {
    public let proxy: ScrollViewProxy
    public let rows: ScrollView<V>.Type
    public let reader: ScrollViewReader<V>.Type
    public var erased: any View.Type { reader }
    public func build(_ content: () -> V) -> ScrollView<V> {
        ScrollView(.vertical, showsIndicators: false, content: content)
    }
    public func jump<ID: Hashable>(_ id: ID, _ point: UnitPoint?) {
        proxy.scrollTo(id, anchor: point)
    }
}
