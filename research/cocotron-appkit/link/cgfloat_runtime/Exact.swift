// SPDX-License-Identifier: Apache-2.0
import CoreGraphics

@inline(never)
func exact<T: BinaryInteger>(_ value: T) -> CGFloat? {
    CGFloat(exactly: value)
}

public func conversions() -> Bool {
    let limit: UInt64 = 1 << 53
    return exact(0)?.native == 0 && exact(-17)?.native == -17
        && exact(limit)?.native == Double(limit)
        && exact(limit + 1) == nil && exact(limit + 2)?.native == Double(limit + 2)
        && exact(Int64.min)?.native == Double(Int64.min)
        && exact(Int64.max) == nil && exact(UInt64.max) == nil
}
