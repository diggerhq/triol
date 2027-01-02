// SPDX-License-Identifier: Apache-2.0
import Foundation

public func verifyStrings() -> Bool {
    let text = "A\u{0}🚀e\u{301}"
    let object = text._bridgeToObjectiveC()
    var result: String?
    guard String._conditionallyBridgeFromObjectiveC(object, result: &result), result == text,
          String._unconditionallyBridgeFromObjectiveC(nil) == "" else { return false }
    String._forceBridgeFromObjectiveC(object, result: &result)
    guard result == text, String(NSString(stringLiteral: "emoji🚀")) == "emoji🚀",
          text.lengthOfBytes(using: .utf8) == text.utf8.count,
          String(format: "%04d", 7) == "0007" else { return false }
    guard let bounds = Range<String.Index>(NSRange(location: 2, length: 2), in: text),
          text[bounds] == "🚀" else { return false }
    let slice = "drop🚀XXfooXX".dropFirst(4)
    guard let found = slice.range(of: "XX", locale: Locale(identifier: "en_US")),
          slice[found] == "XX",
          slice.replacingOccurrences(of: "XX", with: "Y", range: found) == "🚀YfooXX" else { return false }
    return "café".localizedCaseInsensitiveContains("CAF")
        && "a  b".components(separatedBy: .whitespaces) == ["a", "", "b"]
        && "\nHi ".trimmingCharacters(in: .whitespacesAndNewlines) == "Hi"
}
