// SPDX-License-Identifier: Apache-2.0
import ColorKit

// Narrow Date for this source-built client's stand-in Foundation only, as
// URL.swift is: seconds since 2001-01-01 UTC, read from CoreFoundation.
public struct Date: Comparable, Hashable, Sendable {
    public let timeIntervalSinceReferenceDate: Double
    public init(timeIntervalSinceReferenceDate: Double) {
        self.timeIntervalSinceReferenceDate = timeIntervalSinceReferenceDate
    }
    public init() { self.init(timeIntervalSinceReferenceDate: CFAbsoluteTimeGetCurrent()) }
    public func addingTimeInterval(_ interval: Double) -> Date {
        Date(timeIntervalSinceReferenceDate: timeIntervalSinceReferenceDate + interval)
    }
    public func timeIntervalSince(_ date: Date) -> Double {
        timeIntervalSinceReferenceDate - date.timeIntervalSinceReferenceDate
    }
    public static func < (a: Date, b: Date) -> Bool {
        a.timeIntervalSinceReferenceDate < b.timeIntervalSinceReferenceDate
    }
}
