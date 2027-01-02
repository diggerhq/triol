// SPDX-License-Identifier: Apache-2.0
// Test-only observer for the unavailable Linux NSMeasurementFormatter.
// Keep the real swift-corelibs NSMeasurement and Unit, with NSData owning the test bytes.
import Foundation

public final class RecordingFormatter {
    public private(set) var received: NSMeasurement?
    fileprivate let reply: NSData
    public init(reply: String) { self.reply = NSData(data: Data(reply.utf8)) }
    fileprivate func record(_ boxed: NSMeasurement) { received = boxed }
}
public typealias NSMeasurementFormatter = RecordingFormatter

func TirolFormatMeasurement(_ formatter: RecordingFormatter, _ measurement: NSMeasurement) -> NSData? {
    formatter.record(measurement)
    return formatter.reply
}

func TirolMeasurementBytes(_ text: NSData, _ count: UnsafeMutablePointer<UInt>) -> UnsafeRawPointer? {
    count.pointee = UInt(text.length)
    return text.bytes
}
