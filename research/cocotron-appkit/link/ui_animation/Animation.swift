// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
internal import Glibc
#else
internal import AnimationMath
#endif

public struct Animation: Equatable, Sendable {
    private enum Curve: Equatable, Sendable {
        case linear(Double)
        case cubic(Double, Double, Double)
        case spring(Double, Double, Double)
    }

    private final class Storage: Sendable {
        let curve: Curve
        let reverses: Bool?

        init(_ curve: Curve, _ reverses: Bool?) {
            self.curve = curve
            self.reverses = reverses
        }
    }

    private let storage: Storage
    private var curve: Curve { storage.curve }
    private var reverses: Bool? { storage.reverses }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.curve == rhs.curve && lhs.reverses == rhs.reverses
    }

    private init(_ curve: Curve, reverses: Bool? = nil) {
        storage = Storage(curve, reverses)
    }

    public static func linear(duration: Double) -> Self { Self(.linear(duration)) }
    public static func easeOut(duration: Double) -> Self { Self(.cubic(duration, 0, 0.58)) }
    public static func easeInOut(duration: Double) -> Self { Self(.cubic(duration, 0.42, 0.58)) }
    public static func spring(response: Double = 0.55, dampingFraction: Double = 0.825,
                              blendDuration: Double = 0) -> Self {
        Self(.spring(response, dampingFraction, blendDuration))
    }

    public func repeatForever(autoreverses: Bool = true) -> Self {
        Self(curve, reverses: autoreverses)
    }

    // Sample one isolated transition. A spring has no fixed end, so the caller
    // supplies its cycle length when repeating. Blend applies only to retargeting.
    @_spi(Tirol) public func progress(at seconds: Double, springCycle: Double) -> Double {
        let duration: Double
        switch curve {
        case .linear(let d), .cubic(let d, _, _): duration = d
        case .spring: duration = springCycle
        }
        var t = max(0, seconds)
        if let reverses {
            precondition(duration > 0)
            t = t.truncatingRemainder(dividingBy: reverses ? 2 * duration : duration)
            if t > duration { t = 2 * duration - t }
        }
        switch curve {
        case .linear:
            return duration > 0 ? min(1, t / duration) : 1
        case .cubic(_, let x1, let x2):
            if t >= duration { return 1 }
            if t == 0 { return 0 }
            // Solve x(u) = elapsed fraction before evaluating y(u).
            var low = 0.0, high = 1.0
            for _ in 0..<48 {
                let u = (low + high) / 2
                let v = 1 - u
                let x = 3 * v * u * (v * x1 + u * x2) + u * u * u
                if x < t / duration { low = u } else { high = u }
            }
            return low * low * (3 - 2 * low)
        case .spring(let response, let z, _):
            guard response > 0 else { return 1 }
            // Unit step response with zero initial velocity.
            let x = 2 * Double.pi * t / response
            if z == 1 { return 1 - (1 + x) * exp(-x) }
            if z < 1 {
                let w = (1 - z * z).squareRoot()
                return 1 - exp(-z * x) * (cos(w * x) + z / w * sin(w * x))
            }
            let fast = z + (z * z - 1).squareRoot()
            let slow = 1 / fast
            return 1 - (fast * exp(-slow * x) - slow * exp(-fast * x)) / (fast - slow)
        }
    }
}

public struct Transaction: Sendable {
    private final class Storage: Sendable {
        let animation: Animation?
        let disabled: Bool

        init(_ animation: Animation?, _ disabled: Bool) {
            self.animation = animation
            self.disabled = disabled
        }
    }

    private var storage: Storage
    public var animation: Animation? {
        get { storage.animation }
        set { storage = Storage(newValue, storage.disabled) }
    }
    public var disablesAnimations: Bool {
        get { storage.disabled }
        set { storage = Storage(storage.animation, newValue) }
    }

    public init(animation: Animation? = nil) { storage = Storage(animation, false) }

    fileprivate static let scope = TaskLocal<Transaction>(wrappedValue: Transaction())
    @_spi(Tirol) public static var current: Transaction { scope.get() }
}

public func withTransaction<Result>(_ transaction: Transaction, _ body: () throws -> Result)
    rethrows -> Result {
    try Transaction.scope.withValue(transaction, operation: body)
}

public func withAnimation<Result>(_ animation: Animation? = .spring(), _ body: () throws -> Result)
    rethrows -> Result {
    var transaction = Transaction.current
    transaction.animation = animation
    return try withTransaction(transaction, body)
}
