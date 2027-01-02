// SPDX-License-Identifier: Apache-2.0
// Compositing effects. Each modifier turns its subtree into one offscreen
// leaf; the painter applies the effect to that layer and composites it.
import CoreGraphics
#if os(macOS)
import HostingKit
import ColorKit
#else
import struct Foundation.CGSize
#endif

// Ghostty inlines the public constructors, so each stored layout is frozen in
// the order its initializer takes the fields.

@frozen public struct _CompositingGroupEffect: GeometryModifier, Equatable {
    @inlinable public init() {}
    public func geometry() -> Geometry { .effect(.group) }
}

@frozen public struct _BlendModeEffect: GeometryModifier, Equatable {
    public var blendMode: BlendMode
    @inlinable public init(blendMode: BlendMode) { self.blendMode = blendMode }
    public func geometry() -> Geometry { .effect(.blend(blendMode)) }
}

@frozen public struct _BlurEffect: GeometryModifier, Equatable {
    public var radius: CGFloat
    public var isOpaque: Bool
    @inlinable public init(radius: CGFloat, opaque: Bool) {
        self.radius = radius
        self.isOpaque = opaque
    }
    public func geometry() -> Geometry { .effect(.blur(radius.native, opaque: isOpaque)) }
}

@frozen public struct _RotationEffect: GeometryModifier, Equatable {
    public var angle: Angle
    public var anchor: UnitPoint
    @inlinable public init(angle: Angle, anchor: UnitPoint = .center) {
        self.angle = angle
        self.anchor = anchor
    }
    public func geometry() -> Geometry { .effect(.rotation(angle.radians, anchor.x.native, anchor.y.native)) }
}

@frozen public struct _ShadowEffect: ViewModifier, Equatable {
    public var color: Color
    public var radius: CGFloat
    public var offset: CGSize
    @inlinable public init(color: Color, radius: CGFloat, offset: CGSize) {
        self.color = color
        self.radius = radius
        self.offset = offset
    }
    // The Darwin CGSize comes from a C header without Equatable, so compare fields.
    public static func == (a: Self, b: Self) -> Bool {
        a.color == b.color && a.radius == b.radius &&
            a.offset.width == b.offset.width && a.offset.height == b.offset.height
    }
    public func body(content: Content) -> Never { preconditionFailure("primitive effect") }
    // The color resolves in the content's color scheme, as a fill does.
    private var geometry: (ColorScheme) -> Geometry {
        { scheme in .effect(.shadow(color, scheme, radius.native, offset.width.native, offset.height.native)) }
    }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        _ViewOutputs(.layout(modifier.value.geometry(inputs.environment.colorScheme), [body(inputs).node]))
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        let rule = modifier.value.geometry(inputs.view.environment.colorScheme)
        return _ViewListOutputs(body(inputs).items.map { _ViewOutputs(.layout(rule, [$0.node])) })
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

@frozen public struct _MaskEffect<Mask: View>: ViewModifier {
    public var mask: Mask
    @inlinable public init(mask: Mask) { self.mask = mask }
    public func body(content: Content) -> Never { preconditionFailure("primitive effect") }
    // The mask is built in the content's environment and contributes only
    // its alpha: no leaves, targets, preferences or accessibility of its own.
    private static func masked(_ content: _ViewOutputs.Node, _ mask: Mask, _ inputs: _ViewInputs) -> _ViewOutputs {
        let shape = Mask._makeView(view: _GraphValue(mask), inputs: inputs).node
        return _ViewOutputs(.layout(.effect(.mask), [content, shape]))
    }
    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        masked(body(inputs).node, modifier.value.mask, inputs)
    }
    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        _ViewListOutputs(body(inputs).items.map { masked($0.node, modifier.value.mask, inputs.view) })
    }
    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

extension View {
    @_alwaysEmitIntoClient public func compositingGroup() -> ModifiedContent<Self, _CompositingGroupEffect> {
        modifier(_CompositingGroupEffect())
    }
    @_alwaysEmitIntoClient public func blendMode(_ blendMode: BlendMode) -> ModifiedContent<Self, _BlendModeEffect> {
        modifier(_BlendModeEffect(blendMode: blendMode))
    }
    @_alwaysEmitIntoClient public func blur(radius: CGFloat, opaque: Bool = false) -> ModifiedContent<Self, _BlurEffect> {
        modifier(_BlurEffect(radius: radius, opaque: opaque))
    }
    @_alwaysEmitIntoClient public func rotationEffect(_ angle: Angle, anchor: UnitPoint = .center)
        -> ModifiedContent<Self, _RotationEffect> {
        modifier(_RotationEffect(angle: angle, anchor: anchor))
    }
    @_alwaysEmitIntoClient public func shadow(color: Color = Color(.sRGBLinear, white: 0, opacity: 0.33), radius: CGFloat,
                                              x: CGFloat = 0, y: CGFloat = 0) -> ModifiedContent<Self, _ShadowEffect> {
        #if os(macOS)
        modifier(_ShadowEffect(color: color, radius: radius, offset: CGSize(width: x, height: y)))
        #else
        modifier(_ShadowEffect(color: color, radius: radius, offset: CGSize(width: x.native, height: y.native)))
        #endif
    }
    @_alwaysEmitIntoClient public func mask<Mask: View>(_ mask: Mask) -> ModifiedContent<Self, _MaskEffect<Mask>> {
        modifier(_MaskEffect(mask: mask))
    }
    // The mask fills the content's extent and places its own content by alignment.
    @_alwaysEmitIntoClient public func mask<Mask: View>(alignment: Alignment = .center, _ mask: () -> Mask)
        -> ModifiedContent<Self, _MaskEffect<ModifiedContent<Mask, _FlexFrameLayout>>> {
        modifier(_MaskEffect(mask: mask().modifier(_FlexFrameLayout(
            minWidth: nil, idealWidth: nil, maxWidth: .infinity,
            minHeight: nil, idealHeight: nil, maxHeight: .infinity, alignment: alignment))))
    }
}
