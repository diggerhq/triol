// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

// Stack items: flexible space, separators, data-driven children, identity and
// paint order. Stacks interpret the nodes built here (see layout.patch).

@frozen public struct Spacer: View {
    public var minLength: CGFloat?
    @inlinable public init(minLength: CGFloat? = nil) { self.minLength = minLength }
    public var body: Never { preconditionFailure("Spacer is a leaf") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        // The default minimum is the default stack spacing; layout rejects a
        // negative or non-finite minimum.
        .init(.layout(.spacer(view.value.minLength?.native ?? 8), []))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public struct Divider: View {
    public init() {}
    public var body: Never { preconditionFailure("Divider is a leaf") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        // The separator tint follows the color scheme: a tenth of the primary color.
        let line = Color.primary.opacity(0.1)
        guard let tint = line.resolved(in: inputs.environment.colorScheme) else {
            return .init(.failure(.unavailableRGB))
        }
        return .init(.layout(.divider, [.color(tint)]))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public struct ForEach<Data: RandomAccessCollection, ID: Hashable, Content> {
    public var data: Data
    public var content: (Data.Element) -> Content
    let identify: (Data.Element) -> ID

    init(data: Data, identify: @escaping (Data.Element) -> ID, content: @escaping (Data.Element) -> Content) {
        self.data = data
        self.identify = identify
        self.content = content
    }
}

extension ForEach where Content: View {
    public init(_ data: Data, id: KeyPath<Data.Element, ID>, content: @escaping (Data.Element) -> Content) {
        self.init(data: data, identify: { $0[keyPath: id] }, content: content)
    }
}

extension ForEach: View where Content: View {
    public var body: Never { preconditionFailure("ForEach dispatches its elements") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        .init(.group(_makeViewList(view: view, inputs: _ViewListInputs(inputs)).items.map(\.node)))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        // Each element's views carry its identifier, so ScrollViewProxy.scrollTo
        // reaches them, and contribute their own list items to the stack.
        let each = view.value
        return .init(each.data.flatMap { element -> [_ViewOutputs] in
            let id = AnyHashable(each.identify(element))
            let list = Content._makeViewList(view: .init(each.content(element)), inputs: _ViewListInputs(inputs.view.child))
            return list.items.map { .init(.layout(.target(id), [$0.node])) }
        })
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { nil }
}

@frozen public struct IDView<Content: View, ID: Hashable>: View {
    public var content: Content
    public var id: ID
    @inlinable public init(_ content: Content, id: ID) {
        self.content = content
        self.id = id
    }
    public var body: Never { preconditionFailure("IDView is a layout annotation") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let child = Content._makeView(view: .init(view.value.content), inputs: inputs.child)
        return .init(.layout(.target(AnyHashable(view.value.id)), [child.node]))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public protocol _ViewTraitKey {
    associatedtype Value
    static var defaultValue: Value { get }
}

@usableFromInline struct ZIndexTraitKey: _ViewTraitKey {
    @usableFromInline static var defaultValue: Double { 0 }
}

@frozen public struct _TraitWritingModifier<Trait: _ViewTraitKey>: GeometryModifier {
    public let value: Trait.Value
    @inlinable public init(value: Trait.Value) { self.value = value }
    public func geometry() -> Geometry {
        // zIndex is the trait stacks read; any other trait leaves layout as is.
        if Trait.self == ZIndexTraitKey.self, let z = value as? Double { return .zIndex(z) }
        return .trait
    }
}

extension View {
    @_alwaysEmitIntoClient public func _trait<K: _ViewTraitKey>(_ key: K.Type, _ value: K.Value) -> some View {
        modifier(_TraitWritingModifier<K>(value: value))
    }
    @_alwaysEmitIntoClient public func zIndex(_ value: Double) -> some View {
        _trait(ZIndexTraitKey.self, value)
    }
}
