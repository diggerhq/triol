// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import HostingKit
#else
import struct Foundation.CGPoint
import struct Foundation.CGSize
#endif

private func components(_ point: CGPoint) -> (Double, Double) {
    #if os(macOS)
    (point.x.native, point.y.native)
    #else
    (Double(point.x), Double(point.y))
    #endif
}

private func difference(_ p: CGPoint, _ q: CGPoint) -> (Double, Double) {
    let (x, y) = components(p), (u, v) = components(q)
    return (x - u, y - v)
}

public struct GestureSample {
    public let start, current: CGPoint
    public let origins: [CoordinateSpace: CGPoint]
    public let active, ended: Bool
}

public protocol GestureRecognizer<Value> {
    associatedtype Value
    func recognize(_ sample: GestureSample) -> Value?
}

public protocol Gesture {
    associatedtype Value
    associatedtype Recognizer: GestureRecognizer<Value>
    var recognizer: Recognizer { get }
    var handler: ((Value, Bool) -> Void)? { get }
}

extension Gesture {
    public func onEnded(_ action: @escaping (Value) -> Void) -> _EndedGesture<Self> {
        .init(base: self, action: action)
    }
}

extension Gesture where Value: Equatable {
    public func onChanged(_ action: @escaping (Value) -> Void) -> _ChangedGesture<Self> {
        .init(base: self, action: action)
    }
}

public struct _ChangedGesture<Base: Gesture>: Gesture where Base.Value: Equatable {
    fileprivate let base: Base
    fileprivate let action: (Base.Value) -> Void
    public typealias Value = Base.Value
    public var recognizer: Base.Recognizer { base.recognizer }
    public var handler: ((Value, Bool) -> Void)? {
        let previous = base.handler
        return { value, ended in
            previous?(value, ended)
            if !ended { action(value) }
        }
    }
}

public struct _EndedGesture<Base: Gesture>: Gesture {
    fileprivate let base: Base
    fileprivate let action: (Base.Value) -> Void
    public typealias Value = Base.Value
    public var recognizer: Base.Recognizer { base.recognizer }
    public var handler: ((Value, Bool) -> Void)? {
        let previous = base.handler
        return { value, ended in
            previous?(value, ended)
            if ended { action(value) }
        }
    }
}

public struct DragGesture: Gesture {
    public struct Value: Equatable {
        public let startLocation, location: CGPoint
        public var translation: CGSize {
            let (x, y) = difference(location, startLocation)
            #if os(macOS)
            return CGSize(width: CGFloat(x), height: CGFloat(y))
            #else
            return CGSize(width: x, height: y)
            #endif
        }
        public static func == (lhs: Self, rhs: Self) -> Bool {
            components(lhs.location) == components(rhs.location) &&
            components(lhs.startLocation) == components(rhs.startLocation)
        }
    }

    public let minimumDistance: CoreGraphics.CGFloat
    public let coordinateSpace: CoordinateSpace
    public init(minimumDistance: CoreGraphics.CGFloat = .init(10), coordinateSpace: CoordinateSpace = .local) {
        self.minimumDistance = minimumDistance
        self.coordinateSpace = coordinateSpace
    }

    public var recognizer: some GestureRecognizer<Value> {
        DistanceRecognizer(minimumDistance: minimumDistance, coordinateSpace: coordinateSpace)
    }
    public var handler: ((Value, Bool) -> Void)? { nil }
}

private struct DistanceRecognizer: GestureRecognizer {
    typealias Value = DragGesture.Value
    let minimumDistance: CoreGraphics.CGFloat
    let coordinateSpace: CoordinateSpace

    func recognize(_ sample: GestureSample) -> Value? {
        guard let origin = sample.origins[coordinateSpace] else { return nil }
        let (x, y) = difference(sample.current, sample.start)
        let limit = minimumDistance.native
        guard limit.isFinite, limit >= 0, x.isFinite, y.isFinite else { return nil }
        if !sample.active && limit > 0 && max(abs(x), abs(y)) < limit {
            let a = x / limit, b = y / limit
            guard a * a + b * b >= 1 else { return nil }
        }
        func convert(_ p: CGPoint) -> CGPoint? {
            let (x, y) = difference(p, origin)
            guard x.isFinite, y.isFinite else { return nil }
            #if os(macOS)
            return CGPoint(x: CGFloat(x), y: CGFloat(y))
            #else
            return CGPoint(x: x, y: y)
            #endif
        }
        guard let start = convert(sample.start), let current = convert(sample.current) else { return nil }
        return Value(startLocation: start, location: current)
    }
}

