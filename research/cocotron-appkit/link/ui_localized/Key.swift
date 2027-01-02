// SPDX-License-Identifier: Apache-2.0

public protocol _FormatSpecifiable {
    func _formattedInteger(_ specifier: String) -> String?
}

extension Int: _FormatSpecifiable {
    public func _formattedInteger(_ specifier: String) -> String? {
        switch specifier {
        case "%d", "%i", "%ld", "%lld", "%zd": String(self)
        default: nil
        }
    }
}

extension UInt: _FormatSpecifiable {
    public func _formattedInteger(_ specifier: String) -> String? {
        switch specifier {
        case "%u", "%lu", "%llu", "%zu": String(self)
        case "%x", "%llx": String(self, radix: 16)
        case "%X", "%llX": String(self, radix: 16, uppercase: true)
        default: nil
        }
    }
}

@frozen public struct LocalizedStringKey: ExpressibleByStringInterpolation {
    @usableFromInline internal struct Argument {
        let specifier: String
        let value: any _FormatSpecifiable
    }

    public struct StringInterpolation: StringInterpolationProtocol {
        fileprivate var key = ""
        fileprivate var arguments: [Argument] = []

        public init(literalCapacity: Int, interpolationCount: Int) {
            key.reserveCapacity(literalCapacity)
            arguments.reserveCapacity(interpolationCount)
        }

        public mutating func appendLiteral(_ literal: String) {
            for scalar in literal.unicodeScalars {
                if scalar == "%" { key.append("%") }
                key.unicodeScalars.append(scalar)
            }
        }

        public mutating func appendInterpolation<T: _FormatSpecifiable>(_ value: T, specifier: String) {
            key += specifier
            arguments.append(Argument(specifier: specifier, value: value))
        }
    }

    private let key: String
    @_spi(Tirol) public var lookupKey: String { key }
    private let interpolated: Bool
    private let arguments: [Argument]

    public init(stringLiteral value: String) {
        key = value
        interpolated = false
        arguments = []
    }

    public init(stringInterpolation value: StringInterpolation) {
        key = value.key
        interpolated = true
        arguments = value.arguments
    }

    // Accept the original specifier or its positional form, never a C format string.
    @_spi(Tirol) public func resolved(using lookup: (String) -> String?) -> String? {
        let translation = lookup(lookupKey) ?? lookupKey
        guard interpolated else { return translation }
        var formatted: [String] = []
        for argument in arguments {
            guard argument.specifier.first == "%",
                  let value = argument.value._formattedInteger(argument.specifier)
            else { return nil }
            formatted.append(value)
        }
        var rest = translation.utf8[...]
        var bytes: [UInt8] = []
        var next = 0
        var positional: Bool?
        while let byte = rest.popFirst() {
            guard byte == 37 else { bytes.append(byte); continue }
            if rest.first == 37 {
                bytes.append(37)
                rest = rest.dropFirst()
                continue
            }
            let digits = rest.prefix { $0 >= 48 && $0 <= 57 }
            let indexed = !digits.isEmpty
            if let positional, positional != indexed { return nil }
            positional = indexed
            let index: Int
            if indexed {
                rest = rest.dropFirst(digits.count)
                guard rest.popFirst() == 36,
                      let number = Int(String(decoding: digits, as: UTF8.self)), number > 0
                else { return nil }
                index = number - 1
            } else {
                index = next
                next += 1
            }
            guard arguments.indices.contains(index) else { return nil }
            let argument = arguments[index]
            let suffix = argument.specifier.utf8.dropFirst()
            guard rest.starts(with: suffix) else { return nil }
            bytes.append(contentsOf: formatted[index].utf8)
            rest = rest.dropFirst(suffix.count)
        }
        return String(decoding: bytes, as: UTF8.self)
    }
}
