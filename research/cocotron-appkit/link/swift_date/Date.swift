// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import CoreFoundation
import struct Foundation.Date
import class Foundation.NSDate
import class Foundation.DateFormatter
#else
import TirolDateInterop
#endif

public typealias TimeInterval = Double

public struct Date: Sendable, Comparable, Hashable, Codable, _ObjectiveCBridgeable {
    public let timeIntervalSinceReferenceDate: TimeInterval

    public init(timeIntervalSinceReferenceDate seconds: TimeInterval) {
        timeIntervalSinceReferenceDate = seconds
    }

    public init() {
        self.init(timeIntervalSinceReferenceDate: CFAbsoluteTimeGetCurrent())
    }

    public func timeIntervalSince(_ earlier: Date) -> TimeInterval {
        timeIntervalSinceReferenceDate - earlier.timeIntervalSinceReferenceDate
    }

    public func addingTimeInterval(_ seconds: TimeInterval) -> Date {
        Date(timeIntervalSinceReferenceDate: timeIntervalSinceReferenceDate + seconds)
    }

    public static func < (lhs: Date, rhs: Date) -> Bool {
        lhs.timeIntervalSinceReferenceDate < rhs.timeIntervalSinceReferenceDate
    }

    public static func > (lhs: Date, rhs: Date) -> Bool {
        lhs.timeIntervalSinceReferenceDate > rhs.timeIntervalSinceReferenceDate
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.singleValueContainer()
        self.init(timeIntervalSinceReferenceDate: try container.decode(Double.self))
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        try container.encode(timeIntervalSinceReferenceDate)
    }

    public func _bridgeToObjectiveC() -> NSDate {
        NSDate(timeIntervalSinceReferenceDate: timeIntervalSinceReferenceDate)
    }

    public static func _conditionallyBridgeFromObjectiveC(_ source: NSDate, result: inout Date?) -> Bool {
        result = Date(timeIntervalSinceReferenceDate: source.timeIntervalSinceReferenceDate)
        return true
    }

    public static func _forceBridgeFromObjectiveC(_ source: NSDate, result: inout Date?) {
        result = Date(timeIntervalSinceReferenceDate: source.timeIntervalSinceReferenceDate)
    }

    public static func _unconditionallyBridgeFromObjectiveC(_ source: NSDate?) -> Date {
        guard let source else { preconditionFailure("Expected a non-nil NSDate") }
        return Date(timeIntervalSinceReferenceDate: source.timeIntervalSinceReferenceDate)
    }

    public struct FormatStyle {
        public struct DateStyle: Sendable {
            fileprivate let rawValue: UInt
            public static let abbreviated = Self(rawValue: 2)
        }

        public struct TimeStyle: Sendable {
            fileprivate let rawValue: UInt
            public static let omitted = Self(rawValue: 0)
        }
    }

    public func formatted(date: FormatStyle.DateStyle, time: FormatStyle.TimeStyle) -> String {
        precondition(date.rawValue == 2 && time.rawValue == 0, "Unsupported date or time style")
        #if os(Linux)
        let formatter = DateFormatter()
        formatter.setLocalizedDateFormatFromTemplate("yMMMd")
        return formatter.string(from: _bridgeToObjectiveC() as Foundation.Date)
        #else
        guard let text = TirolDateAbbreviated(_bridgeToObjectiveC()) else {
            preconditionFailure("NSDateFormatter failed")
        }
        // Keep the owner of the borrowed UTF-8 buffer alive through the copy.
        return withExtendedLifetime(text) {
            guard let bytes = TirolDateUTF8(text) else { preconditionFailure("Date text has no UTF-8 form") }
            return String(cString: bytes)
        }
        #endif
    }
}
