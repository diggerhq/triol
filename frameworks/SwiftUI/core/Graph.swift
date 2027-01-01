import Observation

// Writes are serialized between updates. Each slot is observable separately.
@Observable final class Cell<Value: Equatable> {
    var value: Value
    init(_ value: Value) { self.value = value }
}

@propertyWrapper struct Binding<Value: Equatable> {
    fileprivate let cell: Cell<Value>
    var wrappedValue: Value {
        get { cell.value }
        nonmutating set { if cell.value != newValue { cell.value = newValue } }
    }
}

@propertyWrapper struct State<Value: Equatable> {
    let projectedValue: Binding<Value>
    init(wrappedValue: Value, _ context: Context, _ key: String) {
        projectedValue = Binding(cell: context.slot(key, initial: wrappedValue))
    }
    var wrappedValue: Value {
        get { projectedValue.wrappedValue }
        nonmutating set { projectedValue.wrappedValue = newValue }
    }
}

@propertyWrapper struct Environment<Value: Equatable> {
    private let cell: Cell<Value>
    init(_ cell: Cell<Value>) { self.cell = cell }
    var wrappedValue: Value { cell.value }
}

final class Context {
    private var slots: [String: Any] = [:]
    fileprivate func slot<T: Equatable>(_ key: String, initial: T) -> Cell<T> {
        if let existing = slots[key] {
            guard let typed = existing as? Cell<T> else { unsupported("state_type") }
            return typed
        }
        let cell = Cell(initial)
        slots[key] = cell
        return cell
    }
}

protocol View: Equatable {
    @ViewBuilder func body(_ context: Context) -> [Child]
}

@resultBuilder enum ViewBuilder {
    static func buildExpression(_ child: Child) -> [Child] { [child] }
    static func buildBlock(_ blocks: [Child]...) -> [Child] { blocks.flatMap { $0 } }
    static func buildArray(_ blocks: [[Child]]) -> [Child] { blocks.flatMap { $0 } }
    static func buildOptional(_ block: [Child]?) -> [Child] { block ?? [] }
    static func buildEither(first block: [Child]) -> [Child] { block }
    static func buildEither(second block: [Child]) -> [Child] { block }
}

// Equality describes the inputs to body. Replace leaf actions on every parent
// evaluation even when their displayed text did not change.
struct Child {
    let id: String
    let content: any View
    let stack: Stack
    let label: String?
    let action: (() -> Void)?
    fileprivate let matches: (any View) -> Bool

    init<V: View>(_ id: String, _ view: V, stack: Stack = .vertical(),
                  label: String? = nil, action: (() -> Void)? = nil) {
        self.id = id
        self.content = view
        self.stack = stack
        self.label = label
        self.action = action
        matches = { ($0 as? V) == view }
    }
}

struct Leaf: View {
    func body(_ context: Context) -> [Child] {}
}

func unsupported(_ reason: String) -> Never {
    // Host diagnostic only. The guest serial record must come from the kernel.
    fatalError("T0 UNSUPPORTED 1 swiftui_\(reason)")
}

final class Node {
    private var item: Child
    private let context = Context()
    private var children: [String: Node] = [:]
    private var order: [String] = []
    private var dirty = true
    private var generation = 0

    init(_ item: Child) { self.item = item }

    private func reconcile() {
        dirty = false
        generation += 1
        let current = generation
        let next = withObservationTracking {
            item.content.body(context)
        } onChange: { [weak self] in
            if self?.generation == current { self?.dirty = true }
        }
        var retained = [String: Node]()
        order = []
        for child in next {
            let key = child.id
            guard retained[key] == nil else { unsupported("duplicate_id") }
            if let old = children[key], type(of: old.item.content) == type(of: child.content) {
                if !child.matches(old.item.content) { old.dirty = true }
                old.item = child
                retained[key] = old
            } else {
                retained[key] = Node(child)
            }
            order.append(key)
        }
        children = retained
    }

    func update(path: [String] = [], trace: inout [[String]]) -> Picture {
        let here = path + [item.id]
        if dirty {
            trace.append(here)
            reconcile()
        }
        if let label = item.label {
            return Picture(label, path: here)
        }
        let pictures = order.map { children[$0]!.update(path: here, trace: &trace) }
        return item.stack.arrange(pictures)
    }

    func activate(_ path: ArraySlice<String>) -> Bool {
        guard path.first == item.id else { return false }
        let rest = path.dropFirst()
        if let key = rest.first { return children[key]?.activate(rest) ?? false }
        guard let action = item.action else { return false }
        action()
        return true
    }
}
