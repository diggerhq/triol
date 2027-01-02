// SPDX-License-Identifier: Apache-2.0
import Combine
@_spi(Tirol) import SwiftUI

final class Model: ObservableObject {
    @Published var label = "first"
}
final class Other: ObservableObject {}
struct Label: View {
    let model: Model
    var body: Text { Text(model.label) }
}
func label(_ host: HostingRoot<Label>) -> String {
    guard case .text(let runs) = host.snapshot().node else { fatalError("missing text") }
    return runs.map(\.string).joined()
}

let path = Model.environmentStore
let other = Other()
var values = EnvironmentValues()
values[keyPath: Other.environmentStore] = other
let first = Model()
values[keyPath: path] = first
let original = values
var lookup = EnvironmentObject<Model>()
lookup.update(from: values)
var host = HostingRoot(Label(model: lookup.wrappedValue))
precondition(label(host) == "first")
lookup.projectedValue.label.wrappedValue = "updated"
precondition(label(host) == "updated")
let second = Model()
second.label = "second"
values[keyPath: Model.environmentStore] = second
lookup.update(from: values)
precondition(lookup.generation == 2 && values[keyPath: path] === second)
host.rootView = Label(model: lookup.wrappedValue)
precondition(label(host) == "second")
values[keyPath: path] = nil
lookup.update(from: values)
precondition(lookup.generation == 3 && values[keyPath: path] == nil)
precondition(original[keyPath: path] === first && values[keyPath: Other.environmentStore] === other)
print("PASS typed paths, replacement, removal, snapshots and live root traversal")
