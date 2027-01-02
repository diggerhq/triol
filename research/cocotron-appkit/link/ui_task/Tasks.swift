// SPDX-License-Identifier: Apache-2.0
private typealias Action = @Sendable @isolated(any) () async -> Void

// Ghostty initializes the stored fields directly. Keep the action first,
// followed by priority and, only on the keyed modifier, the Equatable ID.
public struct _TaskModifier: ViewModifier {
    fileprivate let action: Action
    fileprivate let priority: TaskPriority

    public func body(content: Content) -> some View { content }

    private func attach(_ inputs: _ViewInputs) {
        inputs.environment[TaskKey.self]?.append(Self.self, true, priority, action)
    }

    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        modifier.value.attach(inputs)
        return body(inputs)
    }

    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        modifier.value.attach(inputs.view)
        return body(inputs)
    }

    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

public struct _TaskValueModifier<Value: Equatable>: ViewModifier {
    fileprivate let action: Action
    fileprivate let priority: TaskPriority
    fileprivate let id: Value

    public func body(content: Content) -> some View { content }

    private func attach(_ inputs: _ViewInputs) {
        inputs.environment[TaskKey.self]?.append(Self.self, id, priority, action)
    }

    public static func _makeView(modifier: _GraphValue<Self>, inputs: _ViewInputs,
                                 body: @escaping (_ViewInputs) -> _ViewOutputs) -> _ViewOutputs {
        modifier.value.attach(inputs)
        return body(inputs)
    }

    public static func _makeViewList(modifier: _GraphValue<Self>, inputs: _ViewListInputs,
                                     body: @escaping (_ViewListInputs) -> _ViewListOutputs) -> _ViewListOutputs {
        modifier.value.attach(inputs.view)
        return body(inputs)
    }

    public static func _viewListCount(inputs: _ViewListCountInputs,
                                      body: (_ViewListCountInputs) -> Int?) -> Int? { body(inputs) }
}

extension View {
    public func task(priority: TaskPriority = .userInitiated,
                     _ action: @escaping @Sendable @isolated(any) () async -> Void)
        -> ModifiedContent<Self, _TaskModifier> {
        modifier(_TaskModifier(action: action, priority: priority))
    }

    public func task<ID: Equatable>(id: ID, priority: TaskPriority = .userInitiated,
                                   _ action: @escaping @Sendable @isolated(any) () async -> Void)
        -> ModifiedContent<Self, _TaskValueModifier<ID>> {
        modifier(_TaskValueModifier(action: action, priority: priority, id: id))
    }
}

private enum TaskKey: EnvironmentKey {
    static var defaultValue: Registrations? { nil }
}

private struct Slot {
    let type: ObjectIdentifier
    let id: Any
    let task: Task<Void, Never>
}

// Collect first so building a view outside a mounted session never starts work.
private final class Registrations {
    var entries: [(Slot?) -> Slot] = []

    func append<ID: Equatable>(_ modifier: Any.Type, _ id: ID, _ priority: TaskPriority,
                               _ action: @escaping Action) {
        let type = ObjectIdentifier(modifier)
        entries.append { previous in
            if let previous, previous.type == type, let old = previous.id as? ID, old == id {
                return previous
            }
            previous?.task.cancel()
            return Slot(type: type, id: id, task: Task(priority: priority, operation: action))
        }
    }
}

@_spi(Tirol) public final class ViewTaskSession {
    private var slots: [Slot] = []
    private var root: ObjectIdentifier?
    public init() {}

    // A host can retain handles across an update to await cooperative teardown.
    public var tasks: [Task<Void, Never>] { slots.map(\.task) }

    public func mount<V: View>(_ view: V, in environment: EnvironmentValues = .init()) -> _ViewOutputs {
        let registrations = Registrations()
        var env = environment
        env[TaskKey.self] = registrations
        let result = V._makeView(view: .init(view), inputs: .init(environment: env))
        if case .failure = result.node {
            unmount()
            return result
        }
        if root != ObjectIdentifier(V.self) { unmount() }
        root = ObjectIdentifier(V.self)
        for removed in slots.dropFirst(registrations.entries.count) { removed.task.cancel() }
        slots = registrations.entries.enumerated().map { index, update in
            update(slots.indices.contains(index) ? slots[index] : nil)
        }
        registrations.entries.removeAll()
        return result
    }

    public func unmount() {
        for slot in slots { slot.task.cancel() }
        slots.removeAll()
        root = nil
    }

    deinit { unmount() }
}
