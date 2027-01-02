// SPDX-License-Identifier: Apache-2.0
// The generic formatting surface used by Ghostty's command notification.
public protocol FormatStyle<FormatInput, FormatOutput> {
    associatedtype FormatInput
    associatedtype FormatOutput
    func format(_ value: FormatInput) -> FormatOutput
}

extension Duration {
    public func formatted<S: FormatStyle>(_ style: S) -> S.FormatOutput where S.FormatInput == Self {
        style.format(self)
    }

    public struct UnitsFormatStyle: FormatStyle, Sendable {
        public struct Unit: Hashable, Sendable {
            fileprivate let secondsPerUnit: UInt64
            fileprivate let suffix: String
            public static var hours: Self { .init(secondsPerUnit: 3600, suffix: "hr") }
            public static var minutes: Self { .init(secondsPerUnit: 60, suffix: "min") }
            public static var seconds: Self { .init(secondsPerUnit: 1, suffix: "sec") }
            public static var milliseconds: Self { .init(secondsPerUnit: 0, suffix: "ms") }
        }

        public struct UnitWidth: Sendable {
            public static var abbreviated: Self { .init() }
        }

        public struct ZeroValueUnitsDisplayStrategy: Sendable {
            public static var hide: Self { .init() }
        }

        public struct FractionalPartDisplayStrategy: Sendable {
            public static var hide: Self { .init() }
        }

        fileprivate let allowed: Set<Unit>
        fileprivate let limit: Int?
        fileprivate let length: Int?

        // Round once, before splitting the units. Duration stores signed
        // attoseconds, so even exact half-millisecond ties need no Double.
        private func rounded(_ parts: (seconds: Int64, attoseconds: Int64), to unit: Unit)
            -> (seconds: UInt64, ms: UInt64) {
            let seconds = parts.seconds.magnitude
            let fraction = parts.attoseconds.magnitude
            let scale: UInt64 = 1_000_000_000_000_000
            if unit == .milliseconds {
                let whole = fraction / scale
                let tail = fraction % scale
                let up = tail > scale / 2 || (tail == scale / 2 && whole % 2 == 1)
                let ms = whole + (up ? 1 : 0)
                return (seconds + ms / 1000, ms % 1000)
            }
            let size = unit.secondsPerUnit
            let whole = seconds / size
            let halfSecond = 500 * scale
            let twice = 2 * (seconds % size) + fraction / halfSecond
            let up = twice > size || (twice == size && (fraction % halfSecond != 0 || whole % 2 == 1))
            return ((whole + (up ? 1 : 0)) * size, 0)
        }

        private func number(_ digits: String) -> String {
            let padding = min(64, max(0, length ?? 0))
            let padded = String(repeating: "0", count: max(0, padding - digits.count)) + digits
            var result = ""
            var remaining = padded.count
            for digit in padded {
                if !result.isEmpty && remaining % 3 == 0 { result += "," }
                result.append(digit)
                remaining -= 1
            }
            return result
        }

        public func format(_ value: Duration) -> String {
            let ordered: [Unit] = [.hours, .minutes, .seconds, .milliseconds]
            let units = ordered.filter { allowed.contains($0) }
            guard let last = units.last else { return "" }
            let parts = value.components
            let total = rounded(parts, to: last)
            var seconds = total.seconds
            var fields: [String] = []
            for unit in units {
                let size = unit.secondsPerUnit
                let count = size == 0 ? total.ms : seconds / size
                if count == 0 && !(unit == last && fields.isEmpty) { continue }
                if let limit, fields.count + 1 == limit && unit != last {
                    let capped = rounded(parts, to: unit).seconds
                    let consumed = total.seconds - seconds
                    fields.append(number(String((capped - consumed) / size)) + " " + unit.suffix)
                    break
                }
                // Avoid overflowing UInt64 for a milliseconds-only display.
                var digits = String(count)
                if size == 0 && seconds != 0 {
                    digits = String(seconds) + String(repeating: "0", count: 3 - digits.count) + digits
                }
                fields.append(number(digits) + " " + unit.suffix)
                if size != 0 { seconds %= size }
            }
            let negative = (parts.seconds < 0 || parts.attoseconds < 0) && total != (0, 0)
            return (negative ? "-" : "") + fields.joined(separator: ", ")
        }
    }
}

extension FormatStyle where Self == Duration.UnitsFormatStyle {
    public static func units(
        allowed: Set<Duration.UnitsFormatStyle.Unit>,
        width: Duration.UnitsFormatStyle.UnitWidth,
        maximumUnitCount: Int? = nil,
        zeroValueUnits: Duration.UnitsFormatStyle.ZeroValueUnitsDisplayStrategy = .hide,
        valueLength: Int? = nil,
        fractionalPart: Duration.UnitsFormatStyle.FractionalPartDisplayStrategy = .hide
    ) -> Duration.UnitsFormatStyle {
        .init(allowed: allowed, limit: maximumUnitCount, length: valueLength)
    }
}
