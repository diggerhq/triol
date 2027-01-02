// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

public protocol PaintSource {
    func color(x: Double, y: Double, width: Double, height: Double) -> Color?
}

fileprivate struct Ink: PaintSource {
    let sample: (Double, Double, Double, Double) -> Color?
    func color(x: Double, y: Double, width: Double, height: Double) -> Color? {
        sample(x, y, width, height)
    }
}

public protocol ShapeStyle {
    associatedtype Resolved: PaintSource
    func resolve(in environment: EnvironmentValues) -> Resolved
}

extension Color: ShapeStyle {
    public func resolve(in environment: EnvironmentValues) -> some PaintSource {
        Ink { _, _, _, _ in self }
    }
}

extension LinearGradient: ShapeStyle {
    public func resolve(in environment: EnvironmentValues) -> some PaintSource {
        let scheme = environment.colorScheme
        return Ink { x, y, w, h in
            guard let p = GradientSample(x: x, y: y, width: w, height: h, scheme: scheme),
                  let c = sample(p) else { return nil }
            return Color(red: c.red, green: c.green, blue: c.blue, opacity: c.opacity)
        }
    }
}

@frozen public struct AnyShapeStyle: ShapeStyle {
    @usableFromInline internal final class Box {
        fileprivate let resolve: (EnvironmentValues) -> Ink
        init<S: ShapeStyle>(_ style: S) {
            resolve = { env in
                let paint = style.resolve(in: env)
                return Ink(sample: paint.color)
            }
        }
    }
    private let box: Box
    public init<S: ShapeStyle>(_ style: S) { box = Box(style) }
    public func resolve(in environment: EnvironmentValues) -> some PaintSource {
        box.resolve(environment)
    }
}

private enum Foreground: EnvironmentKey {
    static var defaultValue: Ink? { nil }
}

private enum Background: EnvironmentKey {
    static var defaultValue: Ink? { nil }
}

@frozen public struct BackgroundStyle: ShapeStyle {
    public init() {}
    public func resolve(in environment: EnvironmentValues) -> some PaintSource {
        let base: Color = environment.colorScheme == .dark ? .black : .white
        return environment[Background.self] ?? Ink { _, _, _, _ in base }
    }
}

@frozen public struct HierarchicalShapeStyle: ShapeStyle {
    private let level: Int
    public static var primary: Self { Self(level: 0) }
    public static var secondary: Self { Self(level: 1) }
    public static var tertiary: Self { Self(level: 2) }

    public func resolve(in environment: EnvironmentValues) -> some PaintSource {
        let base = environment.foregroundColor ?? .primary
        let ink = environment[Foreground.self] ?? Ink { _, _, _, _ in base }
        let alpha = level == 0 ? 1.0 : level == 1 ? 0.6 : 0.3
        return Ink { x, y, w, h in ink.sample(x, y, w, h)?.opacity(alpha) }
    }
}

private struct StyledContent<C: View>: View {
    let content: C
    let foreground: Bool
    let style: AnyShapeStyle
    var body: Never { preconditionFailure("style scopes its child") }

    private func child(_ inputs: _ViewInputs) -> _ViewInputs {
        var env = inputs.environment
        // Resolve before installing so relative styles see their parent.
        let ink = Ink(sample: style.resolve(in: env).color)
        if foreground { env[Foreground.self] = ink } else { env[Background.self] = ink }
        return .init(environment: env, depth: inputs.depth - 1)
    }
    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        return C._makeView(view: .init(view.value.content), inputs: view.value.child(inputs))
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        return C._makeViewList(view: .init(view.value.content), inputs: .init(view.value.child(inputs.view)))
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return C._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

public struct _ForegroundStyleModifier<S: ShapeStyle>: ViewModifier {
    let style: S
    public func body(content: Content) -> some View {
        StyledContent(content: content, foreground: true, style: AnyShapeStyle(style))
    }
}

public struct _BackgroundStyleModifier<S: ShapeStyle>: ViewModifier {
    let style: S
    public func body(content: Content) -> some View {
        StyledContent(content: content, foreground: false, style: AnyShapeStyle(style))
    }
}

extension View {
    public func foregroundStyle<S: ShapeStyle>(_ style: S) -> ModifiedContent<Self, _ForegroundStyleModifier<S>> {
        modifier(.init(style: style))
    }
    public func backgroundStyle<S: ShapeStyle>(_ style: S) -> ModifiedContent<Self, _BackgroundStyleModifier<S>> {
        modifier(.init(style: style))
    }
}

public protocol ShapeMask {
    func contains(x: Double, y: Double, width: Double, height: Double) -> Bool
}

public protocol Shape: View {
    associatedtype Mask: ShapeMask
    var mask: Mask { get }
}

extension Shape {
    public func fill<S: ShapeStyle>(_ style: S) -> _ShapeView<Self, S> {
        .init(shape: self, style: style)
    }
    public var body: _ShapeView<Self, HierarchicalShapeStyle> { fill(HierarchicalShapeStyle.primary) }
}

@frozen public struct RectangleCornerRadii {
    public var topLeft, topRight, bottomRight, bottomLeft: CGFloat
    public init(topLeft: CGFloat, topRight: CGFloat, bottomRight: CGFloat, bottomLeft: CGFloat) {
        self.topLeft = topLeft
        self.topRight = topRight
        self.bottomRight = bottomRight
        self.bottomLeft = bottomLeft
    }
}

private struct Outline: ShapeMask {
    enum Kind { case box, round(Double), uneven(RectangleCornerRadii), capsule, circle }
    let kind: Kind
    var inset: Double = 0

