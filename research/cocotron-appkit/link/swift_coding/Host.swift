// SPDX-License-Identifier: Apache-2.0
// Linux test adapter only.
import Foundation
import CoreFoundation
import struct SwiftBytes.Data

func wireArray(_ items: [NSObject]) -> NSObject { NSArray(array: items) }
func wireObject(_ fields: [String: NSObject]) -> NSObject { NSDictionary(dictionary: fields) }
func wireString(_ s: String) -> NSObject { s as NSString }
func wireBool(_ x: Bool) -> NSObject { NSNumber(value: x) }
func wireFloat(_ x: Float) -> NSObject { NSNumber(value: x) }
func wireDouble(_ x: Double) -> NSObject { NSNumber(value: x) }
func wireInt(_ x: Int64) -> NSObject { NSNumber(value: x) }
func wireUInt(_ x: UInt64) -> NSObject { NSNumber(value: x) }
func wireNull(_ plist: Bool) -> NSObject { plist ? wireString("$null") : NSNull() }
func wireBytes(_ x: Data, _ plist: Bool) -> NSObject {
    let bytes = Foundation.Data(x)
    return plist ? bytes as NSData : wireString(bytes.base64EncodedString())
}
func wireJSON(_ obj: NSObject) throws -> Data {
    try Data(JSONSerialization.data(withJSONObject: obj, options: .fragmentsAllowed))
}

func readJSON(_ data: Data) throws -> NSObject {
    try JSONSerialization.jsonObject(with: Foundation.Data(data), options: .fragmentsAllowed) as! NSObject
}
func readArray(_ obj: NSObject) -> [NSObject]? { obj as? [NSObject] }
func readObject(_ obj: NSObject) -> [String: NSObject]? { obj as? [String: NSObject] }
func readString(_ obj: NSObject) -> String? { obj as? String }
func readNull(_ obj: NSObject, _ plist: Bool) -> Bool {
    plist ? readString(obj) == "$null" : obj is NSNull
}
func readBool(_ obj: NSObject) -> Bool? {
    guard let n = obj as? NSNumber, CFGetTypeID(n) == CFBooleanGetTypeID() else { return nil }
    return n.boolValue
}
func readNumber(_ obj: NSObject) -> String? {
    guard let n = obj as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() else { return nil }
    return n.stringValue
}
func readBytes(_ obj: NSObject, _ plist: Bool) -> Data? {
    if plist { return (obj as? Foundation.Data).map { Data($0) } }
    guard let s = readString(obj), let bytes = Foundation.Data(base64Encoded: s) else { return nil }
    return Data(bytes)
}

// Exercise the plist boundary independently of swift-corelibs' keyed archive
// object uniquing and reserved null string.
public func testPlistEncode<T: Encodable>(_ value: T) throws -> Foundation.Data {
    let output = CodingOutput(plist: true)
    try output.encode(value)
    return try PropertyListSerialization.data(fromPropertyList: output.finish(), format: .binary, options: 0)
}
public func testPlistDecode<T: Decodable>(_ type: T.Type, _ data: Foundation.Data) throws -> T {
    let graph = try PropertyListSerialization.propertyList(from: data, format: nil)
    return try CodingInput(value: graph as! NSObject, plist: true).decode(type)
}
