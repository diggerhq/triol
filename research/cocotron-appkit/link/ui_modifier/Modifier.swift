// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

public protocol ViewModifier {
    static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                          body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs
    static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                              body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs
    static func _viewListCount(inputs: _ViewListCountInputs,
                               body: (_ViewListCountInputs) -> Int?) -> Int?
    associatedtype Body: View
    typealias Content = _ViewModifier_Content<Self>
    func body(content: Content) -> Body
}

public struct _ViewModifier_Content<M: ViewModifier>: View {
    fileprivate let single: (_ViewInputs) -> _ViewOutputs
    fileprivate let list: (_ViewListInputs) -> _ViewListOutputs
    public var body: Never { preconditionFailure("content dispatches to its source") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        view.value.single(inputs)
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        view.value.list(inputs)
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { nil }
}

extension ViewModifier {
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        let c = Content(single: body, list: { _ViewListOutputs([body($0.view)]) })
        return Body._makeView(view: _GraphValue(modifier.value.body(content: c)), inputs: inputs)
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let c = Content(single: { _ViewOutputs(.group(body(_ViewListInputs($0)).items.map(\.node))) }, list: body)
        return Body._makeViewList(view: _GraphValue(modifier.value.body(content: c)), inputs: inputs)
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { nil }
}

@frozen public struct ModifiedContent<Content, Modifier> {
    public let content: Content
    public let modifier: Modifier
    public init(content: Content, modifier: Modifier) {
        self.content = content
        self.modifier = modifier
    }
}

extension ModifiedContent: View where Content: View, Modifier: ViewModifier {
    public var body: Never { preconditionFailure("modified content dispatches via modifier") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        return Modifier._makeView(modifier: _GraphValue(view.value.modifier), inputs: inputs.child) {
            Content._makeView(view: _GraphValue(view.value.content), inputs: $0)
        }
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return _ViewListOutputs([_ViewOutputs(.failure(.depthLimit))]) }
        return Modifier._makeViewList(modifier: _GraphValue(view.value.modifier), inputs: _ViewListInputs(inputs.view.child)) {
            Content._makeViewList(view: _GraphValue(view.value.content), inputs: $0)
        }
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Modifier._viewListCount(inputs: .init(depth: inputs.depth - 1), body: Content._viewListCount)
    }
}

extension View {
    public func modifier<M: ViewModifier>(_ modifier: M) -> ModifiedContent<Self, M> {
        ModifiedContent(content: self, modifier: modifier)
    }
    public func frame(width: CGFloat? = nil, height: CGFloat? = nil, alignment: Alignment = .center) -> some View {
        modifier(_FrameLayout(width: width, height: height, alignment: alignment))
    }
    public func offset(x: CGFloat = 0, y: CGFloat = 0) -> some View {
        modifier(_OffsetEffect(x: x, y: y))
    }
    public func padding(_ edges: Edge.Set = .all, _ length: CGFloat? = nil) -> some View {
        modifier(_PaddingLayout(edges: edges, insets: length.map { EdgeInsets(_all: $0) }))
    }
    public func padding(_ length: CGFloat) -> some View { padding(.all, length) }
}

public protocol GeometryModifier: ViewModifier where Body == Never {
    func geometry() -> Geometry
}

extension GeometryModifier {
    public func body(content: Content) -> Never { preconditionFailure("geometry is primitive") }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        _ViewOutputs(.layout(modifier.value.geometry(), [body(inputs).node]))
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        _ViewListOutputs(body(inputs).items.map { _ViewOutputs(.layout(modifier.value.geometry(), [$0.node])) })
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

@frozen public struct EdgeInsets {
    public var top, leading, bottom, trailing: CGFloat
    public init(_all value: CGFloat) { top = value; leading = value; bottom = value; trailing = value }
}

@frozen public struct _FrameLayout: GeometryModifier {
    let width, height: CGFloat?
    let alignment: Alignment
    public init(width: CGFloat?, height: CGFloat?, alignment: Alignment) {
        self.width = width
        self.height = height
        self.alignment = alignment
    }
    public func geometry() -> Geometry { .frame(width?.native, height?.native, alignment) }
}

@frozen public struct _OffsetEffect: GeometryModifier {
    let x, y: CGFloat
    public func geometry() -> Geometry { .offset(x.native, y.native) }
}

@frozen public struct _PaddingLayout: GeometryModifier {
    let edges: Edge.Set
    let insets: EdgeInsets?
    public func geometry() -> Geometry { .padding(edges, insets ?? EdgeInsets(_all: 8)) }
}

@frozen public struct _FlexFrameLayout: GeometryModifier {
    let minWidth, idealWidth, maxWidth, minHeight, idealHeight, maxHeight: CGFloat?
    let alignment: Alignment
    public init(minWidth: CGFloat?, idealWidth: CGFloat?, maxWidth: CGFloat?,
                minHeight: CGFloat?, idealHeight: CGFloat?, maxHeight: CGFloat?, alignment: Alignment) {
        self.minWidth = minWidth
        self.idealWidth = idealWidth
        self.maxWidth = maxWidth
        self.minHeight = minHeight
        self.idealHeight = idealHeight
        self.maxHeight = maxHeight
        self.alignment = alignment
    }
    public func geometry() -> Geometry { .flex(self) }
}
