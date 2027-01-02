// SPDX-License-Identifier: Apache-2.0
public struct TextEditor: View {
    private let text: Binding<String>
    public init(text: Binding<String>) { self.text = text }

    public var body: some View { Text(text.wrappedValue) }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let binding = view.value.text
        let editor = Editing(read: { binding.wrappedValue }, write: { binding.wrappedValue = $0 })
        KeyboardSession.attach(in: inputs.environment, handle: editor.press)
        return Text._makeView(view: .init(Text(binding.wrappedValue)), inputs: inputs)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}