    func contains(x: Double, y: Double, width: Double, height: Double) -> Bool {
        var w = width - 2 * inset, h = height - 2 * inset
        var x = x - inset, y = y - inset
        guard w.isFinite, h.isFinite, w > 0, h > 0 else { return false }
        let half = min(w, h) / 2
        if case .circle = kind {
            x -= w / 2 - half
            y -= h / 2 - half
            w = 2 * half
            h = w
        }
        guard x >= 0, y >= 0, x < w, y < h else { return false }
        let r: Double
        switch kind {
        case .box: return true
        case .capsule, .circle: r = half
        case .round(let radius): r = radius - inset
        case .uneven(let corners):
            let left = x < w / 2
            let top = left ? corners.topLeft : corners.topRight
            let bottom = left ? corners.bottomLeft : corners.bottomRight
            r = (y < h / 2 ? top : bottom).native - inset
        }
        guard r.isFinite else { return false }
        let radius = min(half, max(0, r))
        if radius == 0 { return true }
        let dx = max(0, radius - min(x, w - x)) / radius
        let dy = max(0, radius - min(y, h - y)) / radius
        return dx * dx + dy * dy <= 1
    }
}

public struct Rectangle: Shape {
    public init() {}
    public var mask: some ShapeMask { Outline(kind: .box) }
    public struct _Inset: Shape {
        let amount: Double
        public var mask: some ShapeMask { Outline(kind: .box, inset: amount) }
    }
    public func inset(by amount: CGFloat) -> _Inset { .init(amount: amount.native) }
}

public struct RoundedRectangle: Shape {
    let radius: CGFloat
    public init(cornerRadius: CGFloat) { radius = cornerRadius }
    public var mask: some ShapeMask { Outline(kind: .round(radius.native)) }
    public struct _Inset: Shape {
        let base: RoundedRectangle
        let amount: Double
        public var mask: some ShapeMask { Outline(kind: .round(base.radius.native), inset: amount) }
    }
    public func inset(by amount: CGFloat) -> _Inset { .init(base: self, amount: amount.native) }
}

public struct UnevenRoundedRectangle: Shape {
    let radii: RectangleCornerRadii
    public init(cornerRadii: RectangleCornerRadii) { radii = cornerRadii }
    public var mask: some ShapeMask { Outline(kind: .uneven(radii)) }
}

public struct Circle: Shape {
    public init() {}
    public var mask: some ShapeMask { Outline(kind: .circle) }
}

public struct Capsule: Shape {
    public init() {}
    public var mask: some ShapeMask { Outline(kind: .capsule) }
    public struct _Inset: Shape {
        let amount: Double
        public var mask: some ShapeMask { Outline(kind: .capsule, inset: amount) }
    }
    public func inset(by amount: CGFloat) -> _Inset { .init(amount: amount.native) }
}

public struct ShapePaint {
    fileprivate let mask: any ShapeMask
    fileprivate let ink: any PaintSource
    fileprivate let scheme: ColorScheme

    @_spi(Tirol) public func sample(x: Double, y: Double, width: Double, height: Double) -> Color.Components? {
        guard mask.contains(x: x, y: y, width: width, height: height) else {
            return Color.clear.resolved(in: scheme)
        }
        return ink.color(x: x, y: y, width: width, height: height)?.resolved(in: scheme)
    }
}

public struct _ShapeView<S: Shape, Style: ShapeStyle>: View {
    let shape: S
    let style: Style
    public var body: Never { preconditionFailure("shape is a layout leaf") }
    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        let env = inputs.environment
        let paint = ShapePaint(mask: view.value.shape.mask, ink: view.value.style.resolve(in: env),
                               scheme: env.colorScheme)
        return .init(.layout(.shape(paint), []))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}
