// SPDX-License-Identifier: Apache-2.0
@_spi(Reflection) import Swift

// Opening the existential here preserves each child's own witnesses.
private func single<V: View>(_ value: V, _ inputs: _ViewInputs) -> _ViewOutputs {
    V._makeView(view: _GraphValue(value), inputs: inputs)
}

private func list<V: View>(_ value: V, _ inputs: _ViewListInputs) -> _ViewListOutputs {
    V._makeViewList(view: _GraphValue(value), inputs: inputs)
}

@frozen public struct AnyView: View {
    @usableFromInline final class Box {
        let value: any View
        init(_ value: any View) { self.value = value }
    }
    private let box: Box
    public init<V: View>(_ view: V) { box = (view as? AnyView)?.box ?? Box(view) }
    public var body: Never { preconditionFailure("AnyView dispatches to its stored value") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        single(view.value.box.value, inputs)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        list(view.value.box.value, inputs)
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { nil }
}

@frozen public struct EmptyView: View {
    public init() {}
    public var body: Never { preconditionFailure("EmptyView has no children") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        _ViewOutputs(.group([]))
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs([])
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 0 }
}

@frozen public struct Group<Content> {
    private let content: Content
    public init(content: () -> Content) { self.content = content() }
}

extension Group: View where Content: View {
    public var body: Content { content }
}

@frozen public struct _ConditionalContent<TrueContent, FalseContent> {
    @frozen public enum Storage {
        case trueContent(TrueContent)
        case falseContent(FalseContent)
    }
    private let storage: Storage

    @_spi(Tirol) public init(_ condition: Bool, then yes: () -> TrueContent, else no: () -> FalseContent) {
        storage = condition ? .trueContent(yes()) : .falseContent(no())
    }
}

extension _ConditionalContent: View where TrueContent: View, FalseContent: View {
    public var body: Never { preconditionFailure("conditional dispatch uses the active branch") }

    private var active: any View {
        switch storage {
        case .trueContent(let yes): yes
        case .falseContent(let no): no
        }
    }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        single(view.value.active, inputs)
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        list(view.value.active, inputs)
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        guard let count = TrueContent._viewListCount(inputs: inputs),
              count == FalseContent._viewListCount(inputs: inputs) else { return nil }
        return count
    }
}

@frozen public struct TupleView<T>: View {
    public let value: T
    public init(_ value: T) { self.value = value }
    public var body: Never { preconditionFailure("TupleView visits its elements") }

    private var children: [any View] {
        let tuple = Mirror(reflecting: value)
        precondition(tuple.displayStyle == .tuple, "TupleView requires a tuple")
        return tuple.children.map {
            guard let child = $0.value as? any View else { preconditionFailure("expected a View child") }
            return child
        }
    }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        _ViewOutputs(.group(view.value.children.map { single($0, inputs).node }))
    }

    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        _ViewListOutputs(view.value.children.flatMap { list($0, inputs).items })
    }

    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? {
        // Count from field types without constructing the tuple or evaluating bodies.
        var total = 0
        let complete = _forEachField(of: T.self) { _, _, type, _ in
            guard let child = type as? any View.Type,
                  let n = child._viewListCount(inputs: inputs), n >= 0 else { return false }
            let (sum, overflow) = total.addingReportingOverflow(n)
            if overflow { return false }
            total = sum
            return true
        }
        return complete ? total : nil
    }
}
