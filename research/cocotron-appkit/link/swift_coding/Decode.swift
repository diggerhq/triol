// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import Foundation
import struct SwiftBytes.Data
#else
import TirolCoding
#endif

struct CodingInput: Decoder, SingleValueDecodingContainer {
    let value: NSObject
    let plist: Bool
    var codingPath: [CodingKey] = []
    let userInfo: [CodingUserInfoKey: Any] = [:]

    func child(_ key: CodingKey, _ object: NSObject) throws -> Self {
        guard codingPath.count < 255 else {
            throw DecodingError.dataCorrupted(.init(codingPath: codingPath, debugDescription: "Excessive nesting"))
        }
        return Self(value: object, plist: plist, codingPath: codingPath + [key])
    }

    func mismatch(_ type: Any.Type) -> DecodingError {
        .typeMismatch(type, .init(codingPath: codingPath, debugDescription: "Unexpected value"))
    }

    func container<Key: CodingKey>(keyedBy type: Key.Type) throws -> KeyedDecodingContainer<Key> {
        guard let fields = readObject(value) else { throw mismatch([String: Any].self) }
        return KeyedDecodingContainer(InputFields<Key>(base: self, fields: fields))
    }

    func unkeyedContainer() throws -> UnkeyedDecodingContainer {
        guard let items = readArray(value) else { throw mismatch([Any].self) }
        return InputItems(base: self, items: items)
    }

    func singleValueContainer() throws -> SingleValueDecodingContainer { self }
    func decodeNil() -> Bool { readNull(value, plist) }

    private func integer<T: FixedWidthInteger>(_ type: T.Type) -> T? {
        guard let text = readNumber(value) else { return nil }
        if let n = T(text) { return n }
        guard text.contains(".") || text.contains("e") || text.contains("E"),
              let d = Double(text), d.isFinite else { return nil }
        return T(exactly: d)
    }

    func decode<T: Decodable>(_ type: T.Type) throws -> T {
        let result: Any?
        switch type {
        case is Data.Type: result = readBytes(value, plist)
        case is String.Type: result = readString(value)
        case is Bool.Type: result = readBool(value)
        case is Int.Type: result = integer(Int.self)
        case is Int8.Type: result = integer(Int8.self)
        case is Int16.Type: result = integer(Int16.self)
        case is Int32.Type: result = integer(Int32.self)
        case is Int64.Type: result = integer(Int64.self)
        case is UInt.Type: result = integer(UInt.self)
        case is UInt8.Type: result = integer(UInt8.self)
        case is UInt16.Type: result = integer(UInt16.self)
        case is UInt32.Type: result = integer(UInt32.self)
        case is UInt64.Type: result = integer(UInt64.self)
        case is Int128.Type: result = integer(Int128.self)
        case is UInt128.Type: result = integer(UInt128.self)
        case is Float.Type:
            guard let s = readNumber(value), let f = Float(s), f.isFinite else { throw mismatch(type) }
            result = f
        case is Double.Type:
            guard let s = readNumber(value), let f = Double(s), f.isFinite else { throw mismatch(type) }
            result = f
        default: return try T(from: self)
        }
        guard let typed = result as? T else { throw mismatch(type) }
        return typed
    }
}

private struct InputFields<Key: CodingKey>: KeyedDecodingContainerProtocol {
    let base: CodingInput
    let fields: [String: NSObject]
    var codingPath: [CodingKey] { base.codingPath }
    var allKeys: [Key] { fields.keys.compactMap(Key.init(stringValue:)) }
    func contains(_ key: Key) -> Bool { fields[key.stringValue] != nil }
    private func input(_ key: CodingKey) throws -> CodingInput {
        guard let child = fields[key.stringValue] else {
            throw DecodingError.keyNotFound(key, .init(codingPath: codingPath, debugDescription: "Missing field"))
        }
        return try base.child(key, child)
    }
    func decodeNil(forKey key: Key) throws -> Bool { try input(key).decodeNil() }
    func decode<T: Decodable>(_ type: T.Type, forKey key: Key) throws -> T {
        try input(key).decode(type)
    }
    func nestedContainer<K: CodingKey>(keyedBy type: K.Type, forKey key: Key) throws -> KeyedDecodingContainer<K> {
        try input(key).container(keyedBy: type)
    }
    func nestedUnkeyedContainer(forKey key: Key) throws -> UnkeyedDecodingContainer {
        try input(key).unkeyedContainer()
    }
    func superDecoder() throws -> Decoder { try input(CodingPosition(stringValue: "super")) }
    func superDecoder(forKey key: Key) throws -> Decoder { try input(key) }
}

private struct InputItems: UnkeyedDecodingContainer {
    let base: CodingInput
    let items: [NSObject]
    var codingPath: [CodingKey] { base.codingPath }
    var currentIndex = 0
    var count: Int? { items.count }
    var isAtEnd: Bool { currentIndex == items.count }
    private func peek() throws -> CodingInput {
        guard !isAtEnd else {
            throw DecodingError.valueNotFound(Any.self, .init(codingPath: codingPath, debugDescription: "End of array"))
        }
        return try base.child(CodingPosition(intValue: currentIndex), items[currentIndex])
    }
    mutating func decodeNil() throws -> Bool {
        guard try peek().decodeNil() else { return false }
        currentIndex += 1
        return true
    }
    mutating func decode<T: Decodable>(_ type: T.Type) throws -> T {
        let result = try peek().decode(type)
        currentIndex += 1
        return result
    }
    mutating func nestedContainer<K: CodingKey>(keyedBy type: K.Type) throws -> KeyedDecodingContainer<K> {
        let result = try peek().container(keyedBy: type)
        currentIndex += 1
        return result
    }
    mutating func nestedUnkeyedContainer() throws -> UnkeyedDecodingContainer {
        let result = try peek().unkeyedContainer()
        currentIndex += 1
        return result
    }
    mutating func superDecoder() throws -> Decoder {
        let result = try peek()
        currentIndex += 1
        return result
    }
}

open class JSONDecoder {
    public init() {}
    open func decode<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
        try CodingInput(value: readJSON(data), plist: false).decode(type)
    }
}
