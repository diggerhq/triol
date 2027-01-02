// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
import struct Foundation.CGRect

// Each character is a 2x4 opaque black cell, so text layout is exact.
private func glyphs(_ runs: [Text.Run]) -> ImagePlane? {
    let n = runs.map(\.string).joined().count
    return ImagePlane(width: 2 * n, height: 4, bytes: [UInt8](repeating: 0, count: 2 * n * 4 * 4).enumerated().map {
        $0.offset % 4 == 3 ? 255 : 0
    })
}

private func pixel(_ image: ImagePlane, _ x: Int, _ y: Int) -> [UInt8] {
    let i = 4 * (y * image.width + x)
    return Array(image.bytes[i..<i + 4])
}

private let white: [UInt8] = [255, 255, 255, 255], clear: [UInt8] = [0, 0, 0, 0]
private let blue: [UInt8] = [0, 0, 255, 255]

// A 10x10 red anchor centered at (cx, cy) in a 100x60 window.
private func window(_ shown: Binding<Bool>, _ cx: Double, _ cy: Double, _ edge: Edge,
                    _ anchor: PopoverAttachmentAnchor = .rect(.bounds)) -> some View {
    Color.red.frame(width: 10, height: 10)
        .popover(isPresented: shown, attachmentAnchor: anchor, arrowEdge: edge) {
            Color.blue.frame(width: 40, height: 10)
        }
        .position(x: CGFloat(cx), y: CGFloat(cy))
        .frame(width: 100, height: 60)
}

private func present<V: View>(_ view: V, line: UInt = #line) -> PopoverSession {
    let session = PopoverSession()
    precondition(session.update(view, width: 100, height: 60, text: glyphs), line: line)
    return session
}

// Checks one placement: origin, resolved edge, the content inside the
// chrome, and the arrow tip `tip` along the side facing the anchor.
private func check(_ cx: Double, _ cy: Double, _ edge: Edge, _ x: Double, _ y: Double, _ placed: Edge,
                   _ tip: Int, _ anchor: PopoverAttachmentAnchor = .rect(.bounds), line: UInt = #line) {
    var shown = true
    let binding = Binding(get: { shown }, set: { shown = $0 })
    let session = present(window(binding, cx, cy, edge, anchor), line: line)
    precondition(session.windows.count == 1, line: line)
    let w = session.windows[0]
    precondition(w.x == x && w.y == y && w.edge == placed, "\(w.x),\(w.y),\(w.edge)", line: line)
    let image = w.image
    let vertical = placed == .top || placed == .bottom
    precondition(image.width == (vertical ? 40 : 48) && image.height == (vertical ? 18 : 10), line: line)
    // Content sits away from the arrow strip.
    let (ox, oy) = (placed == .trailing ? 8 : 0, placed == .bottom ? 8 : 0)
    precondition(pixel(image, ox, oy) == blue && pixel(image, ox + 39, oy + 9) == blue, line: line)
    // The arrow: its tip row/column is filled only at the tip, its base is wide.
    switch placed {
    case .bottom:
        precondition(pixel(image, tip, 0) == white && pixel(image, tip - 2, 0) == clear, line: line)
        precondition(pixel(image, tip - 6, 7) == white && pixel(image, tip - 9, 7) == clear, line: line)
    case .top:
        precondition(pixel(image, tip, 17) == white && pixel(image, tip - 2, 17) == clear, line: line)
        precondition(pixel(image, tip - 6, 10) == white && pixel(image, tip - 9, 10) == clear, line: line)
    case .trailing:
        precondition(pixel(image, 0, tip) == white && pixel(image, 0, tip - 2) == clear, line: line)
    case .leading:
        precondition(pixel(image, 47, tip) == white && pixel(image, 47, tip - 2) == clear, line: line)
    }
}