@frozen public struct GestureMask: OptionSet, Sendable {
    public let rawValue: UInt32
    public init(rawValue: UInt32) { self.rawValue = rawValue }
    public static let gesture = Self(rawValue: 1)
    public static let subviews = Self(rawValue: 2)
    public static let all: Self = [.gesture, .subviews]
    public static let none: Self = []
}

private typealias Candidate = (GestureSample, Int) -> (() -> Void)?

// One hit path per session. The caller supplies global points and the origin
// of each coordinate space. A winner owns the sequence until up or cancel.
@_spi(Tirol) public final class GestureSession {
    fileprivate var candidates: [Candidate] = []
    private var start, last: CGPoint?
    private var winner: Candidate?
    private let origins: [CoordinateSpace: CGPoint]

    public init<V: View>(_ view: V, local: CGPoint, named: [AnyHashable: CGPoint] = [:]) {
        var map: [CoordinateSpace: CGPoint] = [.global: CGPoint(), .local: local]
        for (key, value) in named { map[.named(key)] = value }
        origins = map
        var env = EnvironmentValues()
        env[SessionKey.self] = self
        _ = V._makeView(view: _GraphValue(view), inputs: .init(environment: env))
    }

    public func cancel() {
        start = nil
        last = nil
        winner = nil
    }
    public func down(_ point: CGPoint) {
        cancel()
        start = point
        send(point, ended: false, taps: 0)
    }
    public func move(_ point: CGPoint) { send(point, ended: false, taps: 0) }
    public func up(_ point: CGPoint, taps: Int = 0) { send(point, ended: true, taps: taps) }

    private func send(_ point: CGPoint, ended: Bool, taps: Int) {
        guard let start else { return }
        let (x, y) = components(point)
        guard x.isFinite && y.isFinite else { cancel(); return }
        if !ended, let last, components(last) == (x, y) { return }
        last = point
        let sample = GestureSample(start: start, current: point, origins: origins,
                                   active: winner != nil, ended: ended)
        for candidate in winner.map({ [$0] }) ?? candidates {
            if let action = candidate(sample, taps) {
                if ended { cancel() } else { winner = candidate }
                action()
                return
            }
        }
        if ended || winner != nil { cancel() }
    }
}

private enum SessionKey: EnvironmentKey {
    static var defaultValue: GestureSession? { nil }
}

private struct Attached<Content: View>: View {
    let content: Content
    let mask: GestureMask
    let high: Bool
    let candidate: Candidate
    var body: Never { preconditionFailure("gesture attachment uses graph dispatch") }

    private func visit<T>(_ inputs: _ViewInputs, _ child: (_ViewInputs) -> T) -> T {
        var env = inputs.environment
        let session = env[SessionKey.self]
        if !mask.contains(.subviews) { env[SessionKey.self] = nil }
        if high && mask.contains(.gesture) { session?.candidates.append(candidate) }
        let result = child(.init(environment: env, depth: inputs.depth - 1))
        if !high && mask.contains(.gesture) { session?.candidates.append(candidate) }
        return result
    }

    static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        return view.value.visit(inputs) { Content._makeView(view: .init(view.value.content), inputs: $0) }
    }
    static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        guard inputs.view.depth > 0 else { return .init([.init(.failure(.depthLimit))]) }
        return view.value.visit(inputs.view) {
            Content._makeViewList(view: .init(view.value.content), inputs: .init($0))
        }
    }
    static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard inputs.depth > 0 else { return nil }
        return Content._viewListCount(inputs: .init(depth: inputs.depth - 1))
    }
}

extension View {
    private func attach<G: Gesture>(_ gesture: G, _ mask: GestureMask, high: Bool) -> some View {
        let recognizer = gesture.recognizer, handler = gesture.handler
        return Attached(content: self, mask: mask, high: high) { sample, _ in
            guard let value = recognizer.recognize(sample) else { return nil }
            return { handler?(value, sample.ended) }
        }
    }
    public func gesture<G: Gesture>(_ gesture: G, including mask: GestureMask = .all) -> some View {
        attach(gesture, mask, high: false)
    }
    public func highPriorityGesture<G: Gesture>(_ gesture: G, including mask: GestureMask = .all) -> some View {
        attach(gesture, mask, high: true)
    }
    public func onTapGesture(count: Int = 1, perform action: @escaping () -> Void) -> some View {
        Attached(content: self, mask: .all, high: false) { sample, taps in
            sample.ended && taps == count && count > 0 ? action : nil
        }
    }
}
