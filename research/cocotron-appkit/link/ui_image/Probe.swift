// SPDX-License-Identifier: Apache-2.0
import LeafRaster

@_cdecl("render_title")
public func renderTitle(_ dst: UnsafeMutablePointer<UInt8>, _ width: UnsafeMutablePointer<Int32>,
                        _ height: UnsafeMutablePointer<Int32>) -> Int32 {
    func title(_ path: String) -> GlyphLine? {
        GlyphLine([GlyphSpan(path: path, size: 13, text: "Add".unicodeScalars.map(\.value),
                             ink: LeafColor(r: 0, g: 0, b: 0, a: 255))])
    }
    guard title("/sample/absent.ttf") == nil else { return 12 }
    guard let regular = title("/sample/regular.ttf"), let bold = title("/sample/bold.ttf"),
          regular.rgba != bold.rgba, regular.width <= 64, regular.height <= 64 else { return 13 }
    width.pointee = Int32(regular.width)
    height.pointee = Int32(regular.height)
    regular.rgba.withUnsafeBufferPointer { dst.update(from: $0.baseAddress!, count: $0.count) }
    return 0
}
