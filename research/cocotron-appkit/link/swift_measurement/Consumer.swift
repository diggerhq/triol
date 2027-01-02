// SPDX-License-Identifier: Apache-2.0
import Foundation

public struct Sample {
    public let time: Measurement<UnitDuration>
}

public func display(_ milliseconds: UInt64) -> String {
    let measure = Measurement(value: Double(milliseconds), unit: UnitDuration.milliseconds)
    let formatter = MeasurementFormatter()
    formatter.unitOptions = milliseconds > 1000 ? 2 : 1
    formatter.locale = Locale(identifier: "en_US")._bridgeToObjectiveC()
    return formatter.string(from: measure)
}

#if MEASUREMENT_GUEST_TEST
@main
struct Guest {
    static func main() {
        precondition(display(1) == "1 ms")
        precondition(display(1000) == "1,000 ms")
        precondition(display(1001) == "1,001 ms")
        print("Measurement boundary passed")
    }
}
#endif
