// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import Foundation
import struct SwiftBytes.Data
#else
import TirolCoding
import TirolDataInterop
#endif

// A child has stable reference identity even when a nested container is
// copied. Materialize the Foundation graph only after Encodable returns.
final class CodingOutput: Encoder, SingleValueEncodingContainer {
    let codingPath: [CodingKey]
    let userInfo: [CodingUserInfoKey: Any] = [:]
    let plist: Bool
    private enum Kind { case empty, scalar(NSObject), array, object }
    private var kind = Kind.empty
    private var fields: [String: CodingOutput] = [:]
    private var items: [CodingOutput] = []

    init(_ path: [CodingKey] = [], plist: Bool) {
        self.codingPath = path
        self.plist = plist
    }

    func finish() throws -> NSObject {
        guard codingPath.count < 256 else { throw invalid("Excessive nesting") }
        switch kind {
        case .scalar(let value): return value
        case .array: return wireArray(try items.map { try $0.finish() })
        case .object: return wireObject(try fields.mapValues { try $0.finish() })
        case .empty: throw invalid("No value encoded")
        }
    }

    private func invalid(_ reason: String) -> EncodingError {
        .invalidValue("value", .init(codingPath: codingPath, debugDescription: reason))
    }

    func container<Key: CodingKey>(keyedBy: Key.Type) -> KeyedEncodingContainer<Key> {
        kind = .object
        return KeyedEncodingContainer(OutputFields<Key>(base: self))
    }

    func unkeyedContainer() -> UnkeyedEncodingContainer {
        kind = .array
        return OutputItems(base: self)
    }

    func singleValueContainer() -> SingleValueEncodingContainer { self }
    func encodeNil() throws { kind = .scalar(wireNull(plist)) }

    func encode<T: Encodable>(_ value: T) throws {
        guard codingPath.count < 256 else { throw invalid("Excessive nesting") }
        switch value {
        case let x as Data: kind = .scalar(wireBytes(x, plist))
        case let x as String: kind = .scalar(wireString(x))
        case let x as Bool: kind = .scalar(wireBool(x))
        case let x as Float:
            guard x.isFinite else { throw invalid("Nonfinite float") }
            kind = .scalar(wireFloat(x))
        case let x as Double:
            guard x.isFinite else { throw invalid("Nonfinite double") }
            kind = .scalar(wireDouble(x))
        case let x as any BinaryInteger:
            if let signed = Int64(exactly: x) { kind = .scalar(wireInt(signed)) }
            else if let unsigned = UInt64(exactly: x) { kind = .scalar(wireUInt(unsigned)) }
            else { throw invalid("Integer out of range") }
        default: try value.encode(to: self)
        }
    }

    fileprivate func field(_ key: CodingKey) -> CodingOutput {
        let child = CodingOutput(codingPath + [key], plist: plist)
        fields[key.stringValue] = child
        return child
    }
    fileprivate var count: Int { items.count }
    fileprivate func next() -> CodingOutput {
        let child = CodingOutput(codingPath + [CodingPosition(intValue: count)], plist: plist)
        items.append(child)
        return child
    }
}

struct CodingPosition: CodingKey {
    let stringValue: String
    let intValue: Int?
    init(intValue: Int) { self.intValue = intValue; stringValue = "Index \(intValue)" }
    init(stringValue: String) { self.stringValue = stringValue; intValue = nil }
}

private struct OutputFields<Key: CodingKey>: KeyedEncodingContainerProtocol {
    let base: CodingOutput
    var codingPath: [CodingKey] { base.codingPath }
    func encodeNil(forKey key: Key) throws { try base.field(key).encodeNil() }
    func encode<T: Encodable>(_ value: T, forKey key: Key) throws { try base.field(key).encode(value) }
    func nestedContainer<K: CodingKey>(keyedBy type: K.Type, forKey key: Key) -> KeyedEncodingContainer<K> {
        base.field(key).container(keyedBy: type)
    }
    func nestedUnkeyedContainer(forKey key: Key) -> UnkeyedEncodingContainer {
        base.field(key).unkeyedContainer()
    }
    func superEncoder() -> Encoder { base.field(CodingPosition(stringValue: "super")) }
    func superEncoder(forKey key: Key) -> Encoder { base.field(key) }
}

private struct OutputItems: UnkeyedEncodingContainer {
    let base: CodingOutput
    var codingPath: [CodingKey] { base.codingPath }
    var count: Int { base.count }
    func encodeNil() throws { try base.next().encodeNil() }
    func encode<T: Encodable>(_ value: T) throws { try base.next().encode(value) }
    func nestedContainer<K: CodingKey>(keyedBy type: K.Type) -> KeyedEncodingContainer<K> {
        base.next().container(keyedBy: type)
    }
    func nestedUnkeyedContainer() -> UnkeyedEncodingContainer { base.next().unkeyedContainer() }
    func superEncoder() -> Encoder { base.next() }
}

open class JSONEncoder {
    public init() {}
    open func encode<T: Encodable>(_ value: T) throws -> Data {
        let output = CodingOutput(plist: false)
        try output.encode(value)
        return try wireJSON(output.finish())
    }
}
