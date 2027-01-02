#if os(Linux)
import SwiftBytes
import class Foundation.NSData
#else
import TirolDataInterop
#endif

extension Data: _ObjectiveCBridgeable {
    public func _bridgeToObjectiveC() -> NSData {
        withUnsafeBytes { buffer in
            NSData(bytes: buffer.baseAddress, length: numericCast(buffer.count))
        }
    }

    public static func _conditionallyBridgeFromObjectiveC(_ source: NSData,
                                                          result: inout Data?) -> Bool {
        result = _unconditionallyBridgeFromObjectiveC(source)
        return true
    }

    public static func _forceBridgeFromObjectiveC(_ source: NSData, result: inout Data?) {
        result = _unconditionallyBridgeFromObjectiveC(source)
    }

    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSData?) -> Data {
        guard let source else { return Data() }
        return withExtendedLifetime(source) {
            let count = Int(source.length)
            return count == 0 ? Data() : Data(bytes: source.bytes, count: count)
        }
    }
}
