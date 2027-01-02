// SPDX-License-Identifier: Apache-2.0
import TirolKVO
#if os(macOS)
#if canImport(TirolNotificationInterop)
import TirolNotificationInterop
#else
import TirolKVOObjects
#endif
#endif

public struct NSKeyValueObservedChange<Value> {
    public let newValue: Value?
}

public class NSKeyValueObservation: NSObject {
    // The Objective-C bridge owns the observer. Each token consumes exactly
    // one retained handle and may stop it repeatedly before its last release.
    private let handle: UnsafeMutableRawPointer

    init(subject: UnsafeRawPointer, key: String, options: UInt, callback: @escaping () -> Void) {
        handle = key.withCString { TirolKVOStart(subject, $0, options, callback) }
        super.init()
    }

    public func invalidate() { TirolKVOStop(handle) }
    deinit { TirolKVORelease(handle) }
}

// Ghostty passes the address of Self in x20, including for NSObject.
// A class constraint would change both this and the callback ABI.
public protocol _KeyValueCodingAndObserving {}
#if os(macOS)
extension NSObject: _KeyValueCodingAndObserving {}

extension _KeyValueCodingAndObserving {
    public func observe<Value>(
        _ keyPath: KeyPath<Self, Value>,
        options: NSKeyValueObservingOptions = [],
        changeHandler: @escaping (Self, NSKeyValueObservedChange<Value>) -> Void
    ) -> NSKeyValueObservation {
        guard let key = keyPath._kvcKeyPathString else {
            preconditionFailure("KVO requires an Objective-C key path")
        }
        let object = self as AnyObject
        return withExtendedLifetime(object) {
            register(subject: UnsafeRawPointer(Unmanaged.passUnretained(object).toOpaque()),
                     key: key, path: keyPath, options: options.rawValue, handler: changeHandler)
        }
    }
}
#endif

extension _KeyValueCodingAndObserving {
    func register<Value>(subject: UnsafeRawPointer, key: String, path: KeyPath<Self, Value>,
                         options: UInt, handler: @escaping (Self, NSKeyValueObservedChange<Value>) -> Void
    ) -> NSKeyValueObservation {
        precondition(options & ~5 == 0, "Only new and initial KVO options are supported")
        return NSKeyValueObservation(subject: subject, key: key, options: options) {
            [weak object = self as AnyObject] in
            guard let root = object as? Self else { return }
            let value: Value? = options & 1 != 0 ? root[keyPath: path] : nil
            handler(root, NSKeyValueObservedChange(newValue: value))
        }
    }
}
