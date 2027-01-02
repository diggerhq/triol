// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

precondition(MemoryLayout<Transaction>.size == 8)
precondition(MemoryLayout<State<Bool>>.size == 16)
precondition(MemoryLayout<Binding<Bool>>.size == 17)
precondition(MemoryLayout<Binding<Bool>>.stride == 24)
precondition(MemoryLayout<Binding<Double>>.size == 24)
precondition(MemoryLayout<Binding<String>>.size == 32)
let flag = State(wrappedValue: true)
withUnsafeBytes(of: flag) { precondition($0[0] == 1) }
withUnsafeBytes(of: flag.projectedValue) { precondition($0[16] == 1) }
let scale = Binding.constant(37.25)
withUnsafeBytes(of: scale) { precondition($0.load(fromByteOffset: 16, as: Double.self) == 37.25) }

func checkReads() {
    var reads = 0
    var value = 12
    let binding = Binding(get: { reads += 1; return value }, set: { value = $0 })
    precondition(reads == 1)
    binding.wrappedValue = 14
    precondition(binding.wrappedValue == 14 && reads == 2)
}
checkReads()

struct Pane { var name: String; var index: Int }
let source = State(wrappedValue: Pane(name: "pane", index: 1))
let animation = Animation.linear(duration: 2)
let root = withAnimation(animation) { source.projectedValue }
let index = root.index
precondition(index.transaction.animation == animation)
source.wrappedValue.name = "next"
index.wrappedValue = 7
precondition(source.wrappedValue.name == "next" && root.wrappedValue.index == 7)
source.wrappedValue.index = 9
precondition(index.wrappedValue == 9)
print("PASS binding payload offsets, state, transaction capture and live projection")
