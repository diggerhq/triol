// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public struct TaskDemand<ID: Equatable> {
    public var plain: _TaskModifier
    public var keyed: _TaskValueModifier<ID>
    public func visit(_ body: (any ViewModifier) -> Void) {
        body(plain)
        body(keyed)
    }
}
