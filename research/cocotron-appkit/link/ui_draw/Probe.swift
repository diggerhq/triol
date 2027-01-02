// SPDX-License-Identifier: Apache-2.0
import HostingKit

final class Scene: NSView {
  var alternate = false
  var calls = 0
  override func draw(_ dirtyRect: NSRect) {
    calls += 1
    mark()
    // Logical coordinates measured down from the top of the sky.
    func rect(_ x: Int32, _ y: Int32, _ w: Int32, _ h: Int32, _ rgb: UInt32) {
      fill(x, 224 - y - h, w, h, rgb)
    }
    rect(0, 0, 336, 224, 0x1b2150)
    rect(0, 28, 336, 196, 0x343067)
    rect(0, 46, 336, 178, 0x60417c)
    rect(0, 62, 336, 162, 0xa45583)
    rect(0, 78, 336, 146, 0xdf7782)
    rect(0, 96, 336, 128, 0xffad7a)
    rect(0, 114, 336, 110, 0xffcf91)
    func star(_ x: Int32, _ y: Int32) {
      rect(x - 1, y, 3, 1, 0xffe7ae)
      rect(x, y - 2, 1, 5, 0xffe7ae)
    }
    star(25, 20)
    star(86, 35)
    star(199, 22)
    star(303, 41)
    star(150, 55)
    var i: Int32 = 0
    while i < 38 {
      rect((i * 109 + 41) % 330, (i * i * 7 + 13) % 58 + 3, 1, 1, 0xffeacc)
      i += 1
    }
    let glow: UInt32 = alternate ? 0x91edff : 0xffedaa
    var y: Int32 = -26
    while y < 26 {
      var x: Int32 = 0
      while x * x + y * y < 676 { x += 1 }
      rect(224 - x, 85 + y, 2 * x + 1, 1, glow)
      y += 1
    }
    func peak(_ apex: Int32, _ top: Int32, _ shade: UInt32, _ lit: UInt32) {
      var y = top
      while y < 148 {
        let w = y - top
        let split = (w / 6) % 3 - w / 4
        rect(apex - w, y, w + split + 1, 1, shade)
        rect(apex + split, y, w - split + 1, 1, lit)
        y += 1
      }
    }
    peak(167, 84, 0x684675, 0xc07685)
    peak(283, 74, 0x543d6e, 0x92608a)
    peak(100, 54, 0x302c60, 0x81517a)
    peak(36, 88, 0x24264f, 0x624375)
    peak(325, 91, 0x24264f, 0x624375)
    rect(0, 146, 336, 78, 0x233965)
    rect(0, 146, 336, 7, 0x98618a)
    rect(0, 153, 336, 9, 0x634f80)
    rect(0, 162, 336, 12, 0x434477)
    rect(0, 174, 336, 14, 0x323e70)
    i = 0
    while i < 55 {
      rect((i * 79 + 8) % 316, 149 + (i * i * 3 + 2 * i) % 73, 6 + i % 16, 1, 0x775885)
      i += 1
    }
    i = 0
    while i < 14 {
      let w = 39 - i * 2
      rect(224 - w / 2 + (i * 13) % 11 - 5, 146 + i * 4, w, 2, glow)
      i += 1
    }
    func tree(_ x: Int32, _ foot: Int32, _ h: Int32) {
      rect(x - 1, foot - h, 3, h, 0x111c3b)
      var r: Int32 = 1
      while r < h - 5 {
        let w = r / 6 + (r % (h / 5)) / 3
        rect(x - w, foot - h + r, w * 2 + 1, 2, 0x111c3b)
        r += 2
      }
    }
    i = 0
    while i < 18 {
      tree(i * 8, 147, 17 + (i * 23) % 29)
      tree(336 - i * 5, 147, 17 + (i * 37) % 21)
      i += 1
    }
    i = 0
    while i < 90 {
      rect(i * 2, 166 + i * 2 / 3, 2, 60, 0x111c3b)
      rect(334 - i * 2, 180 + i, 2, 44, 0x111c3b)
      i += 1
    }
    tree(12, 192, 103)
    tree(43, 195, 72)
    tree(72, 212, 48)
    tree(290, 217, 68)
    tree(320, 209, 111)
  }
}
@_cdecl("scene")
public func scene(_ alternate: Int32) -> UnsafeMutableRawPointer {
  let v = Scene(frame: NSMakeRect(0, 0, 336, 224))
  v.alternate = alternate != 0
  return Unmanaged.passRetained(v).toOpaque()
}
@_cdecl("draws")
public func draws(_ p: UnsafeMutableRawPointer) -> Int {
  Unmanaged<Scene>.fromOpaque(p).takeUnretainedValue().calls
}
@_cdecl("invalidate")
public func invalidate(_ p: UnsafeMutableRawPointer) {
  let view = Unmanaged<Scene>.fromOpaque(p).takeUnretainedValue()
  view.alternate.toggle()
  view.needsDisplay = true
}
