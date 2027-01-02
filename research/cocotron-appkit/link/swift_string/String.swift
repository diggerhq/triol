// SPDX-License-Identifier: Apache-2.0
#if TIROL_STRING_HOST
import Foundation
#else
@_exported import TirolStringInterop
#endif

private func native<S: StringProtocol>(_ source: S) -> NSString {
    var units = Array(source.utf16)
    units.append(0)
    return units.withUnsafeBufferPointer { TSMake($0.baseAddress!, UInt($0.count - 1)) }
}

private func copied(_ source: NSString) -> String {
    let count = TSLength(source)
    if count == 0 { return "" }
    var units = [UInt16](repeating: 0, count: Int(count))
    units.withUnsafeMutableBufferPointer { TSCopy(source, $0.baseAddress!, count) }
    return String(decoding: units, as: UTF16.self)
}

#if !TIROL_STRING_HOST
extension String: _ObjectiveCBridgeable {
    public func _bridgeToObjectiveC() -> NSString { native(self) }
    public static func _forceBridgeFromObjectiveC(_ source: NSString, result: inout String?) {
        result = copied(source)
    }
    public static func _conditionallyBridgeFromObjectiveC(_ source: NSString, result: inout String?) -> Bool {
        result = copied(source)
        return true
    }
    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSString?) -> String {
        source.map(copied) ?? ""
    }
}

extension NSString {
    public convenience init(stringLiteral value: StaticString) {
        self.init(string: native(value.withUTF8Buffer { String(decoding: $0, as: UTF8.self) }))
    }
}
#endif

extension String {
    public init(_ source: NSString) { self = copied(source) }

    #if !TIROL_STRING_HOST
    public struct Encoding: Hashable, Sendable {
        public let rawValue: UInt
        public static var utf8: Self { Self(rawValue: 4) }
    }
    #endif
    public init?(cString bytes: UnsafePointer<Int8>, encoding: Encoding) {
        guard encoding == .utf8 else { return nil }
        self.init(validatingCString: bytes)
    }

    public init(format: __shared String, _ arguments: CVarArg...) {
        self = withVaList(arguments) { copied(TSFormat(native(format), $0)) }
    }
}

public struct CharacterSet {
    fileprivate let value: NSCharacterSet
    public static var whitespaces: Self { Self(value: TSWhitespace()) }
    public static var newlines: Self { Self(value: TSNewline()) }
    public static var whitespacesAndNewlines: Self { Self(value: TSBoth()) }
}

extension Range where Bound == String.Index {
    public init?(_ range: NSRange, in source: __shared String) {
        guard let result = stringBounds(range, source) else { return nil }
        self = result
    }
}

func stringBounds<S: StringProtocol>(_ range: NSRange, _ source: S) -> Range<String.Index>? {
    guard let start = Int(exactly: range.location), let count = Int(exactly: range.length),
          start >= 0, count >= 0 else { return nil }
    let units = source.utf16
    // Validate NSNotFound and oversized lengths before doing any index arithmetic.
    let length = units.count
    guard start <= length, count <= length - start else { return nil }
    let lower = units.index(units.startIndex, offsetBy: start)
    let upper = units.index(lower, offsetBy: count)
    guard let a = String.Index(lower, within: source),
          let b = String.Index(upper, within: source) else { return nil }
    return a..<b
}

// NSString offsets start at zero even when a Substring uses its parent's indices.
private func offsets<S: StringProtocol>(_ bounds: Range<String.Index>?, _ source: S) -> NSRange {
    let units = source.utf16
    let range = bounds ?? source.startIndex..<source.endIndex
    return NSRange(location: numericCast(units.distance(from: units.startIndex, to: range.lowerBound)),
                   length: numericCast(units.distance(from: range.lowerBound, to: range.upperBound)))
}

extension StringProtocol {
    public var capitalized: String { copied(TSCapital(native(self))) }

    public func lengthOfBytes(using encoding: String.Encoding) -> Int {
        Int(TSByteCount(native(self), encoding.rawValue))
    }

    public func components(separatedBy set: CharacterSet) -> [String] {
        let parts = TSSplit(native(self), set.value)
        return (0..<TSCount(parts)).map { copied(TSPart(parts, $0)) }
    }

    public func trimmingCharacters(in set: CharacterSet) -> String {
        copied(TSTrim(native(self), set.value))
    }

    public func caseInsensitiveCompare<S: StringProtocol>(_ other: S) -> NSComparisonResult {
        TSCompare(native(self), native(other), false)
    }

    public func localizedCaseInsensitiveCompare<S: StringProtocol>(_ other: S) -> NSComparisonResult {
        TSCompare(native(self), native(other), true)
    }

    public func localizedCaseInsensitiveContains<S: StringProtocol>(_ other: S) -> Bool {
        !other.isEmpty && TSContains(native(self), native(other), true)
    }

    public func contains<S: StringProtocol>(_ other: S) -> Bool {
        !other.isEmpty && TSContains(native(self), native(other), false)
    }

    public func replacingOccurrences<T: StringProtocol, R: StringProtocol>(
        of target: T, with replacement: R, options: NSStringCompareOptions = [],
        range: Range<String.Index>? = nil
    ) -> String {
        copied(TSReplace(native(self), native(target), native(replacement), options, offsets(range, self)))
    }

    public func range<S: StringProtocol>(
        of needle: S, options: NSStringCompareOptions = [], range: Range<String.Index>? = nil,
        locale: Locale? = nil
    ) -> Range<String.Index>? {
        guard !needle.isEmpty else { return nil }
        let match = TSFind(native(self), native(needle), options, offsets(range, self), locale?._bridgeToObjectiveC())
        return stringBounds(match, self)
    }
}
