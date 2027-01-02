// SPDX-License-Identifier: Apache-2.0
import Foundation
import TestDates
import Glibc

typealias Value = TestDates.Date
typealias Reference = Foundation.Date
func realtime() -> Double {
    var ts = timespec()
    precondition(clock_gettime(CLOCK_REALTIME, &ts) == 0)
    return Double(ts.tv_sec) - 978307200 + Double(ts.tv_nsec) / 1e9
}

let before = realtime()
let now = Value()
let after = realtime()
precondition((before - 0.000002 ... after + 0.000002).contains(now.timeIntervalSinceReferenceDate))
let encoder = JSONEncoder()
let decoder = JSONDecoder()
for seconds in [-978307200.0, -0.625, 0, 0.125, 730555200.875, 2147483648.25] {
    let date = Value(timeIntervalSinceReferenceDate: seconds)
    let native = Reference(timeIntervalSinceReferenceDate: seconds)
    let later = date.addingTimeInterval(1.25)
    precondition(date < later && later > date && !(date > date) && !(date < date))
    precondition(later.timeIntervalSince(date) == 1.25 && date.timeIntervalSince(later) == -1.25)
    precondition(later.addingTimeInterval(-1.25) == date)
    precondition(date.formatted(date: .abbreviated, time: .omitted)
                 == native.formatted(date: .abbreviated, time: .omitted))
    let boxed = date._bridgeToObjectiveC()
    precondition(boxed.timeIntervalSinceReferenceDate == seconds)
    let other = NSDate(timeIntervalSinceReferenceDate: seconds)
    precondition(Value._unconditionallyBridgeFromObjectiveC(other) == date)
    var result: Value?
    precondition(Value._conditionallyBridgeFromObjectiveC(other, result: &result) && result == date)
    Value._forceBridgeFromObjectiveC(later._bridgeToObjectiveC(), result: &result)
    precondition(result == later)
    let bytes = try encoder.encode(date)
    let expected = try encoder.encode(native)
    let decoded = try decoder.decode(Value.self, from: expected)
    precondition(bytes == expected && decoded == date)
}
do {
    _ = try decoder.decode(Value.self, from: Data("\"2001-01-01\"".utf8))
    preconditionFailure("unexpected string date")
} catch DecodingError.typeMismatch { }
print("clock, arithmetic, ordering, Codable, NSDate and abbreviated dates passed")
