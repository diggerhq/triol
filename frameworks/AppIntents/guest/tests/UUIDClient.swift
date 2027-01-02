import Foundation
import AppIntents

@inline(never)
func decode<T: EntityIdentifierConvertible>(_ type: T.Type, _ string: String) -> T? {
    T.entityIdentifier(for: string)
}

@inline(never)
func encode<T: EntityIdentifierConvertible>(_ identifier: T) -> String {
    identifier.entityIdentifierString
}

@main struct Client {
    static func main() {
        let canonical = "092FA115-BBF2-47B4-93DF-FAB95B3BEE19"
        let id = decode(UUID.self, canonical.lowercased())!
        precondition(encode(id) == canonical)
        precondition(decode(UUID.self, encode(id)) == id)
        let label = DisplayRepresentation(title: "Window \(encode(id))")
        precondition(label.title.resolve(using: { _ in nil }) == "Window " + canonical)
        for bad in ["", canonical + "0", String(canonical.dropLast()), "X" + canonical.dropFirst()] {
            precondition(decode(UUID.self, bad) == nil)
        }
        print("PASS UUID entity conversion and interpolated title")
    }
}
