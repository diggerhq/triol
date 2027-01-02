// SPDX-License-Identifier: Apache-2.0
// Standalone SwiftUI value experiment. Views and graph installation are out of scope.
@propertyWrapper
@dynamicMemberLookup
public struct Binding<Value> {
    private let read: () -> Value
    private let write: (Value) -> Void

    public init(get: @escaping () -> Value, set: @escaping (Value) -> Void) {
        read = get
        write = set
    }

    public static func constant(_ value: Value) -> Binding<Value> {
        Binding(get: { value }, set: { _ in })
    }

    public var wrappedValue: Value {
        get { read() }
        nonmutating set { write(newValue) }
    }

    public var projectedValue: Binding<Value> { self }

    public subscript<Member>(dynamicMember path: WritableKeyPath<Value, Member>) -> Binding<Member> {
        Binding<Member>(
            get: { read()[keyPath: path] },
            set: { member in
                // A sibling may have changed since this projection was made.
                var root = read()
                root[keyPath: path] = member
                write(root)
            }
        )
    }
}

@propertyWrapper
public struct State<Value> {
    // Model a live state location. Copies and escaping projections retain it.
    private final class Location {
        var value: Value
        init(_ value: Value) { self.value = value }
    }

    private let location: Location

    public init(wrappedValue: Value) {
        location = Location(wrappedValue)
    }

    public var wrappedValue: Value {
        get { location.value }
        nonmutating set { location.value = newValue }
    }

    public var projectedValue: Binding<Value> {
        Binding(get: { location.value }, set: { location.value = $0 })
    }
}
