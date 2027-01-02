// SPDX-License-Identifier: Apache-2.0

public protocol ButtonStyle {
    associatedtype Body: View
    typealias Configuration = ButtonStyleConfiguration
    func makeBody(configuration: Configuration) -> Body
}

public struct ButtonStyleConfiguration {
    public struct Label: View {
        fileprivate let content: AnyView
        public var body: some View { content }
    }
    public let label: Label
    public let isPressed: Bool
}

public protocol PrimitiveButtonStyle {
    associatedtype Body: View
    typealias Configuration = PrimitiveButtonStyleConfiguration
    func makeBody(configuration: Configuration) -> Body
}

public struct PrimitiveButtonStyleConfiguration {
    public typealias Label = ButtonStyleConfiguration.Label
    public let label: Label
    fileprivate let pressed: Bool
    fileprivate let action: () -> Void
    public func trigger() { action() }
}

public struct PlainButtonStyle: PrimitiveButtonStyle {
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        configuration.label.offset(y: configuration.pressed ? 1 : 0)
    }
}

public struct BorderedProminentButtonStyle: PrimitiveButtonStyle {
    public init() {}
    public func makeBody(configuration: Configuration) -> some View {
        ProminentLabel(label: configuration.label, pressed: configuration.pressed)
    }
}

private struct ProminentLabel: View {
    let label: ButtonStyleConfiguration.Label
    let pressed: Bool
    var body: Never { preconditionFailure("prominent label uses graph dispatch") }

    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        var env = inputs.environment
        let fill = (env.tintColor ?? .accentColor).opacity(view.value.pressed ? 0.65 : 1)
        env.foregroundColor = .white
        let padded = view.value.label.padding(.horizontal, 10).padding(.vertical, 5)
        let child = _ViewInputs(environment: env, depth: inputs.depth - 1)
        let node = type(of: padded)._makeView(view: _GraphValue(padded), inputs: child)
        return _ViewOutputs(.layout(.buttonBackground(fill, env.colorScheme), [node.node]))
    }

    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([_makeView(view: view, inputs: inputs.view)])
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

private struct Style {
    let standardActivation: Bool
    let render: (PrimitiveButtonStyleConfiguration) -> AnyView

    init<S: ButtonStyle>(_ style: S) {
        standardActivation = true
        render = { AnyView(style.makeBody(configuration: .init(label: $0.label, isPressed: $0.pressed))) }
    }

    init<S: PrimitiveButtonStyle>(_ style: S) {
        // Custom primitive styles own activation through configuration.trigger().
        standardActivation = S.self == PlainButtonStyle.self || S.self == BorderedProminentButtonStyle.self
        render = { AnyView(style.makeBody(configuration: $0)) }
    }
}

private enum StyleKey: EnvironmentKey {
    static var defaultValue: Style { Style(PlainButtonStyle()) }
}

private struct Styled<Content: View>: View {
    let content: Content
    let style: Style
    var body: Never { preconditionFailure("button style is scoped through the environment") }

    private func child(_ inputs: _ViewInputs) -> _ViewInputs {
        var env = inputs.environment
        env[StyleKey.self] = style
        return _ViewInputs(environment: env, depth: inputs.depth - 1)
    }
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        return Content._makeView(view: _GraphValue(view.value.content), inputs: view.value.child(inputs))
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return _ViewListOutputs([_ViewOutputs(.failure(.depthLimit))]) }
        return Content._makeViewList(view: _GraphValue(view.value.content),
                                     inputs: .init(view.value.child(inputs.view)))
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Content._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

extension View {
    public func buttonStyle<S: ButtonStyle>(_ style: S) -> some View {
        Styled(content: self, style: Style(style))
    }
    public func buttonStyle<S: PrimitiveButtonStyle>(_ style: S) -> some View {
        Styled(content: self, style: Style(style))
    }
}

private enum Collector: EnvironmentKey {
    static var defaultValue: ((ButtonControl) -> Void)? { nil }
}

extension EnvironmentValues {
    @_spi(Tirol) public mutating func onButton(_ collect: @escaping (ButtonControl) -> Void) {
        self[Collector.self] = collect
    }
}

// Each visit creates its own control. The host retains it for this snapshot.
public final class ButtonControl {
    private let inputs: _ViewInputs
    private let style: Style
    private let label: ButtonStyleConfiguration.Label
    private let action: () -> Void
    private var tracking = false
    public private(set) var isPressed = false

    fileprivate init(label: AnyView, action: @escaping () -> Void, inputs: _ViewInputs) {
        self.label = .init(content: label)
        self.action = action
        style = inputs.environment[StyleKey.self]
        var env = inputs.environment
        // Do not capture a host collecting its own controls.
        env[Collector.self] = nil
        self.inputs = _ViewInputs(environment: env, depth: inputs.depth - 1)
    }

    public func press() {
        guard !tracking else { return }
        tracking = true
        isPressed = true
    }
    public func move(inside: Bool) { isPressed = tracking && inside }
    public func cancel() { tracking = false; isPressed = false }
    public func release(inside: Bool) {
        let activate = tracking && inside && style.standardActivation
        cancel()
        if activate { action() }
    }
    public func snapshot() -> _ViewOutputs {
        let content = style.render(.init(label: label, pressed: isPressed, action: action))
        return AnyView._makeView(view: _GraphValue(content), inputs: inputs)
    }
}

public struct Button<Label: View>: View {
    private let action: () -> Void
    private let label: Label
    public init(action: @escaping () -> Void, label: () -> Label) {
        self.action = action
        self.label = label()
    }
    public var body: Never { preconditionFailure("Button dispatches through its style") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        let control = ButtonControl(label: AnyView(view.value.label), action: view.value.action, inputs: inputs)
        inputs.environment[Collector.self]?(control)
        return control.snapshot()
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

extension Button where Label == Text {
    public init(_ titleKey: LocalizedStringKey, action: @escaping () -> Void) {
        self.init(action: action) { Text(titleKey) }
    }
    @_disfavoredOverload
    public init<S: StringProtocol>(_ title: S, action: @escaping () -> Void) {
        self.init(action: action) { Text(title) }
    }
}
