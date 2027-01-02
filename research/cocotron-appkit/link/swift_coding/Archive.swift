// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import Foundation
#else
import TirolCoding
import TirolDataInterop
#endif

extension NSKeyedArchiver {
    public func encodeEncodable<T: Encodable>(_ value: T, forKey key: String) throws {
        let output = CodingOutput(plist: true)
        try output.encode(value)
        let graph = try output.finish()
        #if os(Linux)
        encode(graph, forKey: key)
        #else
        TCEncode(self, graph, wireKey(key))
        #endif
    }
}

extension NSKeyedUnarchiver {
    public func decodeDecodable<T: Decodable>(_ type: T.Type, forKey key: String) -> T? {
        #if os(Linux)
        let allowed: [AnyClass] = [NSArray.self, NSDictionary.self, NSString.self,
                                   NSNumber.self, NSData.self, NSDate.self]
        guard let graph = decodeObject(of: allowed, forKey: key) as? NSObject else { return nil }
        #else
        guard let graph = TCPropertyList(self, wireKey(key)) else { return nil }
        #endif
        return try? CodingInput(value: graph, plist: true).decode(type)
    }

    #if !os(Linux)
    public static func unarchivedObject<T: NSObject & NSCoding>(ofClass cls: T.Type,
                                                               from data: Data) throws -> T? {
        var failed = false
        let object = TCRoot(cls, data._bridgeToObjectiveC(), &failed)
        if failed { throw DecodingError.dataCorrupted(.init(codingPath: [], debugDescription: "Invalid archive")) }
        return object as? T
    }
    #endif
}

#if !os(Linux)
extension NSCoder {
    public func decodeObject<T: NSObject & NSCoding>(of cls: T.Type, forKey key: String) -> T? {
        TCDecode(self, cls, wireKey(key)) as? T
    }
}
#endif
