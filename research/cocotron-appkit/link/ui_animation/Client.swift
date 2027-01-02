// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

private enum Failure: Error { case expected }

@main struct Client {
    static func main() async throws {
        let linear = Animation.linear(duration: 2)
        let ease = Animation.easeInOut(duration: 2)
        func check(_ animation: Animation, _ time: Double, _ expected: Double) {
            precondition(abs(animation.progress(at: time, springCycle: 1) - expected) < 1e-6)
        }
        precondition(MemoryLayout<Animation>.size == 8 && MemoryLayout<Transaction>.size == 8)
        check(.linear(duration: 0), 0, 1)
        check(.spring(response: 1, dampingFraction: 0).repeatForever(), 1.25, 1)
        check(linear, -1, 0)
        check(linear, 3, 1)
        check(linear.repeatForever(), 2.5, 0.75)
        check(linear.repeatForever(autoreverses: false), 2.5, 0.25)
        check(ease, 0.5, 0.1291619)
        check(.easeOut(duration: 2), 1, 0.6846432)
        check(.spring(response: 1, dampingFraction: 0), 0.5, 2)
        check(.spring(response: 1, dampingFraction: 1), 1 / (2 * .pi), 0.2642411)
        check(.spring(response: 1, dampingFraction: 2), 1 / (2 * .pi), 0.1777366)
        precondition(Animation.spring(blendDuration: 1) != .spring())

        var outer = Transaction(animation: linear)
        outer.disablesAnimations = true
        var observed: Animation?
        let binding = Binding(get: { 0 }, set: { _ in observed = Transaction.current.animation })
        let inherited = try withTransaction(outer) {
            do {
                try withAnimation(ease) {
                    binding.wrappedValue = 1
                    precondition(Transaction.current.disablesAnimations)
                    let value = withAnimation(nil) { Transaction.current.animation }
                    precondition(value == nil && Transaction.current.animation == ease)
                    throw Failure.expected
                }
            } catch Failure.expected {}
            precondition(Transaction.current.animation == linear)
            return Task { Transaction.current.animation }
        }
        precondition(observed == ease && Transaction.current.animation == nil)
        precondition(!Transaction.current.disablesAnimations)
        let captured = await inherited.value
        precondition(captured == linear)
        let detached = withAnimation(ease) { Task.detached { Transaction.current.animation } }
        let isolated = await detached.value
        precondition(isolated == nil)
        print("PASS timing, binding, nested scopes, throws and task inheritance")
    }
}
