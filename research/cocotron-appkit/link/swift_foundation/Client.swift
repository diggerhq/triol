// SPDX-License-Identifier: Apache-2.0
import Foundation

enum Failure: Error, CustomLocalizedStringResourceConvertible {
    case missing
    var localizedStringResource: LocalizedStringResource { "No window" }
}

@inline(never)
func resource(_ value: any CustomLocalizedStringResourceConvertible) -> LocalizedStringResource {
    value.localizedStringResource
}

let message = resource(Failure.missing)
precondition(message.key == "No window")
precondition(resource(message).resolve { $0 == "No window" ? "Sin ventana" : nil } == "Sin ventana")
let literal = LocalizedStringResource(stringLiteral: "100% %@\0🪟")
precondition(literal.resolve { _ in nil } == "100% %@\0🪟")
var input = String(repeating: "Δ%@\0", count: 40)
let original = input
let title: LocalizedStringResource = "\(input)"
let multiple: LocalizedStringResource = "50% \(input) → \("β")"
input = "changed"
precondition(title.key == "%@" && title.resolve { _ in nil } == original)
precondition(multiple.key == "50%% %@ → %@")
precondition(multiple.resolve { _ in nil } == "50% " + original + " → β")
precondition(multiple.resolve { _ in "%@ %% %@" } == original + " % β")
for bad in ["%@", "%d %@", "%@ %@ %@", "%@ %@ %"] {
    precondition(multiple.resolve { _ in bad } == nil)
}
var builder = String.LocalizationValue.StringInterpolation(literalCapacity: 0, interpolationCount: 0)
builder.appendLiteral("50%")
let percent = LocalizedStringResource(stringInterpolation: builder)
precondition(percent.resolve { _ in nil } == "50%")
print("PASS literal, witness, delayed String interpolation and translation controls")
