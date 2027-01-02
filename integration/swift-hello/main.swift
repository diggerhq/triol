// SPDX-License-Identifier: Apache-2.0
@inline(never)
func greet(_ words: [String], _ counts: [String: Int]) -> () -> Void {
    print("\(words[0]), \(words[1])!")
    return { print("\(words.count) words, \(counts["boots"]!) boots") }
}

let summary = greet(["Hello", "Tirol"], ["boots": 3])
summary()
