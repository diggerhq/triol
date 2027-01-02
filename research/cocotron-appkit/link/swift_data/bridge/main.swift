import SwiftBytes
import class Foundation.NSMutableData

precondition(Data._unconditionallyBridgeFromObjectiveC(nil).isEmpty)
for count in [0, 1, 14, 15, 64, 131072] {
    var original = Data(repeating: 97, count: count)
    let object = original._bridgeToObjectiveC()
    precondition(object.length == count)
    if count > 0 { original[0] = 98 }
    let restored = Data._unconditionallyBridgeFromObjectiveC(object)
    precondition(restored == Data(repeating: 97, count: count))
    let mutable = NSMutableData(length: count)!
    var copied: Data?
    precondition(Data._conditionallyBridgeFromObjectiveC(mutable, result: &copied))
    if count > 0 { mutable.mutableBytes.storeBytes(of: UInt8(42), as: UInt8.self) }
    precondition(copied == Data(repeating: 0, count: count))
    Data._forceBridgeFromObjectiveC(mutable, result: &copied)
    if count > 0 { precondition(copied?.first == 42) }
}
let part = Data(0...63)[7..<42]
precondition(Data._unconditionallyBridgeFromObjectiveC(part._bridgeToObjectiveC()) == Data(7..<42))
print("PASS NSData copy isolation, nil, empty and slice")
