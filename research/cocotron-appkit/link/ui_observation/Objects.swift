// SPDX-License-Identifier: Apache-2.0
public import Combine

@propertyWrapper
@frozen public struct ObservedObject<ObjectType: ObservableObject> {
    public let identity: ObjectIdentifier
    public let wrappedValue: ObjectType

    public init(wrappedValue: ObjectType) {
        identity = ObjectIdentifier(wrappedValue)
        self.wrappedValue = wrappedValue
    }

    @dynamicMemberLookup
    @frozen public struct Wrapper {
        fileprivate let object: ObjectType

        public subscript<Member>(dynamicMember path: ReferenceWritableKeyPath<ObjectType, Member>)
            -> Binding<Member> {
            Binding(get: { object[keyPath: path] }, set: { object[keyPath: path] = $0 })
        }
    }

    public var projectedValue: Wrapper { Wrapper(object: wrappedValue) }

    // Explicit subscription lifetime for a host without a view scheduler.
    public func observe(_ invalidate: @escaping () -> Void) -> AnyCancellable {
        wrappedValue.objectWillChange.sink { _ in invalidate() }
    }
}

private struct ObjectKey<ObjectType: ObservableObject>: EnvironmentKey {
    static var defaultValue: ObjectType? { nil }
}

extension EnvironmentValues {
    public subscript<T: ObservableObject>(object type: T.Type) -> T? {
        get { self[ObjectKey<T>.self] }
        set { self[ObjectKey<T>.self] = newValue }
    }
}

@propertyWrapper
@frozen public struct EnvironmentObject<ObjectType: ObservableObject> {
    private var object: ObjectType?
    public private(set) var generation: UInt = 0

    public init() {}

    public mutating func update(from values: EnvironmentValues) {
        let next = values[object: ObjectType.self]
        if object !== next {
            object = next
            generation &+= 1
        }
    }

    public func error() -> Never {
        fatalError("Missing environment object of type \(ObjectType.self)")
    }

    public var wrappedValue: ObjectType {
        guard let object else { error() }
        return object
    }

    public var projectedValue: ObservedObject<ObjectType>.Wrapper {
        ObservedObject(wrappedValue: wrappedValue).projectedValue
    }
}
