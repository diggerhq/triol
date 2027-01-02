// SPDX-License-Identifier: Apache-2.0
import Foundation

func notice(_ duration: Duration) -> String {
    let style: Duration.UnitsFormatStyle = .units(
        allowed: [.hours, .minutes, .seconds, .milliseconds],
        width: .abbreviated, fractionalPart: .hide)
    #if REFERENCE
    return duration.formatted(style.locale(Locale(identifier: "en_US")))
    #else
    return duration.formatted(style)
    #endif
}

for n: Int64 in [0, 1, 499999, 500000, 500001, 1500000, 2500000, 999500000,
                 59999500000, 3600000000000, 3661234567890, 3600000000000000,
                 -500000, -1500000, -61000500000, 7322000000000] {
    print(notice(.nanoseconds(n)))
}

let minute: Duration.UnitsFormatStyle = .units(
    allowed: [.minutes, .seconds], width: .abbreviated,
    maximumUnitCount: 1, valueLength: 2, fractionalPart: .hide)
let seconds: Duration.UnitsFormatStyle = .units(allowed: [.seconds], width: .abbreviated)
#if REFERENCE
let english = Locale(identifier: "en_US")
print(Duration.seconds(125).formatted(minute.locale(english)))
print(Duration.milliseconds(3500).formatted(seconds.locale(english)))
#else
print(Duration.seconds(125).formatted(minute))
print(Duration.milliseconds(3500).formatted(seconds))
precondition(notice(Duration(secondsComponent: 0, attosecondsComponent: 500_000_000_000_001)) == "1 ms")
precondition(notice(Duration(secondsComponent: 0, attosecondsComponent: 499_999_999_999_999)) == "0 ms")
precondition(Duration.seconds(1).formatted(.units(allowed: [], width: .abbreviated)) == "")
#endif
