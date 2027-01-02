// SPDX-License-Identifier: Apache-2.0
// Keep both values resilient. The client allocates them via value witnesses.
public protocol CustomLocalizedStringResourceConvertible {
    var localizedStringResource: LocalizedStringResource { get }
}

extension String {
    public struct LocalizationValue: Sendable {
        public struct StringInterpolation: StringInterpolationProtocol, Sendable {
            fileprivate var format = ""
            fileprivate var arguments: [String] = []

            public init(literalCapacity: Int, interpolationCount: Int) {
                format.reserveCapacity(literalCapacity)
                arguments.reserveCapacity(interpolationCount)
            }

            public mutating func appendLiteral(_ literal: String) {
                for scalar in literal.unicodeScalars {
                    if scalar == "%" { format.append("%") }
                    format.unicodeScalars.append(scalar)
                }
            }

            public mutating func appendInterpolation(_ argument: String) {
                format += "%@"
                arguments.append(argument)
            }
        }

        fileprivate let format: String
        fileprivate let interpolated: Bool
        fileprivate let arguments: [String]
    }
}

public struct LocalizedStringResource: ExpressibleByStringInterpolation, Sendable,
    CustomLocalizedStringResourceConvertible {
    public let key: String
    public let defaultValue: String.LocalizationValue

    public init(stringLiteral value: String) {
        key = value
        defaultValue = .init(format: value, interpolated: false, arguments: [])
    }

    public init(stringInterpolation value: String.LocalizationValue.StringInterpolation) {
        key = value.format
        defaultValue = .init(format: value.format, interpolated: true, arguments: value.arguments)
    }

    public var localizedStringResource: Self { self }

    // Resolve only on demand. Never pass user data to a format-string API.
    // Support sequential String slots. Reject malformed translations.
    public func resolve(using lookup: (String) -> String?) -> String? {
        let format = lookup(key) ?? defaultValue.format
        let arguments = defaultValue.arguments
        if !defaultValue.interpolated { return format }
        var result = ""
        var slot = 0
        var scalars = format.unicodeScalars.makeIterator()
        while let scalar = scalars.next() {
            if scalar != "%" {
                result.unicodeScalars.append(scalar)
                continue
            }
            switch scalars.next() {
            case "%": result.append("%")
            case "@" where slot < arguments.count:
                result += arguments[slot]
                slot += 1
            default: return nil
            }
        }
        return slot == arguments.count ? result : nil
    }
}
