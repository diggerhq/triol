// SPDX-License-Identifier: Apache-2.0
import TirolCoding
import TirolURLInterop
import TirolDataInterop

func wireKey(_ s: String) -> NSString {
    s.utf8CString.withUnsafeBytes {
        NSString(bytes: $0.baseAddress!, length: UInt($0.count - 1), encoding: 4)!
    }
}

func wireArray(_ items: [NSObject]) -> NSObject {
    let array = TCArray()
    for item in items { TCAppend(array, item) }
    return array
}
func wireObject(_ fields: [String: NSObject]) -> NSObject {
    let dict = TCObject()
    for (key, value) in fields { TCPut(dict, wireKey(key), value) }
    return dict
}
func wireString(_ s: String) -> NSObject { wireKey(s) }
func wireBool(_ x: Bool) -> NSObject { TCBool(x) }
func wireFloat(_ x: Float) -> NSObject { TCFloat(x) }
func wireDouble(_ x: Double) -> NSObject { TCDouble(x) }
func wireInt(_ x: Int64) -> NSObject { TCInt(x) }
func wireUInt(_ x: UInt64) -> NSObject { TCUInt(x) }
func wireNull(_ plist: Bool) -> NSObject { plist ? wireString("$null") : TCNull() }
func wireBytes(_ x: Data, _ plist: Bool) -> NSObject {
    let bytes = x._bridgeToObjectiveC()
    if plist { return bytes }
    return TCBase64(bytes)
}
func wireJSON(_ obj: NSObject) throws -> Data {
    guard let encoded = TCJSON(obj) else {
        throw EncodingError.invalidValue(obj, .init(codingPath: [], debugDescription: "Invalid JSON"))
    }
    return Data._unconditionallyBridgeFromObjectiveC(encoded)
}
func readJSON(_ data: Data) throws -> NSObject {
    guard let obj = TCParse(data._bridgeToObjectiveC()) else {
        throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "Invalid JSON"))
    }
    return obj
}
func readArray(_ obj: NSObject) -> [NSObject]? {
    let n = TCCount(obj)
    guard n >= 0 else { return nil }
    return (0..<n).map { TCItem(obj, $0) }
}
func readObject(_ obj: NSObject) -> [String: NSObject]? {
    guard let keys = TCKeys(obj), let list = readArray(keys) else { return nil }
    var fields = [String: NSObject]()
    for key in list {
        guard let s = key as? NSString, let name = readString(s), let value = TCGet(obj, s) else { return nil }
        fields[name] = value
    }
    return fields
}
func readString(_ obj: NSObject) -> String? {
    guard let s = obj as? NSString else { return nil }
    return withExtendedLifetime(s) {
        guard let p = TURLBytes(s) else { return nil }
        return String(decoding: UnsafeRawBufferPointer(start: p, count: Int(s.lengthOfBytes(usingEncoding: 4))), as: UTF8.self)
    }
}
func readNull(_ obj: NSObject, _ plist: Bool) -> Bool {
    plist ? readString(obj) == "$null" : obj === TCNull()
}
func readBool(_ obj: NSObject) -> Bool? {
    if obj === TCBool(true) { return true }
    if obj === TCBool(false) { return false }
    return nil
}
func readNumber(_ obj: NSObject) -> String? {
    guard let n = obj as? NSNumber, readBool(n) == nil else { return nil }
    return readString(TCNumberText(n))
}
func readBytes(_ obj: NSObject, _ plist: Bool) -> Data? {
    let result: NSData?
    if plist { result = obj as? NSData }
    else if let s = obj as? NSString { result = NSData(base64EncodedString: s, options: 0) }
    else { return nil }
    guard let result else { return nil }
    return Data._unconditionallyBridgeFromObjectiveC(result)
}
