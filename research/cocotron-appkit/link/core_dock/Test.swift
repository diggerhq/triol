// SPDX-License-Identifier: Apache-2.0
// Host test spies. Never compile these into a provider.
var orientations = 0
var reads = 0
var writes: [Bool] = []
var edge: Int32 = 3
func observeEdge(_ orientation: UnsafeMutablePointer<Int32>, _ pinning: UnsafeMutablePointer<Int32>) {
    orientations += 1
    orientation.pointee = edge
}
func observeRead() -> Bool {
    reads += 1
    return false
}
func observeWrite(_ flag: Bool) { writes.append(flag) }

let full = NSScreen(visibleFrame: Area(width: 400, height: 300))
let rail = NSScreen(visibleFrame: Area(width: 368, height: 300))
let positions: [QuickTerminalPosition] = [.top, .bottom, .left, .right, .center]
let controller = Controller()
for position in positions {
    controller.update(position, full)
}
precondition(orientations == 0 && reads == 0 && writes.isEmpty)
print("C05 full frame: all five positions skipped orientation")
precondition(QuickTerminalPosition.top.conflictsWithDock(on: rail))
precondition(!QuickTerminalPosition.left.conflictsWithDock(on: rail))
edge = 0
precondition(!QuickTerminalPosition.top.conflictsWithDock(on: rail))
precondition(orientations == 3)
print("inset control: left rail conflicts with top, not left, unknown edge ignored")
edge = 3
controller.update(.top, rail)
controller.update(.top, rail)
precondition(reads == 1 && writes == [true] && NSApp.depth == 1)
controller.update(.left, rail)
precondition(reads == 1 && writes == [true, false] && NSApp.depth == 0)
print("inset control: one read, one hide and one restore")
