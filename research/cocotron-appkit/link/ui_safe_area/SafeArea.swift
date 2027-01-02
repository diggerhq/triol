// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

@frozen public struct SafeAreaRegions: OptionSet, Sendable {
    public let rawValue: UInt
    public init(rawValue: UInt) { self.rawValue = rawValue }
    public static var container: Self { Self(rawValue: 1) }
    public static var keyboard: Self { Self(rawValue: 2) }
    public static var all: Self { [.container, .keyboard] }
}

// Insets are distances from the same outer bounds. Overlapping regions
// reserve the larger distance, so removing one can reveal the other.
private struct Bounds: EnvironmentKey {
    var container, keyboard: EdgeInsets
    static var defaultValue: Self { Self(container: .init(_all: 0), keyboard: .init(_all: 0)) }

    mutating func remove(_ regions: SafeAreaRegions, _ edges: Edge.Set) -> EdgeInsets {
        var expansion = EdgeInsets(_all: 0)
        for (edge, path) in [(Edge.Set.top, \EdgeInsets.top), (.leading, \.leading),
                             (.bottom, \.bottom), (.trailing, \.trailing)] where edges.contains(edge) {
            let old = max(container[keyPath: path], keyboard[keyPath: path])
            if regions.contains(.container) { container[keyPath: path] = 0 }
            if regions.contains(.keyboard) { keyboard[keyPath: path] = 0 }
            expansion[keyPath: path] = old - max(container[keyPath: path], keyboard[keyPath: path])
        }
        return expansion
    }
}

extension View {
    // The CPU host supplies the container and keyboard reservations once, at the root.
    @_spi(Tirol) public func safeAreaRoot(container: EdgeInsets, keyboard: EdgeInsets = .init(_all: 0),
                                          environment: EnvironmentValues = .init()) -> _ViewOutputs? {
        for i in [container, keyboard] {
            guard [i.top, i.leading, i.bottom, i.trailing].allSatisfy({ $0.isFinite && $0 >= 0 }) else {
                return nil
            }
        }
        var env = environment
        var bounds = Bounds(container: container, keyboard: keyboard)
        env[Bounds.self] = bounds
        let reserved = bounds.remove(.all, .all)
        let root = Self._makeView(view: .init(self), inputs: .init(environment: env))
        return _ViewOutputs(.layout(.padding(.all, reserved), [root.node]))
    }

    @inlinable public func ignoresSafeArea(_ regions: SafeAreaRegions = .all, edges: Edge.Set = .all)
        -> ModifiedContent<Self, _SafeAreaRegionsIgnoringLayout> {
        modifier(.init(regions: regions, edges: edges))
    }

    @inlinable public func environment<V>(_ path: WritableKeyPath<EnvironmentValues, V>, _ value: V)
        -> ModifiedContent<Self, _EnvironmentKeyWritingModifier<V>> {
        modifier(.init(keyPath: path, value: value))
    }
}

@frozen public struct _SafeAreaRegionsIgnoringLayout: ViewModifier {
    public var regions: SafeAreaRegions
    public var edges: Edge.Set
    @inlinable public init(regions: SafeAreaRegions, edges: Edge.Set) {
        self.regions = regions
        self.edges = edges
    }
    public func body(content: Content) -> Never { preconditionFailure("primitive layout") }

    private func scope(_ inputs: _ViewInputs) -> (_ViewInputs, (_ViewOutputs) -> _ViewOutputs) {
        var env = inputs.environment
        let delta = env[Bounds.self].remove(regions, edges)
        if delta.top == 0 && delta.leading == 0 && delta.bottom == 0 && delta.trailing == 0 {
            return (.init(environment: env, depth: inputs.depth), { $0 })
        }
        return (.init(environment: env, depth: inputs.depth), {
            _ViewOutputs(.layout(.safeAreaExpansion(delta), [$0.node]))
        })
    }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        let (child, expand) = modifier.value.scope(inputs)
        return expand(body(child))
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let (child, expand) = modifier.value.scope(inputs.view)
        return _ViewListOutputs(body(.init(child)).items.map(expand))
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

@frozen public struct _EnvironmentKeyWritingModifier<Value>: ViewModifier {
    public var keyPath: WritableKeyPath<EnvironmentValues, Value>
    public var value: Value
    @inlinable public init(keyPath: WritableKeyPath<EnvironmentValues, Value>, value: Value) {
        self.keyPath = keyPath
        self.value = value
    }
    public func body(content: Content) -> Never { preconditionFailure("primitive environment") }
    private func child(_ inputs: _ViewInputs) -> _ViewInputs {
        var env = inputs.environment
        env[keyPath: keyPath] = value
        return .init(environment: env, depth: inputs.depth)
    }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        body(modifier.value.child(inputs))
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        body(.init(modifier.value.child(inputs.view)))
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}
