// SPDX-License-Identifier: Apache-2.0
import Foundation

@main enum Behavior {
    static func main() {
        var n: Int?
        for x in [Int.min, -1, 0, 1, Int.max] {
            let number = x._bridgeToObjectiveC()
            precondition(Int._conditionallyBridgeFromObjectiveC(number, result: &n) && n == x)
            Int._forceBridgeFromObjectiveC(number, result: &n)
            precondition(n == x)
        }
        for bad in [NSNumber(value: UInt64.max), NSNumber(value: 1.5),
                    NSNumber(value: Double.infinity), NSNumber(value: Double.nan)] {
            n = 9
            precondition(!Int._conditionallyBridgeFromObjectiveC(bad, result: &n) && n == nil)
        }
        precondition(true._bridgeToObjectiveC().boolValue && !false._bridgeToObjectiveC().boolValue)
        let list = [5, 3, 5]
        precondition([Int]._unconditionallyBridgeFromObjectiveC(list._bridgeToObjectiveC()) == list)
        let map = ["a": 9, "b": 12]
        precondition([String: Int]._unconditionallyBridgeFromObjectiveC(map._bridgeToObjectiveC()) == map)
        precondition(Set<Int>._unconditionallyBridgeFromObjectiveC(Set(list)._bridgeToObjectiveC()) == Set(list))
        var a: [Int]? = list
        var d: [String: Int]? = map
        precondition(![Int]._conditionallyBridgeFromObjectiveC([1, "x"], result: &a) && a == nil)
        precondition(![String: Int]._conditionallyBridgeFromObjectiveC(["a": 1, "b": "x"], result: &d) && d == nil)
        precondition([Int]._unconditionallyBridgeFromObjectiveC(nil).isEmpty)
        precondition([String: Int]._unconditionallyBridgeFromObjectiveC(nil).isEmpty)
        precondition(Set<Int>._unconditionallyBridgeFromObjectiveC(nil).isEmpty)
        final class Target { var count = 0 }
        weak var released: Target?
        let callback = undoHandler { (target: Target) in target.count += 1 }
        do {
            let target = Target()
            released = target
            callback(Unmanaged.passUnretained(target).toOpaque())
            precondition(target.count == 1)
        }
        withExtendedLifetime(callback) { precondition(released == nil) }
        let label = "50%"
        precondition(undoName("Edit \(label)") == "Edit 50%" && undoName(nil).isEmpty)
        print("PASS numeric bounds, collection round trips, nil and rejected conversions")
    }
}
