// SPDX-License-Identifier: Apache-2.0
import Combine

private func equal<T: Equatable>(_ lhs: T, _ rhs: Any) -> Bool {
    guard let other = rhs as? T else { return false }
    return lhs == other
}

// The sink holds a weak reference so cancellation does not depend on the
// publisher completing. Replacing a handler must not replay a current value.
final class Listener<P: Publisher> where P.Failure == Never {
    private let publisher: P
    var action: (P.Output) -> Void
    private var token: AnyCancellable?

    init(_ publisher: P, _ action: @escaping (P.Output) -> Void) {
        self.publisher = publisher
        self.action = action
        token = publisher.sink { [weak self] value in self?.action(value) }
    }
    func matches(_ next: P) -> Bool {
        if P.self is AnyObject.Type { return publisher as AnyObject === next as AnyObject }
        if let value = publisher as? any Equatable { return equal(value, next) }
        return false
    }
    func cancel() { token?.cancel(); token = nil }
}

struct Mounted {
    var state: Any = ()
    var disappear: (() -> Void)?
}

private struct Slot: Hashable {
    let path: [AnyHashable]
    let kind: ObjectIdentifier
    let index: Int
}

private final class Frame {
    var collecting = true
    var order: [Slot] = []
    var updates: [Slot: (Mounted?) -> Mounted] = [:]
    var counts: [[AnyHashable]: Int] = [:]
}

private enum FrameKey: EnvironmentKey {
    static var defaultValue: Frame? { nil }
}
private enum PathKey: EnvironmentKey {
    static var defaultValue: [AnyHashable] { [] }
}

extension _ViewInputs {
    func lifecycleScope(_ id: AnyHashable) -> Self {
        guard environment[FrameKey.self] != nil else { return self }
        var env = environment
        env[PathKey.self].append(id)
        return .init(environment: env, depth: depth)
    }
    func lifecycle(_ kind: Any.Type, update: @escaping (Mounted?) -> Mounted) {
        guard let frame = environment[FrameKey.self], frame.collecting else { return }
        let path = environment[PathKey.self]
        let key = Slot(path: path, kind: ObjectIdentifier(kind), index: frame.counts[path, default: 0])
        frame.counts[path, default: 0] += 1
        frame.order.append(key)
        frame.updates[key] = update
    }
}

// One session per host, advanced on its serialized UI execution context.
// Defer actions until traversal finishes. A callback can enqueue a redraw
// or unmount without mutating the frame currently being committed.
@_spi(Tirol) public final class LifecycleSession {
    private var mounted: [Slot: Mounted] = [:]
    private var order: [Slot] = []
    private var queue: [Frame] = []
    private var committing = false

    public init() {}
    deinit { remove(order) }

    private func remove(_ keys: [Slot]) {
        // Release subscriptions before disappearance callbacks can publish.
        let callbacks = keys.compactMap { mounted.removeValue(forKey: $0)?.disappear }
        for callback in callbacks { callback() }
    }

    private func commit(_ next: Frame) {
        queue.append(next)
        guard !committing else { return }
        committing = true
        defer { committing = false }
        while !queue.isEmpty {
            let frame = queue.removeFirst()
            remove(order.filter { frame.updates[$0] == nil })
            order = frame.order
            for key in order {
                if let update = frame.updates.removeValue(forKey: key) {
                    mounted[key] = update(mounted[key])
                }
            }
        }
    }

    func render<V: View, R>(_ type: V.Type, in environment: EnvironmentValues,
                            _ body: (EnvironmentValues) -> R?) -> R? {
        var env = environment
        let frame = Frame()
        env[FrameKey.self] = frame
        env[PathKey.self] = [AnyHashable(ObjectIdentifier(type))]
        let output = body(env)
        frame.collecting = false
        guard let result = output else {
            frame.updates.removeAll()
            return nil
        }
        commit(frame)
        return result
    }

    public func redraw<V: View>(_ view: V, in environment: EnvironmentValues = .init()) -> _ViewOutputs {
        render(V.self, in: environment) {
            V._makeView(view: .init(view), inputs: .init(environment: $0))
        }!
    }
    public func list<V: View>(_ view: V, in environment: EnvironmentValues = .init()) -> _ViewListOutputs {
        render(V.self, in: environment) {
            V._makeViewList(view: .init(view), inputs: .init(.init(environment: $0)))
        }!
    }
    public func unmount() { commit(Frame()) }
}
