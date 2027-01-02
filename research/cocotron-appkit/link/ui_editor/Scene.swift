// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import HostingKit
import ObjectiveC
import KeyInput

private typealias Root = Label<Text, Image>
private final class WindowContent: NSHostingView<Root> {
    private let tracking = KeyTracking()
    private var value = "I"
    private lazy var editing = Editing(read: { [unowned self] in value },
                                       write: { [unowned self] in value = $0 })
    private var releases = 0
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
        precondition(editing.press(input, tracking: tracking))
        _ = cancelIfRequested(self)
    }

    override func keyUp(with event: NSEvent) {
        guard let input = shortcut(event, down: false) else { tracking.cancel(); return }
        if !tracking.release(input) {
            precondition(value == "I" && releases == 0)
            return
        }
        releases += 1
        precondition(value == ["", "A", "Ad", "Add"][releases - 1])
        // The replay backend publishes only two frames. Coalesce this burst.
        if releases == 4 {
            rootView = Root(LocalizedStringKey(stringLiteral: value), systemImage: "plus")
        }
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
    let host = WindowContent(rootView: Root("I", systemImage: "plus"))
    host.fontPath = "/sample/regular.ttf"
    guard host.isFlipped,
          host.rootView.bitmap(fontPath: "/missing.ttf") == nil,
          Root("I", systemImage: "missing.symbol").bitmap(fontPath: host.fontPath) == nil
    else { return nil }
    host.setFrameSize(NSMakeSize(336, 224))
    return Unmanaged.passRetained(host).toOpaque()
}

@_cdecl("draws")
public func draws(_ p: UnsafeMutableRawPointer) -> Int {
    Unmanaged<WindowContent>.fromOpaque(p).takeUnretainedValue().calls
}
