// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import ColorKit
#else
internal import Glibc
#endif

// The three measured static getters remain in layout_values/Values.S.
@frozen public struct UnitPoint: Equatable {
    public var x, y: CGFloat
    public init(x: CGFloat, y: CGFloat) {
        self.x = x
        self.y = y
    }
}

@frozen public struct Angle: Equatable {
    public var radians: Double
    public init(radians: Double) { self.radians = radians }
    public init(degrees: Double) { radians = degrees / 180 * .pi }
}

@frozen public struct Gradient: Equatable {
    private let colors: [Color]
    public init(colors: [Color]) { self.colors = colors }

    // Even stops. Resolve semantic colors at sample time, then interpolate
    // premultiplied linear light so transparent stops contribute no fringe.
    @_spi(Tirol) public func sample(_ t: Double, in scheme: ColorScheme) -> Color.Components? {
        guard t.isFinite, !colors.isEmpty else { return nil }
        let position = min(1, max(t, 0)) * Double(colors.count - 1)
        let i = Int(position)
        let fraction = position - Double(i)
        guard let left = colors[i].resolved(in: scheme) else { return nil }
        if fraction == 0 { return left }
        guard let right = colors[i + 1].resolved(in: scheme) else { return nil }
        let a = left.opacity * (1 - fraction)
        let b = right.opacity * fraction
        let alpha = a + b
        if alpha == 0 { return Color.clear.resolved(in: scheme) }

        func linear(_ c: Double) -> Double {
            if abs(c) <= 0.04045 { return c / 12.92 }
            let value = pow((abs(c) + 0.055) / 1.055, 2.4)
            return c < 0 ? -value : value
        }
        func mix(_ x: Double, _ y: Double) -> Double {
            (linear(x) * a + linear(y) * b) / alpha
        }
        return Color(.sRGBLinear, red: mix(left.red, right.red),
                     green: mix(left.green, right.green), blue: mix(left.blue, right.blue),
                     opacity: alpha).resolved(in: scheme)
    }
}

@_spi(Tirol) public struct GradientSample {
    let x, y, width, height: Double
    let scheme: ColorScheme

    public init?(x: Double, y: Double, width: Double, height: Double, scheme: ColorScheme = .light) {
        guard x.isFinite, y.isFinite, width.isFinite, height.isFinite, width > 0, height > 0
        else { return nil }
        self.x = x
        self.y = y
        self.width = width
        self.height = height
        self.scheme = scheme
    }

    fileprivate func offset(from point: UnitPoint) -> (Double, Double) {
        (x - point.x.native * width, y - point.y.native * height)
    }
}

public struct LinearGradient {
    private let gradient: Gradient
    private let start, end: UnitPoint

    public init(gradient: Gradient, startPoint: UnitPoint, endPoint: UnitPoint) {
        self.gradient = gradient
        start = startPoint
        end = endPoint
    }

    @_spi(Tirol) public func sample(_ p: GradientSample) -> Color.Components? {
        let (x, y) = p.offset(from: start)
        let dx = (end.x.native - start.x.native) * p.width
        let dy = (end.y.native - start.y.native) * p.height
        let length = hypot(dx, dy)
        guard length.isFinite, x.isFinite, y.isFinite else { return nil }
        let t = length == 0 ? 1 : (x * (dx / length) + y * (dy / length)) / length
        return gradient.sample(t, in: p.scheme)
    }
}

public struct RadialGradient {
    private let gradient: Gradient
    private let center: UnitPoint
    private let start, end: CGFloat

    public init(gradient: Gradient, center: UnitPoint, startRadius: CGFloat, endRadius: CGFloat) {
        self.gradient = gradient
        self.center = center
        start = startRadius
        end = endRadius
    }

    @_spi(Tirol) public func sample(_ p: GradientSample) -> Color.Components? {
        let (x, y) = p.offset(from: center)
        let r = hypot(x, y)
        let a = start.native, b = end.native
        guard a.isFinite, b.isFinite, a >= 0, b >= 0, r.isFinite else { return nil }
        let t = a == b ? (r < a ? 0.0 : 1.0) : (r - a) / (b - a)
        return gradient.sample(t, in: p.scheme)
    }
}

public struct AngularGradient {
    private let gradient: Gradient
    private let center: UnitPoint
    private let startAngle, endAngle: Angle

    public init(gradient: Gradient, center: UnitPoint, angle: Angle = Angle(radians: 0)) {
        self.gradient = gradient
        self.center = center
        startAngle = angle
        endAngle = Angle(radians: angle.radians + 2 * .pi)
    }

    @_spi(Tirol) public func sample(_ p: GradientSample) -> Color.Components? {
        let (x, y) = p.offset(from: center)
        let span = endAngle.radians - startAngle.radians
        guard x.isFinite, y.isFinite, span.isFinite, span > 0 else { return nil }
        if x == 0 && y == 0 { return gradient.sample(0, in: p.scheme) }
        // Screen coordinates increase downward. Zero points right.
        let turn = (atan2(y, x) - startAngle.radians) / span
        return gradient.sample(turn - turn.rounded(.down), in: p.scheme)
    }
}
