// SPDX-License-Identifier: Apache-2.0
import SwiftUI

public func commands(_ view: Text, _ focus: FocusState<Bool>.Binding,
                     _ path: WritableKeyPath<FocusedValues, Int?>, _ value: Int?,
                     _ key: KeyEquivalent, _ modifiers: EventModifiers, _ shortcut: KeyboardShortcut,
                     _ move: @escaping (MoveCommandDirection) -> Void, _ exit: @escaping () -> Void) -> some View {
    view.focused(focus).focusedValue(path, 1).focusedValue(path, value)
        .keyboardShortcut(key, modifiers: modifiers).keyboardShortcut(shortcut)
        .onMoveCommand(perform: move).onExitCommand(perform: exit)
}
