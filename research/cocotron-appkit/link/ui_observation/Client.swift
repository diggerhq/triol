// SPDX-License-Identifier: Apache-2.0
import Combine
import SwiftUI

final class Model: ObservableObject {
    @Published var count = 0
}
final class Other: ObservableObject {
    @Published var flag = false
}

var environment = EnvironmentValues()
var lookup = EnvironmentObject<Model>()
if CommandLine.arguments.contains("--missing") {
    lookup.update(from: environment)
    print(lookup.wrappedValue.count)
}

let model = Model()
let observed = ObservedObject(wrappedValue: model)
precondition(observed.identity == ObjectIdentifier(model))
var before: [Int] = []
let subscription = observed.observe { before.append(model.count) }
let count = observed.projectedValue.count
count.wrappedValue = 4
model.count += 3
precondition(count.wrappedValue == 7 && before == [0, 4])
subscription.cancel()
count.wrappedValue += 1
precondition(model.count == 8 && before == [0, 4])

environment[object: Model.self] = model
environment[object: Other.self] = Other()
lookup.update(from: environment)
let snapshot = lookup
lookup.update(from: environment)
precondition(lookup.generation == 1 && lookup.wrappedValue === model)
let replacement = Model()
environment[object: Model.self] = replacement
lookup.update(from: environment)
lookup.projectedValue.count.wrappedValue = 12
precondition(lookup.generation == 2 && replacement.count == 12)
precondition(snapshot.wrappedValue === model && snapshot.wrappedValue.count == 8)
environment[object: Model.self] = nil
lookup.update(from: environment)
precondition(lookup.generation == 3 && environment[object: Other.self] != nil)
if CommandLine.arguments.contains("--removed") { print(lookup.wrappedValue.count) }

weak var weakModel: Model?
@MainActor func retainedBinding() -> Binding<Int> {
    let temporary = Model()
    weakModel = temporary
    return ObservedObject(wrappedValue: temporary).projectedValue.count
}
var retained: Binding<Int>? = retainedBinding()
retained?.wrappedValue = 16
precondition(weakModel?.count == 16)
retained = nil
precondition(weakModel == nil)
print("PASS before-change events, cancellation, live binding, lifetime and environment replacement")
