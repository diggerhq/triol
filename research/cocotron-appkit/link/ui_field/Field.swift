// SPDX-License-Identifier: Apache-2.0
// Single-line text entry on the focused editor model. Return submits instead of
// inserting a newline; the editing session survives remounts while focused.

public protocol TextFieldStyle {
    associatedtype _Body: View
    func _body(configuration: TextField<_Label>) -> _Body
    typealias _Label = _TextFieldStyleLabel
}

public struct TextField<Label: View>: View {
    let label: Label
    let title: Text
    let text: Binding<String>
    let changed: (Bool) -> Void
    let commit: () -> Void

    init(label: Label, title: Text, text: Binding<String>,
         changed: @escaping (Bool) -> Void, commit: @escaping () -> Void) {
        self.label = label
        self.title = title
        self.text = text
        self.changed = changed
        self.commit = commit
    }

    public var body: Never { preconditionFailure("text fields render through their style") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let field = view.value
        // A style's configuration renders the editable text itself.
        if let core = field.label as? _TextFieldStyleLabel {
            return _TextFieldStyleLabel._makeView(view: .init(core), inputs: inputs.child)
        }
        let core = _TextFieldStyleLabel(title: field.title, text: field.text,
                                        changed: field.changed, commit: field.commit)
        let configuration = TextField<_TextFieldStyleLabel>(
            label: core, title: field.title, text: field.text, changed: field.changed, commit: field.commit)
        let style = inputs.environment[FieldStyleKey.self] ?? AutomaticFieldStyle.render
        return style(configuration, inputs.child)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

extension TextField where Label == Text {
    public init(_ titleKey: LocalizedStringKey, text: Binding<String>,
                onEditingChanged: @escaping (Bool) -> Void = { _ in },
                onCommit: @escaping () -> Void = {}) {
        let title = Text(titleKey)
        self.init(label: title, title: title, text: text, changed: onEditingChanged, commit: onCommit)
    }
}

public struct _TextFieldStyleLabel: View {
    let title: Text
    let text: Binding<String>
    let changed: (Bool) -> Void
    let commit: () -> Void

    public var body: Never { preconditionFailure("the field label is primitive") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let field = view.value
        let environment = inputs.environment
        if environment[FocusableKey.self], let scope = KeyboardSession.editingScope(in: environment) {
            let changed = field.changed
            scope.refresh { changed(false) }
            let submits = environment[SubmitKey.self]
            let commit = field.commit
            let binding = field.text
            let editor = Editing(read: { binding.wrappedValue }, write: { value in
                if !scope.isEditing {
                    changed(true)
                    scope.begin { changed(false) }
                }
                binding.wrappedValue = value
            })
            KeyboardSession.attach(in: environment) { input, tracking in
                let modifiers = input.modifiers.subtracting(.capsLock)
                guard input.key == .return else { return editor.press(input, tracking: tracking) }
                // Shift-Return ends a single-line edit too; other chords pass through.
                guard modifiers.isSubset(of: .shift) else { return false }
                return tracking.press(input, matching: input) { matched in
                    guard matched else { return }
                    scope.end()
                    commit()
                    for action in submits where action.triggers.contains(.text) { action.run() }
                }
            }
        }
        let value = field.text.wrappedValue
        // An empty field shows its title as placeholder text.
        let shown = value.isEmpty ? field.title.foregroundColor(Color.primary.opacity(0.25)) : Text(value)
        return Text._makeView(view: .init(shown), inputs: inputs.child)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public struct PlainTextFieldStyle: TextFieldStyle {
    public init() {}
    public func _body(configuration: TextField<_Label>) -> some View { configuration }
}

// The bezel: a one point edge around an inset text background.
private enum AutomaticFieldStyle {
    static func render(_ field: TextField<_TextFieldStyleLabel>, _ inputs: _ViewInputs) -> _ViewOutputs {
        let dark = inputs.environment.colorScheme == .dark
        let fill = dark ? Color(white: 0.12) : Color.white
        let bezel = field.padding(.horizontal, 4).padding(.vertical, 2).background(fill)
            .padding(1).background(Color.primary.opacity(0.25))
        return type(of: bezel)._makeView(view: .init(bezel), inputs: inputs)
    }
}

private enum FieldStyleKey: EnvironmentKey {
    static var defaultValue: ((TextField<_TextFieldStyleLabel>, _ViewInputs) -> _ViewOutputs)? { nil }
}

private enum FocusableKey: EnvironmentKey {
    static var defaultValue: Bool { true }
}

struct SubmitAction {
    let triggers: SubmitTriggers
    let run: () -> Void
}

private enum SubmitKey: EnvironmentKey {
    static var defaultValue: [SubmitAction] { [] }
}

// Rewrites the environment for its content, like the keyboard attachments.
private struct EnvironmentScope<Content: View>: View {
    let content: Content
    let apply: (inout EnvironmentValues) -> Void
    var body: Never { preconditionFailure("environment scopes dispatch through the view graph") }

    private func inputs(_ inputs: _ViewInputs) -> _ViewInputs {
        var environment = inputs.environment
        apply(&environment)
        return .init(environment: environment, depth: inputs.depth - 1)
    }

    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        return Content._makeView(view: .init(view.value.content), inputs: view.value.inputs(inputs))
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        return Content._makeViewList(view: .init(view.value.content), inputs: .init(view.value.inputs(inputs.view)))
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Content._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

extension View {
    public func textFieldStyle<S: TextFieldStyle>(_ style: S) -> some View {
        EnvironmentScope(content: self) {
            $0[FieldStyleKey.self] = { field, inputs in
                S._Body._makeView(view: .init(style._body(configuration: field)), inputs: inputs)
            }
        }
    }

    // Inner actions run first; a field submits with the text trigger.
    public func onSubmit(of triggers: SubmitTriggers = .text, _ action: @escaping () -> Void) -> some View {
        EnvironmentScope(content: self) {
            $0[SubmitKey.self].insert(SubmitAction(triggers: triggers, run: action), at: 0)
        }
    }

    // Unfocusable fields stay visible but do not take keyboard input.
    public func focusable(_ isFocusable: Bool = true) -> some View {
        EnvironmentScope(content: self) { $0[FocusableKey.self] = isFocusable }
    }
}
