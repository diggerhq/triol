// SPDX-License-Identifier: Apache-2.0
#if TIROL_MEASUREMENT_HOST
import class Foundation.Unit
import class Foundation.NSMeasurement
#else
@_exported import TirolMeasurementInterop
public typealias Unit = NSUnit
public typealias UnitDuration = NSUnitDuration
public typealias MeasurementFormatter = NSMeasurementFormatter
#endif

public struct Measurement<UnitType: Unit> {
    public var value: Double
    public let unit: UnitType

    public init(value: Double, unit: UnitType) {
        self.value = value
        self.unit = unit
    }

    public func _bridgeToObjectiveC() -> NSMeasurement {
        NSMeasurement(doubleValue: value, unit: unit)
    }
}

extension NSMeasurementFormatter {
    public func string<U: Unit>(from measurement: Measurement<U>) -> String {
        guard let text = TirolFormatMeasurement(self, measurement._bridgeToObjectiveC()) else {
            preconditionFailure("NSMeasurementFormatter returned nil")
        }
        return withExtendedLifetime(text) {
            var count: UInt = 0
            let buffer = withUnsafeMutablePointer(to: &count) { TirolMeasurementBytes(text, $0) }
            guard let bytes = buffer else {
                preconditionFailure("Measurement string has no UTF-8 representation")
            }
            // The returned buffer belongs to the retained NSString. Copy it
            // before leaving the lifetime scope, preserving embedded nulls.
            return String(decoding: UnsafeRawBufferPointer(start: bytes, count: Int(count)), as: UTF8.self)
        }
    }
}
