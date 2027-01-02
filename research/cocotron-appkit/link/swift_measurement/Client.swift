// SPDX-License-Identifier: Apache-2.0
import Foundation
import MeasureProbe

for count in [-1.25, 0, 0.5, 999, 1000, 1001, 61234.375] {
    var sample = MeasureProbe.Measurement(value: count, unit: UnitDuration.milliseconds)
    let original = sample
    let native = Foundation.Measurement(value: count, unit: UnitDuration.milliseconds)
    let boxed = sample._bridgeToObjectiveC()
    sample.value += 2
    precondition(sample.value == count + 2 && original.value == count)
    precondition(boxed.doubleValue == count && boxed.unit == native.unit)
    precondition(boxed.converting(to: UnitDuration.seconds).value == native.converted(to: .seconds).value)
}
let distance = MeasureProbe.Measurement(value: 1250, unit: UnitLength.meters)
precondition(distance._bridgeToObjectiveC().converting(to: UnitLength.kilometers).value == 1.25)
print("generic units, copies, fractional milliseconds and NSMeasurement conversion passed")
let reply = "1,001\u{202f}ms\0tail"
let sink = RecordingFormatter(reply: reply)
for count in [1000.0, 1001.0] {
    let value = MeasureProbe.Measurement(value: count, unit: UnitDuration.milliseconds)
    precondition(sink.string(from: value) == reply)
    precondition(sink.received?.doubleValue == count && sink.received?.unit == UnitDuration.milliseconds)
}
print("formatter forwarding and length-delimited UTF-8 passed")
