// SPDX-License-Identifier: Apache-2.0
// Local snapshots only. The layout of the system view graph is unknown.
public struct _GraphValue<Value> {
    public let value: Value
    public init(_ value: Value) { self.value = value }
}

public struct _ViewInputs {
    public let environment: EnvironmentValues
    fileprivate let depth: Int

    public init(environment: EnvironmentValues, depth: Int = 64) {
        self.environment = environment
        self.depth = depth
    }

    fileprivate var child: Self { Self(environment: environment, depth: depth - 1) }
}

public struct _ViewListInputs {
    public let view: _ViewInputs
    public init(_ view: _ViewInputs) { self.view = view }
}

public struct _ViewListCountInputs {
    fileprivate let depth: Int
    public init(depth: Int = 64) { self.depth = depth }
}

public struct _ViewOutputs {
    @_spi(Tirol) public enum Node {
        case text([Text.Run])
        case color(Color.Components)
        case group([Node])
        case failure(Failure)
    }
    @_spi(Tirol) public enum Failure { case depthLimit, invalidText, unavailableRGB }
    @_spi(Tirol) public let node: Node
    @_spi(Tirol) public init(_ node: Node) { self.node = node }
}

public struct _ViewListOutputs {
    public let items: [_ViewOutputs]
    public init(_ items: [_ViewOutputs]) { self.items = items }
}

public protocol View {
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int?
    associatedtype Body: View
    var body: Body { get }
}

extension View {
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        return Body._makeView(view: _GraphValue(view.value.body), inputs: inputs.child)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return _ViewListOutputs([_ViewOutputs(.failure(.depthLimit))]) }
        return Body._makeViewList(view: _GraphValue(view.value.body), inputs: _ViewListInputs(inputs.view.child))
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Body._viewListCount(inputs: _ViewListCountInputs(depth: inputs.depth - 1))
    }
}

extension Never: View {
    public var body: Never { switch self {} }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        switch view.value {}
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        switch view.value {}
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 0 }
}

extension Text: View {
    public var body: Never { preconditionFailure("Text is a leaf") }

    public static func _makeView(view: _GraphValue<Text>, inputs: _ViewInputs) -> _ViewOutputs {
        guard let runs = view.value.runs(in: inputs.environment) else {
            return _ViewOutputs(.failure(.invalidText))
        }
        return _ViewOutputs(.text(runs))
    }

    public static func _makeViewList(view: _GraphValue<Text>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

extension Color: View {
    public var body: Never { preconditionFailure("Color is a leaf") }

    public static func _makeView(view: _GraphValue<Color>, inputs: _ViewInputs) -> _ViewOutputs {
        guard let color = view.value.resolved(in: inputs.environment.colorScheme) else {
            return _ViewOutputs(.failure(.unavailableRGB))
        }
        return _ViewOutputs(.color(color))
    }

    public static func _makeViewList(view: _GraphValue<Color>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([_makeView(view: view, inputs: inputs.view)])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}
