// SPDX-License-Identifier: Apache-2.0
import Foundation
import TirolBridgeInterop

public func collections(_ list: [Int], _ map: [String: Int], _ members: Set<Int>) -> Bool {
    let a = list._bridgeToObjectiveC()
    let d = map._bridgeToObjectiveC()
    let s = members._bridgeToObjectiveC()
    var array: [Int]?
    var dictionary: [String: Int]?
    return [Int]._conditionallyBridgeFromObjectiveC(a, result: &array)
        && [String: Int]._conditionallyBridgeFromObjectiveC(d, result: &dictionary)
        && [Int]._unconditionallyBridgeFromObjectiveC(a) == list
        && [String: Int]._unconditionallyBridgeFromObjectiveC(d) == map
        && Set<Int>._unconditionallyBridgeFromObjectiveC(s) == members
}

public func numbers(_ value: Int, _ flag: Bool) -> Bool {
    var result: Int?
    Int._forceBridgeFromObjectiveC(value._bridgeToObjectiveC(), result: &result)
    return result == value
        && Int._conditionallyBridgeFromObjectiveC(flag._bridgeToObjectiveC(), result: &result)
        && Int._unconditionallyBridgeFromObjectiveC(value._bridgeToObjectiveC()) == value
}

public func undo<T: AnyObject>(_ manager: NSUndoManager, _ target: T, _ body: @escaping (T) -> Void) {
    manager.registerUndo(withTarget: target, handler: body)
    manager._setActionNameLocalizedStringResource("Edit")
}
