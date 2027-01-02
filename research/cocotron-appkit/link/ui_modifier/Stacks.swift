// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

public protocol StackView: View where Body == Never {
    associatedtype Content: View
    var content: Content { get }
    var layout: Geometry { get }
}

extension StackView {
    public var body: Never { preconditionFailure("stack dispatches its children") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return _ViewOutputs(.failure(.depthLimit)) }
        let list = Content._makeViewList(view: _GraphValue(view.value.content), inputs: _ViewListInputs(inputs.child))
        return _ViewOutputs(.layout(view.value.layout, list.items.map(\.node)))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

@frozen public struct _HStackLayout {
    let alignment: VerticalAlignment
    let spacing: CGFloat?
    var rule: Geometry { .stack(.horizontal, Alignment(horizontal: .center, vertical: alignment), spacing?.native ?? 8) }
}

@frozen public struct HStack<Content: View>: StackView {
    let settings: _HStackLayout
    public let content: Content
    public var layout: Geometry { settings.rule }
    public init(alignment: VerticalAlignment = .center, spacing: CGFloat? = nil, content: () -> Content) {
        settings = _HStackLayout(alignment: alignment, spacing: spacing)
        self.content = content()
    }
}

@frozen public struct _VStackLayout {
    let alignment: HorizontalAlignment
    let spacing: CGFloat?
    var rule: Geometry { .stack(.vertical, Alignment(horizontal: alignment, vertical: .center), spacing?.native ?? 8) }
}

@frozen public struct VStack<Content: View>: StackView {
    let settings: _VStackLayout
    public let content: Content
    public var layout: Geometry { settings.rule }
    public init(alignment: HorizontalAlignment = .center, spacing: CGFloat? = nil, content: () -> Content) {
        settings = _VStackLayout(alignment: alignment, spacing: spacing)
        self.content = content()
    }
}

@frozen public struct _ZStackLayout {
    let alignment: Alignment

    var rule: Geometry { .stack(.overlay, alignment, 0) }
}

@frozen public struct ZStack<Content: View>: StackView {
    let settings: _ZStackLayout
    public let content: Content
    public var layout: Geometry { settings.rule }
    public init(alignment: Alignment = .center, content: () -> Content) {
        settings = _ZStackLayout(alignment: alignment)
        self.content = content()
    }
}
