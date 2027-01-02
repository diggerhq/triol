import Foundation

precondition(MemoryLayout<Data>.size == 16 && MemoryLayout<Data>.stride == 16)
precondition(Data().isEmpty)
let original = Data([1, 2, 3])
var bytes = original
bytes.append(contentsOf: 4...64)
precondition(Array(bytes) == Array(1...64))
precondition(Array(original) == [1, 2, 3])
var part = bytes[8..<48]
precondition(part.startIndex == 8)
part.replaceSubrange(9..<11, with: [90, 91, 92])
precondition(Array(part) == [9, 90, 91, 92] + Array(12...48))
precondition(Array(bytes) == Array(1...64))
var large = Data(repeating: 7, count: 131072)
let saved = large
large[65536] = 8
precondition(saved[65536] == 7 && large[65536] == 8)
print("Data layout and mutation checks passed")
