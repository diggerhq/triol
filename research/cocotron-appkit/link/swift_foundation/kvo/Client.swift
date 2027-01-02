// SPDX-License-Identifier: Apache-2.0
#if os(macOS)
import Foundation
import TirolKVO
import TirolKVOObjects

public func watch(_ subject: NSObject, path: KeyPath<NSObject, Int>) -> NSKeyValueObservation {
    subject.observe(path, options: [.initial, .new]) { _, change in
        precondition(change.newValue != nil)
    }
}

public func cancel(_ observation: NSKeyValueObservation) {
    observation.invalidate()
}
#else
// Linux Swift has no Objective-C superclass interoperability.
public class NSObject {}
private final class Model: _KeyValueCodingAndObserving {
    var number: Int32 { value() }
}

@_cdecl("exercise")
public func exercise() {
    var a = [Int32]()
    var b = [Int32]()
    let model = Model()
    defer { withExtendedLifetime(model) {} }
    let first = model.register(subject: fixture(), key: "number", path: \.number, options: 5) { root, change in
        precondition(root === model)
        a.append(change.newValue!)
    }
    var second: NSKeyValueObservation? = NSKeyValueObservation(subject: fixture(), key: "number", options: 1) {
        b.append(value())
    }
    precondition(a == [10] && b.isEmpty)
    setOther(8)
    setValue(11)
    precondition(a == [10, 11] && b == [11])
    first.invalidate()
    first.invalidate()
    requireRemoval()
    setValue(12)
    withExtendedLifetime(second) {
        precondition(a == [10, 11] && b == [11, 12])
    }
    second = nil
    precondition(removals() == 2)
    setValue(13)
    precondition(b == [11, 12])
    var once: NSKeyValueObservation?
    once = NSKeyValueObservation(subject: fixture(), key: "number", options: 1) {
        once?.invalidate()
        a.append(value())
    }
    setValue(14)
    setValue(15)
    precondition(a == [10, 11, 14] && removals() == 3)
    once = nil
    print("PASS initial, setter, filtering, independent tokens, removal, deinit and self-cancellation")
}
#endif
