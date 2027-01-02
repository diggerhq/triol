// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI

let plain: LocalizedStringKey = "100% ready"
precondition(plain.resolved { _ in nil } == "100% ready")
let key: LocalizedStringKey = "Δ \(Int.min, specifier: "%lld") → \(UInt.max, specifier: "%llu") 50%"
precondition(key.lookupKey == "Δ %lld → %llu 50%%")
precondition(key.resolved { _ in nil } == "Δ -9223372036854775808 → 18446744073709551615 50%")
let translated = key.resolved { $0 == key.lookupKey ? "%2$llu / %1$lld (%2$llu)" : nil }
precondition(translated == "18446744073709551615 / -9223372036854775808 (18446744073709551615)")
for invalid in ["%", "%0$lld", "%3$llu", "%1$llu", "%lld %2$llu", "%9999999999999999999999$lld"] {
    precondition(key.resolved { _ in invalid } == nil)
}
let hex: LocalizedStringKey = "\(UInt(255), specifier: "%X")"
precondition(hex.resolved { _ in nil } == "FF")
let unsupported: LocalizedStringKey = "\(1, specifier: "%@")"
precondition(unsupported.resolved { _ in nil } == nil)
let missing: LocalizedStringKey = "\(1, specifier: "")"
precondition(missing.resolved { _ in nil } == nil)
var literalOnly = LocalizedStringKey.StringInterpolation(literalCapacity: 4, interpolationCount: 0)
literalOnly.appendLiteral("50%")
let escaped = LocalizedStringKey(stringInterpolation: literalOnly)
precondition(escaped.lookupKey == "50%%" && escaped.resolved { _ in nil } == "50%")
precondition(MemoryLayout<LocalizedStringKey>.size == 32)
