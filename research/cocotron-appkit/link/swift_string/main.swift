// SPDX-License-Identifier: Apache-2.0
import class Foundation.NSString
import class Foundation.NSMutableString
import struct Foundation.NSRange
import struct Foundation.Data

let input = "A\u{0}🚀e\u{301}"
let buffer = NSMutableString(string: input)
let copy = String(buffer)
buffer.setString("changed")
precondition(copy == input)
precondition(copy.lengthOfBytes(using: .utf8) == input.utf8.count)
precondition("élan vital".capitalized == "Élan Vital")
precondition(" \n hi\t ".trimmingCharacters(in: CharacterSet.whitespacesAndNewlines) == "hi")
precondition("a  b ".components(separatedBy: CharacterSet.whitespaces) == ["a", "", "b", ""])
precondition("a\nb".components(separatedBy: CharacterSet.newlines) == ["a", "b"])
precondition("Ab".caseInsensitiveCompare("aB") == .orderedSame)
precondition("a".localizedCaseInsensitiveCompare("B") == .orderedAscending)
precondition("Hi Mom".localizedCaseInsensitiveContains("MOM"))
precondition(!"Hi".contains("") && !"ABC".contains("a"))
precondition(String(format: "%04d/%.1f", 7, 2.5) == "0007/2.5")
precondition(String(data: Data(input.utf8), encoding: .utf8) == input)
precondition(String(data: Data([0xc0, 0x80]), encoding: .utf8) == nil)
let invalid: [Int8] = [-1, 0]
invalid.withUnsafeBufferPointer { precondition(String(cString: $0.baseAddress!, encoding: .utf8) == nil) }
let part = "drop🚀XXfooXX".dropFirst(4)
let found = part.range(of: "xx", options: [.caseInsensitive, .backwards])!
precondition(part[found] == "XX" && found.upperBound == part.endIndex)
precondition(part.replacingOccurrences(of: "XX", with: "Y", range: found) == "🚀XXfooY")
precondition(part.range(of: "absent") == nil)
let rocket = stringBounds(NSRange(location: 2, length: 2), input)!
precondition(input[rocket] == "🚀")
for r in [NSRange(location: 3, length: 1), NSRange(location: 1, length: Int.max),
          NSRange(location: Int.max, length: 0), NSRange(location: 5, length: 1)] {
    precondition(stringBounds(r, input) == nil)
}
print("PASS NSString, byte encoding, character sets, formatting, searches and UTF-16 ranges")
