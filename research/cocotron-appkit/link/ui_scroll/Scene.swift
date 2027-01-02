// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import HostingKit
import ObjectiveC
import KeyInput

// Two complete label rows in one offscreen plane, one visible at a time.
private struct Root: BitmapContent {
    static let height = 64
    let top: Int

    func bitmap(fontPath: String) -> LabelBitmap? {
        let width = 128, stride = width * 4
        var pixels = [UInt8](repeating: 0, count: 2 * Self.height * stride)
        let rows: [Label<Text, Image>] = [Label("Add", systemImage: "plus"), Label("I", systemImage: "plus")]
        for (row, label) in rows.enumerated() {
            guard let image = label.bitmap(fontPath: fontPath),
                  image.height <= Self.height, image.width <= width else { return nil }
            for y in 0..<image.height {
                let start = (row * Self.height + y) * stride
                let line = image.width * 4
                pixels[start..<(start + line)] = image.bytes[(y * line)..<((y + 1) * line)]
            }
        }
        return LabelBitmap(width: width, height: Self.height,
            bytes: Array(pixels[(top * stride)..<((top + Self.height) * stride)]))
    }
}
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
            guard matched, let self else { return }
            let h = Double(Root.height)
            let y = scrollOffset(Double(rootView.top), extent: 2*h, viewport: h,
                                 start: h, length: h, anchor: nil)
            rootView = Root(top: Int(y))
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
    let host = WindowContent(rootView: Root(top: 0))
    host.fontPath = "/sample/regular.ttf"
    guard host.isFlipped,
          host.rootView.bitmap(fontPath: "/missing.ttf") == nil
    else { return nil }
    host.setFrameSize(NSMakeSize(336, 224))
    return Unmanaged.passRetained(host).toOpaque()
}

@_cdecl("draws")
public func draws(_ p: UnsafeMutableRawPointer) -> Int {
    Unmanaged<WindowContent>.fromOpaque(p).takeUnretainedValue().calls
}
