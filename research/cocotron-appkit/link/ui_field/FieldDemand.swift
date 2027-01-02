// SPDX-License-Identifier: Apache-2.0
import SwiftUI

// Binds the text field imports the way Ghostty's view code does.
public struct FieldDemand<V: View> {
    public var field: TextField<Text>
    public var style: PlainTextFieldStyle

    public init(_ title: LocalizedStringKey, _ text: Binding<String>,
                _ changed: @escaping (Bool) -> Void, _ commit: @escaping () -> Void) {
        field = TextField(title, text: text, onEditingChanged: changed, onCommit: commit)
        style = PlainTextFieldStyle()
    }
    public func styled(_ view: V) -> some View { view.textFieldStyle(style) }
    public func submitting(_ view: V, _ action: @escaping () -> Void) -> some View { view.onSubmit(of: .text, action) }
    public func focusing(_ view: V, _ on: Bool) -> some View { view.focusable(on) }
    public func erased(_ view: V) -> [any View] {
        [field, styled(view), submitting(view) {}, focusing(view, true)]
    }
}
