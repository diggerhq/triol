// SPDX-License-Identifier: Apache-2.0
#if os(Linux)
import RichText
#else
import Foundation
#endif

enum Weight: AttributedStringKey {
    typealias Value = Int
    static let name = "test.weight"
}
enum Accent: AttributedStringKey {
    typealias Value = String
    static let name = "test.accent"
}
typealias Intent = AttributeScopes.FoundationAttributes.InlinePresentationIntentAttribute

// Keep nominal descriptors referenced in the independent client.
public struct Snapshot {
    public let message: AttributedString
    public let start: AttributedString.Index
    public let view: AttributedString.CharacterView
}

func verify<C: Collection>(_ c: C) where C.Element == Character {
    precondition(c.count == 4)
}

let original = "Ae\u{301}👩🏽‍💻🇯🇵"
var attributes = AttributeContainer()
attributes[Weight.self] = 1
var message = AttributedString(original, attributes: attributes)
let untouched = message
let begin = message.startIndex
let middle = message.index(begin, offsetByCharacters: 2)
let next = message.index(middle, offsetByCharacters: 1)
precondition(begin < middle && message.index(next, offsetByCharacters: -1) == middle)
verify(message.characters)
precondition(String(_characters: message.characters) == original)
precondition(String(message.characters[middle..<next]) == "👩🏽‍💻")
precondition(String(message.characters[next...]) == "🇯🇵")
message[begin...][Weight.self] = 2
message[middle..<next][Weight.self] = 7
message[middle..<next][Accent.self] = "accent"
precondition(message[middle..<next][Weight.self] == 7)
precondition(message[middle..<next][Accent.self] == "accent")
precondition(message[begin..<middle][Weight.self] == 2)
precondition(message[begin...][Weight.self] == nil)
precondition(untouched[begin...][Weight.self] == 1)
precondition(untouched[middle..<next][Accent.self] == nil)
message[middle..<next][Accent.self] = nil
precondition(message[middle..<next][Accent.self] == nil && message[middle..<next][Weight.self] == 7)
message[next..<next][Weight.self] = 9
precondition(message[next...][Weight.self] == 2)
let name = "50% %@"
let localized = AttributedString(localized: "Run \(name) now")
precondition(String(_characters: localized.characters) == "Run 50% %@ now")
let options = AttributedString.MarkdownParsingOptions(
    allowsExtendedAttributes: false, interpretedSyntax: .full, failurePolicy: .throwError, languageCode: nil)
let parsed = try AttributedString(markdown: "After **`5 ms`**.", options: options, baseURL: nil)
precondition(String(_characters: parsed.characters) == "After 5 ms.")
let start = parsed.index(parsed.startIndex, offsetByCharacters: 6)
let end = parsed.index(start, offsetByCharacters: 4)
precondition(parsed[start..<end][Intent.self] == [.code, .stronglyEmphasized])
precondition(parsed[end...][Intent.self] == nil)
for unsupported in ["**open", "[follow](target)", "`unclosed"] {
    precondition((try? AttributedString(markdown: unsupported)) == nil)
}
var joined = AttributedString("A")
let accent = AttributedString("\u{301}")
joined[joined.endIndex...] = accent[accent.startIndex...]
precondition(joined.characters.count == 1 && String(_characters: joined.characters) == "Á")
print("graphemes, slices, layered styles, copy isolation, localization and Markdown passed")
