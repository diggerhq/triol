// SPDX-License-Identifier: Apache-2.0
// Linux swift-corelibs adapters for the Objective-C inline calls.
import Foundation

public typealias NSStringCompareOptions = NSString.CompareOptions
public typealias NSComparisonResult = ComparisonResult
func TSMake(_ units: UnsafePointer<UInt16>, _ length: UInt) -> NSString {
    NSString(characters: units, length: Int(length))
}
func TSLength(_ s: NSString) -> UInt { UInt(s.length) }
func TSCopy(_ s: NSString, _ units: UnsafeMutablePointer<UInt16>, _ count: UInt) {
    s.getCharacters(units, range: NSRange(location: 0, length: Int(count)))
}
func TSWhitespace() -> NSCharacterSet { NSCharacterSet.whitespaces as NSCharacterSet }
func TSNewline() -> NSCharacterSet { NSCharacterSet.newlines as NSCharacterSet }
func TSBoth() -> NSCharacterSet { NSCharacterSet.whitespacesAndNewlines as NSCharacterSet }
func TSByteCount(_ s: NSString, _ encoding: UInt) -> UInt { UInt(s.lengthOfBytes(using: encoding)) }
func TSFormat(_ format: NSString, _ args: CVaListPointer) -> NSString { NSString(format: format as String, arguments: args) }
func TSCapital(_ s: NSString) -> NSString { s.capitalized as NSString }
func TSTrim(_ s: NSString, _ set: NSCharacterSet) -> NSString {
    s.trimmingCharacters(in: set as Foundation.CharacterSet) as NSString
}
func TSSplit(_ s: NSString, _ set: NSCharacterSet) -> [String] {
    s.components(separatedBy: set as Foundation.CharacterSet)
}
func TSCount(_ parts: [String]) -> UInt { UInt(parts.count) }
func TSPart(_ parts: [String], _ i: UInt) -> NSString { parts[Int(i)] as NSString }
func TSCompare(_ a: NSString, _ b: NSString, _ localized: Bool) -> NSComparisonResult {
    localized ? a.localizedCaseInsensitiveCompare(b as String) : a.caseInsensitiveCompare(b as String)
}
func TSContains(_ a: NSString, _ b: NSString, _ localized: Bool) -> Bool {
    localized ? a.localizedCaseInsensitiveContains(b as String) : a.contains(b as String)
}
func TSFind(_ a: NSString, _ b: NSString, _ opts: NSStringCompareOptions, _ bounds: NSRange, _ locale: NSLocale?) -> NSRange {
    a.range(of: b as String, options: opts, range: bounds, locale: locale as Locale?)
}
func TSReplace(_ a: NSString, _ b: NSString, _ c: NSString, _ opts: NSStringCompareOptions, _ bounds: NSRange) -> NSString {
    a.replacingOccurrences(of: b as String, with: c as String, options: opts, range: bounds) as NSString
}
