// SPDX-License-Identifier: Apache-2.0
import Foundation

public func observe(_ other: Date) -> (Double, String, Bool) {
    let now = Date()
    let earlier = now.addingTimeInterval(-1.25)
    let restored = Date._unconditionallyBridgeFromObjectiveC(earlier._bridgeToObjectiveC())
    return (now.timeIntervalSince(restored), other.formatted(date: .abbreviated, time: .omitted),
            now > restored && restored < now)
}

public func persist(_ date: Date) -> (any Codable & _ObjectiveCBridgeable, Double) {
    (date, date.timeIntervalSinceReferenceDate)
}

public struct Entry {
    public let created: Date
}
