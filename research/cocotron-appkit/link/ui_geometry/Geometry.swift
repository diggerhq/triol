// SPDX-License-Identifier: Apache-2.0
import CoreGraphics
#if os(macOS)
import HostingKit
#else
import struct Foundation.CGSize
#endif

public struct GeometryProxy {
    public let size: CGSize
    fileprivate init(_ width: Double, _ height: Double) {
        #if os(macOS)
        size = CGSize(width: CGFloat(width), height: CGFloat(height))
        #else
        size = CGSize(width: width, height: height)
        #endif
    }
}

@frozen public struct GeometryReader<Content: View>: View {
    public let content: (GeometryProxy) -> Content
    public init(content: @escaping (GeometryProxy) -> Content) { self.content = content }
    public var body: Never { preconditionFailure("content needs a size proposal") }

    public static func _makeView(view: _GraphValue<Self>, inputs: _ViewInputs) -> _ViewOutputs {
        guard inputs.depth > 0 else { return .init(.failure(.depthLimit)) }
        let child = _ViewInputs(environment: inputs.environment, depth: inputs.depth - 1)
        return .init(.layout(.reader { width, height in
            let content = view.value.content(GeometryProxy(width, height))
            return Content._makeView(view: .init(content), inputs: child)
        }, []))
    }
    public static func _makeViewList(view: _GraphValue<Self>, inputs: _ViewListInputs) -> _ViewListOutputs {
        .init([_makeView(view: view, inputs: inputs.view)])
    }
    public static func _viewListCount(inputs: _ViewListCountInputs) -> Int? { 1 }
}

public protocol PreferenceKey {
    associatedtype Value
    static var defaultValue: Value { get }
    static func reduce(value: inout Value, nextValue: () -> Value)
    static var _includesRemovedValues: Bool { get }
    static var _isReadableByHost: Bool { get }
    static func _preferenceValuesEqual(_ lhs: Value, _ rhs: Value) -> Bool
}

extension PreferenceKey {
    public static var _includesRemovedValues: Bool { false }
    public static var _isReadableByHost: Bool { false }
    public static func _preferenceValuesEqual(_ lhs: Value, _ rhs: Value) -> Bool { false }
}

extension PreferenceKey where Value: Equatable {
    public static func _preferenceValuesEqual(_ lhs: Value, _ rhs: Value) -> Bool { lhs == rhs }
}

// Keep separate keys even when they share the same Value type. Only siblings
// that actually wrote the key participate in reduction.
private struct Entry {
    var value: Any
    let merge: (Any, Any) -> Any

    init<K: PreferenceKey>(_ key: K.Type, _ initial: K.Value) {
        value = initial
        merge = { first, next in
            var result = first as! K.Value
            K.reduce(value: &result) { next as! K.Value }
            return result
        }
    }
}

private struct ObserverID: Hashable {
    let key: ObjectIdentifier
    var path: [Int]
}

private struct Observation {
    var id: ObserverID
    let value: Any
    let notify: (Any?) -> Void
}

struct Preferences {
    private var entries: [ObjectIdentifier: Entry] = [:]
    fileprivate var observers: [Observation] = []

    mutating func append(_ child: Self, index: Int) {
        for (key, next) in child.entries {
            if var entry = entries[key] {
                entry.value = entry.merge(entry.value, next.value)
                entries[key] = entry
            } else {
                entries[key] = next
            }
        }
        for var observer in child.observers {
            observer.id.path.append(index)
            observers.append(observer)
        }
    }

    fileprivate mutating func write<K: PreferenceKey>(_ key: K.Type, _ value: K.Value) {
        entries[ObjectIdentifier(key)] = Entry(key, value)
    }

    fileprivate mutating func observe<K: PreferenceKey>(_ key: K.Type, _ action: @escaping (K.Value) -> Void)
        where K.Value: Equatable {
        let id = ObjectIdentifier(key)
        let value = entries[id].map { $0.value as! K.Value } ?? K.defaultValue
        // Negative positions distinguish nested observers from sibling indices.
        for i in observers.indices { observers[i].id.path.append(-1) }
        observers.append(Observation(id: .init(key: id, path: []), value: value as Any) { previous in
            let old = previous.map { $0 as! K.Value } ?? K.defaultValue
            if old != value { action(value) }
        })
    }
}

@_spi(Tirol) public final class PreferenceHost {
    private var previous: [ObserverID: Any] = [:]
    public init() {}

    public func fit(_ node: _ViewOutputs.Node, width: Double? = nil, height: Double? = nil,
                    text: LayoutResult.Measure) -> LayoutResult? {
        guard let result = LayoutResult.fit(node, width: width, height: height, text: text) else { return nil }
        let old = previous
        let observers = result.preferences.observers
        previous = Dictionary(uniqueKeysWithValues: observers.map { ($0.id, $0.value) })
        for observer in observers { observer.notify(old[observer.id]) }
        return result
    }
}

public struct PreferenceOperation {
    let apply: (inout Preferences) -> Void
}

public struct _PreferenceWritingModifier<Key: PreferenceKey>: GeometryModifier {
    public let value: Key.Value
    public init(value: Key.Value) { self.value = value }
    public func geometry() -> Geometry {
        .preference(.init { $0.write(Key.self, value) })
    }
}

public struct _PreferenceActionModifier<Key: PreferenceKey>: GeometryModifier where Key.Value: Equatable {
    public let action: (Key.Value) -> Void
    public init(action: @escaping (Key.Value) -> Void) { self.action = action }
    public func geometry() -> Geometry {
        .preference(.init { $0.observe(Key.self, action) })
    }
}

extension View {
    public func preference<K: PreferenceKey>(key: K.Type, value: K.Value)
        -> ModifiedContent<Self, _PreferenceWritingModifier<K>> {
        modifier(.init(value: value))
    }
    public func onPreferenceChange<K: PreferenceKey>(_ key: K.Type, perform: @escaping (K.Value) -> Void)
        -> ModifiedContent<Self, _PreferenceActionModifier<K>> where K.Value: Equatable {
        modifier(.init(action: perform))
    }
}
