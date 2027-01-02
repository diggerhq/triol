// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import HostingKit
import ColorKit
#else
import struct Foundation.CGPoint
import struct Foundation.CGSize
#endif

// Ghostty inlines the public modifier constructors, so each stored layout
// below is frozen in the order its initializer takes the fields.

@frozen public enum ContentMode: Hashable, CaseIterable, Sendable {
    case fit, fill
}

@frozen public struct _OverlayModifier<Overlay: View>: ViewModifier {
    public var overlay: Overlay
    public var alignment: Alignment
    @inlinable public init(overlay: Overlay, alignment: Alignment = .center) {
        self.overlay = overlay
        self.alignment = alignment
    }
    public func body(content: Content) -> Never { preconditionFailure("primitive decoration") }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        decorate(body(inputs).node, modifier.value.overlay, modifier.value.alignment, behind: false, inputs)
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let m = modifier.value
        return _ViewListOutputs(body(inputs).items.map { decorate($0.node, m.overlay, m.alignment, behind: false, inputs.view) })
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

@frozen public struct _BackgroundModifier<Background: View>: ViewModifier {
    public var background: Background
    public var alignment: Alignment
    @inlinable public init(background: Background, alignment: Alignment = .center) {
        self.background = background
        self.alignment = alignment
    }
    public func body(content: Content) -> Never { preconditionFailure("primitive decoration") }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        decorate(body(inputs).node, modifier.value.background, modifier.value.alignment, behind: true, inputs)
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let m = modifier.value
        return _ViewListOutputs(body(inputs).items.map { decorate($0.node, m.background, m.alignment, behind: true, inputs.view) })
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

// The decoration is built in the content's environment and is sized later
// from the content's measured extent, never from the outer proposal.
private func decorate<D: View>(_ content: _ViewOutputs.Node, _ decoration: D, _ alignment: Alignment,
                               behind: Bool, _ inputs: _ViewInputs) -> _ViewOutputs {
    let extra = D._makeView(view: _GraphValue(decoration), inputs: inputs).node
    return _ViewOutputs(.layout(.decoration(alignment, behind: behind), [content, extra]))
}

@frozen public struct _OpacityEffect: GeometryModifier, Equatable {
    public var opacity: Double
    @inlinable public init(opacity: Double) { self.opacity = opacity }
    public func geometry() -> Geometry { .opacity(opacity) }
}

@frozen public struct _HiddenModifier: GeometryModifier {
    @inlinable public init() {}
    public func geometry() -> Geometry { .hidden }
}

@frozen public struct _AllowsHitTestingModifier: GeometryModifier, Equatable {
    public var allowsHitTesting: Bool
    @inlinable public init(allowsHitTesting: Bool) { self.allowsHitTesting = allowsHitTesting }
    public func geometry() -> Geometry { .hitTesting(allowsHitTesting) }
}

@frozen public struct _PositionLayout: GeometryModifier {
    public var position: CGPoint
    @inlinable public init(position: CGPoint) { self.position = position }
    public func geometry() -> Geometry { .position(position.x.native, position.y.native) }
}

@frozen public struct _FixedSizeLayout: GeometryModifier {
    @usableFromInline var horizontal: Bool
    @usableFromInline var vertical: Bool
    @inlinable public init(horizontal: Bool = true, vertical: Bool = true) {
        self.horizontal = horizontal
        self.vertical = vertical
    }
    public func geometry() -> Geometry { .fixedSize(horizontal, vertical) }
}

@frozen public struct _AspectRatioLayout: GeometryModifier {
    public var aspectRatio: CGFloat?
    public var contentMode: ContentMode
    @inlinable public init(aspectRatio: CGFloat?, contentMode: ContentMode) {
        self.aspectRatio = aspectRatio
        self.contentMode = contentMode
    }
    public func geometry() -> Geometry { .aspectRatio(aspectRatio?.native, contentMode) }
}

extension View {
    @_alwaysEmitIntoClient public func overlay<V: View>(_ overlay: V, alignment: Alignment = .center)
        -> ModifiedContent<Self, _OverlayModifier<V>> {
        modifier(_OverlayModifier(overlay: overlay, alignment: alignment))
    }
    @_alwaysEmitIntoClient public func background<V: View>(_ background: V, alignment: Alignment = .center)
        -> ModifiedContent<Self, _BackgroundModifier<V>> {
        modifier(_BackgroundModifier(background: background, alignment: alignment))
    }
    @_alwaysEmitIntoClient public func opacity(_ opacity: Double) -> ModifiedContent<Self, _OpacityEffect> {
        modifier(_OpacityEffect(opacity: opacity))
    }
    @_alwaysEmitIntoClient public func hidden() -> ModifiedContent<Self, _HiddenModifier> {
        modifier(_HiddenModifier())
    }
    @_alwaysEmitIntoClient public func allowsHitTesting(_ enabled: Bool) -> ModifiedContent<Self, _AllowsHitTestingModifier> {
        modifier(_AllowsHitTestingModifier(allowsHitTesting: enabled))
    }
    // Ghostty calls this entry point, so it stays out of line.
    public func position(_ position: CGPoint) -> some View {
        modifier(_PositionLayout(position: position))
    }
    @_alwaysEmitIntoClient public func position(x: CGFloat = 0, y: CGFloat = 0) -> ModifiedContent<Self, _PositionLayout> {
        #if os(macOS)
        return modifier(_PositionLayout(position: CGPoint(x: x, y: y)))
        #else
        return modifier(_PositionLayout(position: CGPoint(x: x.native, y: y.native)))
        #endif
    }
    @_alwaysEmitIntoClient public func fixedSize(horizontal: Bool, vertical: Bool) -> ModifiedContent<Self, _FixedSizeLayout> {
        modifier(_FixedSizeLayout(horizontal: horizontal, vertical: vertical))
    }
    @_alwaysEmitIntoClient public func fixedSize() -> ModifiedContent<Self, _FixedSizeLayout> {
        modifier(_FixedSizeLayout(horizontal: true, vertical: true))
    }
    @_alwaysEmitIntoClient public func aspectRatio(_ aspectRatio: CGFloat? = nil, contentMode: ContentMode)
        -> ModifiedContent<Self, _AspectRatioLayout> {
        modifier(_AspectRatioLayout(aspectRatio: aspectRatio, contentMode: contentMode))
    }
    @_alwaysEmitIntoClient public func aspectRatio(_ aspectRatio: CGSize, contentMode: ContentMode)
        -> ModifiedContent<Self, _AspectRatioLayout> {
        self.aspectRatio(CGFloat(aspectRatio.width.native / aspectRatio.height.native), contentMode: contentMode)
    }
}
