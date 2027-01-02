// SPDX-License-Identifier: Apache-2.0
import Foundation
import SwiftBytes
import TirolCodingHost

enum Icon<Bytes: Codable & Equatable>: Codable, Equatable {
    case classic
    case custom(Bytes)
    case customStyle(version: Int, screenColors: [String], ghostColor: String, frame: String)
}
typealias Local = Icon<SwiftBytes.Data>
typealias Standard = Icon<Foundation.Data>
let encoder = TirolCodingHost.JSONEncoder()
let decoder = TirolCodingHost.JSONDecoder()
let reference = Foundation.JSONEncoder()
let reader = Foundation.JSONDecoder()

func compare(_ local: Local?, _ standard: Standard?) throws {
    let decoded = try reader.decode(Standard?.self, from: Foundation.Data(encoder.encode(local)))
    let back = try decoder.decode(Local?.self, from: SwiftBytes.Data(reference.encode(standard)))
    precondition(decoded == standard && back == local)
}
try compare(nil, nil)
try compare(.classic, .classic)
let bytes = (0..<4097).map { UInt8(truncatingIfNeeded: $0) }
try compare(.custom(.init(bytes)), .custom(.init(bytes)))
let colors = ["🪟", "a\u{0}b\n\"c"]
try compare(.customStyle(version: 1, screenColors: colors, ghostColor: "蓝", frame: "a"),
            .customStyle(version: 1, screenColors: colors, ghostColor: "蓝", frame: "a"))

func invalid<T: Decodable>(_ type: T.Type, _ text: String) {
    let a = try? reader.decode(type, from: Foundation.Data(text.utf8))
    let b = try? decoder.decode(type, from: SwiftBytes.Data(text.utf8))
    precondition(a == nil && b == nil, text)
}
for s in ["", "{", "[]", "null", "{}", #"{"unknown":{}}"#, #"{"custom":{"_0":"!"}}"#,
          #"{"classic":{},"custom":{"_0":""}}"#, #"{"classic":{}}x"#] { invalid(Local.self, s) }
invalid(Bool.self, "1")
invalid(Int.self, "true")
invalid(Int.self, "1.2")
invalid(UInt8.self, "256")
invalid(UInt.self, "-1")
invalid(String.self, "null")
for n in [Double.nan, Double.infinity, -Double.infinity] {
    precondition((try? encoder.encode(n)) == nil && (try? reference.encode(n)) == nil)
}

struct State<B: Codable & Equatable>: Codable, Equatable {
    let payload: B
    let tabs: [String?]
    let flags: [Bool]
    let limits: [Int64]
    init(_ payload: B, archive: Bool = false) {
        self.payload = payload
        tabs = archive ? ["α", "🍎"] : ["α", nil, "🍎"]
        flags = [false, true]
        limits = archive ? [.min, 42, .max] : [.min, 0, .max]
    }
}
let jsonState = State(SwiftBytes.Data(bytes))
let jsonExpected = State(Foundation.Data(bytes))
let decoded = try reader.decode(type(of: jsonExpected), from: Foundation.Data(encoder.encode(jsonState)))
let back = try decoder.decode(type(of: jsonState), from: SwiftBytes.Data(reference.encode(jsonExpected)))
precondition(decoded == jsonExpected && back == jsonState)

let plistState = try PropertyListDecoder().decode(type(of: jsonExpected), from: testPlistEncode(jsonState))
let plistBack = try testPlistDecode(type(of: jsonState), PropertyListEncoder().encode(jsonExpected))
precondition(plistState == jsonExpected && plistBack == jsonState)

// Compare both directions at the property list boundary. Linux lacks the
// keyed Codable methods, but supplies secure archives and a plist reference.
// Linux NSKeyedArchiver coalesces false with 0 and consumes "$null".
// Exercise those separately in JSON and keep this archive unambiguous.
let state = State(SwiftBytes.Data(bytes), archive: true)
let expected = State(Foundation.Data(bytes), archive: true)
let archive = NSKeyedArchiver(requiringSecureCoding: true)
try archive.encodeEncodable(state, forKey: "value")
let plist = try PropertyListEncoder().encode(expected)
archive.encode(try PropertyListSerialization.propertyList(from: plist, format: nil), forKey: "reference")
archive.encode(["wrong": 1], forKey: "bad")
let outer = try NSKeyedArchiver.archivedData(withRootObject: archive.encodedData, requiringSecureCoding: true)
let inner = try NSKeyedUnarchiver.unarchivedObject(ofClass: NSData.self, from: outer)!
let input = try NSKeyedUnarchiver(forReadingFrom: inner as Foundation.Data)
input.requiresSecureCoding = true
input.decodingFailurePolicy = .setErrorAndReturn
let classes: [AnyClass] = [NSDictionary.self, NSArray.self, NSString.self, NSNumber.self, NSData.self]
let graph = input.decodeObject(of: classes, forKey: "value")!
let result = try PropertyListDecoder().decode(type(of: expected), from:
    PropertyListSerialization.data(fromPropertyList: graph, format: .binary, options: 0))
precondition(result == expected)
for key in ["value", "reference"] {
    precondition(input.decodeDecodable(type(of: state), forKey: key) == state)
}
precondition(input.decodeDecodable(type(of: state), forKey: "bad") == nil)
input.finishDecoding()
print("PASS independent JSON and secure archive client against Foundation")
