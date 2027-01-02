// SPDX-License-Identifier: Apache-2.0
import Foundation

func mustThrow(_ perform: () throws -> Void) {
    do { try perform(); fatalError("unexpected success") } catch {}
}

let root = CommandLine.arguments[1]
let file = URL(fileURLWithPath: root + "/sample")
if CommandLine.arguments.count == 3 {
    mustThrow { try Data(repeating: 7, count: 131073).write(to: file, options: .atomic) }
} else {
    precondition(MemoryLayout<Data>.size == 16 && MemoryLayout<Data>.stride == 16)
    precondition(MemoryLayout<Data.WritingOptions>.size == 8 && MemoryLayout<Data.ReadingOptions>.size == 8)
    precondition(Data.WritingOptions.atomic.rawValue == 1)
    mustThrow { _ = try Data(contentsOf: file) }
    let directory = URL(fileURLWithPath: root)
    mustThrow { _ = try Data(contentsOf: directory) }
    let remote = URL(string: "https://example.invalid/test")!
    mustThrow { _ = try Data(contentsOf: remote) }
    mustThrow { try Data().write(to: remote) }
    let remoteFile = URL(string: "file://other.invalid" + root + "/sample")!
    mustThrow { try Data().write(to: remoteFile) }
    #if DATA_URL_ADAPTER
    let base = URL(filePath: root, directoryHint: .isDirectory)
    let child = URL(filePath: "café file 你好", relativeTo: base)
    let decoded = URL(fileURLWithPath: root + "/café file 你好")
    try Data([42, 0, 7]).write(to: child, options: .atomic)
    let result = try Data(contentsOf: decoded)
    precondition(Array(result) == [42, 0, 7])
    #else
    for bad in ["", root + "/sample\0suffix"] {
        let invalid = URL(fileURLWithPath: bad)
        mustThrow { _ = try Data(contentsOf: invalid) }
        mustThrow { try Data().write(to: invalid) }
    }
    #endif
    try Data().write(to: file, options: .withoutOverwriting)
    let empty = try Data(contentsOf: file)
    precondition(empty.isEmpty)
    let original = Data((0..<131101).map { UInt8(truncatingIfNeeded: $0) })
    let slice = original[8..<131099]
    try slice.write(to: file)
    let large = try Data(contentsOf: file)
    precondition(large == slice && large.startIndex == 0)
    try Data([0, 255, 3]).write(to: file)
    let short = try Data(contentsOf: file)
    precondition(Array(short) == [0, 255, 3])
    try slice.write(to: file, options: .atomic)
    mustThrow { try Data().write(to: file, options: .withoutOverwriting) }
    mustThrow { try Data().write(to: file, options: [.atomic, .withoutOverwriting]) }
    mustThrow { try Data().write(to: file, options: .init(rawValue: 0x80000000)) }
    mustThrow { _ = try Data(contentsOf: file, options: .init(rawValue: 8)) }
    let saved = try Data(contentsOf: file)
    precondition(saved == slice)
    print("PASS empty, slice, multi-chunk, overwrite, atomic, exclusive and errors")
}
