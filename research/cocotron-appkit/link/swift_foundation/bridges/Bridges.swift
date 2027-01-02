// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import Foundation
#else
import TirolBridgeInterop
extension Int: _ObjectiveCBridgeable {}
extension Bool: _ObjectiveCBridgeable {}
extension Array: _ObjectiveCBridgeable {}
extension Dictionary: _ObjectiveCBridgeable {}
extension Set: _ObjectiveCBridgeable {}
#endif

private func exactInteger(_ number: NSNumber) -> Int? {
    switch number.objCType.pointee {
    case 102, 100: return Int(exactly: number.doubleValue) // f, d
    case 67, 83, 73, 76, 81: return Int(exactly: number.uint64Value) // C, S, I, L, Q
    default: return Int(exactly: number.int64Value)
    }
}

extension Int {
    public func _bridgeToObjectiveC() -> NSNumber {
        #if os(Linux)
        return NSNumber(value: self)
        #else
        return TBInteger(Int64(self))
        #endif
    }
    public static func _conditionallyBridgeFromObjectiveC(_ source: NSNumber, result: inout Int?) -> Bool {
        result = exactInteger(source)
        return result != nil
    }
    public static func _forceBridgeFromObjectiveC(_ source: NSNumber, result: inout Int?) {
        result = exactInteger(source)!
    }
    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSNumber?) -> Int {
        source.flatMap(exactInteger) ?? 0
    }
}

extension Bool {
    public func _bridgeToObjectiveC() -> NSNumber {
        #if os(Linux)
        return NSNumber(value: self)
        #else
        return TBBoolean(self)
        #endif
    }
    public static func _conditionallyBridgeFromObjectiveC(_ source: NSNumber, result: inout Bool?) -> Bool {
        result = exactInteger(source).flatMap { $0 == 0 ? false : $0 == 1 ? true : nil }
        return result != nil
    }
    public static func _forceBridgeFromObjectiveC(_ source: NSNumber, result: inout Bool?) {
        guard _conditionallyBridgeFromObjectiveC(source, result: &result) else {
            preconditionFailure("Incompatible Objective-C value")
        }
    }
    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSNumber?) -> Bool {
        source.flatMap(exactInteger) == 1
    }
}

private func boxed<T>(_ items: [T]) -> NSArray {
    let objects = items.map { $0 as AnyObject }
    #if os(Linux)
    return NSArray(array: objects)
    #else
    // The array retains its elements until the Objective-C factory has retained them.
    return objects.withUnsafeBytes { TBArray($0.baseAddress, UInt(objects.count)) }
    #endif
}

private func bridgeCount(_ array: NSArray) -> Int {
    #if os(Linux)
    return array.count
    #else
    return Int(TSCount(array))
    #endif
}

private func item(_ array: NSArray, _ index: Int) -> AnyObject {
    #if os(Linux)
    return array.object(at: index) as AnyObject
    #else
    return withExtendedLifetime(array) {
        Unmanaged<AnyObject>.fromOpaque(TBItem(array, UInt(index))).takeUnretainedValue()
    }
    #endif
}

private func unpack<T>(_ source: NSArray) -> [T]? {
    var result = [T]()
    for i in 0..<bridgeCount(source) {
        guard let value = item(source, i) as? T else { return nil }
        result.append(value)
    }
    return result
}

extension Array {
    public func _bridgeToObjectiveC() -> NSArray { boxed(self) }
    public static func _conditionallyBridgeFromObjectiveC(_ source: NSArray, result: inout Self?) -> Bool {
        result = unpack(source)
        return result != nil
    }
    public static func _forceBridgeFromObjectiveC(_ source: NSArray, result: inout Self?) {
        result = unpack(source)!
    }
    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSArray?) -> Self {
        source.map { unpack($0)! } ?? []
    }
}

extension Set {
    public func _bridgeToObjectiveC() -> NSSet {
        #if os(Linux)
        return NSSet(array: Array(self))
        #else
        return TBSet(boxed(Array(self)))
        #endif
    }
    public static func _conditionallyBridgeFromObjectiveC(_ source: NSSet, result: inout Self?) -> Bool {
        #if os(Linux)
        let members = source.allObjects as NSArray
        #else
        let members = TBMembers(source)
        #endif
        result = (unpack(members) as [Element]?).map { Self($0) }
        return result != nil
    }
    public static func _forceBridgeFromObjectiveC(_ source: NSSet, result: inout Self?) {
        guard _conditionallyBridgeFromObjectiveC(source, result: &result) else {
            preconditionFailure("Incompatible Objective-C value")
        }
    }
    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSSet?) -> Self {
        guard let source else { return [] }
        var result: Self?
        _forceBridgeFromObjectiveC(source, result: &result)
        return result!
    }
}

extension Dictionary {
    public func _bridgeToObjectiveC() -> NSDictionary {
        #if os(Linux)
        return self as NSDictionary
        #else
        return TBDict(boxed(Array(keys)), boxed(Array(values)))
        #endif
    }
    public static func _conditionallyBridgeFromObjectiveC(_ source: NSDictionary, result: inout Self?) -> Bool {
        result = nil
        var values = Self()
        #if os(Linux)
        let keys = source.allKeys as NSArray
        #else
        let keys = TBKeys(source)
        #endif
        defer { withExtendedLifetime(source) {} }
        for i in 0..<bridgeCount(keys) {
            let object = item(keys, i)
            guard let key = object as? Key else { return false }
            #if os(Linux)
            guard let value = source.object(forKey: object) as? Value else { return false }
            #else
            guard let raw = TBValue(source, UnsafeRawPointer(Unmanaged.passUnretained(object).toOpaque())),
                  let value = Unmanaged<AnyObject>.fromOpaque(raw).takeUnretainedValue() as? Value
            else { return false }
            #endif
            values.updateValue(value, forKey: key)
        }
        result = values
        return true
    }
    public static func _forceBridgeFromObjectiveC(_ source: NSDictionary, result: inout Self?) {
        guard _conditionallyBridgeFromObjectiveC(source, result: &result) else {
            preconditionFailure("Incompatible Objective-C value")
        }
    }
    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSDictionary?) -> Self {
        guard let source else { return [:] }
        var result: Self?
        _forceBridgeFromObjectiveC(source, result: &result)
        return result!
    }
}

// The manager copies its block and keeps an unowned target. Capture only the
// typed handler. The caller must unregister the target before destruction.
func undoHandler<T: AnyObject>(_ handler: @escaping (T) -> Void) -> (UnsafeRawPointer) -> Void {
    { pointer in handler(Unmanaged<T>.fromOpaque(pointer).takeUnretainedValue()) }
}

func undoName(_ resource: LocalizedStringResource?) -> String {
    resource?.resolve { _ in nil } ?? ""
}

#if !os(Linux)
extension NSUndoManager {
    public func registerUndo<T: AnyObject>(withTarget target: T, handler: @escaping (T) -> Void) {
        withExtendedLifetime(target) {
            TBUndo(self, UnsafeRawPointer(Unmanaged.passUnretained(target).toOpaque()), undoHandler(handler))
        }
    }
    public func _setActionNameLocalizedStringResource(_ resource: LocalizedStringResource?) {
        TBName(self, undoName(resource)._bridgeToObjectiveC())
    }
}
#endif
