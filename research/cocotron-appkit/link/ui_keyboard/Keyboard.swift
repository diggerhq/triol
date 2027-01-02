// SPDX-License-Identifier: Apache-2.0
private final class Focus {
    let binding: FocusState<Bool>.Binding
    init(_ binding: FocusState<Bool>.Binding) { self.binding = binding }
}

private struct Scope {
    weak var session: KeyboardSession?
    var focus: Focus?
    var values = FocusedValues()
    var handle: ((KeyboardShortcut, KeyTracking) -> Bool)?
    var shortcut: KeyboardShortcut?
    var exit: (() -> Void)?
    var move: ((MoveCommandDirection) -> Void)?
}

private enum KeyboardKey: EnvironmentKey {
    static var defaultValue: Scope { Scope() }
}

public final class KeyboardSession {
    fileprivate var scopes: [Scope] = []
    fileprivate var controls: [(Scope, ButtonControl)] = []
    private let tracking = KeyTracking()
    private var pressedFocus: Focus?

    public init() {}

    private var current: Scope? {
        scopes.first { $0.focus?.binding.wrappedValue == true }
    }

    public var focusedValues: FocusedValues { current?.values ?? .init() }

    public func mount<V: View>(_ content: V, in environment: EnvironmentValues = .init()) -> _ViewOutputs {
        cancel()
        scopes.removeAll()
        controls.removeAll()
        var env = environment
        env[KeyboardKey.self] = Scope(session: self)
        return V._makeView(view: .init(content), inputs: .init(environment: env))
    }

    static func attach(in environment: EnvironmentValues,
                       handle: @escaping (KeyboardShortcut, KeyTracking) -> Bool) {
        var scope = environment[KeyboardKey.self]
        scope.handle = handle
        scope.session?.scopes.append(scope)
    }

    public func cancel() {
        pressedFocus = nil
        tracking.cancel()
    }

    public func resignFocus() {
        cancel()
        for scope in scopes { scope.focus?.binding.wrappedValue = false }
    }

    @discardableResult
    public func keyDown(_ key: KeyEquivalent, modifiers: EventModifiers = [], repeated: Bool = false) -> Bool {
        guard !repeated else { return false }
        if key == .escape && modifiers.isEmpty { cancel() }
        guard !tracking.isTracking else { return false }
        let input = KeyboardShortcut(key, modifiers: modifiers)
        let focused = current
        let scope = focused ?? scopes.first {
            $0.focus == nil && (key == .escape ? $0.exit != nil : $0.move != nil)
        }
        if let focused, focused.handle?(input, tracking) == true {
            pressedFocus = focused.focus
            return true
        }
        if modifiers.isEmpty, let scope {
            if key == .escape, let exit = scope.exit {
                pressedFocus = scope.focus
                return tracking.press(input, matching: .cancelAction) { if $0 { exit() } }
            }
            if let move = scope.move {
                let direction: MoveCommandDirection?
                switch key {
                case .leftArrow: direction = .left
                case .rightArrow: direction = .right
                case .upArrow: direction = .up
                case .downArrow: direction = .down
                default: direction = nil
                }
                if let direction {
                    let accepted = tracking.press(input, matching: input) { if $0 { move(direction) } }
                    if accepted { pressedFocus = scope.focus }
                    return accepted
                }
            }
        }
        let matches = controls.filter { $0.0.shortcut == input }
        guard let (_, button) = matches.first(where: { $0.0.focus === focused?.focus })
                ?? matches.first(where: { $0.0.focus == nil }) else { return false }
        guard tracking.press(input, matching: input, completion: { matched in
            if matched { button.release(inside: true) } else { button.cancel() }
        }) else { return false }
        pressedFocus = focused?.focus
        button.press()
        return true
    }

    @discardableResult
    public func keyUp(_ key: KeyEquivalent, modifiers: EventModifiers = []) -> Bool {
        guard pressedFocus === current?.focus else { cancel(); return false }
        pressedFocus = nil
        return tracking.release(KeyboardShortcut(key, modifiers: modifiers))
    }
}

private struct KeyboardView<Content: View>: View {
    let content: Content
    let apply: (inout Scope) -> Void
    var body: Never { preconditionFailure("keyboard attachments dispatch through the view graph") }

    func visit<T>(_ inputs: _ViewInputs, render: (_ViewInputs) -> T) -> T {
        var environment = inputs.environment
        var scope = environment[KeyboardKey.self]
        guard let session = scope.session else { return render(inputs.child) }
        apply(&scope)
        environment[KeyboardKey.self] = scope
        environment.onButton { [scope] button in
            scope.session?.controls.append((scope, button))
        }
        let prior = session.scopes.count
        let result = render(.init(environment: environment, depth: inputs.depth - 1))
        // Store the innermost context so outer commands stay scoped to the focus binding.
        if session.scopes.count == prior { session.scopes.append(scope) }
        return result
    }

    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        return view.value.visit(inputs) { Content._makeView(view: .init(view.value.content), inputs: $0) }
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        return view.value.visit(inputs.view) { Content._makeViewList(view: .init(view.value.content), inputs: .init($0)) }
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Content._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

extension View {
    public func keyboardShortcut(_ shortcut: KeyboardShortcut) -> some View {
        KeyboardView(content: self) { $0.shortcut = shortcut }
    }
    public func keyboardShortcut(_ key: KeyEquivalent, modifiers: EventModifiers = .command) -> some View {
        keyboardShortcut(KeyboardShortcut(key, modifiers: modifiers))
    }
    public func focused(_ binding: FocusState<Bool>.Binding) -> some View {
        KeyboardView(content: self) { $0.focus = Focus(binding) }
    }
    public func focusedValue<T>(_ path: WritableKeyPath<FocusedValues,T?>, _ value: T) -> some View {
        KeyboardView(content: self) { $0.values[keyPath: path] = value }
    }
    public func focusedValue<T>(_ path: WritableKeyPath<FocusedValues,T?>, _ value: T?) -> some View {
        KeyboardView(content: self) { $0.values[keyPath: path] = value }
    }
    public func onExitCommand(perform action: (() -> Void)?) -> some View {
        KeyboardView(content: self) { $0.exit = action }
    }
    public func onMoveCommand(perform action: ((MoveCommandDirection) -> Void)?) -> some View {
        KeyboardView(content: self) { $0.move = action }
    }
}
