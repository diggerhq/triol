// SPDX-License-Identifier: Apache-2.0
// Foundation value subset. Keep the public byte tuple and the shared String
// parameter so Swift emits the same accessor and initializer as Foundation.
public typealias uuid_t = (
    UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8,
    UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8, UInt8
)

public struct UUID: Sendable, Hashable, CustomStringConvertible, Codable {
    public let uuid: uuid_t

    public init(uuid: uuid_t) {
        self.uuid = uuid
    }

    public init() {
        var generator = SystemRandomNumberGenerator()
        var bytes: uuid_t = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
        // The tuple is 16 consecutive UInt8 values. The temporary buffer never escapes.
        withUnsafeMutableBytes(of: &bytes) { buffer in
            for offset in [0, 8] {
                let word = generator.next()
                for i in 0..<8 {
                    buffer[offset + i] = UInt8(truncatingIfNeeded: word >> (8 * i))
                }
            }
            buffer[6] = (buffer[6] & 0x0f) | 0x40
            buffer[8] = (buffer[8] & 0x3f) | 0x80
        }
        uuid = bytes
    }

    private static func digit(_ byte: UInt8) -> UInt8? {
        switch byte {
        case 48...57: return byte - 48
        case 65...70: return byte - 55
        case 97...102: return byte - 87
        default: return nil
        }
    }

    public init?(uuidString text: __shared String) {
        var input = text.utf8.makeIterator()
        var bytes: uuid_t = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)
        let valid = withUnsafeMutableBytes(of: &bytes) { buffer in
            for i in buffer.indices {
                if i == 4 || i == 6 || i == 8 || i == 10 {
                    guard input.next() == 45 else { return false }
                }
                guard let a = input.next(), let high = Self.digit(a),
                      let b = input.next(), let low = Self.digit(b) else { return false }
                buffer[i] = high << 4 | low
            }
            return input.next() == nil
        }
        guard valid else { return nil }
        uuid = bytes
    }

    public var uuidString: String {
        let hex = Array("0123456789ABCDEF".utf8)
        var result = [UInt8]()
        result.reserveCapacity(36)
        withUnsafeBytes(of: uuid) { bytes in
            for (i, byte) in bytes.enumerated() {
                if i == 4 || i == 6 || i == 8 || i == 10 { result.append(45) }
                result.append(hex[Int(byte >> 4)])
                result.append(hex[Int(byte & 15)])
            }
        }
        return String(decoding: result, as: UTF8.self)
    }

    public var description: String { uuidString }

    public static func == (lhs: UUID, rhs: UUID) -> Bool {
        withUnsafeBytes(of: lhs.uuid) { left in
            withUnsafeBytes(of: rhs.uuid) { right in left.elementsEqual(right) }
        }
    }

    public func hash(into hasher: inout Hasher) {
        withUnsafeBytes(of: uuid) { hasher.combine(bytes: $0) }
    }

    public func encode(to encoder: Encoder) throws {
        var value = encoder.singleValueContainer()
        try value.encode(uuidString)
    }

    public init(from decoder: Decoder) throws {
        let value = try decoder.singleValueContainer()
        let text = try value.decode(String.self)
        guard let parsed = UUID(uuidString: text) else {
            throw DecodingError.dataCorruptedError(in: value, debugDescription: "Invalid UUID string")
        }
        self = parsed
    }
}
