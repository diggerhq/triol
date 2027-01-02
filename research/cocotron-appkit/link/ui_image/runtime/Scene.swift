// SPDX-License-Identifier: Apache-2.0
import SwiftUI
import HostingKit
import ObjectiveC

private typealias Root = Label<Text, Image>
private final class WindowContent: NSHostingView<Root> {
    var calls = 0
    var alternate = false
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
    host.alternate = alternate != 0
    if host.alternate { host.rootView = Root("I", systemImage: "plus") }
    host.setFrameSize(NSMakeSize(336, 224))
    return Unmanaged.passRetained(host).toOpaque()
}

@_cdecl("draws")
public func draws(_ p: UnsafeMutableRawPointer) -> Int {
    Unmanaged<WindowContent>.fromOpaque(p).takeUnretainedValue().calls
}

@_cdecl("invalidate")
public func invalidate(_ p: UnsafeMutableRawPointer) {
    let host = Unmanaged<WindowContent>.fromOpaque(p).takeUnretainedValue()
    host.alternate.toggle()
    host.rootView = Root(host.alternate ? "I" : "Add", systemImage: "plus")
}
