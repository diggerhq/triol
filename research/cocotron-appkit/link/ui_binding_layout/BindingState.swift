// SPDX-License-Identifier: Apache-2.0
// Alternative to binding_state/BindingState.swift for the direct value build.
@usableFromInline final class BindingLocation<Value> {
    let read: () -> Value
    let write: (Value) -> Void

    init(_ read: @escaping () -> Value, _ write: @escaping (Value) -> Void) {
        self.read = read
        self.write = write
    }
}

@propertyWrapper
@dynamicMemberLookup
@frozen public struct Binding<Value> {
    public let transaction: Transaction
    private let location: BindingLocation<Value>
    private let snapshot: Value

    private init(transaction: Transaction, get: @escaping () -> Value, set: @escaping (Value) -> Void) {
        self.transaction = transaction
        location = BindingLocation(get, set)
        snapshot = get()
    }

    public init(get: @escaping () -> Value, set: @escaping (Value) -> Void) {
        self.init(transaction: Transaction.current, get: get, set: set)
    }

    public static func constant(_ value: Value) -> Binding<Value> {
        Binding(get: { value }, set: { _ in })
    }

    public var wrappedValue: Value {
        get { location.read() }
        nonmutating set { location.write(newValue) }
    }

    public var projectedValue: Binding<Value> { self }

    public subscript<Member>(dynamicMember path: WritableKeyPath<Value, Member>) -> Binding<Member> {
        Binding<Member>(transaction: transaction, get: { [location] in location.read()[keyPath: path] },
                        set: { [location] member in
            var root = location.read()
            root[keyPath: path] = member
            location.write(root)
        })
    }
}

@propertyWrapper
@frozen public struct State<Value> {
    @usableFromInline final class Location {
        var value: Value
        init(_ value: Value) { self.value = value }
    }

    private let initial: Value
    private let location: Location

    public init(wrappedValue: Value) {
        initial = wrappedValue
        location = Location(wrappedValue)
    }

    public var wrappedValue: Value {
        get { location.value }
        nonmutating set { location.value = newValue }
    }

    public var projectedValue: Binding<Value> {
        Binding(get: { [location] in location.value }, set: { [location] in location.value = $0 })
    }
}
