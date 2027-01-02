// SPDX-License-Identifier: Apache-2.0
import Foundation
import FoundationEssentials

typealias Value = Foundation.UUID
typealias Reference = FoundationEssentials.UUID
let input = "01234567-89AB-CDEF-0123-456789ABCDEF"
let value = Value(uuidString: input.lowercased())!
let native = Reference(uuidString: input)!
precondition(MemoryLayout<Value>.size == 16 && MemoryLayout<Value>.stride == 16)
precondition(MemoryLayout<Value>.alignment == MemoryLayout<Reference>.alignment)
precondition(value.uuidString == input && String(describing: value) == input)
precondition(value == Value(uuid: native.uuid))
precondition(Reference(uuid: value.uuid) == native)
precondition(Set([value, Value(uuidString: input)!]).count == 1)
precondition(value.hashValue == native.hashValue)

for i in input.indices {
    var changed = input
    changed.replaceSubrange(i...i, with: input[i] == "-" ? "0" : "g")
    precondition(Value(uuidString: changed) == nil && Reference(uuidString: changed) == nil)
}
for text in ["", String(input.dropLast()), input + "0", input + "\0more",
             "{" + input + "}", "０" + input.dropFirst(), " " + input] {
    precondition(Value(uuidString: text) == nil)
}

let encoder = JSONEncoder()
let decoder = JSONDecoder()
let encoded = try encoder.encode(value)
let expected = try encoder.encode(native)
precondition(encoded == expected)
let decoded = try decoder.decode(Value.self, from: encoded)
precondition(decoded == value)
do {
    _ = try decoder.decode([Value].self, from: Data("[\"bad\"]".utf8))
    preconditionFailure("accepted invalid UUID")
} catch DecodingError.dataCorrupted(let context) {
    precondition(context.codingPath.last?.intValue == 0)
}
do {
    _ = try decoder.decode(Value.self, from: Data("123".utf8))
    preconditionFailure("accepted numeric UUID")
} catch DecodingError.typeMismatch { }

var generated = Set<Value>()
for _ in 0..<512 {
    let id = Value()
    precondition(id.uuid.6 >> 4 == 4 && id.uuid.8 >> 6 == 2)
    precondition(generated.insert(id).inserted)
    precondition(Value(uuidString: id.description) == id)
    precondition(Reference(uuid: id.uuid).uuidString == id.uuidString)
}
print("UUID tuple, parsing, hashing, Codable and 512 v4 round trips passed")
