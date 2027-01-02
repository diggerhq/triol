// SPDX-License-Identifier: Apache-2.0
import HostingKit
import ObjectiveC
import LabelBridge
import Presentation
import LeafRaster

private final class Scene: NSView, OrientationInput {
    var topDown = false
    override var isFlipped: Bool { topDown }
    var rootView = "Add" { didSet { needsDisplay = true } }
    var calls = 0
    var expectedFlip = false
    override func draw(_ dirtyRect: NSRect) {
        guard isFlipped == expectedFlip else { return }
        fill(0, 0, 336, 224, 0xffffff)
        guard let title = GlyphLine([GlyphSpan(path: "/sample/regular.ttf", size: 13,
            text: rootView.unicodeScalars.map(\.value), ink: LeafColor(r: 0,g: 0,b: 0,a: 255))]),
            let plus = TirolLookup("plus", nil, 1), let rep = TirolRep(plus),
            rep.pixelsWide == 16, rep.pixelsHigh == 16 else { return }
        var icon = [UInt8](repeating: 0, count: 16*16*4)
        guard TirolRGBA(rep, &icon, 16, 16) == 1, title.height == 17 else { return }
        let width = title.width + 20
        var pixels = [UInt8](repeating: 0, count: width*17*4)
        for y in 0..<17 {
            let start = y*width*4
            if y < 16 { pixels[start..<(start+64)] = icon[(y*64)..<(y*64+64)] }
            pixels[(start+80)..<(start+width*4)] = title.rgba[(y*title.width*4)..<((y+1)*title.width*4)]
        }
        if TirolPresent(self, pixels, Int32(width), 17) == 1 {
            calls += 1
            mark()
        }
    }
}
@_cdecl("scene")
public func scene(_ alternate: Int32) -> UnsafeMutableRawPointer? {
    let view = Scene(frame: NSMakeRect(0, 0, 336, 224))
    guard CheckOrientation(view, alternate) == 1 else { return nil }
    if alternate != 0 { view.expectedFlip = true; view.rootView = "I" }
    return Unmanaged.passRetained(view).toOpaque()
}
@_cdecl("draws")
public func draws(_ p: UnsafeMutableRawPointer) -> Int {
    Unmanaged<Scene>.fromOpaque(p).takeUnretainedValue().calls
}
@_cdecl("invalidate")
public func invalidate(_ p: UnsafeMutableRawPointer) {
    let view = Unmanaged<Scene>.fromOpaque(p).takeUnretainedValue()
    view.rootView = view.rootView == "Add" ? "I" : "Add"
}
