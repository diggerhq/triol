// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import struct Foundation.URL

// Binds the control imports the way Ghostty's view code does.
public struct ControlsDemand<V: View> {
    public var toggle: Toggle<Text>
    public var link: Link<Text>
    public var bar: ProgressView<EmptyView, EmptyView>
    public var ring: ProgressView<EmptyView, EmptyView>

    public init(_ title: LocalizedStringKey, _ label: Text, _ isOn: Binding<Bool>, _ url: URL,
                _ value: Double?, _ total: Double) {
        toggle = Toggle(title, isOn: isOn)
        link = Link(destination: url) { label }
        bar = ProgressView(value: value, total: total)
        ring = ProgressView()
    }
    public func helped(_ view: V, _ key: LocalizedStringKey) -> some View { view.help(key) }
    public func helped(_ view: V, _ text: String) -> some View { view.help(text) }
    public func erased(_ view: V) -> [any View] {
        [link, helped(view, "key" as LocalizedStringKey), helped(view, String())]
    }
}
