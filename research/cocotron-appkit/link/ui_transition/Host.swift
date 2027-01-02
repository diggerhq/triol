// SPDX-License-Identifier: Apache-2.0
@_spi(Tirol) import SwiftUI
import CoreGraphics

private func tile() -> some View {
    HStack(spacing: 0) {
        TupleView((Color.red.frame(width: 2, height: 4), Color.blue.frame(width: 2, height: 4)))
    }
}

private func raster<V: View>(_ view: V, _ fraction: Double) -> ImagePlane? {
    var env = EnvironmentValues()
    env.transitionVisibility = fraction
    return ImageRenderer(content: view.padding(4)).raster(environment: env)
}

// Compare the entire padded image, including pixels outside the original bounds.
private func check(_ effect: AnyTransition, _ fraction: Double, _ x: Int, _ y: Int,
                   _ side: Int = 4, _ alpha: UInt8 = 255, reversed: Bool = false,
                   line: UInt = #line) {
    let image = raster(tile().transition(effect), fraction)!
    precondition(image.width == 12 && image.height == 12)
    for j in 0..<12 {
        for i in 0..<12 {
            let k = 4 * (j * 12 + i)
            var expected: [UInt8] = [0,0,0,0]
            if alpha > 0 && (x..<x+side).contains(i) && (y..<y+side).contains(j) {
                expected = (i < x + side/2) != reversed ? [255,0,0,alpha] : [0,0,255,alpha]
            }
            precondition(Array(image.bytes[k..<k+4]) == expected, "pixel \(i),\(j)", line: line)
        }
    }
}

@main struct Tests {
    static func main() {
        precondition(MemoryLayout<AnyTransition>.size == MemoryLayout<UnsafeRawPointer>.size)
        let up = AnyTransition.move(edge: .top)
        let right = AnyTransition.move(edge: .trailing)
        let shrink = AnyTransition.scale(scale: 0, anchor: .topLeading)
        check(up, 0, 4, 0)
        check(.move(edge: .leading), 0, 0, 4)
        check(right, 0, 8, 4)
        check(.move(edge: .bottom), 0, 4, 8)
        check(.opacity, -1, 4, 4, 4, 0)
        check(.opacity, 2, 4, 4)
        check(.scale(scale: 0), 0, 4, 4, 0)
        check(.scale(scale: 0), 0.5, 5, 5, 2)
        check(.scale(scale: 0, anchor: .bottomTrailing), 0.5, 6, 6, 2)
        check(.scale(scale: -1), 0, 4, 4, reversed: true)
        check(.scale(scale: 2), 0, 2, 2, 8)
        check(right.combined(with: shrink), 0.5, 5, 4, 2)
        check(shrink.combined(with: right), 0.5, 6, 4, 2)
        let combined = up.combined(with: .opacity)
        check(combined, 0, 4, 0, 4, 0)
        check(combined, 0.5, 4, 2, 4, 128)
        check(combined, 1, 4, 4)
        check(combined.combined(with: .opacity), 0.5, 4, 2, 4, 64)
        check(up, 0.5, 4, 2)
        check(.opacity.combined(with: .scale(scale: 0.95)), 0.5, 4, 4, 4, 128)
        let list = HStack(spacing: 0) {
            TupleView((Color.red.frame(width: 2, height: 4).transition(up),
                       Color.blue.frame(width: 2, height: 4)))
        }
        let stack = raster(list, 0.5)!
        let red = 4 * (2 * 12 + 4), blue = red + 8
        precondition(Array(stack.bytes[red..<red+4]) == [255,0,0,255])
        precondition(stack.bytes[blue+3] == 0)
        precondition(stack.bytes[blue+2*12*4+2] == 255)
        let normal = ImageRenderer(content: tile()).raster()!
        let unchanged = ImageRenderer(content: tile().transition(combined)).raster()!
        precondition(normal.bytes == unchanged.bytes)
        // Overlapping content fades once after compositing.
        let pair = ZStack { TupleView((Color.red.zIndex(1), Color.blue)) }
        let group = raster(pair.frame(width: 4, height: 4).transition(.opacity), 0.5)!
        let i = 4 * (5 * 12 + 5)
        precondition(Array(group.bytes[i..<i+4]) == [255,0,0,128])
        precondition(raster(tile().transition(.opacity), .nan) == nil)
        precondition(raster(tile().transition(.scale(scale: .infinity)), 0) == nil)
        print("PASS transition pixels, composition, visibility, invalid inputs")
    }
}
