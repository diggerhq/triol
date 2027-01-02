// SPDX-License-Identifier: Apache-2.0
// Offsets count extended grapheme clusters. The binding remains authoritative.
final class Editing {
    private let read: () -> String
    private let write: (String) -> Void
    private var snapshot: String
    private var anchor: Int
    private var caret: Int

    init(read: @escaping () -> String, write: @escaping (String) -> Void) {
        self.read = read
        self.write = write
        snapshot = read()
        anchor = snapshot.count
        caret = anchor
    }

    private func reset(_ value: String) {
        snapshot = value
        caret = value.count
        anchor = caret
    }

    func press(_ input: KeyboardShortcut, tracking: KeyTracking) -> Bool {
        let key = input.key
        // NSEvent already translated the character for Caps Lock and Shift.
        let modifiers = input.modifiers.subtracting(.capsLock)
        let shift = modifiers == .shift
        guard shift || modifiers.isEmpty else { return false }
        let c = key.character
        let back = key == .delete || c == "\u{8}"
        let move = key == .leftArrow || key == .rightArrow
        guard back || move || key == .deleteForward || key == .return ||
            (c >= " " && !(c >= "\u{f700}" && c <= "\u{f8ff}") && !c.isNewline)
        else { return false }
        let initial = read()
        if initial != snapshot { reset(initial) }
        return tracking.press(input, matching: input) { [self] matched in
            guard matched, initial == read() else { return }
            var lo = min(anchor, caret), hi = max(anchor, caret)
            if move {
                let left = key == .leftArrow
                if shift || lo == hi {
                    caret = max(0, min(initial.count, caret + (left ? -1 : 1)))
                } else {
                    caret = left ? lo : hi
                }
                if !shift { anchor = caret }
                return
            }
            if lo == hi {
                if back { lo = max(0, lo - 1) }
                if key == .deleteForward { hi = min(initial.count, hi + 1) }
            }
            var prefix = String(initial.prefix(lo))
            if !back && key != .deleteForward { prefix.append(key == .return ? "\n" : c) }
            let value = prefix + initial.dropFirst(hi)
            if value != initial { write(value) }
            let actual = read()
            guard actual == value else { reset(actual); return }
            snapshot = actual
            caret = min(prefix.count, actual.count)
            anchor = caret
        }
    }
}