@main struct Tests {
    static func main() {
        precondition(MemoryLayout<Anchor<CGRect>.Source>.size == MemoryLayout<UnsafeRawPointer>.size)

        // Below the anchor, centered on it, with the arrow pointing up at its center.
        check(50, 20, .bottom, 30, 25, .bottom, 20)
        // Above it.
        check(50, 40, .top, 30, 17, .top, 20)
        // No room below: flips above. No room above: flips below.
        check(50, 50, .bottom, 30, 27, .top, 20)
        check(50, 10, .top, 30, 15, .bottom, 20)
        // Near the window's edges: slides inside, the arrow follows the anchor
        // and stops short of the rounded corners.
        check(18, 20, .bottom, 0, 25, .bottom, 18)
        check(8, 20, .bottom, 0, 25, .bottom, 14)
        check(85, 20, .bottom, 60, 25, .bottom, 25)
        check(95, 20, .bottom, 60, 25, .bottom, 26)
        // Beside the anchor; a side shorter than both corners centers the arrow.
        check(40, 30, .trailing, 45, 25, .trailing, 5)
        check(60, 30, .leading, 7, 25, .leading, 5)
        check(30, 30, .leading, 35, 25, .trailing, 5)
        // Other anchors: a rect in the anchor's coordinates, and a unit point.
        check(50, 20, .bottom, 25, 16, .bottom, 20, .rect(.rect(CGRect(x: 0, y: 0, width: 0, height: 1))))
        check(50, 20, .bottom, 35, 25, .bottom, 20, .point(.bottomTrailing))
        precondition(PopoverSession().update(
            window(.constant(true), 50, 20, .bottom, .rect(.rect(CGRect(x: 0, y: 0, width: -1, height: 1)))),
            width: 100, height: 60, text: glyphs) == false)

        // Not presented: nothing is attached, and presenting leaves the window's pixels unchanged.
        var shown = false
        let binding = Binding(get: { shown }, set: { shown = $0 })
        precondition(present(window(binding, 50, 20, .bottom)).windows.isEmpty)
        let hidden = ImageRenderer(content: window(binding, 50, 20, .bottom)).raster()!
        shown = true
        let visible = ImageRenderer(content: window(binding, 50, 20, .bottom)).raster()!
        precondition(hidden.bytes == visible.bytes)

        // Ghostty's form: defaults, in a stack, with a button that closes it.
        var closed = 0
        let ghostty = VStack(spacing: 0) {
            TupleView((Color.cyan.frame(width: 30, height: 6),
                       Text("abc").popover(isPresented: binding, arrowEdge: .bottom) {
                           Button("Disable") { shown = false; closed += 1 }.padding(2)
                       }))
        }.frame(width: 100, height: 60, alignment: .topLeading)
        var session = present(ghostty)
        precondition(session.windows.count == 1)
        var w = session.windows[0]
        precondition(w.edge == .bottom && w.y == 10 && w.image.height == 8 + 8)
        precondition(w.x == 6 && w.image.width == 18)
        precondition(w.buttons.count == 1)
        w.buttons[0].press()
        w.buttons[0].release(inside: true)
        precondition(!shown && closed == 1)
        precondition(present(ghostty).windows.isEmpty)
        // The default edge is the top; with no room there it flips below.
        shown = true
        let plain = Color.red.frame(width: 10, height: 10).popover(isPresented: binding) { Color.blue.frame(width: 40, height: 10) }
        precondition(present(plain.position(x: 50, y: 40).frame(width: 100, height: 60)).windows[0].edge == .top)
        precondition(present(plain.position(x: 50, y: 5).frame(width: 100, height: 60)).windows[0].edge == .bottom)

        // A press inside keeps it; a press outside closes it and goes on to the window.
        session = present(ghostty)
        w = session.windows[0]
        precondition(session.mouseDown(x: w.x + 1, y: w.y + 9))
        precondition(shown && session.windows.count == 1)
        precondition(!session.mouseDown(x: 90, y: 50))
        precondition(!shown && session.windows.isEmpty && closed == 1)
        precondition(!session.mouseDown(x: 90, y: 50))

        // Escape closes the most recent popover only.
        shown = true
        var second = true
        let both = VStack(spacing: 20) {
            TupleView((Color.red.frame(width: 10, height: 10).popover(isPresented: binding, arrowEdge: .bottom) { Color.blue.frame(width: 4, height: 4) },
                       Color.red.frame(width: 10, height: 10).popover(isPresented: Binding(get: { second }, set: { second = $0 }), arrowEdge: .bottom) { Color.blue.frame(width: 4, height: 4) }))
        }.frame(width: 100, height: 60)
        session = present(both)
        precondition(session.windows.count == 2)
        precondition(session.cancel() && shown && !second && session.windows.count == 1)
        precondition(session.cancel() && !shown && !session.cancel())
        print("PASS popover placement, flipping, chrome, anchors, buttons, outside press, escape")
    }
}
