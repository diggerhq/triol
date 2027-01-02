// SPDX-License-Identifier: Apache-2.0
public import Combine

@frozen public struct _AppearanceActionModifier: ViewModifier {
    public var appear: (() -> Void)?
    public var disappear: (() -> Void)?
    @inlinable public init(appear: (() -> Void)?, disappear: (() -> Void)?) {
        self.appear = appear
        self.disappear = disappear
    }
    public func body(content: Content) -> Never { preconditionFailure("primitive appearance modifier") }

    private func record(_ inputs: _ViewInputs) {
        inputs.lifecycle(Self.self) { previous in
            if previous == nil { appear?() }
            return Mounted(disappear: disappear)
        }
    }

    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        let output = body(inputs)
        modifier.value.record(inputs)
        return output
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let output = body(inputs)
        modifier.value.record(inputs.view)
        return output
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

@frozen public struct _ValueActionModifier<Value: Equatable>: ViewModifier {
    public var value: Value
    public var action: (Value) -> Void
    @inlinable public init(value: Value, action: @escaping (Value) -> Void) {
        self.value = value
        self.action = action
    }
    public func body(content: Content) -> Never { preconditionFailure("primitive change modifier") }

    private func record(_ inputs: _ViewInputs) {
        inputs.lifecycle(Self.self) { previous in
            if let previous, let old = previous.state as? Value, old != value { action(value) }
            return Mounted(state: value)
        }
    }

    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        let output = body(inputs)
        modifier.value.record(inputs)
        return output
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let output = body(inputs)
        modifier.value.record(inputs.view)
        return output
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

@frozen public struct SubscriptionView<Publisher: Combine.Publisher, Content: View>: View
where Publisher.Failure == Never {
    public var content: Content
    public var publisher: Publisher
    public var action: (Publisher.Output) -> Void

    @inlinable public init(content: Content, publisher: Publisher, action: @escaping (Publisher.Output) -> Void) {
        self.content = content
        self.publisher = publisher
        self.action = action
    }
    public var body: Never { preconditionFailure("subscription dispatches to content") }

    private func record(_ inputs: _ViewInputs) {
        inputs.lifecycle(Self.self) { previous in
            if let live = previous?.state as? Listener<Publisher>, live.matches(publisher) {
                live.action = action
                return Mounted(state: live)
            }
            (previous?.state as? Listener<Publisher>)?.cancel()
            let live = Listener(publisher, action)
            return Mounted(state: live)
        }
    }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let output = Content._makeView(view: .init(view.value.content), inputs: inputs.child)
        view.value.record(inputs)
        return output
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        let output = Content._makeViewList(view: .init(view.value.content), inputs: .init(inputs.view.child))
        view.value.record(inputs.view)
        return output
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Content._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

extension View {
    @inlinable public func onAppear(perform action: (() -> Void)? = nil)
        -> ModifiedContent<Self, _AppearanceActionModifier> {
        .init(content: self, modifier: .init(appear: action, disappear: nil))
    }
    @inlinable public func onDisappear(perform action: (() -> Void)? = nil)
        -> ModifiedContent<Self, _AppearanceActionModifier> {
        .init(content: self, modifier: .init(appear: nil, disappear: action))
    }
    @inlinable public func onChange<V: Equatable>(of value: V, perform action: @escaping (V) -> Void)
        -> ModifiedContent<Self, _ValueActionModifier<V>> {
        .init(content: self, modifier: .init(value: value, action: action))
    }
    @inlinable public func onReceive<P: Publisher>(_ publisher: P, perform action: @escaping (P.Output) -> Void)
        -> SubscriptionView<P, Self> where P.Failure == Never {
        .init(content: self, publisher: publisher, action: action)
    }
}
