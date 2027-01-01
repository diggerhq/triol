// SPDX-License-Identifier: Apache-2.0
final class Greeting {
    let words = ["Hello", "Tirol"]
    let counts = ["boots": 3]
}

// Keep an observable shared reference across the call boundary.
@inline(never)
func greet(_ message: Greeting) -> Greeting {
    print("\(message.words[0]), \(message.words[1])!")
    return message
}

let message = Greeting()
let echoed = greet(message)
print("\(message.words.count) words, \(echoed.counts["boots"]!) boots")
