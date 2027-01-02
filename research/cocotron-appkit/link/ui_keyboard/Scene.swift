// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import HostingKit
import ObjectiveC
import KeyInput

private typealias Root = Label<Text, Image>
private final class WindowContent: NSHostingView<Root> {
    private let tracking = KeyTracking()
    override func acceptsFirstResponder() -> Bool { true }
    override func resignFirstResponder() -> Bool {
        tracking.cancel()
        return super.resignFirstResponder()
    }

    private func shortcut(_ event: NSEvent, down: Bool) -> KeyboardShortcut? {
        let byte = keyEvent(self, event, down ? 1 : 0)
        guard byte > 0, let scalar = Unicode.Scalar(Int(byte)) else { return nil }
        return KeyboardShortcut(KeyEquivalent(Character(scalar)),
                                modifiers: EventModifiers(rawValue: keyFlags(event)))
    }

    override func keyDown(with event: NSEvent) {
        guard let input = shortcut(event, down: true) else { return }
        _ = tracking.press(input, matching: KeyboardShortcut(KeyEquivalent("q"), modifiers: [])) { [weak self] matched in
            if matched { self?.rootView = Root("I", systemImage: "plus") }
        }
        _ = cancelIfRequested(self)
    }

    override func keyUp(with event: NSEvent) {
        guard let input = shortcut(event, down: false) else { tracking.cancel(); return }
        _ = tracking.release(input)
    }
    var calls = 0
    override func draw(_ dirtyRect: NSRect) {
        fill(0, 0, 336, 224, 0xffffff)
        super.draw(dirtyRect)
        calls += 1
        mark()
    }
}

@_cdecl("scene")
public func scene(_ alternate: Int32) -> UnsafeMutableRawPointer? {
    let host = WindowContent(rootView: Root("Add", systemImage: "plus"))
    host.fontPath = "/sample/regular.ttf"
    guard host.isFlipped,
          host.rootView.bitmap(fontPath: "/missing.ttf") == nil,
          Root("Add", systemImage: "missing.symbol").bitmap(fontPath: host.fontPath) == nil
    else { return nil }
    host.setFrameSize(NSMakeSize(336, 224))
    return Unmanaged.passRetained(host).toOpaque()
}

@_cdecl("draws")
public func draws(_ p: UnsafeMutableRawPointer) -> Int {
    Unmanaged<WindowContent>.fromOpaque(p).takeUnretainedValue().calls
}
