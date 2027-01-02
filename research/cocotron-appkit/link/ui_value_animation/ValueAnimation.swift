// SPDX-License-Identifier: Apache-2.0
// One session per stable traversal. Each pass starts at slot zero.
private struct Previous<Value> {
    let value: Value
}

private final class Pass {
    let previous: [Any]
    var next: [Any] = []
    init(_ previous: [Any]) { self.previous = previous }

    func changed<Value: Equatable>(_ value: Value) -> Bool {
        let index = next.count
        next.append(Previous(value: value))
        guard index < previous.count, let old = previous[index] as? Previous<Value> else {
            return false
        }
        return old.value != value
    }
}

private enum PassKey: EnvironmentKey {
    static var defaultValue: Pass? { nil }
}

@_spi(Tirol) public final class ValueAnimationSession {
    private var history: [Any] = []
    public init() {}

    public func update<Result>(in environment: EnvironmentValues,
                               _ render: (EnvironmentValues) -> Result) -> Result {
        var snapshot = environment
        let pass = Pass(history)
        snapshot[PassKey.self] = pass
        let result = render(snapshot)
        history = pass.next
        return result
    }
}

@frozen public struct _AnimationModifier<Value: Equatable>: ViewModifier {
    public let animation: Animation?
    public let value: Value
    public init(animation: Animation?, value: Value) {
        self.animation = animation
        self.value = value
    }
    public func body(content: Content) -> Never {
        preconditionFailure("animation dispatches through transaction witnesses")
    }

    private func evaluate<Result>(_ inputs: _ViewInputs, _ render: () -> Result) -> Result {
        var transaction = Transaction.current
        guard inputs.environment[PassKey.self]?.changed(value) == true,
              !transaction.disablesAnimations else { return render() }
        transaction.animation = animation
        return withTransaction(transaction, render)
    }

    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        modifier.value.evaluate(inputs) { body(inputs) }
    }

    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        modifier.value.evaluate(inputs.view) { body(inputs) }
    }

    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? {
        body(inputs)
    }
}

extension View {
    public func animation<V: Equatable>(_ animation: Animation?, value: V) -> some View {
        modifier(_AnimationModifier(animation: animation, value: value))
    }
}
