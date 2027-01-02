// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics
import LeafRaster
import struct Foundation.Data
import struct Foundation.URL

private func pixel(_ image: ImagePlane, _ x: Int, _ y: Int) -> [UInt8] {
    let i = 4*(y*image.width+x)
    return Array(image.bytes[i..<(i+4)])
}

// One black, regular text run for the host label control.
private func title(_ runs: [Text.Run]) -> ImagePlane? {
    guard runs.count == 1, let run = runs.first,
          let scratch = leaf_create(1,1) else { return nil }
    defer { leaf_free(scratch) }
    let scalars = run.string.unicodeScalars.map(\.value)
    let font = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"
    let size = Int32(run.font.resolved(scale: 1).points)
    var metrics = LeafMetrics()
    let count = Int32(scalars.count)
    guard leaf_run(scratch,font,size,scalars,count,0,0,nil,&metrics) != 0 else { return nil }
    let w = metrics.width, h = metrics.ascent+metrics.descent, baseline = metrics.ascent
    guard let canvas = leaf_create(w,h) else { return nil }
    defer { leaf_free(canvas) }
    var ink = LeafColor(r:0,g:0,b:0,a:255)
    guard leaf_run(canvas,font,size,scalars,count,0,baseline,&ink,&metrics) != 0 else { return nil }
    return .init(width: Int(w), height: Int(h),
                 bytes: Array(UnsafeBufferPointer(start: leaf_pixels(canvas), count: Int(w*h*4))))
}

@main struct Controls {
    static func main() throws {
        precondition(MemoryLayout<Image>.size == 8 && MemoryLayout<Image?>.size == 8)
        precondition(ImagePlane(width: 1,height: 2,bytes: [0]) == nil)
        precondition(ImagePlane(width: Int.max,height: 2,bytes: []) == nil)
        let bytes = (0..<12).flatMap { i -> [UInt8] in [UInt8(i),0,0,255] }
        let source = ImagePlane(width: 4,height: 3,bytes: bytes)!
        let icon = Image(pixels: source)
        let original = ImageRenderer(content: icon)
        precondition(original.raster(width: 8, height: 6)?.bytes == bytes)
        let caps = EdgeInsets(_all: 1)
        let stretched = ImageRenderer(content: icon.resizable(capInsets: caps)).raster(width: 8,height: 5)!
        for (y,sy) in [0,1,1,1,2].enumerated() {
            for (x,sx) in [0,1,1,1,2,2,2,3].enumerated() {
                precondition(pixel(stretched,x,y) == pixel(source,sx,sy))
            }
        }
        let tiled = ImageRenderer(content: icon.resizable(capInsets: caps,resizingMode: .tile))
            .raster(width: 8,height: 5)!
        precondition((0..<8).map { pixel(tiled,$0,0)[0] } == [0,1,2,1,2,1,2,3])
        let tiny = ImageRenderer(content: icon.resizable(capInsets: caps)).raster(width: 1,height: 1)!
        precondition(pixel(tiny,0,0) == pixel(source,3,2))
        precondition(ImageRenderer(content: icon.resizable(capInsets: .init(_all: 3))).raster() == nil)
        precondition(ImageRenderer(content: Optional<Image>.none).raster() == nil)
        precondition(ImageRenderer(content: Optional(icon)).raster()?.bytes == bytes)
        precondition(ImageRenderer(content: Image(systemName: "tirol.nonexistent.735")).raster() == nil)
        precondition(ImageRenderer(content: Image("tirol.nonexistent.735", bundle: nil)).raster() == nil)
        let overlay = Image(pixels: ImagePlane(width:1,height:1,bytes:[255,0,0,128])!)
        let mix = ImageRenderer(content: ZStack { TupleView((Color.blue, overlay)) }).raster(width:1,height:1)!
        precondition(mix.bytes == [128,0,127,255])
        let raw = Array(try Data(contentsOf: URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("plus.rgba")))
        let bitmap = ImagePlane(width: Int(raw[0]),height: Int(raw[1]),bytes: Array(raw.dropFirst(2)))!
        let plus = Image(pixels: bitmap)
        original.content = plus
        let result = original.raster()!
        precondition(result.bytes == bitmap.bytes)
        let doubled = ImageRenderer(content: plus.resizable()).raster(
            width: Double(bitmap.width*2),height: Double(bitmap.height*2))!
        for j in 0..<doubled.height {
            for i in 0..<doubled.width { precondition(pixel(doubled,i,j) == pixel(bitmap,i/2,j/2)) }
        }
        let label = Label(title: { Text(String("Add")) }, icon: { plus })
        let renderer = ImageRenderer(content: label)
        precondition(renderer.raster() == nil)
        let line = renderer.raster(text: title)!
        precondition(line.width > bitmap.width+4)
        var left = 0, right = 0
        for y in 0..<line.height {
            for x in 0..<line.width where pixel(line,x,y)[3] > 0 {
                if x < bitmap.width { left += 1 }
                else { precondition(x >= bitmap.width+4); right += 1 }
            }
        }
        precondition(left > 0 && right > 0)
        print("PASS bitmap, caps, tile, missing, alpha, symbol", bitmap.width, bitmap.height,
              "label", line.width, line.height, "coverage", left, right)
    }
}
