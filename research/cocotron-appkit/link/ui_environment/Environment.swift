// SPDX-License-Identifier: Apache-2.0
// Values are snapshots. A view host supplies updates explicitly.
public protocol EnvironmentKey {
    associatedtype Value
    static var defaultValue: Value { get }
    static func _valuesEqual(_ lhs: Value, _ rhs: Value) -> Bool
}

extension EnvironmentKey {
    // Without an equality witness, conservatively invalidate.
    public static func _valuesEqual(_ lhs: Value, _ rhs: Value) -> Bool { false }
}

extension EnvironmentKey where Value: Equatable {
    public static func _valuesEqual(_ lhs: Value, _ rhs: Value) -> Bool { lhs == rhs }
}

private struct Entry<T> {
    let value: T
}

public struct DismissAction {
    private let action: () -> Void
    public init(_ action: @escaping () -> Void) { self.action = action }
    public func callAsFunction() { action() }
}

public struct EnvironmentValues {
    private var storage: [ObjectIdentifier: Any] = [:]
    public var colorScheme: ColorScheme = .light
    public var controlSize: ControlSize = .regular
    public var multilineTextAlignment: TextAlignment = .leading
    public var lineLimit: Int?
    public private(set) var dismiss: DismissAction

    // An unattached context has no presentation to dismiss.
    public init() { dismiss = DismissAction {} }
    public init(dismiss: DismissAction) { self.dismiss = dismiss }

    public subscript<K: EnvironmentKey>(_ key: K.Type) -> K.Value {
        get {
            if let box = storage[ObjectIdentifier(key)] as? Entry<K.Value> { return box.value }
            return K.defaultValue
        }
        set { storage[ObjectIdentifier(key)] = Entry(value: newValue) }
    }
}

@propertyWrapper
@frozen public struct Environment<Value> {
    @frozen public enum Content {
        case keyPath(KeyPath<EnvironmentValues, Value>)
        case value(Value)
    }
    @usableFromInline internal var content: Content
    @inlinable public init(_ path: KeyPath<EnvironmentValues, Value>) {
        content = .keyPath(path)
    }
    @inlinable public var wrappedValue: Value {
        switch content {
        case .keyPath(let path): return EnvironmentValues()[keyPath: path]
        case .value(let value): return value
        }
    }
    // Keep the original key path in the declaration, outside each snapshot.
    public func resolved(in values: EnvironmentValues) -> Self {
        guard case .keyPath(let path) = content else { return self }
        var snapshot = self
        snapshot.content = .value(values[keyPath: path])
        return snapshot
    }
}

public protocol FocusedValueKey {
    associatedtype Value
}

public struct FocusedValues {
    private var storage: [ObjectIdentifier: Any] = [:]
    public init() {}
    public subscript<K: FocusedValueKey>(_ key: K.Type) -> K.Value? {
        get { (storage[ObjectIdentifier(key)] as? Entry<K.Value>)?.value }
        set { storage[ObjectIdentifier(key)] = newValue.map { Entry(value: $0) } }
    }
}

@propertyWrapper
public struct FocusedValue<Value> {
    public enum Content {
        case keyPath(KeyPath<FocusedValues, Value?>)
        case value(Value?)
    }
    public private(set) var content: Content
    private let keyPath: KeyPath<FocusedValues, Value?>
    public init(_ path: KeyPath<FocusedValues, Value?>) {
        keyPath = path
        content = .keyPath(path)
    }
    public var wrappedValue: Value? {
        if case .value(let value) = content { return value }
        return nil
    }
    public mutating func update(from values: FocusedValues) {
        content = .value(values[keyPath: keyPath])
    }
}

@propertyWrapper
public struct FocusState<Value: Hashable> {
    fileprivate final class Location {
        var value: Value
        init(_ value: Value) { self.value = value }
    }
    @propertyWrapper
    public struct Binding {
        fileprivate let location: Location
        public var wrappedValue: Value {
            get { location.value }
            nonmutating set { location.value = newValue }
        }
        public var projectedValue: Self { self }
    }
    private let location: Location
    public init() where Value == Bool { location = Location(false) }
    public init<T>() where Value == T? { location = Location(nil) }
    public var wrappedValue: Value {
        get { location.value }
        nonmutating set { location.value = newValue }
    }
    public var projectedValue: Binding { Binding(location: location) }
}
