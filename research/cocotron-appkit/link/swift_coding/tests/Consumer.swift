// SPDX-License-Identifier: Apache-2.0
import Foundation
import TirolCoding

public func roundTrip<T: Codable>(_ value: T) throws -> T {
    let data = try JSONEncoder().encode(value)
    return try JSONDecoder().decode(T.self, from: data)
}

public func encode<T: Encodable>(_ value: T, _ coder: NSKeyedArchiver) throws {
    try coder.encodeEncodable(value, forKey: "value")
}

public func decode<T: Decodable>(_ type: T.Type, _ coder: NSKeyedUnarchiver) -> T? {
    coder.decodeDecodable(type, forKey: "value")
}

public func root<T: NSObject & NSCoding>(_ type: T.Type, _ bytes: Data) throws -> T? {
    try NSKeyedUnarchiver.unarchivedObject(ofClass: type, from: bytes)
}

public func item<T: NSObject & NSCoding>(_ type: T.Type, _ coder: NSCoder) -> T? {
    coder.decodeObject(of: type, forKey: "data")
}
