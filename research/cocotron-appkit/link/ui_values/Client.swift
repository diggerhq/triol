// SPDX-License-Identifier: Apache-2.0
import SwiftUI

precondition(ColorScheme.allCases == [.light, .dark])
precondition(ControlSize.allCases == [.mini, .small, .regular, .large, .extraLarge])
precondition(TextAlignment.allCases == [.leading, .center, .trailing])
for operation in [DropOperation.copy, .move, .cancel, .forbidden] {
    precondition(DropProposal(operation: operation).operation == operation)
}
precondition(Set([MoveCommandDirection.up, .down, .left, .right]).count == 4)
precondition(AccessibilityAdjustmentDirection.increment != .decrement)
precondition(RoundedCornerStyle.circular != .continuous)
precondition(RoundedCornerStyle.continuous == .continuous)
precondition(RoundedCornerStyle.circular == .circular)
precondition(CoordinateSpace.local != .global)
precondition(CoordinateSpace.named("pane") == .named("pane"))
precondition(CoordinateSpace.named("pane") != .named("other"))
precondition(BlendMode.color != .colorDodge)
func checkSendable<T: Sendable>(_ value: T) {}
checkSendable(SubmitTriggers.text)
checkSendable(SubmitTriggers.search)
var triggers: SubmitTriggers = [.text, .search]
triggers.remove(.search)
precondition(triggers == .text && !triggers.isEmpty)
