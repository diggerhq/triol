// SPDX-License-Identifier: Apache-2.0

@frozen public struct FillStyle {
    public var isEOFilled: Bool
    public var isAntialiased: Bool
    public init(eoFill: Bool = false, antialiased: Bool = true) {
        isEOFilled = eoFill
        isAntialiased = antialiased
    }
}

public struct _ClipEffect<S: Shape>: GeometryModifier {
    let shape: S
    public func geometry() -> Geometry { .region(shape.mask, hit: false) }
}

public struct _ContentShapeModifier<S: Shape>: GeometryModifier {
    let shape: S
    public func geometry() -> Geometry { .region(shape.mask, hit: true) }
}

extension View {
    public func clipShape<S: Shape>(_ shape: S) -> ModifiedContent<Self, _ClipEffect<S>> {
        modifier(.init(shape: shape))
    }
    public func contentShape<S: Shape>(_ shape: S) -> ModifiedContent<Self, _ContentShapeModifier<S>> {
        modifier(.init(shape: shape))
    }
}

// Origins are leaf-relative, so later placement moves the whole group.
struct Region {
    let mask: any ShapeMask
    let dx, dy, width, height: Double
    func contains(_ x: Double, _ y: Double) -> Bool {
        mask.contains(x: x + dx, y: y + dy, width: width, height: height)
    }
}

@_spi(Tirol) extension Placement {
    public func visible(localX x: Double, localY y: Double) -> Bool {
        clips.allSatisfy { $0.contains(x, y) }
    }
    public func hitTest(x: Double, y: Double) -> Bool {
        let u = x - self.x, v = y - self.y
        if let hitRegion { return hitRegion.contains(u,v) }
        return u >= 0 && v >= 0 && u < width && v < height
    }
}

private enum Backdrop: EnvironmentKey {
    static var defaultValue: ((Double, Double) -> Color?)? { nil }
}

extension EnvironmentValues {
    @_spi(Tirol) public mutating func backdrop(_ sample: @escaping (Double, Double) -> Color?) {
        self[Backdrop.self] = sample
    }
}

// Local CPU policy for an explicitly supplied backdrop in shape coordinates.
public struct Material: ShapeStyle {
    private let regularWeight: Bool
    public static var regular: Self { Self(regularWeight: true) }
    public static var ultraThin: Self { Self(regularWeight: false) }
    public func resolve(in environment: EnvironmentValues) -> some PaintSource {
        Filter(source: environment[Backdrop.self], scheme: environment.colorScheme,
               radius: regularWeight ? 2 : 1, tint: regularWeight ? 0.34 : 0.12)
    }

    private struct Filter: PaintSource {
        let source: ((Double, Double) -> Color?)?
        let scheme: ColorScheme
        let radius: Int
        let tint: Double
        func color(x: Double, y: Double, width: Double, height: Double) -> Color? {
            guard let source, width > 0, height > 0 else { return nil }
            var red = 0.0, green = 0.0, blue = 0.0, alpha = 0.0
            for j in -radius...radius {
                for i in -radius...radius {
                    let u = min(width.nextDown, max(0, x + Double(i)))
                    let v = min(height.nextDown, max(0, y + Double(j)))
                    guard let c = source(u, v)?.resolved(in: scheme) else { return nil }
                    red += c.red * c.opacity
                    green += c.green * c.opacity
                    blue += c.blue * c.opacity
                    alpha += c.opacity
                }
            }
            let side = Double(radius * 2 + 1)
            let scale = (1 - tint) / (side * side)
            let a = alpha * scale + tint
            let bias = scheme == .dark ? 0 : tint
            return Color(red: (red*scale+bias)/a, green: (green*scale+bias)/a,
                         blue: (blue*scale+bias)/a, opacity: a)
        }
    }
}
